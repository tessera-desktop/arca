---
id: ADR-0033
title: "Responsive File Browsing and Optics v0.0.121"
status: accepted
date: 2026-12-23
scope: [presentation/ui, accessibility, theme, build/dependencies]
superseded_by: null
negative_knowledge: true
---

# 0033. Responsive File Browsing and Optics v0.0.121

- Status: Accepted
- Date: 2026-12-23

## Context

The browser and the Portal chooser must agree on file identity, selection,
navigation and feedback. A permanently expanded filter competed with the path.
Miller estimated the available width using a fixed sidebar allowance even when
the user resized the split. Rebuilding whole column snapshots also undermined
virtualization. The [design proposal](../explanation/ui-ux-redesign.zh-CN.md)
records the starting point and acceptance targets.

## Decision

Keep one Optics presentation and the engine selection model from ADR-0029.
Pin Rust bindings and native builds to v0.0.121 for the dialog and application
APIs used by the window. Follow ADR-0024 for local development and promotion.

| Question | Decision and trade-off |
| --- | --- |
| Who owns presentation state? | The engine owns directory requests, tabs, selection, sort, filtering and file operations. The UI owns transient edits, focus, menus and viewport geometry. Match the pending destination before acting on asynchronous navigation results. Preserve failed input for correction. |
| How much infrastructure? | Keep semantic colors in `theme.rs` and shared constraints in `layout.rs`. Compose Optics controls directly. A second widget library or a generic component registry would add another focus and styling contract without another consumer. |
| How does navigation adapt? | Clickable path segments expose ancestors through a popup. Ctrl+L edits the path. Ctrl+F or F3 opens a directory filter. Keep nonempty filters discoverable. Below 960 logical pixels the filter uses another row, below 800 secondary actions move to the menu, and below 720 the view selector moves there too. This costs an extra click on small windows. |
| How is space shared? | Clamp the inline split to 160–360 px. Below 720 px show the same places as a drawer and reclaim the split. Use the resulting content width for grid navigation and Miller's 676 px three-column threshold. A compact Miller view keeps the active directory alone per ADR-0022. |
| What happens to many tabs? | Disambiguate repeated names with path suffixes. Use a ComboBox when the strip cannot fit. This preserves selection access at the expense of simultaneous labels. |
| Which controls can be generic? | Reuse TabStrip, SegmentedControl, ComboBox, Dialog, PopupMenu, split handles and scrolling. Optics DataGrid accepts text and one selected row. File icons, multiple selection, inline rename and drag targets require composed rows. Keep these behaviors in the shared file item code and each view's geometry in its own module. |
| What density is useful? | Grid tiles span 116–144 px with 60 px artwork and two measured 13 px lines. Preserve short extensions during truncation. List rows use a fixed 36 px height plus 2 px gap for predictable scrolling. Keep the active sort column when dropping metadata. Distinguish keyboard focus, selection and cut state. |
| How is identity preserved? | Scope file interaction by tab and path. Indexes only locate entries in the current listing. Build visible items plus overscan and snapshot only the necessary Miller rows. Filtering and index creation can still depend on directory size. |
| How are input conflicts handled? | Route keys in `app/input.rs` before building fields. Give modal layers and editors priority over file actions. As of Optics v0.0.131, use `Frame::focus` for named widgets and `Ui::clear_focus` through a temporary context borrow to release focus. |
| How is feedback delivered? | Separate empty directories, no matches and read errors. Surface cancellation and undo inline. A task center would imply multiple concurrent transfers when the engine runs one. Timed toasts could hide recovery actions. Keep device operations on the shared sidebar. |
| How do previews and chooser differ? | Quick Look fits the window and uses the existing spring and reduced-motion behavior. Miller retains an embedded preview. Avoid animating every hover or forcing both previews into a modal layout. Keep the chooser's actions reachable as options scroll, retain its overwrite confirmation and preserve its stdout protocol. |

Recursive search, dual panes and plugins need separate product and engine
decisions. They do not follow from changing the browser layout.

## Consequences and verification

Changes to responsive controls must cover both sides of each breakpoint, focus
and keyboard reachability. Test frame overflow and duplicate IDs as well as
selection, rename, error recovery and modal isolation. Keep test locality checks
recursive as view modules move into subdirectories.

The [view reference](../reference/view-modes.md) describes the geometry.
Headless tests exercise layout and input. They cannot establish compositor
drag-and-drop, device behavior, fractional-scale rendering or screen-reader
quality. Use the [Wayland acceptance procedure](../dev/guides/acceptance.md) for
desktop validation and the [packaging checks](../dev/guides/packaging.md) for static
linkage. Compare performance only with equivalent workloads and builds.
