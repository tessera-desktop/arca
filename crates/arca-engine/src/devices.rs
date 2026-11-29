//! Removable volumes: discovery, user-level mount control, and hotplug polling.
//!
//! A plugged-in USB stick is mounted for the user by whatever session file
//! manager their desktop ships. Arca *is* a file manager, so it has to do that
//! job itself: list the removable filesystems, mount one without root through
//! `org.freedesktop.UDisks2` over the system D-Bus, unmount/eject it safely,
//! and notice when a stick is pulled.
//!
//! # Boundaries
//!
//! Discovery reads only kernel and udev interfaces — never a hardware probe:
//!
//! - `/sys/class/block/*` — which block devices exist, their device numbers,
//!   sizes, and whether the containing disk is removable.
//! - `/run/udev/data/b<major>:<minor>` — the filesystem type, label and bus of
//!   each device, exactly as udev already probed them.
//! - `/proc/self/mountinfo` — which of those device numbers are mounted, and
//!   where. Matching by *device number* survives `/dev/disk/*` aliasing.
//!
//! Mounting talks directly to `org.freedesktop.UDisks2` over the system D-Bus
//! Unix socket via [`crate::dbus`] rather than calling `mount(2)`: an
//! unprivileged process must not mount, and the udisks2 daemon is the component
//! that owns the policy question ("may the active local user mount this
//! removable filesystem?"). Its stock polkit default answers *yes* for
//! `filesystem-mount` on removable media, so no password is required, while a
//! mount policy tightened by an administrator is still honoured instead of
//! bypassed.
//!
//! Everything here is a plain value over injectable roots, so the parsing logic
//! and D-Bus round trips are unit-tested against fixture trees and an
//! in-process mock bus without touching real hardware (ADR-0019).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::dbus::{self, Connection, Encoder, FLAG_ALLOW_INTERACTIVE_AUTHORIZATION, Variant};
use crate::watch::WakeFn;

const UDISKS2_BUS_NAME: &str = "org.freedesktop.UDisks2";
const UDISKS2_MANAGER_PATH: &str = "/org/freedesktop/UDisks2/Manager";
const UDISKS2_MANAGER_IFACE: &str = "org.freedesktop.UDisks2.Manager";
const UDISKS2_BLOCK_IFACE: &str = "org.freedesktop.UDisks2.Block";
const UDISKS2_FILESYSTEM_IFACE: &str = "org.freedesktop.UDisks2.Filesystem";
const UDISKS2_DRIVE_IFACE: &str = "org.freedesktop.UDisks2.Drive";

const DBUS_PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const DBUS_QUIET_TIMEOUT: Duration = Duration::from_secs(15);
const DBUS_INTERACTIVE_TIMEOUT: Duration = Duration::from_secs(120);

/// How often the hotplug poller re-reads the device tree.
///
/// A stick takes a moment to be probed by udev, so the interval only has to be
/// short enough to feel immediate. Polling `/sys` is a handful of small reads,
/// not a hardware scan, so this costs nothing measurable.
pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_millis(1500);

/// The byte size of a `/sys` `size` unit (512-byte sectors, always).
const SECTOR_SIZE: u64 = 512;

/// What to do with a volume. A type rather than three booleans so no call site
/// can swap the destructive direction (unmount) for the safe one (mount).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VolumeOp {
    /// Ask udisks2 to mount the filesystem.
    Mount,
    /// Ask udisks2 to unmount it and flush the cache.
    Unmount,
    /// Unmount (if mounted) and power the drive off, so the stick can be pulled
    /// without losing a buffered write.
    Eject,
}

impl VolumeOp {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            VolumeOp::Mount => "mount",
            VolumeOp::Unmount => "unmount",
            VolumeOp::Eject => "eject",
        }
    }

    /// Whether the operation leaves the volume unmounted.
    #[must_use]
    pub fn unmounts(self) -> bool {
        matches!(self, VolumeOp::Unmount | VolumeOp::Eject)
    }
}

/// One removable filesystem, as the kernel currently reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    /// Kernel device node, e.g. `/dev/sda1`.
    pub device: String,
    /// The filesystem label, or the device name when it has none.
    pub name: String,
    /// Filesystem type as udev detected it (`exfat`, `vfat`, `ext4`, …).
    pub fs_type: String,
    /// Filesystem size in bytes.
    pub size: u64,
    /// Drive model, for the status line (`SanDisk 3.2Gen1`).
    pub drive_model: String,
    /// Where it is mounted, or `None` when it is not.
    pub mount_point: Option<PathBuf>,
    /// Mounted read-only (write-protect switch, dirty exfat, `ro` mount).
    pub read_only: bool,
}

impl Volume {
    /// Whether the filesystem is mounted.
    #[must_use]
    pub fn is_mounted(&self) -> bool {
        self.mount_point.is_some()
    }

    /// Whether `path` lies on this volume.
    ///
    /// Lets the UI notice that the directory being browsed is about to vanish
    /// underneath the user when the volume is unmounted.
    #[must_use]
    pub fn holds(&self, path: &str) -> bool {
        let Some(mount_point) = &self.mount_point else {
            return false;
        };
        let mount_point = mount_point.to_string_lossy();
        path == mount_point
            || (path.starts_with(mount_point.as_ref())
                && path.as_bytes().get(mount_point.len()) == Some(&b'/'))
    }
}

/// Discovery roots plus the system D-Bus endpoint for udisks2.
///
/// [`VolumeService::system`] reads the live kernel interfaces and speaks
/// `org.freedesktop.UDisks2` directly over the system D-Bus socket;
/// [`VolumeService::sandboxed`] repoints every root at a fixture tree and has
/// no bus endpoint at all, which is what tests use.
#[derive(Clone, Debug)]
pub struct VolumeService {
    sysfs: PathBuf,
    udev: PathBuf,
    mountinfo: PathBuf,
    dbus_socket: Option<PathBuf>,
}

impl VolumeService {
    /// The live system: `/sys`, `/run/udev`, `/proc`, and the system D-Bus
    /// socket when `org.freedesktop.UDisks2` is running or activatable.
    #[must_use]
    pub fn system() -> VolumeService {
        let dbus_socket = dbus::system_bus_socket().filter(|sock| udisks2_available(sock));
        VolumeService {
            sysfs: PathBuf::from("/sys/class/block"),
            udev: PathBuf::from("/run/udev/data"),
            mountinfo: PathBuf::from("/proc/self/mountinfo"),
            dbus_socket,
        }
    }

    /// A read-only service over explicit roots, with no D-Bus endpoint.
    #[must_use]
    pub fn sandboxed(
        sysfs: impl Into<PathBuf>,
        udev: impl Into<PathBuf>,
        mountinfo: impl Into<PathBuf>,
    ) -> VolumeService {
        VolumeService {
            sysfs: sysfs.into(),
            udev: udev.into(),
            mountinfo: mountinfo.into(),
            dbus_socket: None,
        }
    }

    /// Connect mount/unmount/eject requests to an explicit D-Bus Unix socket
    /// (tests point this at an in-process mock bus).
    #[must_use]
    pub fn with_dbus_socket(mut self, socket: impl Into<PathBuf>) -> VolumeService {
        self.dbus_socket = Some(socket.into());
        self
    }

    /// Whether mount/unmount/eject can be performed at all.
    #[must_use]
    pub fn supports_mounts(&self) -> bool {
        self.dbus_socket.is_some()
    }

    /// Every removable filesystem currently present, in a stable order.
    #[must_use]
    pub fn scan(&self) -> Vec<Volume> {
        let _span = crate::telemetry::span("devices.scan");
        let mounts = self.mounts();
        let mut volumes = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.sysfs) else {
            return volumes;
        };
        for entry in entries.flatten() {
            let node = entry.file_name().to_string_lossy().into_owned();
            // Device-mapper, MD, loop and RAM disks are never removable media,
            // and their names would otherwise be mistaken for partitions.
            if node.starts_with("dm-")
                || node.starts_with("md")
                || node.starts_with("loop")
                || node.starts_with("ram")
                || node.starts_with("zram")
            {
                continue;
            }
            if let Some(volume) = self.read_volume(&node, &mounts) {
                volumes.push(volume);
            }
        }
        volumes.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.device.cmp(&b.device))
        });
        volumes
    }

    fn read_volume(&self, node: &str, mounts: &[(String, PathBuf, bool)]) -> Option<Volume> {
        let dir = self.sysfs.join(node);
        let device_number = read_trimmed(&dir.join("dev"))?;
        let is_partition = dir.join("partition").exists();
        // A partition's disk is the directory its entry resolves out of; a
        // whole-disk entry is its own disk.
        let disk_node = if is_partition {
            disk_of(&dir)
        } else {
            node.to_string()
        };
        let disk_dir = self.sysfs.join(&disk_node);

        let record = self.udev_record(&device_number);
        let disk_number = read_trimmed(&disk_dir.join("dev")).unwrap_or_default();
        let disk_record = self.udev_record(&disk_number);

        // Only filesystems are mountable. Swap, LUKS containers and RAID
        // members need a different conversation with udisks2 (unlock, assemble)
        // and are deliberately out of scope.
        let fs_type = udev_value(&record, "ID_FS_TYPE").unwrap_or_default();
        let usage = udev_value(&record, "ID_FS_USAGE").unwrap_or_default();
        if fs_type.is_empty() || fs_type == "swap" || (!usage.is_empty() && usage != "filesystem") {
            return None;
        }

        let removable = read_trimmed(&disk_dir.join("removable")).as_deref() == Some("1")
            || udev_value(&disk_record, "ID_BUS").as_deref() == Some("usb")
            || udev_value(&record, "ID_BUS").as_deref() == Some("usb");
        if !removable {
            return None;
        }

        let label = udev_value(&record, "ID_FS_LABEL").filter(|label| !label.is_empty());
        let size = read_trimmed(&dir.join("size"))
            .and_then(|sectors| sectors.parse::<u64>().ok())
            .map(|sectors| sectors * SECTOR_SIZE)
            .unwrap_or(0);
        let drive_model = udev_value(&disk_record, "ID_MODEL")
            .or_else(|| udev_value(&record, "ID_MODEL"))
            .map(|model| model.replace('_', " "))
            .unwrap_or_default();

        // One device number can appear twice (a bind mount); the first entry in
        // mountinfo order is the primary mount.
        let mount = mounts
            .iter()
            .find(|(number, _, _)| *number == device_number);
        let mount_point = mount.map(|(_, path, _)| path.clone());
        let read_only = mount.is_some_and(|(_, _, read_only)| *read_only);

        Some(Volume {
            device: format!("/dev/{node}"),
            name: label.unwrap_or_else(|| node.to_string()),
            fs_type,
            size,
            drive_model,
            mount_point,
            read_only,
        })
    }

    /// udev's recorded properties for one device number (`major:minor`).
    fn udev_record(&self, device_number: &str) -> String {
        if device_number.is_empty() {
            return String::new();
        }
        std::fs::read_to_string(self.udev.join(format!("b{device_number}"))).unwrap_or_default()
    }

    /// `(device number, mount point, read-only)` for every mount.
    fn mounts(&self) -> Vec<(String, PathBuf, bool)> {
        let Ok(content) = std::fs::read_to_string(&self.mountinfo) else {
            return Vec::new();
        };
        parse_mountinfo(&content)
    }

    /// Mount `volume` and report where it landed.
    ///
    /// This is the user-initiated path, so udisks2 may raise a polkit
    /// authentication prompt when the administrator's policy asks for one.
    pub fn mount(&self, volume: &Volume) -> Result<Option<PathBuf>, String> {
        self.mount_with_mode(volume, true)
    }

    /// Mount `volume` without any chance of an authentication prompt.
    ///
    /// Used for the automatic mount of newly appeared media: the user did not
    /// ask for it, so it must either work silently or not happen at all.
    pub fn mount_quietly(&self, volume: &Volume) -> Result<Option<PathBuf>, String> {
        self.mount_with_mode(volume, false)
    }

    fn mount_with_mode(
        &self,
        volume: &Volume,
        interactive: bool,
    ) -> Result<Option<PathBuf>, String> {
        let _span = crate::telemetry::span("devices.op");
        let mut conn = self.connect_dbus(if interactive {
            DBUS_INTERACTIVE_TIMEOUT
        } else {
            DBUS_QUIET_TIMEOUT
        })?;
        let block_path = resolve_block_device(&mut conn, &volume.device)?;
        let (body, flags) = options_body_and_flags(interactive);
        let reply = conn.call(
            UDISKS2_BUS_NAME,
            &block_path,
            UDISKS2_FILESYSTEM_IFACE,
            "Mount",
            "a{sv}",
            &body,
            flags,
        )?;
        let mount_path = reply.body_decoder().read_string()?;
        Ok((!mount_path.is_empty()).then(|| PathBuf::from(mount_path)))
    }

    /// Unmount `volume`.
    pub fn unmount(&self, volume: &Volume) -> Result<(), String> {
        let _span = crate::telemetry::span("devices.op");
        let mut conn = self.connect_dbus(DBUS_INTERACTIVE_TIMEOUT)?;
        let block_path = resolve_block_device(&mut conn, &volume.device)?;
        unmount_block(&mut conn, &block_path, true)
    }

    /// Unmount `volume` (when mounted) and power its drive off.
    pub fn eject(&self, volume: &Volume) -> Result<(), String> {
        let _span = crate::telemetry::span("devices.op");
        let mut conn = self.connect_dbus(DBUS_INTERACTIVE_TIMEOUT)?;
        let block_path = resolve_block_device(&mut conn, &volume.device)?;
        if volume.is_mounted() {
            unmount_block(&mut conn, &block_path, true)?;
        }
        let drive_path = block_drive_object(&mut conn, &block_path)?;
        let (body, flags) = options_body_and_flags(true);
        conn.call(
            UDISKS2_BUS_NAME,
            &drive_path,
            UDISKS2_DRIVE_IFACE,
            "PowerOff",
            "a{sv}",
            &body,
            flags,
        )?;
        Ok(())
    }

    fn connect_dbus(&self, timeout: Duration) -> Result<Connection, String> {
        let socket = self.dbus_socket.as_ref().ok_or_else(|| {
            "udisks2 is not available on the system D-Bus; install udisks2 to mount removable media"
                .to_string()
        })?;
        Connection::connect(socket, timeout)
    }
}

impl Default for VolumeService {
    /// No devices and no D-Bus endpoint: the safe default for embedders and
    /// tests that never configure a service.
    fn default() -> Self {
        Self::sandboxed(
            "/nonexistent/sys/class/block",
            "/nonexistent/udev/data",
            "/nonexistent/mountinfo",
        )
    }
}

/// Check whether `org.freedesktop.UDisks2` is currently running on or
/// activatable via the D-Bus socket at `socket`.
fn udisks2_available(socket: &Path) -> bool {
    let Ok(mut conn) = Connection::connect(socket, DBUS_PROBE_TIMEOUT) else {
        return false;
    };
    let mut name_arg = Encoder::new();
    name_arg.write_string(UDISKS2_BUS_NAME);
    if let Ok(reply) = conn.call(
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        "s",
        &name_arg.into_bytes(),
        0,
    ) && reply.body_decoder().read_bool().unwrap_or(false)
    {
        return true;
    }
    if let Ok(reply) = conn.call(
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "ListActivatableNames",
        "",
        &[],
        0,
    ) && let Ok(names) = reply.body_decoder().read_string_array()
    {
        return names.iter().any(|name| name == UDISKS2_BUS_NAME);
    }
    false
}

/// Encode the UDisks2 `a{sv}` options dictionary and D-Bus header flags.
///
/// An automatic mount (`interactive == false`) sets
/// `auth.no_user_interaction = true` and omits
/// `ALLOW_INTERACTIVE_AUTHORIZATION`, so polkit never raises an unrequested
/// password prompt.
fn options_body_and_flags(interactive: bool) -> (Vec<u8>, u8) {
    let mut enc = Encoder::new();
    if interactive {
        enc.write_dict(&[]);
        (enc.into_bytes(), FLAG_ALLOW_INTERACTIVE_AUTHORIZATION)
    } else {
        enc.write_dict(&[("auth.no_user_interaction", Variant::Bool(true))]);
        (enc.into_bytes(), 0)
    }
}

fn unmount_block(conn: &mut Connection, block_path: &str, interactive: bool) -> Result<(), String> {
    let (body, flags) = options_body_and_flags(interactive);
    conn.call(
        UDISKS2_BUS_NAME,
        block_path,
        UDISKS2_FILESYSTEM_IFACE,
        "Unmount",
        "a{sv}",
        &body,
        flags,
    )?;
    Ok(())
}

/// Ask `org.freedesktop.UDisks2.Manager.ResolveDevice` for the D-Bus object
/// path of a kernel block device node such as `/dev/sda1`.
fn resolve_block_device(conn: &mut Connection, device: &str) -> Result<String, String> {
    let mut args = Encoder::new();
    args.write_dict(&[("path", Variant::String(device.to_string()))]);
    args.write_dict(&[]);
    let reply = conn.call(
        UDISKS2_BUS_NAME,
        UDISKS2_MANAGER_PATH,
        UDISKS2_MANAGER_IFACE,
        "ResolveDevice",
        "a{sv}a{sv}",
        &args.into_bytes(),
        0,
    )?;
    let paths = reply.body_decoder().read_string_array()?;
    paths
        .into_iter()
        .next()
        .ok_or_else(|| format!("Device {device} is not registered with udisks2"))
}

/// Read the `org.freedesktop.UDisks2.Block.Drive` object path property.
fn block_drive_object(conn: &mut Connection, block_path: &str) -> Result<String, String> {
    let mut args = Encoder::new();
    args.write_string(UDISKS2_BLOCK_IFACE);
    args.write_string("Drive");
    let reply = conn.call(
        UDISKS2_BUS_NAME,
        block_path,
        "org.freedesktop.DBus.Properties",
        "Get",
        "ss",
        &args.into_bytes(),
        0,
    )?;
    match reply.body_decoder().read_variant()? {
        Variant::ObjectPath(path) if !path.is_empty() && path != "/" => Ok(path),
        _ => Err(format!("No drive object associated with {block_path}")),
    }
}

/// `(device number, mount point, read-only)` for each `/proc/self/mountinfo`
/// line. Octal escapes (`\040` for a space) are decoded per `proc(5)`.
fn parse_mountinfo(content: &str) -> Vec<(String, PathBuf, bool)> {
    let mut mounts = Vec::new();
    for line in content.lines() {
        let mut fields = line.split(' ');
        // mount ID, parent ID, major:minor, root, mount point, per-mount
        // options; the filesystem type and source follow a `-` separator.
        let (
            Some(_id),
            Some(_parent),
            Some(device_number),
            Some(_root),
            Some(mount_point),
            Some(options),
        ) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        )
        else {
            continue;
        };
        // `ro` in the per-mount options means this mount is read-only even when
        // the filesystem itself is writable.
        let read_only = options.split(',').any(|option| option == "ro");
        mounts.push((
            device_number.to_string(),
            PathBuf::from(decode_mount_escape(mount_point)),
            read_only,
        ));
    }
    mounts
}

/// Decode the octal escapes `proc(5)` uses in mount paths.
fn decode_mount_escape(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\' && index + 3 < bytes.len() {
            let digits = &field[index + 1..index + 4];
            if digits.chars().all(|c| c.is_digit(8))
                && let Ok(value) = u8::from_str_radix(digits, 8)
            {
                out.push(value);
                index += 4;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `E:ID_FS_LABEL=stick` → `stick`, from a udev device record.
fn udev_value(record: &str, key: &str) -> Option<String> {
    record.lines().find_map(|line| {
        let line = line.strip_prefix("E:")?;
        let (name, value) = line.split_once('=')?;
        (name == key).then(|| value.to_string())
    })
}

fn read_trimmed(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|value| value.trim().to_string())
}

/// Resolve `/sys/class/block/sda1` to its disk entry name (`sda`).
fn disk_of(entry: &Path) -> String {
    std::fs::canonicalize(entry)
        .ok()
        // …/block/sda/sda1 → the last component is the partition, the one
        // before it is the disk.
        .and_then(|target| target.parent().map(Path::to_path_buf))
        .and_then(|parent| {
            parent
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_default()
}

enum DeviceCommand {
    Refresh,
    SetWakeFn(Option<WakeFn>),
    Stop,
}

/// Polls the device tree off the UI thread and publishes snapshots.
///
/// Modelled on [`crate::watch::FsWatcher`]: a named worker thread, a command
/// channel for "rescan now" / "wake the UI", and a snapshot channel the caller
/// drains without blocking. A snapshot is published only when it differs from
/// the previous one, so an idle machine produces no frames.
pub struct DeviceMonitor {
    cmd_tx: Sender<DeviceCommand>,
    snapshots: Receiver<Vec<Volume>>,
    worker: Option<JoinHandle<()>>,
}

impl DeviceMonitor {
    /// Start polling `service` every `interval`.
    pub fn start(service: VolumeService, interval: Duration) -> std::io::Result<DeviceMonitor> {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (snapshots_tx, snapshots) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("arca-devices".into())
            .spawn(move || run_monitor(service, interval, cmd_rx, snapshots_tx))?;
        Ok(DeviceMonitor {
            cmd_tx,
            snapshots,
            worker: Some(worker),
        })
    }

    /// Rescan as soon as possible (after a mount or unmount, say).
    pub fn refresh(&self) {
        let _ = self.cmd_tx.send(DeviceCommand::Refresh);
    }

    /// Set or replace the callback that wakes the UI event loop.
    pub fn set_wake_fn(&self, wake_fn: Option<WakeFn>) {
        let _ = self.cmd_tx.send(DeviceCommand::SetWakeFn(wake_fn));
    }

    /// The newest snapshot, if one was published since the last drain.
    pub fn drain(&self) -> Option<Vec<Volume>> {
        let mut latest = None;
        while let Ok(snapshot) = self.snapshots.try_recv() {
            latest = Some(snapshot);
        }
        latest
    }
}

impl Drop for DeviceMonitor {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(DeviceCommand::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn run_monitor(
    service: VolumeService,
    interval: Duration,
    cmd_rx: Receiver<DeviceCommand>,
    snapshots: Sender<Vec<Volume>>,
) {
    let mut wake_fn: Option<WakeFn> = None;
    let mut last: Option<Vec<Volume>> = None;
    // The first scan runs immediately: media that was already attached when
    // the window opened must appear (and auto-mount) without waiting a poll
    // interval.
    loop {
        let volumes = service.scan();
        if last.as_ref() != Some(&volumes) {
            crate::telemetry::counter("devices.scan_changed", 1);
            log::debug!(
                target: "arca_engine::devices",
                "removable volumes: {:?}",
                volumes
                    .iter()
                    .map(|volume| (&volume.device, &volume.mount_point))
                    .collect::<Vec<_>>()
            );
            last = Some(volumes.clone());
            if snapshots.send(volumes).is_err() {
                return;
            }
            if let Some(wake) = &wake_fn {
                wake();
            }
        }

        // Then wait out the interval, reacting to commands immediately.
        let deadline = Instant::now() + interval;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match cmd_rx.recv_timeout(remaining) {
                Ok(DeviceCommand::Refresh) => break,
                Ok(DeviceCommand::SetWakeFn(new_wake_fn)) => wake_fn = new_wake_fn,
                Ok(DeviceCommand::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => break,
            }
        }
    }
}

#[cfg(test)]
pub(crate) use tests::{MockUdisks, MockUdisksConfig};

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixture tree shaped like `/sys/class/block`, `/run/udev/data` and
    /// `/proc/self/mountinfo`, so every branch is exercised without hardware.
    struct Tree {
        root: PathBuf,
    }

    impl Tree {
        fn new(tag: &str) -> Tree {
            let root = std::env::temp_dir().join(format!(
                "arca-devices-{tag}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(root.join("sys")).unwrap();
            std::fs::create_dir_all(root.join("udev")).unwrap();
            std::fs::write(root.join("mountinfo"), b"").unwrap();
            Tree { root }
        }

        fn block(&self, node: &str, device_number: &str, sectors: u64) -> &Tree {
            let dir = self.root.join("sys").join(node);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("dev"), format!("{device_number}\n")).unwrap();
            std::fs::write(dir.join("size"), format!("{sectors}\n")).unwrap();
            self
        }

        fn disk(&self, node: &str, device_number: &str, removable: bool) -> &Tree {
            self.block(node, device_number, 1);
            std::fs::write(
                self.root.join("sys").join(node).join("removable"),
                if removable { "1\n" } else { "0\n" },
            )
            .unwrap();
            self
        }

        /// Mirrors `/sys/class/block/sda1`, which is a symlink into
        /// `/sys/devices/…/block/sda/sda1`.
        fn partition(&self, disk: &str, node: &str, device_number: &str, sectors: u64) -> &Tree {
            self.block(&format!("{disk}/{node}"), device_number, sectors);
            std::fs::write(
                self.root
                    .join("sys")
                    .join(disk)
                    .join(node)
                    .join("partition"),
                b"1\n",
            )
            .unwrap();
            let real = self.root.join("sys").join(disk).join(node);
            std::os::unix::fs::symlink(&real, self.root.join("sys").join(node)).unwrap();
            self
        }

        fn udev(&self, device_number: &str, properties: &[(&str, &str)]) -> &Tree {
            let mut record = String::new();
            for (key, value) in properties {
                record.push_str(&format!("E:{key}={value}\n"));
            }
            std::fs::write(
                self.root.join("udev").join(format!("b{device_number}")),
                record,
            )
            .unwrap();
            self
        }

        fn mountinfo(&self, content: &str) -> &Tree {
            std::fs::write(self.root.join("mountinfo"), content).unwrap();
            self
        }

        fn service(&self) -> VolumeService {
            VolumeService::sandboxed(
                self.root.join("sys"),
                self.root.join("udev"),
                self.root.join("mountinfo"),
            )
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// Recorded UDisks2 method call observed by [`MockUdisks`].
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct RecordedCall {
        pub member: String,
        pub path: String,
        pub flags: u8,
        pub options: Vec<(String, Variant)>,
    }

    /// In-process mock D-Bus + UDisks2 server for unit tests in `devices` and
    /// `state`. Speaks the exact D-Bus wire protocol without touching real
    /// hardware or spawning any external binary.
    pub(crate) struct MockUdisks {
        socket: PathBuf,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
        calls: std::sync::Arc<std::sync::Mutex<Vec<RecordedCall>>>,
        worker: Option<JoinHandle<()>>,
    }

    #[derive(Clone)]
    pub(crate) struct MockUdisksConfig {
        pub mount_point: String,
        pub mount_error: Option<(String, String)>,
        pub has_owner: bool,
        pub activatable: bool,
    }

    impl Default for MockUdisksConfig {
        fn default() -> Self {
            Self {
                mount_point: "/run/media/me/stick".to_string(),
                mount_error: None,
                has_owner: true,
                activatable: true,
            }
        }
    }

    impl MockUdisks {
        pub(crate) fn start(socket: PathBuf, config: MockUdisksConfig) -> MockUdisks {
            let listener = std::os::unix::net::UnixListener::bind(&socket).expect("bind mock bus");
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let stop_worker = std::sync::Arc::clone(&stop);
            let calls_worker = std::sync::Arc::clone(&calls);

            let worker = thread::spawn(move || {
                while !stop_worker.load(std::sync::atomic::Ordering::SeqCst) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        break;
                    };
                    if stop_worker.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                    if dbus::accept_external_auth(&mut stream).is_err() {
                        continue;
                    }
                    let mut reply_serial = 1u32;
                    while let Ok(msg) = dbus::read_message(&mut stream) {
                        let member = msg.fields.member.clone().unwrap_or_default();
                        let path = msg.fields.path.clone().unwrap_or_default();
                        let next_serial = |s: &mut u32| {
                            let cur = *s;
                            *s += 1;
                            cur
                        };
                        match member.as_str() {
                            "Hello" => {
                                let mut body = Encoder::new();
                                body.write_string(":1.42");
                                let _ = dbus::write_message(
                                    &mut stream,
                                    dbus::MESSAGE_METHOD_RETURN,
                                    0,
                                    next_serial(&mut reply_serial),
                                    &dbus::HeaderFields {
                                        reply_serial: Some(msg.serial),
                                        signature: Some("s".into()),
                                        ..dbus::HeaderFields::default()
                                    },
                                    &body.into_bytes(),
                                );
                            }
                            "NameHasOwner" => {
                                let mut body = Encoder::new();
                                body.write_bool(config.has_owner);
                                let _ = dbus::write_message(
                                    &mut stream,
                                    dbus::MESSAGE_METHOD_RETURN,
                                    0,
                                    next_serial(&mut reply_serial),
                                    &dbus::HeaderFields {
                                        reply_serial: Some(msg.serial),
                                        signature: Some("b".into()),
                                        ..dbus::HeaderFields::default()
                                    },
                                    &body.into_bytes(),
                                );
                            }
                            "ListActivatableNames" => {
                                let mut body = Encoder::new();
                                if config.activatable {
                                    body.write_string_array(&[UDISKS2_BUS_NAME]);
                                } else {
                                    body.write_string_array(&[]);
                                }
                                let _ = dbus::write_message(
                                    &mut stream,
                                    dbus::MESSAGE_METHOD_RETURN,
                                    0,
                                    next_serial(&mut reply_serial),
                                    &dbus::HeaderFields {
                                        reply_serial: Some(msg.serial),
                                        signature: Some("as".into()),
                                        ..dbus::HeaderFields::default()
                                    },
                                    &body.into_bytes(),
                                );
                            }
                            "ResolveDevice" => {
                                let mut dec = msg.body_decoder();
                                let devspec = dec.read_dict().unwrap_or_default();
                                let dev_path = devspec
                                    .into_iter()
                                    .find_map(|(k, v)| match (k.as_str(), v) {
                                        ("path", Variant::String(s)) => Some(s),
                                        _ => None,
                                    })
                                    .unwrap_or_default();
                                let node = dev_path.strip_prefix("/dev/").unwrap_or(&dev_path);
                                let obj_path =
                                    format!("/org/freedesktop/UDisks2/block_devices/{node}");
                                let mut body = Encoder::new();
                                body.write_string_array(&[&obj_path]);
                                let _ = dbus::write_message(
                                    &mut stream,
                                    dbus::MESSAGE_METHOD_RETURN,
                                    0,
                                    next_serial(&mut reply_serial),
                                    &dbus::HeaderFields {
                                        reply_serial: Some(msg.serial),
                                        signature: Some("ao".into()),
                                        ..dbus::HeaderFields::default()
                                    },
                                    &body.into_bytes(),
                                );
                            }
                            "Get" => {
                                let mut body = Encoder::new();
                                body.write_variant(&Variant::ObjectPath(
                                    "/org/freedesktop/UDisks2/drives/Mock_Drive_0".into(),
                                ));
                                let _ = dbus::write_message(
                                    &mut stream,
                                    dbus::MESSAGE_METHOD_RETURN,
                                    0,
                                    next_serial(&mut reply_serial),
                                    &dbus::HeaderFields {
                                        reply_serial: Some(msg.serial),
                                        signature: Some("v".into()),
                                        ..dbus::HeaderFields::default()
                                    },
                                    &body.into_bytes(),
                                );
                            }
                            "Mount" => {
                                let options = msg.body_decoder().read_dict().unwrap_or_default();
                                calls_worker.lock().unwrap().push(RecordedCall {
                                    member,
                                    path,
                                    flags: msg.flags,
                                    options,
                                });
                                if let Some((err_name, err_text)) = &config.mount_error {
                                    let mut body = Encoder::new();
                                    body.write_string(err_text);
                                    let _ = dbus::write_message(
                                        &mut stream,
                                        dbus::MESSAGE_ERROR,
                                        0,
                                        next_serial(&mut reply_serial),
                                        &dbus::HeaderFields {
                                            reply_serial: Some(msg.serial),
                                            error_name: Some(err_name.clone()),
                                            signature: Some("s".into()),
                                            ..dbus::HeaderFields::default()
                                        },
                                        &body.into_bytes(),
                                    );
                                } else {
                                    let mut body = Encoder::new();
                                    body.write_string(&config.mount_point);
                                    let _ = dbus::write_message(
                                        &mut stream,
                                        dbus::MESSAGE_METHOD_RETURN,
                                        0,
                                        next_serial(&mut reply_serial),
                                        &dbus::HeaderFields {
                                            reply_serial: Some(msg.serial),
                                            signature: Some("s".into()),
                                            ..dbus::HeaderFields::default()
                                        },
                                        &body.into_bytes(),
                                    );
                                }
                            }
                            "Unmount" | "PowerOff" => {
                                let options = msg.body_decoder().read_dict().unwrap_or_default();
                                calls_worker.lock().unwrap().push(RecordedCall {
                                    member,
                                    path,
                                    flags: msg.flags,
                                    options,
                                });
                                let _ = dbus::write_message(
                                    &mut stream,
                                    dbus::MESSAGE_METHOD_RETURN,
                                    0,
                                    next_serial(&mut reply_serial),
                                    &dbus::HeaderFields {
                                        reply_serial: Some(msg.serial),
                                        ..dbus::HeaderFields::default()
                                    },
                                    &[],
                                );
                            }
                            other => {
                                let mut body = Encoder::new();
                                body.write_string(&format!("unexpected method {other}"));
                                let _ = dbus::write_message(
                                    &mut stream,
                                    dbus::MESSAGE_ERROR,
                                    0,
                                    next_serial(&mut reply_serial),
                                    &dbus::HeaderFields {
                                        reply_serial: Some(msg.serial),
                                        error_name: Some(
                                            "org.freedesktop.DBus.Error.UnknownMethod".into(),
                                        ),
                                        signature: Some("s".into()),
                                        ..dbus::HeaderFields::default()
                                    },
                                    &body.into_bytes(),
                                );
                            }
                        }
                    }
                }
            });

            MockUdisks {
                socket,
                stop,
                calls,
                worker: Some(worker),
            }
        }

        pub(crate) fn socket(&self) -> &Path {
            &self.socket
        }

        pub(crate) fn calls(&self) -> Vec<RecordedCall> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Drop for MockUdisks {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = std::os::unix::net::UnixStream::connect(&self.socket);
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
            let _ = std::fs::remove_file(&self.socket);
        }
    }

    fn dummy_volume() -> Volume {
        Volume {
            device: "/dev/sda1".into(),
            name: "stick".into(),
            fs_type: "exfat".into(),
            size: 0,
            drive_model: String::new(),
            mount_point: None,
            read_only: false,
        }
    }

    #[test]
    fn a_removable_filesystem_is_reported_with_its_metadata() {
        let tree = Tree::new("volume");
        tree.disk("sda", "8:0", true)
            .partition("sda", "sda1", "8:1", 2_400_000)
            .udev("8:0", &[("ID_BUS", "usb"), ("ID_MODEL", "SanDisk_3.2Gen1")])
            .udev(
                "8:1",
                &[
                    ("ID_FS_TYPE", "exfat"),
                    ("ID_FS_USAGE", "filesystem"),
                    ("ID_FS_LABEL", "mportable"),
                ],
            )
            .mountinfo("36 1 8:1 / /run/media/me/mportable rw,nosuid,nodev - exfat /dev/sda1 rw\n");

        let volumes = tree.service().scan();
        assert_eq!(volumes.len(), 1);
        let volume = &volumes[0];
        assert_eq!(volume.device, "/dev/sda1");
        assert_eq!(volume.name, "mportable");
        assert_eq!(volume.fs_type, "exfat");
        assert_eq!(volume.drive_model, "SanDisk 3.2Gen1");
        assert_eq!(volume.size, 2_400_000 * SECTOR_SIZE);
        assert_eq!(
            volume.mount_point.as_deref(),
            Some(Path::new("/run/media/me/mportable"))
        );
        assert!(volume.is_mounted());
        assert!(!volume.read_only);
    }

    #[test]
    fn internal_and_unmountable_devices_are_not_listed() {
        let tree = Tree::new("filter");
        // Internal NVMe partition: not removable.
        tree.disk("nvme0n1", "259:0", false)
            .partition("nvme0n1", "nvme0n1p1", "259:1", 100)
            .udev("259:0", &[("ID_BUS", "nvme")])
            .udev(
                "259:1",
                &[("ID_FS_TYPE", "btrfs"), ("ID_FS_USAGE", "filesystem")],
            );
        // Swap and LUKS need a different udisks2 conversation.
        tree.disk("sdb", "8:16", true)
            .partition("sdb", "sdb1", "8:17", 100)
            .partition("sdb", "sdb2", "8:18", 100)
            .udev("8:17", &[("ID_FS_TYPE", "swap"), ("ID_FS_USAGE", "other")])
            .udev(
                "8:18",
                &[("ID_FS_TYPE", "crypto_LUKS"), ("ID_FS_USAGE", "crypto")],
            );
        // Device-mapper nodes are never removable media.
        tree.block("dm-0", "253:0", 100)
            .udev("253:0", &[("ID_FS_TYPE", "ext4")]);

        assert!(tree.service().scan().is_empty());
    }

    #[test]
    fn a_usb_bus_marks_a_partition_removable_even_without_the_flag() {
        let tree = Tree::new("usb");
        tree.disk("sdc", "8:32", false)
            .partition("sdc", "sdc1", "8:33", 100)
            .udev("8:32", &[("ID_BUS", "usb")])
            .udev(
                "8:33",
                &[("ID_FS_TYPE", "vfat"), ("ID_FS_USAGE", "filesystem")],
            );

        let volumes = tree.service().scan();
        assert_eq!(volumes.len(), 1);
        // No label: the device name stands in, and an unmounted volume has no
        // mount point to offer.
        assert_eq!(volumes[0].name, "sdc1");
        assert_eq!(volumes[0].mount_point, None);
        assert!(!volumes[0].is_mounted());
    }

    #[test]
    fn mount_points_come_from_device_numbers_and_decode_escapes() {
        let tree = Tree::new("mountinfo");
        tree.disk("sdd", "8:48", true)
            .partition("sdd", "sdd1", "8:49", 100)
            .udev(
                "8:49",
                &[("ID_FS_TYPE", "exfat"), ("ID_FS_LABEL", "My Stick")],
            )
            .mountinfo(
                "40 1 8:49 / /run/media/me/My\\040Stick ro,nosuid - exfat /dev/sdd1 ro\n\
                 41 1 8:49 / /run/media/me/bind rw - exfat /dev/sdd1 rw\n",
            );

        let volumes = tree.service().scan();
        assert_eq!(volumes.len(), 1);
        let volume = &volumes[0];
        assert_eq!(
            volume.mount_point.as_deref(),
            Some(Path::new("/run/media/me/My Stick"))
        );
        assert!(volume.read_only, "the first mount's ro option wins");
        assert!(volume.holds("/run/media/me/My Stick"));
        assert!(volume.holds("/run/media/me/My Stick/sub"));
        assert!(!volume.holds("/run/media/me/My Stickx"));
        assert!(!volume.holds("/run/media/me"));
    }

    #[test]
    fn volumes_sort_by_label() {
        let tree = Tree::new("sort");
        tree.disk("sde", "8:64", true)
            .partition("sde", "sde1", "8:65", 100)
            .partition("sde", "sde2", "8:66", 100)
            .udev("8:65", &[("ID_FS_TYPE", "exfat"), ("ID_FS_LABEL", "zeta")])
            .udev("8:66", &[("ID_FS_TYPE", "exfat"), ("ID_FS_LABEL", "Alpha")]);

        let names: Vec<String> = tree
            .service()
            .scan()
            .into_iter()
            .map(|volume| volume.name)
            .collect();
        assert_eq!(names, ["Alpha", "zeta"]);
    }

    #[test]
    fn missing_roots_yield_no_devices_and_no_panic() {
        let service = VolumeService::default();
        assert!(service.scan().is_empty());
        assert!(!service.supports_mounts());
        assert!(service.mount(&dummy_volume()).is_err());
        assert!(service.unmount(&dummy_volume()).is_err());
        assert!(service.eject(&dummy_volume()).is_err());
    }

    /// A mount/unmount/eject round trip over the pure-std D-Bus client against
    /// an in-process mock bus: the same wire path production takes, without
    /// touching a real block device.
    #[test]
    fn mount_and_unmount_speak_udisks2_over_dbus() {
        let tree = Tree::new("dbus");
        let bus = MockUdisks::start(tree.root.join("bus.sock"), MockUdisksConfig::default());
        let service = tree.service().with_dbus_socket(bus.socket());
        assert!(service.supports_mounts());

        let volume = dummy_volume();
        assert_eq!(
            service.mount(&volume).unwrap(),
            Some(PathBuf::from("/run/media/me/stick"))
        );
        assert_eq!(
            service.mount_quietly(&volume).unwrap(),
            Some(PathBuf::from("/run/media/me/stick"))
        );
        service.unmount(&volume).unwrap();

        // Eject unmounts a mounted volume first, then powers its drive off.
        let mounted = Volume {
            mount_point: Some(PathBuf::from("/run/media/me/stick")),
            ..dummy_volume()
        };
        service.eject(&mounted).unwrap();
        service.eject(&volume).unwrap();

        let calls = bus.calls();
        assert_eq!(calls.len(), 6);
        // 1. User-initiated mount allows interactive polkit prompts.
        assert_eq!(calls[0].member, "Mount");
        assert_eq!(calls[0].path, "/org/freedesktop/UDisks2/block_devices/sda1");
        assert_eq!(calls[0].flags, FLAG_ALLOW_INTERACTIVE_AUTHORIZATION);
        assert!(calls[0].options.is_empty());
        // 2. Quiet mount suppresses polkit prompts.
        assert_eq!(calls[1].member, "Mount");
        assert_eq!(calls[1].flags, 0);
        assert_eq!(
            calls[1].options,
            vec![("auth.no_user_interaction".into(), Variant::Bool(true))]
        );
        // 3. Unmount.
        assert_eq!(calls[2].member, "Unmount");
        assert_eq!(calls[2].path, "/org/freedesktop/UDisks2/block_devices/sda1");
        // 4-5. Eject on mounted volume unmounts then powers off the Drive object.
        assert_eq!(calls[3].member, "Unmount");
        assert_eq!(calls[4].member, "PowerOff");
        assert_eq!(
            calls[4].path,
            "/org/freedesktop/UDisks2/drives/Mock_Drive_0"
        );
        // 6. Eject on unmounted volume powers off directly.
        assert_eq!(calls[5].member, "PowerOff");
    }

    #[test]
    fn udisks2_availability_probe_checks_running_and_activatable() {
        let tree = Tree::new("probe");
        let running = MockUdisks::start(
            tree.root.join("running.sock"),
            MockUdisksConfig {
                has_owner: true,
                activatable: false,
                ..MockUdisksConfig::default()
            },
        );
        assert!(udisks2_available(running.socket()));

        let activatable = MockUdisks::start(
            tree.root.join("activatable.sock"),
            MockUdisksConfig {
                has_owner: false,
                activatable: true,
                ..MockUdisksConfig::default()
            },
        );
        assert!(udisks2_available(activatable.socket()));

        let absent = MockUdisks::start(
            tree.root.join("absent.sock"),
            MockUdisksConfig {
                has_owner: false,
                activatable: false,
                ..MockUdisksConfig::default()
            },
        );
        assert!(!udisks2_available(absent.socket()));
    }

    #[test]
    fn a_failing_udisks2_call_reports_its_dbus_error() {
        let tree = Tree::new("dbus-fail");
        let bus = MockUdisks::start(
            tree.root.join("bus.sock"),
            MockUdisksConfig {
                mount_error: Some(("org.freedesktop.UDisks2.Error.Failed".into(), "no".into())),
                ..MockUdisksConfig::default()
            },
        );

        let error = tree
            .service()
            .with_dbus_socket(bus.socket())
            .mount(&dummy_volume())
            .unwrap_err();
        assert_eq!(error, "org.freedesktop.UDisks2.Error.Failed: no");
    }

    /// The monitor publishes one snapshot per real change and stays quiet
    /// otherwise, so an idle window is never repainted for devices.
    #[test]
    fn the_monitor_publishes_only_changes() {
        let tree = Tree::new("monitor");
        tree.disk("sdf", "8:80", true)
            .partition("sdf", "sdf1", "8:81", 100)
            .udev("8:81", &[("ID_FS_TYPE", "exfat"), ("ID_FS_LABEL", "first")]);
        let monitor = DeviceMonitor::start(tree.service(), Duration::from_millis(20))
            .expect("device monitor");

        let snapshot = wait_for_snapshot(&monitor, Duration::from_secs(5)).expect("first snapshot");
        assert_eq!(snapshot.len(), 1);
        assert_eq!(snapshot[0].name, "first");
        assert!(
            wait_for_snapshot(&monitor, Duration::from_millis(200)).is_none(),
            "no second snapshot without a change"
        );

        // Changed media is republished on the next poll.
        tree.udev(
            "8:81",
            &[("ID_FS_TYPE", "exfat"), ("ID_FS_LABEL", "second")],
        );
        monitor.refresh();
        let renamed =
            wait_for_snapshot(&monitor, Duration::from_secs(5)).expect("changed snapshot");
        assert_eq!(renamed[0].name, "second");
    }

    /// Manual smoke test against the live kernel interfaces and system D-Bus.
    ///
    /// Ignored by default: it is the only test that reads real hardware, and it
    /// only *reads* (`scan`, `ResolveDevice`, `Block.Drive`), never mounts.
    /// Run it after a change to discovery or D-Bus wire code:
    ///
    /// ```text
    /// cargo test -p arca-engine -- --ignored live_scan
    /// ```
    #[test]
    #[ignore = "reads the live /sys, /run/udev and system D-Bus of the host"]
    fn live_scan_reports_removable_media() {
        let service = VolumeService::system();
        let volumes = service.scan();
        println!(
            "udisks2 over system D-Bus: {:?}",
            service.supports_mounts().then_some("available")
        );
        if let Some(sock) = &service.dbus_socket {
            let mut conn = Connection::connect(sock, DBUS_PROBE_TIMEOUT).expect("system bus");
            for volume in &volumes {
                let block_obj =
                    resolve_block_device(&mut conn, &volume.device).expect("ResolveDevice");
                let drive_obj =
                    block_drive_object(&mut conn, &block_obj).expect("Block.Drive property");
                println!(
                    "{} ({}) {} {} mount={:?} ro={} -> block={} drive={}",
                    volume.device,
                    volume.name,
                    volume.fs_type,
                    format_bytes(volume.size),
                    volume.mount_point,
                    volume.read_only,
                    block_obj,
                    drive_obj,
                );
            }
        }
        // A second scan must be stable: the poller relies on equality to stay
        // quiet while nothing changes.
        assert_eq!(volumes, service.scan(), "scan must be deterministic");
    }

    fn format_bytes(bytes: u64) -> String {
        const GB: u64 = 1024 * 1024 * 1024;
        if bytes >= GB {
            format!("{:.1}G", bytes as f64 / GB as f64)
        } else {
            format!("{:.0}M", bytes as f64 / (1024.0 * 1024.0))
        }
    }

    fn wait_for_snapshot(monitor: &DeviceMonitor, within: Duration) -> Option<Vec<Volume>> {
        let start = Instant::now();
        while start.elapsed() < within {
            if let Some(snapshot) = monitor.drain() {
                return Some(snapshot);
            }
            thread::sleep(Duration::from_millis(5));
        }
        None
    }
}
