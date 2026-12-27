//! Three production content presentations (`docs/reference/view-modes.md`): grid, detailed list and Miller
//! columns. All share the same selection and file-operation model.

use arca_engine::entry::{FileType, SortKey};
use arca_engine::format::{format_size, format_time};
use arca_engine::{Entry, ViewMode};
use optics_ui::{Align, Color, CornerRadii, Frame, Insets, LayoutOpts};
use std::path::PathBuf;

mod drag;
pub(crate) use drag::build_drag_preview;
mod grid;
pub(crate) use grid::GridHit;
mod item;
mod list;
mod marquee;
mod miller;
use crate::app::{FocusTarget, UiApp};
use crate::icons::{ArtworkState, AssetId, IconSet, entry_icon, ids};
use crate::layout;
use crate::theme::{self, Tones};
use grid::build_grid;
pub(crate) use grid::{
    GRID_DEFAULT_CARD_HEIGHT, GRID_GAP, GRID_MAX_CARD_WIDTH, GRID_MIN_CARD_WIDTH,
};
use item::FileItem;
use list::build_list;
pub(crate) use marquee::Marquee;
pub(crate) use miller::ColumnWidths;
use miller::build_miller;

/// Row pitches (row height + the parent column's gap) for the virtualized
/// listings.
const LIST_ROW_PITCH: f32 = layout::ROW + layout::ROW_GAP;

/// Extra rows built past each viewport edge so one-frame-stale geometry
/// never flashes blank while scrolling.
const OVERSCAN_ROWS: usize = 2;

/// Offset and viewport height of the scroll node with `scroll_id`, retained
/// from the previous frame. Both queries must run from the scroll's *parent*
/// id scope: inside the scroll closure the id is re-hashed against the
/// scroll's own scope and never matches, so the lookup would silently fail
/// and freeze the virtualized window on its first-frame fallback.
fn scroll_geometry(frame: &Frame, scroll_id: &str) -> Option<(f32, f32)> {
    let (_, offset) = frame.scroll_offset(scroll_id)?;
    let viewport_h = frame.node_bounds(scroll_id).map(|rect| rect.h)?;
    Some((offset, viewport_h))
}

/// Reveal the cursor only on keyboard movement, rename or view changes.
/// Wheel scrolling must remain independent of the selected file.
fn active_geometry(
    app: &mut UiApp,
    f: &mut Frame,
    id: &str,
    pitch: f32,
    columns: usize,
) -> Option<(f32, f32)> {
    let (offset, h) = scroll_geometry(f, id)?;
    if h <= 0.0 {
        return None;
    }
    if std::mem::take(&mut app.reveal_selection)
        && let Some(index) = app.state.selected()
    {
        let top = (index / columns) as f32 * pitch;
        let next = offset
            .min(top)
            .max((top + pitch + 8.0 - h).min(top))
            .max(0.0);
        if (next - offset).abs() > 0.5 {
            f.scroll_to(id, 0.0, next);
            return Some((next, h));
        }
    }
    Some((offset, h))
}

/// Row range intersecting the scroll viewport: the retained scroll offset
/// plus the viewport height from last frame's bounds, plus overscan. Falls
/// back to the first `fallback_rows` rows when no geometry exists yet
/// (first frame).
///
/// optics-ui's per-frame arena is 1 MiB and draw calls past the limit are dropped
/// silently (blank icons and labels), so a large listing must only ever
/// build the rows that are actually visible.
fn visible_rows(
    geometry: Option<(f32, f32)>,
    row_count: usize,
    pitch: f32,
    fallback_rows: usize,
) -> (usize, usize) {
    if row_count == 0 {
        return (0, 0);
    }
    let Some((offset, viewport_h)) = geometry else {
        return (0, row_count.min(fallback_rows));
    };
    let first = ((offset / pitch).floor() as usize).saturating_sub(OVERSCAN_ROWS);
    let last = (((offset + viewport_h) / pitch).ceil() as usize + OVERSCAN_ROWS + 1).min(row_count);
    if first >= last {
        // Stale offset right after navigating away from a longer listing:
        // anchor to the content end — optics-ui clamps the offset during layout,
        // so the next frame is consistent again.
        return (row_count.saturating_sub(fallback_rows), row_count);
    }
    (first, last)
}

/// Height a spacer needs to stand in for `rows` elided rows: the rows plus
/// their gaps, minus the one gap the spacer's own presence already adds.
/// Never zero so the column's child count — and with it the total content
/// height — stays constant.
fn spacer_height(rows: usize, pitch: f32, gap: f32) -> f32 {
    (rows as f32 * pitch - gap).max(0.001)
}

/// Snapshot the index mapping before constructing interactive rows. Most
/// folders have no filter and need only a count, even for millions of files.
enum Visible {
    All(usize),
    Filtered(Vec<usize>),
}

impl Visible {
    fn new(state: &arca_engine::AppState) -> Self {
        if !state.has_active_filter() {
            Self::All(state.entries().len())
        } else {
            Self::Filtered(state.visible())
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::All(n) => *n,
            Self::Filtered(indices) => indices.len(),
        }
    }

    fn entry(&self, row: usize) -> usize {
        match self {
            Self::All(_) => row,
            Self::Filtered(indices) => indices[row],
        }
    }
}

pub(crate) fn build_content(
    app: &mut UiApp,
    frame: &mut Frame,
    input: &optics_ui::Input,
    tones: &Tones,
) {
    let previous = app.marquee.take();
    let icons = app.icons;
    if app.last_view != Some(app.state.view_mode) {
        app.last_view = Some(app.state.view_mode);
        app.reveal_selection = true;
    }
    frame
        .column()
        .flex(1.0)
        .gap(if app.state.view_mode == ViewMode::List {
            0.0
        } else {
            8.0
        })
        .padding(if app.state.view_mode == ViewMode::Miller {
            // Columns paint to the pane edges and own their scroll insets.
            Insets::all(0.)
        } else {
            Insets {
                top: if app.state.view_mode == ViewMode::List {
                    list::TOP_PAD
                } else {
                    0.
                },
                bottom: if app.chooser.is_some() {
                    layout::CONTENT_PAD
                } else {
                    0.
                },
                ..Insets::all(layout::CONTENT_PAD)
            }
        })
        .cross(Align::Stretch)
        .bg(tones.content)
        .show(|frame| {
            if let Some(target) = app.state.navigation_target() {
                placeholder(
                    frame,
                    &icons,
                    tones,
                    ids::Folder,
                    "Loading folder…",
                    std::path::Path::new(target)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(target),
                    None,
                );
                return;
            }
            if let Some(error) = app.state.read_error() {
                if placeholder(
                    frame,
                    &icons,
                    tones,
                    ids::AlertCircle,
                    "Cannot read this folder",
                    error,
                    Some("Retry"),
                ) {
                    app.state.refresh();
                }
                return;
            }
            let visible = Visible::new(&app.state);
            if visible.len() == 0 && app.state.view_mode != ViewMode::Miller {
                empty_listing(app, frame, tones);
                return;
            }

            app.marquee = Marquee::begin(app, frame, input, previous, visible.len());
            match app.state.view_mode {
                ViewMode::Grid => build_grid(app, frame, tones, &visible),
                ViewMode::List => build_list(app, frame, tones, &visible),
                ViewMode::Miller => build_miller(app, frame, tones, &visible),
            }
            if let Some(selection) = app.marquee.take() {
                selection.finish(app, frame, input);
            }
        });
}

/// Restore standard desktop arrow cursor over content listing items (ADR desktop conventions:
/// file manager items are desktop objects, not web hyperlinks, so they use the standard arrow cursor).
///
/// The cursor hint is a single per-frame value where the last writer wins, so
/// this only overrides it while `hovered` — the item just built is the one
/// under the pointer. An unconditional reset would clobber hints set by
/// widgets built earlier in the frame, such as the toolbar text fields'
/// I-beam.
pub(crate) fn suppress_item_pointer_cursor(frame: &mut Frame, hovered: bool) {
    if hovered {
        frame.set_cursor_hint(optics_ui::CursorHint::Default);
    }
}

/// Grid-card artwork: the entry's decoded thumbnail (album cover, image
/// file) fitted into a `size` square, or the type glyph while it decodes.
/// Only built — i.e. visible — cards ever reach here, so requests stay lazy.
fn card_art(
    app: &mut UiApp,
    frame: &mut Frame,
    entry: &Entry,
    size: f32,
    state: ArtworkState,
) -> (optics_ui::Rect, bool) {
    let thumbable = crate::thumbs::is_thumbable(&entry.name);
    if !thumbable && !app.preview.audio_active() {
        return draw_art(frame, &app.icons, None, entry, size, state);
    }
    let path = arca_engine::entry::child_path(app.state.cwd(), &entry.name);
    let art = thumbable.then(|| app.thumbs.image_for(&path)).flatten();
    app.preview.artwork(frame, &path, size, |frame| {
        draw_art(frame, &app.icons, art, entry, size, state)
    })
}

fn draw_art(
    frame: &mut Frame,
    icons: &IconSet,
    art: Option<&crate::thumbs::UploadedThumb>,
    entry: &Entry,
    size: f32,
    state: ArtworkState,
) -> (optics_ui::Rect, bool) {
    if let Some(art) = art {
        let (dw, dh) = if art.width >= art.height {
            (size, size * art.height as f32 / art.width.max(1) as f32)
        } else {
            (size * art.width as f32 / art.height.max(1) as f32, size)
        };
        // Multiply the image itself to preserve its aspect and alpha.
        // SAFETY: the frame is live; the store owns the image and it
        // outlives the frame.
        unsafe {
            if state == ArtworkState::Selected {
                let tint = Color::rgba(255, 255, 255, 255).lerp(frame.theme().accent(), 0.45);
                frame.image_tinted(art.raw.cast(), dw, dh, tint);
            } else {
                frame.image(art.raw.cast(), dw, dh);
            }
        }
        return (frame.response().rect, true);
    }
    (
        icons.artwork(frame, entry.navigable, entry_icon(entry), size, state),
        false,
    )
}

fn empty_listing(app: &mut UiApp, frame: &mut Frame, tones: &Tones) {
    let icons = app.icons;
    if !app.state.filter().is_empty() {
        if placeholder(
            frame,
            &icons,
            tones,
            ids::Search,
            "No matching files",
            "",
            Some("Clear filter"),
        ) {
            app.clear_filter(frame);
        }
    } else if app.state.is_trash_location(app.state.cwd()) {
        placeholder(frame, &icons, tones, ids::Trash, "Trash is empty", "", None);
    } else if !app.state.entries().is_empty() {
        placeholder(
            frame,
            &icons,
            tones,
            ids::Search,
            "No matching files",
            "Check the file type filter",
            None,
        );
    } else if placeholder(
        frame,
        &icons,
        tones,
        ids::Folder,
        "This folder is empty",
        "",
        Some("New folder"),
    ) && let Some(name) = app.state.create_folder()
    {
        app.begin_rename(name);
    }
}

fn placeholder(
    frame: &mut Frame,
    icons: &IconSet,
    tones: &Tones,
    icon: AssetId,
    headline: &str,
    detail: &str,
    action: Option<&str>,
) -> bool {
    frame
        .column()
        .flex(1.0)
        .gap(10.0)
        .padding(Insets::all(8.0))
        .align(Align::Center)
        .cross(Align::Center)
        .show(|frame| {
            frame
                .column()
                .width(64.0)
                .height(64.0)
                .align(Align::Center)
                .cross(Align::Center)
                .bg(tones.card)
                .corner_radii(CornerRadii::uniform(16.0))
                .show(|frame| icons.icon(frame, icon, 34.0));
            frame.heading(headline, 3);
            if !detail.is_empty() {
                theme::label_colored_sized_ellipsis(frame, detail, 13.0, tones.muted);
            }
            action.is_some_and(|label| frame.action(label).height(32.0).show().clicked)
        })
        .1
}

#[cfg(test)]
mod tests {
    use crate::test_support::{fixture, frame};

    #[test]
    fn all_three_view_modes_build_headless() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1280.0, 760.0), 1.0 / 60.0);
        for mode in [
            arca_engine::ViewMode::Grid,
            arca_engine::ViewMode::List,
            arca_engine::ViewMode::Miller,
        ] {
            app.state.set_view_mode(mode);
            for _ in 0..2 {
                frame(&mut app, &mut ui, &input);
            }
        }
    }

    #[test]
    fn scroll_viewports_reach_the_status_bar_without_a_fixed_bottom_gap() {
        use crate::layout::{BAR, STATUS_BAR};
        use arca_engine::ViewMode;
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().unwrap();
        let input = optics_ui::Input::new((1040., 700.), 1. / 60.);
        for (mode, id) in [
            (ViewMode::Grid, "grid-files"),
            (ViewMode::List, "list-files"),
        ] {
            app.state.set_view_mode(mode);
            for _ in 0..3 {
                frame(&mut app, &mut ui, &input);
            }
            let viewport = ui
                .snapshot()
                .unwrap()
                .accessibility_nodes()
                .into_iter()
                .find(|node| {
                    node.role == optics_ui::A11yRole::ScrollArea
                        && node.bounds.x >= app.pane_start()
                })
                .expect(id)
                .bounds;
            if mode == ViewMode::Grid {
                assert_eq!(viewport.y, BAR);
            }
            assert_eq!(viewport.y + viewport.h, 700. - STATUS_BAR, "{id}");
        }
    }

    #[test]
    fn compact_window_builds_every_view() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((720.0, 520.0), 1.0 / 60.0);
        for mode in [
            arca_engine::ViewMode::Grid,
            arca_engine::ViewMode::List,
            arca_engine::ViewMode::Miller,
        ] {
            app.state.set_view_mode(mode);
            frame(&mut app, &mut ui, &input);
        }
    }

    // The 1 MiB frame-arena invariant for multi-thousand-entry directories now
    // lives in the root integration suite (`tests/integration/virtualization.rs`),
    // where it is named by CI as an architectural invariant and exercises the
    // public `UiApp` surface instead of this module's private helpers.

    #[test]
    fn light_and_dark_mode_renders_all_views_and_icons() {
        let (dir, mut app) = fixture();
        std::fs::write(dir.join("photo.png"), b"fake png").unwrap();
        std::fs::write(dir.join("song.mp3"), b"fake mp3").unwrap();
        std::fs::write(dir.join("clip.mp4"), b"fake mp4").unwrap();
        std::fs::write(dir.join("archive.zip"), b"fake zip").unwrap();
        std::fs::write(dir.join("main.rs"), b"fn main() {}").unwrap();
        std::fs::write(dir.join("build.sh"), b"#!/bin/sh\n").unwrap();
        app.state.navigate(dir.to_str().unwrap());

        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);

        for theme in [arca_engine::ThemeMode::Light, arca_engine::ThemeMode::Dark] {
            app.state.set_theme(theme);
            for view_mode in [
                arca_engine::ViewMode::Grid,
                arca_engine::ViewMode::List,
                arca_engine::ViewMode::Miller,
            ] {
                app.state.set_view_mode(view_mode);
                frame(&mut app, &mut ui, &input);
            }
        }
    }

    #[test]
    fn inline_rename_submit_on_return() {
        let (dir, mut app) = fixture();
        let file_path = dir.join("test_file.txt");
        std::fs::write(&file_path, "hello").unwrap();
        app.state.navigate(dir.to_str().unwrap());

        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        frame(&mut app, &mut ui, &input);

        // Start rename
        app.begin_rename("test_file.txt".to_string());
        assert_eq!(app.renaming.as_deref(), Some("test_file.txt"));
        app.rename.set("renamed_file.txt");

        // First frame with rename textfield active
        frame(&mut app, &mut ui, &input);

        // Press Return to submit rename
        let mut enter_input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        enter_input.push_key(optics_ui::key::RETURN, true, false);
        frame(&mut app, &mut ui, &enter_input);

        assert!(app.renaming.is_none());
        assert!(dir.join("renamed_file.txt").exists());
        assert!(!dir.join("test_file.txt").exists());
    }

    #[test]
    fn inline_rename_preselects_stem_so_backspace_removes_stem_only() {
        let (dir, mut app) = fixture();
        let file_path = dir.join("report.pdf");
        std::fs::write(&file_path, "pdf data").unwrap();
        app.state.refresh();

        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        frame(&mut app, &mut ui, &input);

        // Initiate rename: "report.pdf", stem is "report" (len 6)
        app.begin_rename("report.pdf".to_string());
        assert_eq!(app.renaming.as_deref(), Some("report.pdf"));

        // Frame 1: rename textfield is activated and pre-selects the stem (0..6)
        frame(&mut app, &mut ui, &input);

        // Frame 2: Backspace with selection active deletes "report", leaving ".pdf"
        let mut bs_input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        bs_input.push_key(optics_ui::key::BACKSPACE, true, false);
        frame(&mut app, &mut ui, &bs_input);

        assert_eq!(app.rename.as_str(), ".pdf");
    }
}
