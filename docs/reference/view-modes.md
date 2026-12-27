# View Modes Reference

Arca presents a directory in one of three view modes: **Grid**, **List**, and
**Miller columns**. This page specifies what each mode shows, how it is laid out,
how it responds to input, and what it costs. The rationale behind the default
mode and the Miller layout is recorded in ADR-0022. See [ADR-0033](../adr/0033-responsive-optics-file-browser.md) for responsive layout decisions.

---

## Summary

| Mode | `view =` | CLI flag | Shows | Best for |
|------|----------|----------|-------|----------|
| **Grid** (default) | `grid` | `--grid` | Tiles: artwork or type icon, name below | Photos, music, any folder recognised by its artwork |
| **List** | `list` | `--list` | One row per entry with Name, Size, Modified | Scanning and sorting metadata |
| **Miller** | `miller` | `--miller` | Active directory, plus preview and parent when space allows | Walking a directory tree while keeping your place |

In **Grid** and **List**, drag from empty space to select files inside the
rectangle. In a full list, start in either side margin. Hold **Shift** to add
files or **Ctrl** to toggle them. Press **Esc** while dragging to restore the
previous selection. Click empty space to clear the selection.

All three modes share one model:

- **Same selection.** The cursor, multi-selection, and range anchor are stored by
  entry name, so switching modes keeps the same files selected.
- **Same listing.** Sorting, hidden-file visibility, and the filter field apply to
  every mode.
- **Same operations.** Copy, cut, paste, rename, trash, drag-and-drop, the context
  menu, and Quick Look act on the selection the same way in every mode.
- **Virtualized.** Only rows or tiles inside the viewport (plus two rows of
  overscan at each edge) are built and drawn. Filtering and building an index of
  visible entries can still take time proportional to directory size.

---

## Choosing a Mode

| Method | Persists? |
|--------|-----------|
| Gear menu → Grid · List · Columns at every window width | Yes, written to `arca.conf` |
| `view = grid \| list \| miller` in `~/.config/arca/arca.conf` | Yes |
| `arca --grid`, `--list`, or `--miller` at launch | No, this window only |

- **Default.** When `view` is missing or has an unrecognised value, Arca uses
  **Grid**. A saved `view = list` or `view = miller` is honoured unchanged.
- **Scope.** The mode is global: every tab uses the active mode.

---

## Grid

Tiles flow left to right and wrap into rows.

### Layout

| Property | Value |
|----------|-------|
| Tile width | Fluid, 94–116 px: as many columns as fit the content width, then each tile's width is clamped to that range |
| Artwork slot | 60 px square, top-aligned |
| Name | 13 px, up to 2 lines, then ellipsized. Line height is measured from the active font (Latin and CJK) so two-line names never overlap the next row. |
| Gap | 4 px between tiles and rows |

### Artwork

- **Folders.** Special directories such as Music and Pictures use a small
  symbol centred on the folder face.
- **Thumbnails.** When thumbnails are on, images (PNG, JPEG) and audio with
  embedded covers (FLAC, MP3) show their artwork; every other entry shows its
  type icon.
- **Loading.** Thumbnails are decoded off the UI thread, only for tiles in view,
  and newest request first. They are cached in the shared desktop thumbnail cache
  (see [Thumbnail Extraction and Caching Pipeline](../explanation/thumbnail-pipeline.md)).
- **Selection.** Click the icon, thumbnail or a line of the filename to select an item.
  Hover changes the icon and name colour. Selection tints the artwork and name blue.
  Keyboard focus underlines the name. The background stays clear, and the gaps
  around the artwork and text count as blank space.

### Keyboard

| Key | Action |
|-----|--------|
| `Left` / `Right` | Previous / next tile |
| `Up` / `Down` | Same column, previous / next row |
| `Enter` | Open the selected entry |

---

## List

One row per visible entry.

### Layout

| Property | Value |
|----------|-------|
| Row height | 36 px, plus a 2 px gap |
| Columns | Name (type icon, then name; fills the remaining width), Size (86 px), Modified (124 px) |
| Header | Click a column header to sort by it; click again to reverse the order. The active column shows a direction chevron. |
| Rows | The selection is highlighted |

In Trash, Origin and Deleted are informational. Missing records show a dash.
Only the Name header sorts this view.

Below 500 px of content width the list keeps one metadata column, preferring
the active sort key. Below 360 px only an actively sorted metadata column remains.

### Keyboard

| Key | Action |
|-----|--------|
| `Up` / `Down` | Previous / next row (`Shift` extends the selection) |
| `Enter` | Open the selected entry |

---

## Miller Columns

Click a name once to preview it without changing folders. Double-click to open it.
For a folder, click the arrow at the end of its row to enter in one click.
The active column stays in the centre of a three-column layout.

```text
┌──────────────┬──────────────────┬──────────────────────┐
│  Documents   │  Projects      ▸ │  arca/               │
│▶ Music      ▸│▶ Albums        ▸ │  ├─ 2019 Live        │
│  Pictures   ▸│  Singles       ▸ │  └─ cover.png        │
│              │  notes.txt       │                      │
└──────────────┴──────────────────┴──────────────────────┘
   ▶ = selected     ▸ = navigable directory
```

### Columns

| Slot | Content |
|------|---------|
| **Parent** (left) | Listing of the active directory's parent, with the active directory highlighted and scrolled into view. Press `Left` to go up. At the filesystem root this column is omitted. |
| **Active** (centre) | The current directory. It is the only column that honours the filter field, accepts right-click and multi-selection, and owns the cursor. The status bar shows the count. Rows are 30 px high with 2 px gaps. |
| **Preview** (right) | Depends on the cursor: |
| | • **Directory**: its listing, scrolled to the top. Shows *Loading…* while the read is in flight, *Empty folder* when it has no entries, or the read error. |
| | • **File**: a details card with its artwork (thumbnail when available, otherwise the type icon, 128 px), name, MIME type, size, and modification time. |
| | • **Nothing selected**: blank, with its width reserved for the next preview. |

### Width

The active column has the lightest background. Drag where the background changes
to resize the adjacent columns. Arca estimates initial widths
from a small sample of names when entering a directory. Selecting another item
keeps both boundaries still. The window remembers manual widths when a column
temporarily disappears. Scrollbars fade out when idle.

| Content area | Layout |
|--------------|--------|
| ≥ 676 px with a parent | Parent, active and preview |
| ≥ 448 px without room for three columns or at the filesystem root | Active and preview side by side |
| < 448 px | Active only. No new preview reads start here. |

### Input

| Input | Action |
|-------|--------|
| `Up` / `Down` | Move the cursor. The preview follows it. |
| `Home` / `End` | Jump to the first or last visible entry. Hold Shift to extend selection. |
| `Right` / `Enter` | Open the selected entry in the browser. |
| `Left` | Go up and select the folder just left if it is still visible. |
| `Esc` | Clear selection in the browser when no other dismissal takes precedence. |
| Click a name in the **parent** or **preview** listing | Make that listing active, keep the clicked row selected and preview it on the right. |
| Click a folder chevron in any column | Enter the folder directly. |

### Cost and freshness

- **Directory reads.** The active and parent listings are read when the active
  directory changes: one extra `read_dir`, for the parent. The preview listing is
  read off the UI thread each time the cursor lands on a new directory. Only the
  newest request publishes, so holding `Down` through a column of large folders
  never blocks a frame.
- **Change watching.** The active and parent directories are watched for changes.
  The preview is re-read when the cursor moves onto it or when sorting or
  hidden-file visibility changes, not on filesystem events.
- **Empty folder.** The active column shows the empty state and keeps the parent accessible when space allows. A filter with no matches offers to clear the filter.

---

## Implementation Map

| Concern | Location |
|---------|----------|
| Mode enum and config parsing | `crates/arca-engine/src/config.rs` (`ViewMode`) |
| Miller column model (parent, active) | `crates/arca-engine/src/state.rs` (`rebuild_miller_columns`) |
| Miller preview loader | `crates/arca-engine/src/miller_preview.rs`, exposed as `AppState::request_miller_preview` / `miller_preview` |
| Rendering of all three modes | `crates/arca-ui/src/content/{grid,list,miller,item}.rs` |
| Mode-specific keys | `crates/arca-ui/src/app/input.rs` (`handle_keys`) |
