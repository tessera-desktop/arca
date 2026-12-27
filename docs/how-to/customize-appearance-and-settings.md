# How to Customize Appearance and Settings

This guide explains how to switch color themes, configure thumbnail generation,
set default listing modes, and manage configuration keys for Arca.

---

## Find a Quick Setting

Open **View and appearance** on the right of the toolbar.

- **View** controls the layout, hidden files, and thumbnails. Both switches
  keep the menu open so you can adjust them together.
- **Theme** lets you follow the system or choose a light or dark appearance.
- **Actions** includes **Refresh** (`F5`) and **New tab** (`Ctrl+T`) when the
  tab strip is hidden in a single-tab browser window. In narrow windows,
  **Forward** and **Parent folder** move here from the toolbar.

## Switch Color Themes

Arca natively follows the Wayland system color preference (light or dark), but you
can override this setting manually:

1. Click the **View and appearance** (sliders) button on the right side of the toolbar.
2. Under **Theme**, choose one of the following options.
   - **System** — Follows the Wayland compositor preference (e.g., via
     `xdg-desktop-portal` settings) live without restarting.
   - **Light** — Forces the Tessera light color scheme.
   - **Dark** — Forces the Tessera dark color scheme.
3. Select your preference. The UI recolors instantly across all open windows and
   tabs.
4. Your choice is automatically persisted to `~/.config/arca/arca.conf`.

---

## Toggle Thumbnail Generation

Open the **View and appearance** menu and toggle **Show thumbnails**. The same menu lets you
toggle **Show hidden files** (`Ctrl+H`) and refresh the folder (`F5`).

You can also configure thumbnails in the settings file.

1. Open `~/.config/arca/arca.conf` in your text editor.
2. Set `show_thumbnails`:
   ```ini
   show_thumbnails = false
   ```
3. When set to `false`, Arca displays lightweight generic MIME icons instead of
   decoding image pixels or audio tags. This is useful on low-power devices or
   metered storage. Explicit `Space` previews still work.

---

## Set Default View Mode

Arca opens folders in **Grid** view by default. To choose Grid, List, or Miller
column view instead (see [View Modes Reference](../reference/view-modes.md)):

1. Open the **View and appearance** menu and choose **Grid**, **List**, or **Columns** (Miller).
2. Arca automatically remembers the last active view mode in `arca.conf`:
   ```ini
   view = miller
   ```
3. Alternatively, pass a flag when launching from the command line or desktop launcher:
   ```bash
   arca --grid ~/Pictures
   arca --list ~/Downloads
   arca --miller ~/Code
   ```

---

## Edit Configuration Manually

Arca stores configuration in `$XDG_CONFIG_HOME/arca/arca.conf` (defaults to
`~/.config/arca/arca.conf`).

The file uses standard `key = value` syntax:

```ini
# Show or hide hidden files (files starting with '.')
show_hidden = false

# Primary sort attribute: name | size | modified
sort = name

# Sort direction: true (ascending) | false (descending)
sort_ascending = true

# Theme mode: system | light | dark
theme = system

# Default view mode: grid | list | miller
view = grid

# Off-thread thumbnail generation: true | false
show_thumbnails = true

# Pinned custom bookmarks
bookmark = /home/username/work/projects
bookmark = /mnt/data/storage
```

---

## Clear Thumbnail Cache

Decoded thumbnails are written to the standard FreeDesktop Thumbnail Managing
Standard location, `$XDG_CACHE_HOME/thumbnails/normal/` (typically
`~/.cache/thumbnails/normal/`), as 128 px PNGs keyed by `MD5(file URI)` and tagged
with `Thumb::URI`/`Thumb::MTime`. Other desktop applications read and write the same
cache, so covers survive restarts and are shared across the desktop. Arca never
prunes this shared cache itself.

To purge thumbnail cache files and free disk space:

```bash
rm -rf ~/.cache/thumbnails/normal/*
```

Arca automatically regenerates thumbnails on demand when directories are revisited.
