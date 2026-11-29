# Removable Volumes (USB Sticks and SD Cards)

Arca mounts removable media as the session user, the same way a desktop file
manager does. Plug a stick in and it appears under **Devices** in the sidebar,
already mounted and ready to browse. Copy, move, drag-and-drop, rename, trash
and preview all work on it exactly as they do on any other directory.

---

## How It Works

| Step | Who does it | Why this way |
|------|-------------|--------------|
| Detect the stick | `/sys/class/block`, `/run/udev/data` read on a worker thread every 1.5 s | No daemon of our own, no hardware probe: udev has already identified the filesystem and its label. |
| Mount it | `org.freedesktop.UDisks2` over the system D-Bus | An unprivileged process may not call `mount(2)`. Arca speaks D-Bus directly (no `udisksctl` CLI needed); udisks2 owns the policy question ("may the active local user mount removable media?") and its stock polkit rule answers **yes** without a password. |
| Choose the mount point | udisks2 | Usually `/run/media/<user>/<label>`, with a collision-safe name. |
| Notice a removal | The same poll | A snapshot that differs from the previous one repaints the sidebar immediately. |

The README-level summary is that Arca needs **no root, no fstab entry and no
manual mount command**. The only requirement is the udisks2 daemon on the
system D-Bus, which every mainstream distribution ships:

```bash
# Debian/Ubuntu
sudo apt install udisks2
# Fedora
sudo dnf install udisks2
# Arch
sudo pacman -S udisks2
```

Without udisks2 on the system D-Bus, volumes are still listed (so you can see
that a stick is attached), but the mount items report that udisks2 is missing.

---

## Browsing and Ejecting

- **Click** a device in the sidebar to browse it. An unmounted volume is mounted
  first, then opened — the click is remembered, so no second click is needed.
- **Right-click** a device for its context menu:
  - **Open** — browse an already mounted volume.
  - **Unmount** — flush and release the filesystem. The stick stays attached and
    can be mounted again.
  - **Eject** — unmount and power the drive down, so it is safe to pull out.
- An unmounted device is labelled `<name> (not mounted)`.

Anything you are browsing **on** a volume that disappears (unmounted here, or
pulled out physically) falls back to the nearest directory that still exists —
usually `/run/media/<user>` — instead of leaving an unreadable listing on screen.

---

## Interoperating With Other Applications

Copy and paste are the desktop interchange formats, not an Arca-private
protocol, so a stick behaves like any other medium:

- `Ctrl+C` / `Ctrl+X` stage a `text/uri-list` plus
  `x-special/gnome-copied-files` payload; `Ctrl+V` reads either format back, so
  files copied in Arca paste into a terminal file manager and vice versa.
- **Drag and drop** works in both directions, including dropping files onto a
  mounted device row in the sidebar.
- A move that crosses the device boundary (`rename(2)` returns `EXDEV`) falls
  back to copy-then-delete, so dragging a file **to** or **from** a stick works
  even though a stick is a different filesystem.
- Transfers of 8 MiB or more run on a background worker with progress in the
  status bar, so copying a large folder to a slow stick does not freeze the
  window.
- Files deleted on the stick go to the volume's own `.Trash-<uid>` (FreeDesktop
  Trash specification), so deleting is instant and restoreable rather than a
  cross-device copy.

---

## Turning Automatic Mounting Off

Automatic mounting is on by default. To make Arca list removable media without
mounting it until you ask:

```ini
# ~/.config/arca/arca.conf
auto_mount_removable = false
```

Arca then never mounts media on its own; clicking a device (or the
context menu's **Mount**) still mounts it.

An automatic mount is always performed with `auth.no_user_interaction = true`
(and without `ALLOW_INTERACTIVE_AUTHORIZATION`), so it can never raise a polkit
password dialog. If an administrator has tightened the
`org.freedesktop.udisks2.filesystem-mount` policy, the automatic mount silently
reports failure in the log and the volume stays visible for an explicit click —
which does show the authentication prompt.

---

## Troubleshooting

| Symptom | Cause and fix |
|---------|---------------|
| A stick is not listed at all | The filesystem is one Arca does not mount on its own: `swap`, a LUKS container (`crypto_LUKS`), a RAID member, or an ISO image. Unlock or assemble it with `udisksctl`/`cryptsetup` first; the filesystem appears once it exists. |
| `Install udisks2 to mount media` in the menu | `org.freedesktop.UDisks2` is neither running nor activatable on the system D-Bus. Install udisks2 (see above). |
| Automatic mount fails, explicit Mount prompts for a password | Your administrator's polkit rule asks for authentication for this class of device. That is the intended behaviour: Arca does not bypass policy. |
| The volume is greyed out as read-only | The stick's write-protect switch is on, the filesystem is dirty (`exfat`/`ntfs` after an unplug without eject), or it was mounted `ro`. Eject it properly, then re-insert it. |
| Plugging in does nothing until the pointer moves | The device poller wakes the window itself; if this persists, check `ARCA_LOG=debug` output for the `arca_engine::devices` target. |

---

## See Also

- [Navigate and Browse Directories](navigate-and-browse.md) — sidebar, bookmarks
  and tabs.
- [Manage Files and Use Trash](file-operations-and-trash.md) — paste, drag and
  drop, and the per-volume Trash.
- [Configuration Reference](../reference/configuration.md) —
  `auto_mount_removable`.
