# Getting Started with Arca

In this tutorial, you will launch Arca, navigate directories using both the
mouse and the keyboard, switch between different view modes, open and close
tabs, and preview files with Quick Look.

---

## Prerequisites

Before beginning, ensure you have:
- A running Wayland desktop session (such as Tessera, Sway, or GNOME Wayland).
- The `arca` binary built or installed on your system.

---

## Step 1: Launch Arca

Open your terminal and run:

```bash
arca
```

The file listing takes up most of the window.

- The toolbar combines navigation, the current path, filtering and a gear menu.
- A left sidebar displaying standard bookmarks (Home, Documents, Downloads,
  Music, Pictures, Videos, and Trash).

---

## Step 2: Navigate with Keyboard Shortcuts

Arca is optimized for fast, keyboard-first navigation.

1. Press `Down Arrow` or `Up Arrow` to move the selection across files in the
   listing. Notice the active selection updates immediately.
2. Highlight any subdirectory and press `Enter`. Arca opens that directory.
   The address field at the top updates to show the new path.
3. Press `Backspace` (or `Alt+Up Arrow`) to return to the parent directory.
4. Press `Alt+Left Arrow` to navigate backward in your history, and
   `Alt+Right Arrow` to move forward again.

---

## Step 3: Switch View Modes

Arca provides three distinct viewing styles suited for different workflows:

1. Open the **View and appearance** menu and choose **Grid** to see icons and thumbnails. Use `Left Arrow` and
   `Right Arrow` to move horizontally across the grid.
2. Reopen the **View and appearance** menu and choose **List**. Files now appear in a compact table displaying
   file name, size, and last modified date.
3. Choose **Columns** from the same menu (or launch with `arca --miller`). The current
   folder sits in the centre column, its parent on the left, and the right
   column previews the selected folder's contents (or the selected file's
   details). Press `Right Arrow` to step into the selected folder and
   `Left Arrow` to step back out: the folder you are in always stays in the
   centre.
4. Choose **Grid** from the **View and appearance** menu to return to the default view. The
   [View Modes Reference](../reference/view-modes.md) describes every mode in
   detail.

---

## Step 4: Work with Tabs

You can manage multiple directories simultaneously using tabs:

1. Press `Ctrl+T` or choose **New tab** from the **View and appearance** menu. The tab strip
   appears with two tabs at your current location.
2. In the new tab, navigate to another folder (for example, `Downloads`).
3. Press `Ctrl+Tab` to switch back to your first tab.
4. Press `Ctrl+Shift+Tab` to return to the second tab.
5. When finished, press `Ctrl+W` to close the active tab. The strip disappears when only one tab remains.

---

## Step 5: Inspect Files with Quick Look

Arca lets you inspect files without launching heavy external applications:

1. Select an image file (`.png` or `.jpeg`).
2. Press `Space`. Drag the Quick Look window by its title bar to move it
   beside the browser.
3. Click **File information** (the circled **i**) or press `I` in Quick Look
   to see the full path, image dimensions and file size. Press `Esc` to hide
   the information, then `Esc` again to close the preview.
4. Select an audio file (`.mp3` or `.flac`) and press `Space`.
   Playback starts and a progress ring appears on the file icon.
5. Click the control to pause or resume. Press `Space` again to stop.

---

## Step 6: Filter and Find Files

1. Press `Ctrl+F` while viewing any folder. The search filter field receives focus.
2. Type part of a filename (such as `doc` or `.rs`).
3. The listing updates in real time, showing only items that match your query.
4. Press `Esc` to clear the filter and return to the complete directory listing.

---

## What's Next?

Congratulations! You have mastered the fundamentals of Arca. To dive deeper into
specific workflows and features, explore:

- [How to Navigate and Browse](../how-to/navigate-and-browse.md)
- [How to Manage Files and Use Trash](../how-to/file-operations-and-trash.md)
- [How to Customize Appearance and Settings](../how-to/customize-appearance-and-settings.md)
- [Configuration Reference](../reference/configuration.md)
