---
id: ADR-0032
title: "Synchronize with Optics v0.0.106: Safe Rust Surface, Dropped Direct -sys Crates, and Batched Thumbnail Uploads"
status: accepted
date: 2026-12-11
scope: [build/dependencies, presentation/ui, rendering/images, accessibility, theme]
superseded_by: null
negative_knowledge: true
---

# 0032. Synchronize with Optics v0.0.106: Safe Rust Surface, Dropped Direct -sys Crates, and Batched Thumbnail Uploads

- Status: Accepted
- Date: 2026-12-11
- Deciders: Arca Architecture Working Group
- Consulted: Optics Graphics/UI/Window/App Maintainers
- Extends: [ADR-0031](0031-synchronize-with-optics-v0.0.96-devtools-and-append-only-uploads.md)
- References: Optics `v0.0.97`–`v0.0.106`, Optics ADR-0191, ADR-0203, ADR-0204

---

## Context and Problem Statement

Between Optics `v0.0.96` and `v0.0.106`, the Rust bindings matured from thin
wrapper helpers over raw `-sys` types into a self-contained, idiomatic safe
surface:

1. **Typed vector icons and popup menus (Optics ADR-0203 / ADR-0204).**
   `optics_ui::{VectorIcon, IconPath, IconId}` replaced raw `optics_ui_icon_cmd`
   / `optics_ui_icon_run` registration; `PopupMenu::new(id).show(...)` replaced
   the free `patterns::popup_menu` function; `Frame::spacer` replaced `"##"`
   virtualization spacer labels.
2. **Safe `Input`, fluent layout/widget builders, `KeyConvention`, and `Ui::stats()`.**
   `Input` exposed safe getters (`display_size`, `cursor`, `mods`, `mouse_down`,
   `mouse_pressed`, `pressed_keys`, `dt`), `Frame` exposed safe `scroll_offset`
   / `scroll_to`, `scroll_area`, `text`, `field`, `action`, `key_convention`,
   and `TextEditBuilder::leading`, `Application` exposed `builder(...)` and
   `prefers_dark()`, and `Ui::stats()` exposed typed `overflow` and
   `duplicate_count` diagnostics.
3. **Batched GPU upload scopes (`optics_ui::gfx::Device::uploads_begin`).**
   `optics-ui` re-exports `optics_ui::gfx` (and its `sys` submodule), allowing
   per-frame thumbnail uploads to share one batched command buffer / queue
   submit without adding a direct `optics-gfx-sys` dependency to `arca-ui`.
4. **Live-region status announcements and borderless chrome tokens.**
   `optics-ui` exposed live-region announcements (ADR-0191) and theme tokens
   (`with_success`, `with_warning`, `with_overlay_shadow`, `with_border_width(0.0)`).

Keeping `optics-ui-sys` and `optics-gfx-sys` as direct workspace dependencies
in `Cargo.toml` and retaining raw `input.as_raw()` / `"##"` label conventions
would leave Arca straddling two API generations and duplicate version-pinning
surface across manifests and scripts.

---

## Decision Outcome

Repin all Optics workspace dependencies (`Cargo.toml`) and CI (`OPTICS_TAG`) to
`v0.0.106`, drop `optics-ui-sys` and `optics-gfx-sys` as direct dependencies,
and adopt the idiomatic safe Rust surface across `arca-ui` and `arca-tests`
without shims:

### 1. Three Direct Optics Dependencies and Fail-Closed Tag Enforcement

- `[workspace.dependencies]` declares only `optics-app`, `optics-window`, and
  `optics-ui` (each with `tag = "v0.0.106"` and `features = ["static"]`).
- `crates/arca-ui/Cargo.toml` drops direct `optics-ui-sys` and `optics-gfx-sys`
  entries. The narrow remaining FFI calls that Optics `v0.0.106` does not yet
  expose on `Frame` or `Image` (`optics_ui_current_id`, `optics_ui_set_focus`,
  `optics_ui_set_caret_blink`, `optics_ui_reduced_motion`, `optics_ui_icon_info`,
  and `OPTICS_GFX_IMAGE_USAGE_APPEND_ONLY` thumbnail creation/upload/release)
  go through `optics_ui::sys` and `optics_ui::gfx::sys` with explicit `SAFETY`
  comments.
- `scripts/optics-release-ref.sh` drops its brittle hardcoded package count and
  enforces fail-closed that *every* `optics-*` dependency in `Cargo.toml`
  targets `https://github.com/ming2k/optics` at one single `tag = "v..."`.
  `.github/workflows/ci.yml` invokes the script directly as the single source
  of truth.

### 2. Idiomatic Safe UI Surface and Borderless Theme

- SVG decoding (`crates/arca-ui/src/icons/vector.rs`) builds safe
  `optics_ui::{VectorIcon, IconPath}` directly and registers typed `IconId`
  handles via `Ui::register_icon(&icon)`.
- Context menus use `PopupMenu::new(id).show(...)`; virtualization spacers use
  `Frame::spacer(...)`; redundant `"##"` prefixes on explicit box/field ids are
  dropped; toolbar location/filter fields use `TextEditBuilder::leading(...)`;
  grid cards collapse into single `column().id_label(...)` pressables.
- Shortcuts use `Frame::key_convention().shortcut_mod()` and
  `optics_ui::key::char(...)`; `scripts/check-docs.py keys` is updated to parse
  this form fail-closed and enforce bidirectional parity against
  `docs/reference/keyboard-shortcuts.md`.
- `branded_theme` sets `border_width(0.0)` with explicit `success`, `warning`,
  and `overlay_shadow` tokens, removing per-widget `border_width` overrides and
  separating floating surfaces by shadow.
- `UiApp::announce_status_change` forwards non-empty status changes to Optics'
  live-region announcement channel.
- Headless integration suites assert `ui.stats().overflow.is_empty()` and
  `ui.stats().duplicate_count == 0` instead of only `overflowed()`.

### 3. Batched Thumbnail Uploads and Cached Dimensions

- `device::borrowed()` borrows a non-owning `optics_ui::gfx::Device` handle;
  `ThumbStore::drain_uploads` wraps the frame's 4 ms upload budget in
  `dev.uploads_begin()` so multiple thumbnails submit in one command batch.
- `UploadedThumb` caches `(width, height)` at upload time, eliminating
  per-frame FFI geometry queries while rendering Grid and Quick Look artwork.

---

## Negative Knowledge (What Was Explicitly Rejected)

- **Keeping direct `optics-ui-sys` / `optics-gfx-sys` dependencies.** Rejected:
  `optics-ui` already re-exports `optics_ui::sys` and `optics_ui::gfx::sys`
  strictly co-versioned with the safe bindings. Direct `-sys` entries widened
  the manifest pin surface and invited raw FFI bypasses of safe builders.
- **Wrapping `Frame` focus/caret/reduced-motion FFI behind a local compatibility
  trait.** Rejected: Optics `v0.0.106` exposes `focus`, `clear_focus`,
  `set_caret_blink`, and `reduced_motion` on `Ui` rather than `Frame`, and
  `Image` does not yet expose an `APPEND_ONLY` constructor. Four small,
  localized `unsafe` call sites with clear `SAFETY` invariants are simpler and
  easier to delete once upstream adds `Frame` / `Image` methods than an
  intermediate abstraction layer.
- **Hardcoding `expected_packages=3` in `scripts/optics-release-ref.sh`.**
  Rejected: the script had already been hand-edited five times (`3 → 5 → 7 → 6
  → 5 → 3`) as Optics merged and split crates, and CI duplicated its own regex
  instead of calling it. Validating *all* `optics-*` lines fail-closed removes
  the drift class permanently.

---

## Consequences

### Positive

- Workspace manifests declare only the three high-level Optics crates
  (`optics-app`, `optics-window`, `optics-ui`); CI and release tooling share
  one fail-closed pin validator.
- `arca-ui` and `arca-tests` drop raw `input.as_raw()` reads, manual scroll FFI
  wrappers, `"##"` spacer conventions, and per-frame thumbnail geometry FFI
  queries, while gaining batched GPU uploads, live-region status announcements,
  and duplicate-id detection in every headless integration test.
- Full verification suite (`clippy -D warnings`, `rustdoc -D warnings`, 31
  native-free architecture/engine tests, 419 nextest tests, release tests, and
  both static `[INV-BUILD-01]` and dynamic release link gates) passes cleanly.

### Negative

- Requires Optics `v0.0.106` (no backward compatibility shims for `v0.0.93` or
  `v0.0.96`).
- A few narrow `optics_ui::sys` and `optics_ui::gfx::sys` calls remain until
  upstream exposes `Frame` focus/caret/reduced-motion helpers and an
  `APPEND_ONLY` `Image` builder.

---

## Links

- [Synchronize with Optics v0.0.96](0031-synchronize-with-optics-v0.0.96-devtools-and-append-only-uploads.md)
- [Optics Migration History](../dev/internals/optics-migration.md)
- [Local Worktree](../dev/guides/local-worktree.md)
- [Subsystem Blueprint](../dev/subsystems.md)
