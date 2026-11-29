---
id: ADR-0029
title: "Unified Single-Source Selection Model for Browsing and FileChooser"
status: accepted
date: 2026-11-29
scope: [engine/state, presentation/ui, portal/chooser, cli]
superseded_by: null
negative_knowledge: true
---

# 0029. Unified Single-Source Selection Model for Browsing and FileChooser

- Status: Accepted
- Date: 2026-11-29
- Deciders: Arca Architecture Working Group
- Consulted: Portal Integration Maintainers (`xdg-desktop-portal-atrium`), UI/UX Engineering
- References: [ADR-0002](0002-xdg-desktop-portal-prompter.md), [ADR-0022](0022-grid-default-and-centred-miller-columns.md), [ADR-0023](0023-chooser-contract-v1-hardened-ipc-and-strict-cli.md), [Keyboard Shortcuts](../reference/keyboard-shortcuts.md), [Portal File Picker](../how-to/use-portal-file-picker.md)

---

## Context and Problem Statement

While the XDG Desktop Portal backend (`xdg-desktop-portal-atrium`) and Arca's
wire contract ([ADR-0023](0023-chooser-contract-v1-hardened-ipc-and-strict-cli.md))
already carried `FileChooserRequest::multiple` end to end, the UI layer
maintained **two divergent selection models**:

1. `AppState` owned the authoritative, name-based, filter-aware, re-sort-safe
   multi-selection (`selected_names`, `cursor_name`, `anchor_name`) that drove
   visual highlighting in Grid/List views, `Shift+Click`, `Shift+Arrow`,
   `Ctrl+A`, and the status bar.
2. `ChooserState` maintained a separate `selected_paths: BTreeSet<PathBuf>`
   staging set that drove `trigger_accept` in chooser mode.

This dual state produced four concrete defects in file-upload and picker
workflows:

- **`Shift+Click`, `Shift+Arrow`, and `Ctrl+A` were silently dropped on accept**:
  all three mutated `AppState` without updating `ChooserState::selected_paths`,
  so highlighted files were not submitted.
- **Plain clicks diverged from visual state**: plain single-click reset
  `AppState` to one highlighted row while toggling `ChooserState::selected_paths`
  in the background, allowing invisible previously clicked files to be uploaded.
- **Multi-directory selection (`OpenDirectory { multiple: true }`) was
  unreachable**: `row_clicked` only wrote `selected_paths` for `OpenFile`.
- **View and modifier gaps**: Grid `Shift+Left`/`Shift+Right`, `Ctrl+Shift+Click`
  additive ranges, and Miller active-column multi-selection highlighting and
  modifier clicks were missing; single-select choosers (`multiple: false`) still
  allowed `Ctrl+A` and modifier clicks to highlight multiple rows.

---

## Decision Drivers

- **WYSIWYG Submission Invariant**: What is highlighted in the active directory
  is always the exact candidate set submitted on Accept. No invisible cross-folder
  staged paths may ever be silently uploaded.
- **Single Source of Truth**: One selection model (`AppState`) must govern
  browsing, drag-and-drop, clipboard/trash, and every `FileChooserMode`.
- **Cardinality Enforcement at the Boundary**: Single-select choosers
  (`multiple: false`, `SaveFile`, `SaveFiles`) must clamp multi-selection
  gestures at input time *and* on accept resolution.
- **View Parity**: Grid, List, and the active Miller column must share identical
  `Ctrl`/`Shift`/`Ctrl+Shift` click and keyboard selection semantics.
- **Break Clean**: Retire `ChooserState::selected_paths` completely rather than
  trying to synchronize two state machines.

---

## Decision Outcome

Chosen option: **Retire `ChooserState::selected_paths` and make `AppState` the
sole selection authority across all views and chooser modes.**

### 1. Single Authoritative Selection (`AppState`)

- `ChooserState::selected_paths`, `toggle_selected_path`, and
  `accept_selection` are removed.
- `AppState` gains `select_range_add_visible(index)` for `Ctrl+Shift+Click`
  additive range selection (unioning `[anchor..=target]` into `selected_names`
  while keeping the anchor invariant intact).
- Selection is strictly scoped to the visible entries of `cwd`, matching
  desktop file chooser conventions (GTK4, Qt, Finder, Explorer) and preventing
  accidental submission of out-of-view files from previously visited folders.

### 2. Cardinality Policy (`UiApp::allows_multi_selection`)

- **Normal browsing** (`chooser.is_none()`): multi-selection is always enabled.
- **Multi-select chooser** (`OpenFile` or `OpenDirectory` with
  `request.multiple == true`): multi-selection is enabled; plain click replaces
  selection, `Ctrl+Click` toggles, `Shift+Click` selects range,
  `Ctrl+Shift+Click` adds range, `Shift+Arrow` extends range, `Ctrl+A` selects
  all visible entries.
- **Single-select chooser** (`multiple == false`, `SaveFile`, `SaveFiles`):
  multi-selection is disabled. `Ctrl+Click`, `Shift+Click`, and `Shift+Arrow`
  clamp to single selection, and `Ctrl+A` is a no-op.

### 3. Mode-Aware Accept Resolution (`ChooserState::resolve_open_action`)

- **`OpenFile`**:
  - `multiple == true`: submits all highlighted non-navigable entries in visible
    order (cleanly filtering out directories when a mixed set is selected via
    `Ctrl+A` or range selection). If no files are selected and exactly one
    directory is selected, descends into it.
  - `multiple == false`: descends if the cursor is a directory; accepts the
    single cursor file otherwise.
- **`OpenDirectory`**:
  - `multiple == true`: submits all highlighted navigable directories in visible
    order, falling back to `cwd` when no subdirectory is selected.
  - `multiple == false`: submits the highlighted subdirectory if navigable,
    otherwise `cwd`.
- **Footer feedback**: in multi-select choosers, the footer displays the count
  of eligible selected files/folders (`"N files selected"` / `"N folders selected"`).
- **CLI parity**: `--choose-dirs` is added alongside `--choose-dir`,
  `--choose-file`, and `--choose-files`.

### 4. View Parity Across Grid, List, and Miller

- **Grid**: `Shift+Left` and `Shift+Right` extend selection horizontally via
  `move_selection_ext(±1, extend_selection)`.
- **Miller**: the active column highlights `app.state.is_selected(visible_idx)`
  instead of only the single cursor row, and routes modifier clicks (`Ctrl`,
  `Shift`) and chooser clicks through `UiApp::row_clicked`.

---

## Negative Knowledge (What Was Explicitly Rejected)

- **Keeping `ChooserState::selected_paths` synchronized with `AppState`**:
  Rejected. Dual state invites drift whenever a new navigation, filter, or
  shortcut path is added.
- **Cross-directory invisible staging in file pickers**: Rejected. Submitting
  files the user can no longer see is a security and UX footgun; portal callers
  expect selection to reflect the active view.

---

## Consequences

### Positive

- Portal multi-file uploads (`OpenFile { multiple: true }`) and multi-folder
  picks (`OpenDirectory { multiple: true }`) work consistently with
  `Ctrl+Click`, `Shift+Click`, `Ctrl+Shift+Click`, `Shift+Arrow`, and `Ctrl+A`
  across Grid, List, and Miller views.
- Visual highlight and submitted paths can never disagree.
- Single-select choosers never display misleading multi-row highlights.

### Negative

- Users who relied on the previous undocumented plain-click toggle quirk in
  `--choose-files` now use standard desktop `Ctrl+Click` / `Shift+Click` /
  `Ctrl+A` gestures. This is an intentional break-clean alignment with desktop
  conventions.
