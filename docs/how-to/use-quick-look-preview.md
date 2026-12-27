# How to Use Quick Look Preview

Select a file in Grid, List or Columns and press `Space`. Quick Look stays
inside Arca, including when the format is unsupported. To launch the default
application, use **Open** or `Enter` in the browser.

## Play music

Press `Space` to start playback. The artwork dims under a circular control on
the file icon. Its ring shows playback progress when the duration is available.
Click the control to pause or resume. Press `Space` or `Esc` to stop. Selecting
another item or leaving the folder also stops playback.

Arca streams local audio through the default output device. Supported formats
include MP3, FLAC, WAV, Ogg Vorbis and M4A with AAC or ALAC. If the file cannot
be decoded or the output device is unavailable, check the status bar.

## View file information

Quick Look opens images, text and folders in a separate Arca window.
The title bar shows the filename on one line, the **File information**
button (a circled **i**) and the window controls. Drag the title bar to move
the window or drag an edge or corner to resize it. If the window cannot
start, Arca shows the preview inside the browser.

Quick Look chooses an opening size for the first item. Portrait and landscape
images get different proportions, short notes use less space than long text,
and folders open in a compact window. If the image header does not provide
dimensions, Quick Look uses a medium window while decoding the picture.

The window keeps its size as you move between items, including after you
resize it. Close and reopen the preview to fit the newly selected item.

Click **File information** or press `I` while the preview has focus. An
overlay shows the full path and available details, such as file size,
modification time, MIME type and image dimensions. It works at any window
size and leaves the preview at its current size. Click the button or press
`I` again to hide the overlay.

`Esc` dismisses the overlay first. With the overlay closed, `Esc` closes
the preview. Press `Space` or click the window's close button to close the
preview directly, even when the overlay is open.

## Inspect Images

Quick Look decodes JPEG, PNG, GIF, WebP, BMP and ICO images on demand,
even when **Show thumbnails** is off. It centres the still image and fits it
to the preview area while preserving the aspect ratio. The decoder reads up to
32 MiB and limits the preview to 1,920 pixels on the longest edge. The full
preview stays separate from the desktop thumbnail cache.

## Inspect Directories

The preview shows the folder's item count directly. For larger folders
it displays “More than 10,000 items”. Open **File information** to see
when the folder was last modified.

## Inspect Text Files and Source Code

Scroll through the first 20 KiB of a text file such as `.txt`, `.md`,
`.rs`, `.toml` or `.json`. Longer excerpts end with `… Preview truncated`.
For unrecognised formats, Quick Look checks for NUL bytes and control
characters before showing a text excerpt. Open **File information** for
size, modification time and MIME type.

## Special files

Quick Look displays the type directly for special files such as `Named pipe`,
`Socket`, `Character device` and `Block device`. It never opens these files
because reading them can block indefinitely.

---

## Continuous Preview with Keyboard Navigation

Select another item in the browser or use the arrow keys in either window.
`Left` and `Up` select the previous item. `Right` and `Down` select the next.
The same preview window updates in place. Selecting an audio file switches
to playback on its icon. Leaving the folder or closing the browser closes
the preview.
