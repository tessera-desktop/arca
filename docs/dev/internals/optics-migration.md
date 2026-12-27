# Optics migration

Arca uses Optics for the Wayland event loop, widgets and GPU rendering.
The engine owns filesystem operations, navigation, preferences and selection.
The [architecture decisions](../../adr/0033-responsive-optics-file-browser.md)
record the browser design and the reasons for keeping these layers separate.

## Build and link

The workspace and CI pin Optics `v0.0.131`. Rebuild native libraries and
Rust bindings together when changing this tag. The pre-1.0 ABI changes
between patch releases. Git checkouts need Meson 1.8+, a C23 compiler
supporting `#embed` and `slangc`.

The default Cargo features select static Optics archives. In a
[linked worktree](../guides/local-worktree.md), the Cargo patch points to
the sibling Rust crates and Meson build and sets `OPTICS_DYNAMIC=1`.
The binary, UI and test packages share `scripts/optics-rpath.rs`. Cargo
passes each package the search paths published by its direct dependencies.
The script emits a transitive ELF search path only for shared builds.

## Window and GPU ownership

The browser and portal chooser share `run_browser`. Optics runs the start,
build and stop callbacks synchronously. The chooser returns its first
recorded response when the loop exits. Closing without a response cancels
the request. Quick Look runs a separate preview process with its own context.

Each window borrows its device from `StartHost`. Headless sessions can run
without a GPU. The listing batches pending uploads within a per-frame budget.
The preview owns one full-size picture independent of listing preferences.
Arca uses the graphics bindings' raw image descriptors for append-only,
premultiplied region uploads. Each texture owns one reference, released on
eviction, replacement, upload failure or shutdown. The stop hook clears
textures and unregisters icons before Optics destroys the device and context.

## State and input flow

The UI routes keys before building widgets. Escape dismisses the innermost
active layer. Text fields receive editing shortcuts ahead of the file listing.
Named widgets use `Frame::focus`. Releasing focus uses `Ui::clear_focus`
through a short-lived borrow of the live context. Reduced motion and the
caret blink period use the safe frame methods.

Keyboard and menu actions share file clipboard handling. A pending paste is
tied to its tab and directory. The listing stops waiting when the user moves
to another destination, opens a modal preview or starts editing text.

## Testing

Run the [automated checks](../guides/testing.md) and the
[Wayland acceptance procedure](../guides/acceptance.md). The release gate
checks static linkage before and after stripping debug information. It also
checks a shared build to catch missing runtime search paths.
