---
id: ADR-0028
title: "User-Level Removable Volume Integration through udisks2"
status: accepted
date: 2026-11-28
scope: [engine/devices, engine/state, presentation/ui, security/polkit]
superseded_by: null
negative_knowledge: true
---

# 0028. User-Level Removable Volume Integration through udisks2

- Status: Accepted
- Date: 2026-11-28
- Deciders: Arca Architecture Working Group
- Consulted: Desktop Integration Maintainers, Release Engineering
- References: [ADR-0019](0019-explicit-test-resources.md), [ADR-0020](0020-asynchronous-directory-navigation.md), [Removable Volumes](../how-to/removable-volumes.md)

---

## Context and Problem Statement

Arca is the file manager of the destination desktop. Until now it could only
open a USB stick if something *else* had already mounted it: there was no device
model, no sidebar entry, and no way to mount, unmount or eject. A user who logs
into a bare Wayland session — or who uses Arca without a desktop file manager —
plugs in a stick and sees nothing. Copying to it is impossible because there is
no directory to copy to.

Three questions had to be answered together:

1. **Who is allowed to mount?** `mount(2)` needs `CAP_SYS_ADMIN`; a session
   process has none. Options are a setuid helper, a user-namespace mount, an
   fstab entry per device, or delegating to the udisks2 daemon.
2. **Where does device state come from?** Probing hardware directly is slow,
   racy and duplicates work udev has already done.
3. **How does the UI stay responsive?** Both discovery and mounting are blocking
   round trips (udev state reads, a D-Bus call that may wait on polkit).

## Decision Drivers

- Driver 1: **No root, no fstab, no setuid.** Installing a file manager must not
  require an administrator to pre-authorise hardware.
- Driver 2: **Policy stays with the policy owner.** Arca must not be able to
  mount something the administrator denied, and must not silently escalate.
- Driver 3: **No blocking work in a frame.** Discovery is periodic; a mount can
  wait for a polkit dialogue. Neither may stall presentation
  ([ADR-0020](0020-asynchronous-directory-navigation.md)).
- Driver 4: **Zero new dependencies.** `arca-engine` has an approved dependency
  list enforced by `architecture::engine_layer_never_links_the_graphics_stack`;
  adding `zbus`/`nix`/`libmount` would have to justify itself.
- Driver 5: **Tests must not touch hardware.** A test may never mount a real
  stick, let alone unmount the developer's root filesystem
  ([ADR-0019](0019-explicit-test-resources.md)).

## Architectural Decisions

### 1. Discovery reads kernel and udev state, never a probe

`arca_engine::devices::VolumeService::scan` enumerates `/sys/class/block/*` for
device nodes, device numbers and sizes, treats a device as removable when the
containing disk's `removable` flag is `1` **or** udev recorded `ID_BUS=usb`, and
takes the filesystem type, label and size from udev's already-written
`/run/udev/data/b<major>:<minor>` record. Mount points come from
`/proc/self/mountinfo`, matched by **device number** rather than by path, so
`/dev/disk/by-*` aliasing and bind mounts cannot confuse it.

Device-mapper, MD, loop and zram nodes are skipped outright, and only filesystems
(`ID_FS_USAGE=filesystem`, not `swap`) are offered: unlocking LUKS and assembling
RAID are a different, destructive conversation that this application does not
own.

### 2. Mounting delegates to udisks2 directly over the system D-Bus (`arca_engine::dbus`)

`VolumeService::mount`/`unmount`/`eject` speak D-Bus wire protocol v1 directly
to `org.freedesktop.UDisks2` over the system bus Unix domain socket
(`/run/dbus/system_bus_socket` or `DBUS_SYSTEM_BUS_ADDRESS`) using a minimal
pure-`std` synchronous client (`arca_engine::dbus`). The daemon performs the
privileged operation; Arca supplies intent — with zero external CLI (`udisksctl`)
and zero third-party D-Bus crates.

This keeps the polkit decision with the component that owns it — the stock
`org.freedesktop.udisks2.filesystem-mount` default is `allow_active=yes`, so a
removable filesystem mounts with no password, while an administrator who
tightened that rule still gets an authentication prompt for a *user-requested*
mount (`ALLOW_INTERACTIVE_AUTHORIZATION`).

An **automatic** mount (newly appeared media) passes
`auth.no_user_interaction = true` and omits `ALLOW_INTERACTIVE_AUTHORIZATION`:
it must never raise an unrequested password dialog. It either works silently or
is logged and left for an explicit click.

At construction, `VolumeService::system` probes `NameHasOwner` /
`ListActivatableNames` for `org.freedesktop.UDisks2`; when absent the sidebar
still lists attached media but the mount items explain that udisks2 is missing
rather than failing obscurely.

### 3. Hotplug is one named poller thread, off the frame path

`DeviceMonitor` mirrors `watch::FsWatcher`: a named `arca-devices` thread, a
command channel (`Refresh`, `SetWakeFn`, `Stop`), a snapshot channel the UI
drains non-blocking through `AppState::poll_devices`, and a wake callback that
posts to the main thread. It publishes **only when a snapshot differs** from the
previous one, so an idle machine produces no frames. The interval is 1.5 s: `/sys`
reads are cheap and udev has already finished probing by then.

Mount/unmount/eject are separate one-shot threads (`arca-devices-op`) collected
by `AppState::poll_volume_ops`, because a D-Bus call to udisks2 can wait on the
daemon or on polkit. The frame requests another animation frame while one is in
flight, the same way it does for a transfer or a navigation.

### 4. The sidebar row is the whole workflow

`Devices` is a sidebar section between the fixed places and user bookmarks. A
click mounts (when needed) and browses; the click is remembered so the listing
opens when the mount reports its mount point, with no second click. The context
menu offers **Open**, **Unmount** and **Eject**. A mounted row is a drop target
for its own mount point, so drag-and-drop onto the sidebar behaves exactly like a
drop into the directory.

If the directory being browsed disappears with its volume — unmounted here or
pulled out physically — the window climbs to the nearest ancestor that still
exists (`/run/media/<user>`) and reports what happened, instead of showing an
unreadable listing (`[INV-DEV-02]`).

### 5. Devices are an injected service, off by default for embedders

`AppState::new` (the interactive window) starts the live monitor.
`AppState::with_config*` (tests, the portal chooser, embedders) starts **no**
monitor and holds a service rooted at non-existent paths, so nothing can probe or
mount hardware. `enable_devices(service)` / `set_volume_service(service)` opt in,
and `apply_volume_snapshot` accepts the monitor's own value type, so hotplug
behaviour is driven in tests without a poller, a daemon or a stick.

## Normative Invariants Established

- **`[INV-DEV-01] No Unprivileged Mount`** — Arca never calls `mount(2)`, never
  mounts outside udisks2 policy, and never lets an automatic mount prompt. The
  whole mount surface is `org.freedesktop.UDisks2` D-Bus calls over the system
  bus, waited on off the frame thread.
  Enforced by `devices::tests::mount_and_unmount_speak_udisks2_over_dbus`,
  `devices::tests::a_failing_udisks2_call_reports_its_dbus_error`,
  `state::tests::auto_mount_targets_only_newly_appeared_unmounted_volumes`,
  `state::tests::a_volume_operation_runs_off_thread_and_reports`.
- **`[INV-DEV-02] Volume-Bound Browsing`** — Losing the volume under the current
  listing moves the window out of the vanished tree. Enforced by
  `state::tests::unmounting_the_browsed_volume_falls_back_to_the_parent`.

## Consequences

### Positive

- A plugged-in stick is browsable, writable and ejectable with no root, no fstab
  entry, no external `udisksctl` CLI, and no second application.
- No new dependency: discovery is `std::fs`, mounting is a minimal pure-`std`
  D-Bus wire v1 client over `std::os::unix::net::UnixStream`.
- Policy questions are answered by polkit, not by Arca's code, so a locked-down
  machine stays locked down and gets a normal authentication prompt.
- Typed D-Bus replies and structured error names (`org.freedesktop.UDisks2.Error.*`)
  instead of locale-sensitive stdout text parsing.
- Every branch is unit-tested against fixture trees and an in-process mock D-Bus
  server; no test can mount or unmount real hardware.

### Negative & Trade-offs

- Hotplug latency is bounded by the poll interval (up to ~1.5 s) instead of being
  event-driven. udev's `monitor` netlink socket would be instant but is another
  kernel protocol to own; polling `/sys` costs microseconds.
- Only filesystems udisks2 can mount are offered. LUKS, RAID and ISO images need
  `unlock`/`assemble`/`loop-setup`, which are deliberately out of scope.
- The mount point is whatever udisks2 picks (`/run/media/<user>/<label>`), so
  Arca does not choose or persist a stable path. It receives the mount path
  directly from `Filesystem.Mount` and tracks it via `/proc/self/mountinfo`.
- An external file manager may also auto-mount the same media; a volume that is
  already mounted is adopted, never mounted twice.

## Rejected Alternatives & Negative Knowledge

### 1. A setuid or polkit-helper binary of our own

- **Why considered**: no dependence on udisks2.
- **Why rejected**: shipping a privileged helper is a permanent security
  liability that every distribution would have to review and package. udisks2
  already exists, is audited, and its policy is what administrators configure.

### 2. Direct `mount(2)` in a user namespace

- **Why considered**: no daemon needed.
- **Why rejected**: the resulting mount is private to the namespace, so the
  volume would be invisible to every other application — the opposite of
  interoperating with them. It also needs a newer kernel and cannot do the
  flush-on-unmount that makes removal safe.

### 3. Pull in a third-party D-Bus runtime (`zbus`) or shell out to `udisksctl`

- **Why considered**: `zbus` avoids writing wire framing; `udisksctl` avoids
  D-Bus code altogether.
- **Why rejected**: `zbus` adds a large async dependency tree to `arca-engine`'s
  reviewed dependency list for four synchronous RPCs, while `udisksctl` depends
  on an external CLI binary and parses human-facing stdout prose. A minimal
  pure-`std` D-Bus v1 client (`arca_engine::dbus`) stays zero-dependency,
  self-contained, and strongly typed.

### 4. Watch udev's netlink socket instead of polling

- **Why considered**: instant hotplug, no interval.
- **Why rejected**: it duplicates a kernel protocol (socket framing, `NETLINK_KOBJECT_UEVENT`
  parsing, monitor groups) that must then be maintained for one signal that a
  cheap `/sys` diff already provides. Polling stays the simpler correct answer
  until the latency is actually a complaint.

### 5. Auto-mount everything that appears, including after an explicit unmount

- **Why considered**: simplest rule ("mounted unless the user interferes" would
  need extra state either way).
- **Why rejected**: re-mounting a volume the user just unmounted every 1.5 s
  fights the user, and would make **Eject** impossible to complete. Only a volume
  that newly appears in a snapshot is auto-mounted, once.

## Links

- [ADR-0019: Explicit Test Resources](0019-explicit-test-resources.md)
- [ADR-0020: Asynchronous Directory Navigation at the UI Boundary](0020-asynchronous-directory-navigation.md)
- [Removable Volumes](../how-to/removable-volumes.md)
- [Subsystem Blueprint](../dev/subsystems.md)
