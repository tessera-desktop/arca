---
id: ADR-0030
title: "Synchronize with Optics v0.0.93: Compositional UI Primitives and Scoped Style Quiescence"
status: accepted
date: 2026-11-29
scope: [build/dependencies, presentation/ui, rendering/quiescence]
superseded_by: null
negative_knowledge: true
---

# 0030. Synchronize with Optics v0.0.93: Compositional UI Primitives and Scoped Style Quiescence

- Status: Accepted
- Date: 2026-11-29
- Deciders: Arca Architecture Working Group
- Consulted: Optics Graphics/UI/Window Maintainers
- Extends: [ADR-0026](0026-synchronize-with-optics-v0.0.89-and-single-representation-options.md)
- References: Optics `v0.0.92`, Optics `v0.0.93`, Optics ADR-0178, ADR-0179, ADR-0180, ADR-0181, ADR-0182, ADR-0183, ADR-0184

---

## Context and Problem Statement

Optics `v0.0.92` and `v0.0.93` landed two sets of changes that directly affect
Arca's UI layer and frame-quiescence guarantees:

1. **Compositional UI Primitives (Optics ADR-0180, `v0.0.92`)**:
   - Scalar `LayoutOpts::pad: f32` was replaced with per-edge
     `LayoutOpts::padding: Insets` (break-clean rename so stale initializers
     fail to compile).
   - Added selective `BorderEdges`, post-layout zero-alloc
     `TextOverflow::Ellipsis`, and analytic multi-layer SDF `Shadow` with exact
     paint-extent damage tracking.
2. **Theme-Change Damage Integrity (Optics ADR-0184, `v0.0.93`)**:
   - `optics_ui_set_theme` now marks `ui->theme_changed_this_frame = true`
     whenever called mid-frame with a theme differing from `ui->theme`, forcing
     `ui->anim_pending = true` so the whole tree converges on the next frame.
   - Arca previously abused `frame.set_theme(tmp); ...; frame.set_theme(prev)`
     as a per-widget styling mechanism in `theme.rs`, `toolbar.rs`,
     `content.rs`, and `chooser.rs`. Under ADR-0184, every mid-frame mutation
     triggered a permanent repaint loop (`anim_pending == true` on every frame),
     breaking quiescence across all seven `damage_and_quiescence` /
     `interaction_stress` integration suites.

---

## Decision Outcome

Repin Arca's Optics dependencies (`Cargo.toml` and `.github/workflows/ci.yml`
`OPTICS_TAG`) to `v0.0.93` and adopt the new compositional and styling contracts
cleanly across `arca-ui`:

### 1. Retire Mid-Frame `frame.set_theme()` Abuse in Favour of Scoped `Style`

- Every per-widget override (`theme.rs` coloured labels, `toolbar.rs` location /
  filter inputs and segmented control, `content.rs` transparent hover/active
  suppression on Grid/List/Miller rows and sort headers, `chooser.rs` primary
  action buttons) now uses `frame.push_style(Style::new()...)` /
  `frame.pop_style()`.
- `frame.set_theme(...)` is reserved exclusively for document-wide light/dark
  theme application in `UiApp::apply_theme`, and `UiApp::start` seeds the
  initial theme via `ui.set_theme(...)` before frame 1.
- Steady-state frames invoke zero mid-frame theme mutations and return cleanly to
  zero-damage quiescence under Optics ADR-0184.

### 2. Adopt Optics ADR-0180 Compositional Primitives

- **Per-edge `Insets`**: All `LayoutOpts::pad` sites migrate to
  `LayoutOpts::padding`; chrome bars (`toolbar.rs`, `statusbar.rs`,
  `chooser.rs` footer) use `Insets::xy(h, v)` for proper horizontal/vertical
  rhythm.
- **Selective `BorderEdges`**: Toolbar (`BorderEdges::BOTTOM`), status bar
  (`BorderEdges::TOP`), and chooser footer (`BorderEdges::TOP`) paint crisp
  single-edge hairline dividers (`tones.divider` / `tones.popover_border`)
  instead of 4-sided strokes or extra separator nodes.
- **Post-layout `TextOverflow::Ellipsis`**: List row filenames, Miller row
  filenames, and Miller column headers set `overflow: TextOverflow::Ellipsis`
  for zero-alloc, first-frame, resize-instant truncation without mid-glyph
  clipping.
- **Analytic `Shadow`**: `Tones` defines dark/light-calibrated `popover_shadow`
  and `modal_shadow` tokens applied to floating context/settings menus
  (`menus.rs`), chooser dropdowns and overwrite confirmation modal
  (`chooser.rs`), and the Quick Look preview modal (`preview.rs`).

### 3. Untouched Upstream Surfaces

- Optics ADR-0181 (display-list viewports) and ADR-0182 (bindless compute
  custom-effect seam) require no Arca-side changes: Arca remains pure
  `optics-ui` chrome with `None` host canvas recording (ADR-0010).
- Optics ADR-0178 (Wayland fractional scaling, IME context, surface geometry
  integrity) and ADR-0179 (multi-page glyph atlas coherence) are inherited
  transparently through `optics-window` and `optics-ui`.

---

## Negative Knowledge (What Was Explicitly Rejected)

- **Suppressing or working around `theme_changed_this_frame` in Optics**:
  Rejected. ADR-0184's invariant is sound — mutating the global document theme
  mid-frame genuinely leaves earlier widgets stale. The bug was Arca using
  `set_theme` where `push_style` / `pop_style` was always the intended scoped
  override mechanism.

---

## Consequences

### Positive

- Full workspace suite (`arca`, `arca-engine`, `arca-ui`, `arca-xdg`,
  `arca-tests` integration + e2e) builds and passes cleanly against Optics
  `v0.0.93`, with zero damage/quiescence regressions.
- Chrome bars, menus, modals, and truncated filenames now use first-class
  Optics primitives with zero steady-state heap allocations.

### Negative

- Requires Optics `v0.0.93` (no backward compatibility with `v0.0.91` or
  earlier due to the `pad` → `padding` clean break).
