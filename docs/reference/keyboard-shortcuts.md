# Keyboard Shortcuts Reference

This document details all keyboard shortcuts and navigation controls available
in Arca.

---

## Global and Application Controls

| Shortcut | Context | Action |
|----------|---------|--------|
| `Esc` | Global | Dismiss one layer at a time. Menus, drawer, confirmations, editors and Quick Look take precedence over transfer cancellation and chooser dismissal. |
| `Ctrl+R` / `F5` | Global | Refresh current directory listing from disk. |
| `Ctrl+H` | Global | Toggle visibility of hidden files and folders. |
| `Ctrl+Z` | Global | Undo the last reversible file operation. |
| `Ctrl+Shift+Z` / `Ctrl+Y` | Global | Redo the last undone file operation. |
| `Ctrl+A` | Listing | Select every visible item. |
| `F11` | Global | Toggle fullscreen. |
| `Ctrl+Q` | Global | Close the window. |

---

## Directory Navigation

| Shortcut | Context | Action |
|----------|---------|--------|
| `Up Arrow` / `Down Arrow` | Listing | Move selection up or down. |
| `Shift+Up` / `Shift+Down` | Listing | Extend selection range vertically (disabled in single-select choosers). |
| `Left Arrow` / `Right Arrow` | Grid | Move selection horizontally across grid items. |
| `Shift+Left` / `Shift+Right` | Grid | Extend selection range horizontally across grid items (disabled in single-select choosers). |
| `Ctrl+Click` | Listing (Grid, List, active Miller column) | Toggle an individual item in the multi-selection (clamped to single-select in single-select choosers). |
| `Shift+Click` | Listing (Grid, List, active Miller column) | Select contiguous range from the anchor to the clicked item. |
| `Ctrl+Shift+Click` | Listing (Grid, List, active Miller column) | Add contiguous range from the anchor to the existing multi-selection without clearing earlier items. |
| `Left Arrow` | Miller columns | Go up and select the folder just left. |
| `Right Arrow` | Miller columns | Enter the selected directory or open the file in browser mode. |
| `Home` / `End` | Listing | Select the first or last visible entry. Hold Shift to extend the selection. |
| `Esc` | Miller browser | Clear selection after other dismissals. |
| `Enter` | Listing | Open selected directory or launch default application for file. |
| `Backspace` | Listing | Navigate up to parent directory. |
| `Alt+Up Arrow` | Listing | Navigate up to parent directory. |
| `Alt+Left Arrow` | Global | Navigate backward in directory history. |
| `Alt+Right Arrow` | Global | Navigate forward in directory history. |
| `Ctrl+L` | Global | Select the full address. Tab completes the path and Enter navigates. |
| `Ctrl+F` / `F3` | Global | Show and focus the current directory filter. Esc leaves the filter applied. Use Clear filter to remove it. |

---

## Tabs

| Shortcut | Context | Action |
|----------|---------|--------|
| `Ctrl+T` | Global | Open a new tab cloning the current location. |
| `Ctrl+W` | Global | Close the active tab. Closing the last tab closes the window. |
| `Ctrl+Tab` | Global | Switch to next tab. |
| `Ctrl+Shift+Tab` | Global | Switch to previous tab. |
| `Ctrl+1` … `Ctrl+9` | Global | Switch directly to tab 1 through 9. |

---

## File Operations

| Shortcut | Context | Action |
|----------|---------|--------|
| `Ctrl+Shift+N` | Listing | Create a new folder with inline rename. |
| `Ctrl+E` / `F2` | Listing | Inline rename currently selected item. |
| `Delete` | Listing | Move selected items to Trash. |
| `Shift+Delete` | Listing | Delete selected items permanently, bypassing Trash. |
| `Ctrl+C` | Listing | Copy selected items to clipboard. |
| `Ctrl+X` | Listing | Cut selected items to clipboard. |
| `Ctrl+V` | Listing | Paste items from clipboard into current folder. |

---

## Quick Look Preview

| Shortcut | Context | Action |
|----------|---------|--------|
| `Space` | Listing | Play or stop audio on the icon, or toggle the built-in preview window. |
| `Left` / `Up`, `Right` / `Down` | Quick Look or browser listing | With Quick Look open, preview the previous or next item. |
| `I` | Quick Look focused | Toggle **File information** to see the full path and available metadata. |
| `Esc` | Quick Look focused | Hide **File information** if open. Otherwise close the preview. |
| `Space` or `Ctrl+W` | Quick Look window focused | Close just the preview window, even when **File information** is open. |

---

## Context Menus

| Shortcut | Context | Action |
|----------|---------|--------|
| `Right-click` (row) | Listing | Context menu: Open, Quick Look, Open in New Tab, bookmark toggle, Rename, Copy, Cut, Paste, Copy Path, Open With, Move to Trash. |
| `Right-click` (sidebar) | Sidebar | Context menu: Open in New Tab, Copy Path, Remove from Bookmarks, Empty Trash. |

In a Trash listing the last group becomes **Restore** and **Delete permanently**;
"Move to Trash" is never offered there.

---

## Development Builds

| Shortcut | Context | Action |
|----------|---------|--------|
| `Ctrl+Shift+I` / `Cmd+Option+I` (macOS) | Global | Toggle the Optics DevTools drawer. Provided by the Optics application shell and present only when Arca runs against an Optics build compiled with DevTools; arm it with `OPTICS_DEVTOOLS=1`. Arca binds no debug key of its own, so `F12` remains free for other tools. |

See [How to Inspect the UI with DevTools](../how-to/inspect-the-ui.md).

---

## Text Field Focus Rule

While any text entry field has active focus (such as the location bar, filter
field, or inline rename):
- Alphanumeric keys and editing shortcuts belong strictly to the text widget.
- `Enter` commits the value.
- `Esc` cancels or dismisses focus.
- Application-level navigation shortcuts resume only when focus returns to the
  listing.
