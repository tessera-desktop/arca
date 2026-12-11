# Optics migration

Record of Arca's port from the legacy hand-written stack to the
[optics](https://github.com/ming2k/optics) monorepo (`optics-app` / `optics-gfx` / `optics-ui` /
`optics-window`), and of the resulting workspace
architecture.

Optics `v0.0.82` renamed every module to its semantic name (Optics ADR-0169,
ADR-0170, ADR-0172): the codenames below (`aperture`, `flux`, `lens`, `iris`,
`reticle`, `transit`) survive only in historical documents and in the
per-release evolution log at the end of this page. Optics `v0.0.83` then made
the Rust link mode shared-preferred by default and added an additive `static`
feature; Arca enables `static` in the workspace manifest so canonical and
release builds embed Optics by default, while local `local` worktrees override to
dynamic via `OPTICS_DYNAMIC=1` (ADR-0015, ADR-0016).

## Before → after

| Concern | Legacy (pre-0.2) | Now |
|---------|------------------|-----|
| Window, Wayland, event loop | Hand-written C shim (`c_src/platform.c`) generating xdg-shell / xdg-decoration / text-input protocol code in `build.rs` | `optics-window` owns the window, GPU device and event loop; the `optics-app` shell runs the `optics-ui` interface inside it |
| Application shell | Hand-wired `Ui::run` loop | `optics_app::Application` with start/stop lifecycle and an optional host recorder |
| UI toolkit | `flux-ui` via hand-written FFI (`src/ffi.rs`, icon ids as raw integers) | `optics-ui` safe bindings (`VectorIcon`/`IconId`, fluent builders, `PopupMenu`, `Input`, `KeyConvention`), plus narrow `optics_ui::sys` / `optics_ui::gfx::sys` escape hatches for host-level focus, caret blink, reduced-motion queries, and append-only thumbnail uploads; Arca decodes and registers its own SVG icon set per `optics_ui` context |
| Layout | single crate, `app.rs` + `fs.rs` | workspace: `arca-engine` (logic) · `arca-ui` (view) · `arca` (bin) |
| Theme | manual dark toggle only | follows the system colour scheme live; System → Light → Dark override, persisted |
| Settings | none | `~/.config/arca/arca.conf` (hidden files, sort, theme, bookmarks) |

The legacy C shim and FFI were deleted wholesale; no code was carried over
unchanged, but the interaction model (toolbar / sidebar / list / status
bar) and icon mapping were ported deliberately.

## How the binding works

- The workspace declares tagged Git dependencies on `optics-app`,
  `optics-window`, and `optics-ui`. No `-sys` crate or `optics-gfx` crate is
  declared directly: the narrow C-only escape hatches go through
  `optics_ui::sys` and `optics_ui::gfx::sys` (e.g. `Device::uploads_begin()`
  with append-only thumbnail image allocation).
  In canonical and CI builds, the committed `Cargo.lock` resolves the tagged
  Git sources and links installed or sibling Optics libraries at the exact
  pinned version. In a linked `local` worktree, the untracked `.cargo/config.toml`
  patches the Optics crates to `../optics/crates/*` and points
  `OPTICS_SOURCE_DIR` / `OPTICS_BUILD_DIR` at the sibling Meson build tree
  (`optics-*-uninstalled.pc`), keeping Rust bindings and native libraries
  co-versioned without `meson install` (ADR-0024).
- `optics-app` re-publishes its library directories as
  `links = "optics_app_rs"` rpath metadata, `optics-window` as
  `links = "optics_window_rs"`, and `optics-ui` as `links = "optics_ui_rs"`.
  Arca's workspace manifest enables `features = ["static"]` by default so
  canonical and release builds embed `liboptics_*.a` with no rpath, while
  linked `local` worktrees set `[env] OPTICS_DYNAMIC = "1"` so `arca-ui`
  relays all three lists and `arca` relays the `optics-app` list into
  `-Wl,-rpath` arguments (with `--disable-new-dtags` so transitive deps
  resolve), letting binaries and test executables run without
  `LD_LIBRARY_PATH`. The motion vocabulary is pure Safe Rust inside
  `optics-ui` (`optics_ui::motion`, Optics ADR-0177), so it has no native
  library, no crate of its own, and no rpath relay.
- Where the safe `optics-ui` `Frame` surface is intentionally narrow, `arca-ui`
  drops to `optics_ui::sys` via `frame.as_raw()` inside dedicated helpers for
  label-scoped focus (Ctrl+L / F3 / inline rename), caret blink cadence, and
  reduced-motion queries. Focus labels are resolved by `optics_ui_current_id`
  immediately after the target widget is built, while that widget's id scope is
  current; no numeric widget id is cached across frames.

## State and input flow

`arca_engine::AppState` is the single source of truth (cwd, entries,
history, selection, filter, clipboard, bookmarks, config). `arca-ui`
renders it every frame and calls its methods on input. Key routing rule:
while any text field owns focus, all keys except `Return` pass through to
the field — app shortcuts only fire when no field is focused.

Rename is inline (the row's name swaps to a text field): `Return` commits,
focus loss cancels. `Esc` is reserved by `optics-window` for quitting.

## Testing

- `arca-engine`: unit tests for sorting, filtering, formatting, history,
  path handling, config round-trip, trash naming/encoding, copy/move —
  all headless with temp-dir fixtures.
- `arca-ui`: smoke tests drive real frames through `optics_ui::Ui::headless()`
  (frame builds, `Ctrl+H` toggles hidden files, arrow+return navigation,
  filter application).
- Manual: `cargo run` inside a Wayland session.

## Evolution After v0.2.0

Following the initial 0.2.0 release:
1. **Workspace Modularization (v0.2.2)**: `arca-core` was formally split into `crates/arca-xdg` (pure-std Freedesktop specifications: Base Dirs, User Dirs, RFC 8089 URIs, MIME sniffing, `.desktop`, and FreeDesktop Trash v1.0) and `crates/arca-engine` (application state machine, navigation, file operations, configuration, thumbnail caching).
2. **Viewport Virtualization**: All directory listing views (**Grid**, **List**, and **Miller columns**) were virtualized to guarantee execution within the `optics-ui` 1 MiB immediate-mode frame arena budget (`virtualization::large_directory_does_not_overflow_frame_arena_in_any_view`).
3. **Motion Dynamics & Optics v0.0.60 Alignment (ADR-0004)**: Adopted Optics motion (now `optics_ui::motion`) for centralized cubic easing and spring dynamics in Quick Look modal transitions, and hardware-accelerated premultiplied thumbnail uploads via the `optics_gfx_image_update_region` descriptor.
4. **Regional Damage & Quiescence (Optics v0.0.74, ADR-0008)**: Adopted the bounded regional damage rect list, departure damage for removed rows, host-controlled caret/selection placement, and zero-damage idle presentation.
5. **Native Frame Damage & Caret Phases (Optics v0.0.76, ADR-0009)**: Delegated the per-image damage epoch ledger to the window/gfx layers, moved focus to build-site label resolution, disabled the caret blink under reduced motion, and verified scrolling viewport damage and caret-flip-only repaints.
6. **Record-Only Host Canvas (Optics v0.0.78, ADR-0010)**: Retired the deleted `PaintHost`/live-paint contract, kept both entry points on the pure-chrome record seam with an empty `RecordHost`, and audited the gfx snapshot, dynamic-slot, and DisplayList wire contracts against Arca's write-once thumbnail ownership.
7. **Unified Bindings & Pure-Rust Motion (Optics v0.0.79, ADR-0011)**: Moved the local patch to one bindings workspace, retired the native motion FFI crate and its rpath relay, and kept icon registration on `optics-ui` so every shipped SVG compiles through the shared vector compiler without an application-side duplicate.
8. **Application Shell & Descriptor-Only Operations (Optics v0.0.80, ADR-0012)**: Moved the application lifecycle into the separate application-shell library, split UI imports onto the widget crate and platform control onto the window crate, and adopted the final scroll and image-update descriptors. The removed graphics CPU/MSAA/supersampling paths had no Arca call sites.
9. **Semantic Module Names (Optics v0.0.82, ADR-0013)**: Adopted the `optics-<module>` crate names and unified `optics_<module>_` symbols (Optics ADR-0169, ADR-0170, ADR-0172), moved the local patch to the repository-root `../optics/crates/` tree, and re-derived the rpath relay from the `optics_app_rs`/`optics_window_rs`/`optics_ui_rs` `links` keys. Public C entry points updated: `optics_ui_*` for widgets and icons, `optics_window_*` for platform control, `optics_gfx_*` for thumbnail images, and `optics_app_*` for the lifecycle.
10. **Optics Link Mode (ADR-0014)**: Kept link selection as a build input — `OPTICS_STATIC=1`, `OPTICS_DYNAMIC=1`, or the upstream default of the pinned release — and stopped treating the *outcome* as an invariant of every build. The `arca` and `arca-ui` build scripts only relay the rpaths that the shared branch publishes; the release artifact is pinned to static by the release invocation and verified with `scripts/check-optics-link.sh --expect static` in the CI job `test`.
11. **Shared-Preferred Linking (Optics v0.0.83, ADR-0015)**: Repinned the workspace to `v0.0.83`, whose `optics-*-sys` crates link `liboptics_*.so` by default and expose an additive `static` Cargo feature; `OPTICS_STATIC` / `OPTICS_DYNAMIC` remain the top-priority overrides. Adopted the `optics_app::window` and `optics_ui::GfxDiagnostic` renames (no Arca call site used the retired `iris` / `FluxDiagnostic` names) and noted the Optics ADR-0173 retirement of the shader fallback, earcut vault, and upper-case `OPTICS_GFX_INIT` aliases, none of which Arca called.
12. **Default-Static Manifest & Dev Dynamic Override (ADR-0016)**: Enabled `features = ["static"]` on all native Optics dependencies in the root `Cargo.toml` so canonical `main`, CI, and release builds embed `liboptics_*.a` without extra flags, while `.cargo/optics-local.toml` sets `[env] OPTICS_DYNAMIC = "1"` in linked `local` worktrees for fast shared-library iteration via the rpath relay.
13. **Optics v0.0.86 & Root Test Architecture (ADR-0017)**: Repinned to `v0.0.86`, which unifies `-sys` FFI type ownership (`v0.0.84`), resolves image snapshots to the original RenderPlan handle and ties `vk_image` lifetime to the shared owner (`v0.0.85`), and accepts falsy `OPTICS_DYNAMIC` values while retiring over-engineered tree guardrails (`v0.0.86`). No Arca call site changed. Moved the damage suite into the new root `arca-tests` package, added `test-support`, and made the architecture firewalls, prompter contract, IPC handshake, virtualization, and click-stress suites runnable from `cargo test`. Directory opens no longer request XDG activation tokens, and "Open with" discovery is cached per MIME type.
14. **Canonical Lockfile, Explicit Test Resources, and Asynchronous Navigation (ADR-0018, ADR-0019, ADR-0020)**: Removed the `[patch]` workflow: the committed `Cargo.lock` always resolves the tagged Optics Git source, and a local `.cargo/config.toml` only points `OPTICS_SOURCE_DIR` / `OPTICS_BUILD_DIR` at `../optics`. The interactive window now reads directories on a worker and publishes only the newest request; thumbnail caches and Trash roots are injectable so tests never touch the user's real cache or Trash. CI builds the pinned Optics tag with a C23 Clang and runs the suite under nextest.
15. **Co-Versioned Local Optics Patch & Read-Only Lockfile Guardrail (ADR-0024)**: Superseded ADR-0018 by restoring `[patch."https://github.com/ming2k/optics"]` in `.cargo/optics-local.toml` alongside `[env] OPTICS_DYNAMIC = "1"` so local `local` builds keep Rust bindings and native libraries strictly co-versioned against `../optics` (avoiding `pkg-config --exact-version` failures whenever `../optics` bumps ahead of `Cargo.toml`), while `.githooks/pre-commit` enforces a strictly read-only guardrail that refuses staged local lockfiles and validates canonical `--locked` resolution on `main`.
16. **Pure Graphics Core & App-Owned Icons (Optics v0.0.88, ADR-0025)**: Repinned to `v0.0.88`, which retires `liboptics_svg`, `liboptics_scene`, `liboptics_material`, the bundled icon pack and the process-global icon registry with no shims (Optics ADR-0174). Arca now decodes its SVG icons itself (`roxmltree` + `svgtypes`, `icons/vector.rs`), registers them per `optics_ui` context in the start hook (`IconSet`, `UiApp::start`), and unregisters them in the stop hook. `OPTICS_UI_ICON_NONE` (`0`) is the only empty id. The `v0.0.87` scene-codec change had no Arca call sites.
17. **Per-Corner Radii & Single-Representation Frame Options (Optics v0.0.89, ADR-0026)**: Repinned to `v0.0.89` (Optics ADR-0175), which replaces scalar corner radii with `CornerRadii` and removes the `Frame` helper variants with no aliases. `LayoutOpts.radius` became `corner_radii: CornerRadii::uniform(r)`, `row_ex`/`column_ex` became `row()`/`column().with_opts(..).show(..)`, the `label_*` variants became `label` / `label_with(LabelOpts)`, the `textfield_*`/`textedit_ex` variants became `textedit(TextEditOpts)`, and `icon_raw`/`selectable_icon_sized`/`textfield_set_caret` became `icon`/`selectable_with_icon`/`textedit_set_caret`. Rendering is unchanged. Arca called none of the removed `optics-gfx` canvas variants.
18. **Icon Registry Growth Fix (Optics v0.0.90, ADR-0026)**: Repinned to `v0.0.90`, which zeroes the grown tail of the per-context icon registry. In `v0.0.88`–`v0.0.89`, headless contexts (libc `malloc`) could free garbage slot pointers at teardown. That was the cause of the intermittent `free(): invalid pointer` aborts and the one-process test segfault. No Arca call site changed.
19. **Compositional UI Primitives & Scoped Style Quiescence (Optics v0.0.93, ADR-0030)**: Repinned to `v0.0.93`. Per-edge `LayoutOpts::padding: Insets` replaced scalar `pad`, selective `BorderEdges` gave chrome bars single-edge hairlines, `TextOverflow::Ellipsis` moved truncation post-layout, and analytic `Shadow` tokens replaced ad-hoc modal depth. Every per-widget `frame.set_theme()` override became `push_style`/`pop_style`, because a mid-frame theme mutation now marks the frame dirty and would have kept the window permanently animating.
20. **Runtime DevTools, Keyboard-Complete Composites & Append-Only Uploads (Optics v0.0.94–v0.0.96, ADR-0031)**: Repinned to `v0.0.96`. The runtime inspector and `Config::inspector()` are gone, replaced by compile-time-gated in-process DevTools (`Config::devtools(DevtoolsMode::Env)`, `OPTICS_DEVTOOLS=1|open`, `Ctrl+Shift+I` owned by the shell); `ARCA_INSPECTOR` is deleted. The chooser's hand-rolled filter dropdown and per-choice popups became the `ComboBox` pattern, dropping `filter_menu_open` / `choice_menus_open` and the mirrored overlay state. `split_handle_v` became `split_handle` (relative drag, keyboard resize), `TreeItem` rows carry stable ids under a named `TreeView`, and thumbnails are uploaded into `OPTICS_GFX_IMAGE_USAGE_APPEND_ONLY` images so the first region update skips whole-image copy-on-write.
21. **Safe Idiomatic Rust Surface, Widget Identity & Upload Batching (Optics v0.0.97–v0.0.106, ADR-0032)**: Repinned to `v0.0.106` and dropped direct `optics-ui-sys` / `optics-gfx-sys` dependencies. Vector icons construct safe `optics_ui::{VectorIcon, IconPath, IconId}` directly; context menus use `PopupMenu::new(...).show(...)`; frame health checks use typed `Ui::stats()` (`overflow`, `duplicate_count`); scroll position and viewport scrolling use safe `Frame::scroll_offset` / `Frame::scroll_to` and `Frame::scroll_area`; adorned toolbar text fields use `TextEditBuilder::leading` without wrapper icons; virtualization spacers use `Frame::spacer` instead of `"##"` labels (Optics ADR-0203); input and shortcut handling use safe `Input` getters, `Frame::key_convention().shortcut_mod()`, and `key::char(...)`; theme detection uses `Application::prefers_dark()`; Quick Look uses `SpringParams::critically_damped`; and per-frame thumbnail uploads batch through `Device::uploads_begin()`.
