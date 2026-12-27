---
id: ADR-0031
title: "Synchronize with Optics v0.0.96: Runtime DevTools, Keyboard-Complete Composites, and Append-Only Thumbnail Uploads"
status: accepted
date: 2026-12-03
scope: [build/dependencies, presentation/ui, rendering/images, accessibility]
superseded_by: null
negative_knowledge: true
---

# 0031. Synchronize with Optics v0.0.96: Runtime DevTools, Keyboard-Complete Composites, and Append-Only Thumbnail Uploads

- Status: Accepted
- Date: 2026-12-03
- Deciders: Arca Architecture Working Group
- Consulted: Optics Graphics/UI/Window/App Maintainers
- Extends: [ADR-0030](0030-synchronize-with-optics-v0.0.93-compositional-ui-and-style-scoping.md)
- References: Optics `v0.0.94`, Optics `v0.0.95`, Optics `v0.0.96`, Optics ADR-0035, ADR-0186, ADR-0188, ADR-0189, ADR-0191, ADR-0192, ADR-0193, ADR-0194, ADR-0195

---

## Context and Problem Statement

Arca pinned Optics `v0.0.93`. Three releases then changed surfaces Arca uses,
and one of them removed an API Arca called:

1. **`v0.0.94` — capability closure (Optics ADR-0186 … ADR-0192).** The UAX#14
   paragraph engine took over label layout and ellipsis; the interaction
   patterns Arca hand-rolled in the file chooser became first-class
   (`optics_ui_combobox`, `optics_ui_toast`, `optics_ui_palette`,
   `optics_ui_segmented`, `optics_ui_nav_*`); the introspection ABI became
   permanent.
2. **`v0.0.95` — allocation and metric honesty (Optics ADR-0193, ADR-0194).**
   `OPTICS_GFX_IMAGE_USAGE_APPEND_ONLY` gave monotonic image uploads a contract
   that skips whole-image copy-on-write, and every pattern default height began
   deriving from the *scaled* font metric instead of a literal.
3. **`v0.0.96` — DevTools and keyboard-complete composites (Optics ADR-0195,
   ADR-0035, ADR-0191).** `<optics/ui/inspector.h>` and `optics_ui_inspector`
   are **deleted**, replaced by compile-time-gated in-process DevTools;
   `optics_app_opts.inspector` (Rust `Config::inspector()`) became
   `optics_app_opts.devtools` (`DevtoolsMode`), and the shortcut moved from
   `F12` to `Ctrl+Shift+I` / `Cmd+Option+I`. `optics_ui_split_handle_v` became
   `optics_ui_split_handle` with an `axis` field, `optics_ui_tree_view` adopted
   the WAI-ARIA tree pattern with stable id-keyed rows, `optics_ui_datagrid`
   became a keyboard-navigable grid, and the window layer gained UI Automation
   and NSAccessibility transports beside AT-SPI.

Arca had accumulated local substitutes for the first two: a hand-rolled
filter dropdown and per-`Choice` popup menus in the chooser (each with its own
open-state map and Escape bookkeeping), a private `ARCA_INSPECTOR` environment
variable selected from `cfg!(debug_assertions)`, and `SAMPLED` image uploads
that wrote the full thumbnail after creation. All three are exactly what the
releases above replaced, so the sync is a **deletion** exercise as much as an
adoption one.

---

## Decision Outcome

Repin all five tagged Optics dependencies (`Cargo.toml`) and CI's `OPTICS_TAG`
to `v0.0.96`, and adopt the new contracts without compatibility shims:

### 1. Runtime DevTools Replace the Inspector (Optics ADR-0195)

- Both windows (the interactive listing and the portal chooser) configure
  `.devtools(crate::devtools_mode())`, which returns `DevtoolsMode::Env`.
- `ARCA_INSPECTOR` is **deleted**. Arca no longer derives a debug-only policy of
  its own: `OPTICS_DEVTOOLS=1` arms the shell-owned shortcut and
  `OPTICS_DEVTOOLS=open` starts the drawer open, in every build that compiled
  DevTools in. Release archives compile the drawer, its overlays, and its key
  binding out, so the environment-gated mode can never surface developer UI to
  a user who did not ask for it.
- Arca binds no toggle key. The shortcut, the dock modes, the element picker,
  and the zero-damage overlays belong to `liboptics_app` / `liboptics_ui`;
  `F12` is left free for the rest of the desktop.
- Documented in [How to Inspect the UI with DevTools](../how-to/inspect-the-ui.md),
  the environment-variable table in [CLI Reference](../reference/cli.md), and
  the development-build block of [Keyboard Shortcuts](../reference/keyboard-shortcuts.md).

### 2. Retire the Hand-Rolled Chooser Popups (Optics ADR-0188)

The file chooser's filter dropdown and per-`Choice` option popups are now the
`ComboBox` pattern:

- `ChooserState::filter_menu_open` and `ChooserState::choice_menus_open`
  (a `HashMap<String, bool>` of per-choice overlay state) are gone, together
  with `CHOOSER_FILTER_DROPDOWN`, `build_filter_popover`, and the manual
  `place` / `place_close` cycles that mirrored optics-ui's own transient
  dismissal into a second source of truth.
- Filter selection publishes through `AppState::set_file_filter` from the
  pattern's `changed` result, so the chooser no longer re-derives the filter
  from widget state.
- Escape handling follows the pattern's contract: when optics-ui reports an
  open overlay (`Frame::has_open_overlay`), Arca leaves `Esc` unconsumed and
  lets the transient pass dismiss the popup; otherwise it consumes the key.

### 3. Pressable Split Handle (Optics ADR-0195)

`split_handle_v` became `split_handle` with an explicit axis. The sidebar
divider now sets `SplitOpts::stacked = false` and gains what the retired
`optics_ui_separator`-based handle could not do: a real press target
(`handle_width + 2 * hit_expand`, 9 px here), drag relative to the press rather
than to the window origin, and WAI-ARIA window-splitter keyboard resizing
(arrows along the axis, `Home` / `End`) while it holds focus. Arca's
app-level arrow bindings still run first (see Negative Knowledge).

### 4. Stable Row Identity and Named Trees (Optics ADR-0035)

The headless pattern test now keys `TreeItem`s with `.id(1..3)`, names the tree
(`TreeView::label`), and moves focus to the selection
(`TreeView::focus_selected`). Rows therefore keep hover, focus, and keyboard
cursor across a collapse instead of inheriting the animation state of whatever
row slid into the vacated index, and the tree is announced as a tree with a
name rather than an anonymous run of rows.

### 5. Append-Only Thumbnail Uploads (Optics ADR-0193)

`ThumbStore` uploads each decode exactly once into a freshly created
`OPTICS_GFX_IMAGE_USAGE_APPEND_ONLY` image. That is the contract's exact shape
— previously unused, disjoint texels only — so snapshots share the live
backing image instead of paying a whole-image copy-on-write on the first
region update. Eviction still releases the image and a re-request re-decodes;
the cache never rewrites a published texel.

### 6. Untouched Upstream Surfaces

- **Cross-platform accessibility transports** (UI Automation, NSAccessibility)
  are inherited through `optics-window`; Arca's AT-SPI path already flowed
  through the same role table.
- **Paragraph layout, batched text flushes, and text-scaled pattern metrics**
  arrive inside `optics-ui`; Arca's label and ellipsis call sites pick them up
  without a source change.
- **`optics-motion`** stays absorbed into `optics-ui` (Optics ADR-0177). The
  remaining `optics-motion` references in Arca's README, architecture notes,
  migration guide, and both `build.rs` headers are removed as stale.

---

## Negative Knowledge (What Was Explicitly Rejected)

- **Keeping `ARCA_INSPECTOR`.** Rejected: it was a second activation policy for
  the same instrument, invisible in `--help` and undocumented, and it could not
  express "start open". One upstream contract (`OPTICS_DEVTOOLS`) is enough.
- **Requesting `DevtoolsMode::On`.** Rejected: unconditional activation would
  show a diagnostics drawer to every user of a build that compiled DevTools in
  and would occupy viewport space (`DOCK_RIGHT` reserves the root inset).
- **Binding our own DevTools key or `F12`.** Rejected per ADR-0195: keybinding
  policy belongs to the shell, and a second binding would double-toggle on
  presses the shell already consumed.
- **Re-deriving `optics_ui__control_height` in Rust.** Rejected: it is an
  internal metric with an authored-baseline rule (`base × font_px / 14`, floored
  at `font_px + 8`), and copying the formula into `arca-ui` would create a
  second authority that silently drifts. Arca keeps its authored chrome metrics
  where Tessera density is the point (the 30 px tab strip, 32 px status bar) and
  lets the toolkit derive what it owns — the chooser `ComboBox` passes
  `height(0.0)`, which now means "control height", not "zero".
- **Renaming `SplitOpts::stacked` or shimming `split_handle_v`.** Rejected: a
  local alias would keep a second name alive for a handle whose behaviour
  changed (relative drag, keyboard support), which is precisely the kind of
  stale pattern this sync removes.
- **Moving Arca's listing arrow bindings into the widgets.** Rejected here:
  `UiApp::handle_keys` runs at the top of `build`, before any widget exists, so
  it consumes `Up`/`Down` always and `Left`/`Right` in the Grid and Miller
  views regardless of which node holds focus. The consequence is that the new
  splitter responds to `Home`/`End` (unbound in Arca) and to arrows only in the
  List view, where Arca leaves them alone. Fixing that properly means turning
  the listing keys into focus-scoped handling — a redesign of the input model,
  not a line in a sync.
- **Migrating Arca's listing rows onto `optics_ui_datagrid` / `optics_ui_tree_view`
  for keyboard completeness.** Rejected for now: Arca's Grid/List/Miller
  listings already own arrows, `Home`/`End`, range selection, and type-ahead at
  the app layer across three view modalities the patterns do not model, and
  `optics-ui` `v0.0.96` exposes no Rust seam for an application to declare
  semantics on a hand-built row (`optics_ui_a11y` is C-only). The listing is
  therefore keyboard-complete but not yet in the accessibility tree; that gap
  is tracked here rather than papered over with a pattern it does not fit.

---

## Consequences

### Positive

- `cargo check`, `cargo test -p arca-ui` (102 tests), and the root suite
  (`arca-tests`: 16 end-to-end + 56 integration, including
  `damage_and_quiescence` and `interaction_stress`) pass against Optics
  `v0.0.96` with zero damage/quiescence regressions.
- The chooser lost 142 lines of overlay bookkeeping (57 net, alongside a
  `HashMap` of per-choice popup state and a whole popover builder); every
  dropdown is now one pattern call with keyboard navigation and transient
  dismissal for free.
- Developers get the Elements / Rendering / Frame / Input & A11y drawer on a
  live Arca window without a rebuild toggle, and release binaries carry none of
  it.
- Thumbnail first-upload no longer pays a copy-on-write of the whole image,
  which matters most when scrolling a cached folder finishes dozens of decodes
  inside one frame budget.

### Negative

- Requires Optics `v0.0.96`. `Config::inspector()`, `split_handle_v`, and
  `<optics/ui/inspector.h>` no longer exist, and there is no shim: the pinned
  tag, CI's `OPTICS_TAG`, and the runtime policy all move together.
- Whether DevTools exist at all is now a property of the *Optics* build
  (`-Ddevtools=auto|enabled|disabled`), so `OPTICS_DEVTOOLS=1` does nothing
  against a distribution Optics compiled without them — documented in the
  how-to rather than worked around.
- Arca's authored chrome metrics do not grow with the system text scale the way
  the toolkit's patterns now do; the tab strip and status bar remain dense
  (see Negative Knowledge).

---

## Links

- [Synchronize with Optics v0.0.93](0030-synchronize-with-optics-v0.0.93-compositional-ui-and-style-scoping.md)
- [Optics migration history](../dev/internals/optics-migration.md)
- [How to Inspect the UI with DevTools](../how-to/inspect-the-ui.md)
- Optics [ADR-0195](https://github.com/ming2k/optics/blob/v0.0.96/docs/adr/0195-runtime-devtools-architecture-and-gating.md), [ADR-0193](https://github.com/ming2k/optics/blob/v0.0.96/docs/adr/0193-append-only-atlas-images-and-batched-text-flushes.md), [ADR-0194](https://github.com/ming2k/optics/blob/v0.0.96/docs/adr/0194-text-scaled-control-metrics-and-single-row-grid-tracks.md)
