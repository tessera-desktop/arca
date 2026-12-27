//! Responsive directory columns and cursor preview.
use super::*;

use optics_ui::patterns::{SplitOpts, split_handle};

const THREE_COLUMNS: f32 = 676.;
const TWO_COLUMNS: f32 = 448.;
const MIN_PARENT: f32 = 144.;
const MIN_ACTIVE: f32 = 200.;
const MIN_PREVIEW: f32 = 192.;
const INSET: f32 = 8.;
const ROW: f32 = 30.0;
const MILLER_ROW_PITCH: f32 = ROW + layout::ROW_GAP;

/// One horizontal slot of the Miller layout, left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MillerSlot {
    Parent,
    Active,
    Preview,
}

fn miller_slots(available: f32, has_parent: bool) -> &'static [MillerSlot] {
    if has_parent && available >= THREE_COLUMNS {
        &[MillerSlot::Parent, MillerSlot::Active, MillerSlot::Preview]
    } else if available >= TWO_COLUMNS {
        &[MillerSlot::Active, MillerSlot::Preview]
    } else {
        &[MillerSlot::Active]
    }
}

/// Remember explicit outer widths even when a narrow window hides a pane.
/// The centre absorbs window resizes. Preview changes never move a divider.
#[derive(Default)]
pub(crate) struct ColumnWidths {
    parent: Option<f32>,
    preview: Option<f32>,
    parent_fit: f32,
    active_fit: f32,
    pub(crate) split_focused: bool,
}

impl ColumnWidths {
    fn resolve(&self, available: f32, count: usize) -> [f32; 3] {
        if count == 1 {
            return [0., available, 0.];
        }
        let parent = if count == 3 {
            self.parent
                .unwrap_or_else(|| self.parent_fit.min((available * 0.30).floor()))
                .clamp(MIN_PARENT, available - MIN_ACTIVE - MIN_PREVIEW)
        } else {
            0.
        };
        let rest = available - parent;
        let preview = self
            .preview
            .unwrap_or_else(|| {
                let half = (rest * 0.5).floor();
                half.min(rest - self.active_fit.min(rest * 0.60).ceil())
            })
            .clamp(MIN_PREVIEW, rest - MIN_ACTIVE);
        [parent, rest - preview, preview]
    }
}

// Bound shaping cost even for very large folders. Include icon, chevron,
// scroll gutter and row insets. Only measure on directory changes.
fn fit_names(f: &Frame, entries: &[Entry]) -> f32 {
    let size = f.theme().font_size();
    entries
        .iter()
        .take(24)
        .map(|e| f.measure_text(&e.name, size).width.ceil() + 76.)
        .fold(0., f32::max)
}

fn divider(f: &mut Frame, width: &mut f32, min: f32, max: f32) -> bool {
    // An unstyled split has a resize cursor and keyboard focus feedback,
    // but no resting stroke.
    split_handle(
        f,
        "column-divider",
        width,
        &SplitOpts {
            min_size: min,
            max_size: max.max(min + 0.01),
            handle_width: 1.,
            hit_expand: 4.,
            ..Default::default()
        },
    )
}

pub(super) fn build_miller(app: &mut UiApp, frame: &mut Frame, tones: &Tones, visible: &Visible) {
    let available = app.miller_width();
    let slots = miller_slots(available, app.state.miller_columns().len() > 1);
    if slots.contains(&MillerSlot::Preview) {
        app.state.request_miller_preview(app.async_navigation);
        app.state.poll_miller_preview();
        if app.state.is_loading_miller_preview() {
            optics_app::Application::request_frame();
        }
    }

    let model = app.state.miller_columns();
    let Some(active) = model.last().map(|c| c.path.clone()) else {
        return;
    };
    let parent = model
        .len()
        .checked_sub(2)
        .map(|index| (model[index].path.clone(), model[index].selected));
    let column_height = app.viewport.1;
    let seed_scroll = app.miller_seeded_for.as_deref() != Some(active.as_str());
    if seed_scroll {
        app.reveal_selection = true;
        app.column_widths.parent_fit = fit_names(frame, miller_entries(app, MillerSlot::Parent));
        app.column_widths.active_fit = fit_names(frame, app.state.entries());
    }
    let [mut left, mut centre, mut right] = app.column_widths.resolve(available, slots.len());
    let preview_path = app.state.miller_preview().map(|p| p.key.path.clone());
    let seed_preview = app.miller_preview_seeded_for != preview_path;
    frame.row().flex(1.0).cross(Align::Stretch).show(|frame| {
        frame.for_each(
            slots.iter().copied(),
            |slot| *slot as u8,
            |frame, slot| {
                let (width, background) = match slot {
                    MillerSlot::Parent => (left, tones.column_parent),
                    MillerSlot::Active => (centre, tones.column_active),
                    MillerSlot::Preview => (right, tones.content),
                };
                frame
                    .column()
                    .width(width)
                    .bg(background)
                    .cross(Align::Stretch)
                    .show(|frame| match slot {
                        MillerSlot::Parent => {
                            let column = parent.as_ref().expect("not blank");
                            let scroll_id = "miller-list-parent";
                            miller_list(
                                app,
                                frame,
                                tones,
                                scroll_id,
                                &column.0,
                                MillerSlot::Parent,
                                None,
                                column.1,
                                column_height,
                            );
                            if seed_scroll {
                                seed_to_selection(frame, scroll_id, column.1);
                            }
                        }
                        MillerSlot::Active => {
                            if visible.len() == 0 {
                                empty_listing(app, frame, tones);
                                return;
                            }
                            if seed_scroll && app.state.selected().is_none() {
                                frame.scroll_to("miller-list-active", 0., 0.);
                            }
                            miller_list(
                                app,
                                frame,
                                tones,
                                "miller-list-active",
                                &active,
                                MillerSlot::Active,
                                Some(visible),
                                app.state.selected(),
                                column_height,
                            );
                        }
                        MillerSlot::Preview => {
                            if visible.len() == 0 {
                                return;
                            }
                            miller_preview_column(app, frame, tones, column_height, seed_preview);
                        }
                    });
                // The native handle updates the preceding pane in this layout
                // pass. Give its neighbour the exact remaining space.
                match slot {
                    MillerSlot::Parent => {
                        if divider(frame, &mut left, MIN_PARENT, available - right - MIN_ACTIVE) {
                            app.column_widths.parent = Some(left);
                            app.column_widths.preview = Some(right);
                            centre = available - left - right;
                        }
                    }
                    MillerSlot::Active if slots.len() > 1 => {
                        if divider(
                            frame,
                            &mut centre,
                            MIN_ACTIVE,
                            available - left - MIN_PREVIEW,
                        ) {
                            right = available - left - centre;
                            app.column_widths.preview = Some(right);
                        }
                    }
                    _ => return,
                }
                let response = frame.response();
                if response.focused && !response.pressed && !response.focus_visible {
                    crate::clear_focus(frame);
                }
                app.column_widths.split_focused |= response.focus_visible;
            },
        );
    });
    app.miller_seeded_for = Some(active);
    app.miller_preview_seeded_for = preview_path;
}

/// Scroll a non-active column so its highlighted row is in view.
fn seed_to_selection(frame: &mut Frame, scroll_id: &str, selected: Option<usize>) {
    if let Some(selected) = selected {
        let height = frame.node_bounds(scroll_id).map_or(0., |r| r.h);
        let offset = (selected as f32 * MILLER_ROW_PITCH
            - (height - MILLER_ROW_PITCH).max(0.) / 2.)
            .max(0.0);
        frame.scroll_to(scroll_id, 0.0, offset);
    }
}

/// Right-hand column: the listing of the directory under the cursor, or the
/// details of the file under it.
fn miller_preview_column(
    app: &mut UiApp,
    frame: &mut Frame,
    tones: &Tones,
    column_height: f32,
    seed: bool,
) {
    let Some(entry) = app.state.selected_entry().cloned() else {
        return;
    };
    if !entry.navigable {
        miller_file_details(app, frame, tones, &entry);
        return;
    }
    let path = arca_engine::entry::child_path(app.state.cwd(), &entry.name);
    let scroll_id = "miller-list-preview";
    let listing = app
        .state
        .miller_preview()
        .map(|preview| preview.listing.as_ref());
    match listing {
        None => miller_note(frame, tones, "Loading…"),
        Some(Err(error)) => miller_note(frame, tones, error),
        Some(Ok(entries)) if entries.is_empty() => miller_note(frame, tones, "Empty folder"),
        Some(Ok(_)) => {
            miller_list(
                app,
                frame,
                tones,
                scroll_id,
                &path,
                MillerSlot::Preview,
                None,
                None,
                column_height,
            );
            if seed {
                frame.scroll_to(scroll_id, 0.0, 0.0);
            }
        }
    }
}

fn miller_note(frame: &mut Frame, tones: &Tones, text: &str) {
    frame
        .row()
        .height(28.0)
        .padding(Insets::all(8.0))
        .cross(Align::Center)
        .show(|frame| theme::label_colored_sized(frame, text, 12.0, tones.muted));
}

/// File under the cursor: large artwork (thumbnail when available) and the
/// metadata the list view shows.
fn miller_file_details(app: &mut UiApp, frame: &mut Frame, tones: &Tones, entry: &Entry) {
    frame
        .column()
        .gap(10.0)
        .padding(Insets::all(12.0))
        .cross(Align::Center)
        .show(|frame| {
            frame.spacer(16.0);
            card_art(app, frame, entry, 128.0, ArtworkState::Normal);
            let font_size = frame.theme().font_size();
            frame.text(&entry.name).size(font_size).ellipsis().show();
            let kind = if entry.mime_type.is_empty() {
                "File"
            } else {
                entry.mime_type.as_str()
            };
            theme::label_colored_sized(frame, kind, 12.0, tones.muted);
            theme::label_colored_sized(frame, &format_size(entry.size), 12.0, tones.muted);
            theme::label_colored_sized(frame, &format_time(entry.mtime), 12.0, tones.muted);
        });
}

fn miller_entries(app: &UiApp, slot: MillerSlot) -> &[Entry] {
    match slot {
        MillerSlot::Active => app.state.entries(),
        MillerSlot::Parent => app
            .state
            .miller_columns()
            .first()
            .map(|c| c.entries.as_slice())
            .unwrap_or_default(),
        MillerSlot::Preview => app
            .state
            .miller_preview()
            .and_then(|p| p.listing.as_ref().ok())
            .map(|v| v.as_slice())
            .unwrap_or_default(),
    }
}

/// Virtualized rows of one Miller column. `visible` maps visible indices to
/// `entries` for the active column (filter-aware, right-clickable); other
/// columns list every entry.
#[expect(
    clippy::too_many_arguments,
    reason = "per-column render state threaded through one immediate-mode call"
)]
fn miller_list(
    app: &mut UiApp,
    frame: &mut Frame,
    tones: &Tones,
    scroll_id: &str,
    directory: &str,
    slot: MillerSlot,
    visible: Option<&Visible>,
    selected: Option<usize>,
    column_height: f32,
) {
    let fallback = (column_height / MILLER_ROW_PITCH).ceil() as usize + OVERSCAN_ROWS + 2;
    let geometry = if slot == MillerSlot::Active {
        active_geometry(app, frame, scroll_id, MILLER_ROW_PITCH, 1)
    } else {
        scroll_geometry(frame, scroll_id)
    };
    frame
        .scroll_area(scroll_id)
        .padding(INSET)
        .flex(1.0)
        .show(|frame| {
            frame.column().gap(2.0).cross(Align::Stretch).show(|frame| {
                let entries = miller_entries(app, slot);
                let entry_count = visible.map_or(entries.len(), Visible::len);
                let (first, last) = visible_rows(geometry, entry_count, MILLER_ROW_PITCH, fallback);
                frame.spacer(spacer_height(first, MILLER_ROW_PITCH, 2.0));
                // Snapshot only the viewport. A click may replace the entire directory.
                let rows: Vec<_> = (first..last)
                    .filter_map(|row| {
                        let index = visible.map_or(row, |v| v.entry(row));
                        entries.get(index).cloned().map(|entry| (row, entry))
                    })
                    .collect();
                for (row, entry) in rows {
                    miller_row(
                        app,
                        frame,
                        tones,
                        directory,
                        &entry,
                        visible.map(|_| row),
                        selected == Some(row),
                    );
                }
                frame.spacer(spacer_height(entry_count - last, MILLER_ROW_PITCH, 2.0));
            });
        });
}

fn miller_row(
    app: &mut UiApp,
    frame: &mut Frame,
    tones: &Tones,
    directory: &str,
    entry: &Entry,
    visible_index: Option<usize>,
    selected: bool,
) {
    let icons = app.icons;
    let item = visible_index.map(|i| FileItem::new(app, frame, entry, i));
    let miller_id = format!("miller-{directory}/{}", entry.name);
    if item.is_some() && app.renaming.as_deref() == Some(&entry.name) {
        frame.push_id(&entry.name);
        frame.row().height(ROW).cross(Align::Center).show(|f| {
            item::rename(app, f, "miller-rename", None);
        });
        frame.pop_id();
        return;
    }
    let options = item
        .as_ref()
        .map(|i| i.row_appearance(app, frame, tones))
        .unwrap_or_else(|| LayoutOpts {
            style: optics_ui::Style::new().with_bg_hover(tones.row_hover),
            bg: if selected {
                tones.nav_group
            } else {
                Color::TRANSPARENT
            },
            ..Default::default()
        });
    let row_id = item.as_ref().map_or(miller_id.as_str(), |i| &i.id);
    let over_arrow = |r: &optics_ui::Rect| {
        app.cursor_pos.0 >= r.x + r.w - ROW && crate::app::rect_contains(r, app.cursor_pos)
    };
    let arrow_hovered = entry.navigable
        && app.mods == 0
        && frame.node_bounds(row_id).as_ref().is_some_and(over_arrow);
    let opacity = frame.opacity();
    if item.as_ref().is_some_and(|i| i.dragged) {
        frame.set_opacity(opacity * 0.35);
    }
    let (response, ()) = frame
        .row()
        .id_label(row_id, &entry.name)
        .with_opts(&options)
        .height(ROW)
        .gap(7.0)
        .padding(Insets::xy(INSET, 4.0))
        .cross(Align::Center)
        .corner_radii(CornerRadii::uniform(6.0))
        .show(|frame| {
            let draw = |f: &mut Frame| icons.icon(f, entry_icon(entry), 17.0);
            if let Some(item) = &item {
                item.artwork(frame, |f| app.preview.artwork(f, &item.path, 17., draw));
            } else {
                draw(frame);
            }
            let font_size = frame.theme().font_size();
            frame
                .text(&entry.name)
                .flex(1.0)
                .size(font_size)
                .ellipsis()
                .show();
            if entry.navigable {
                let ink = if arrow_hovered {
                    frame.theme().accent()
                } else {
                    tones.muted
                };
                frame.push_style(optics_ui::Style::new().with_fg(ink));
                icons.icon(frame, ids::ChevronRight, 13.0);
                frame.pop_style();
            }
        });
    frame.set_opacity(opacity);
    let enter = entry.navigable && app.mods == 0 && over_arrow(&response.rect);
    if let Some(item) = item {
        // Keep the entire row available for drag, context and range gestures.
        if response.clicked && enter {
            app.last_click = None;
            app.open_child(&entry.name);
        } else {
            item.finish(app, frame, entry, response);
        }
        return;
    }
    if response.clicked {
        app.miller_clicked(directory, &entry.name, enter);
    }
    suppress_item_pointer_cursor(frame, response.hovered);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{fixture, frame};
    #[test]
    fn miller_keeps_the_active_directory_in_the_centre() {
        // Wide: parent | active | preview.
        let wide = miller_slots(1200.0, true);
        assert_eq!(
            wide,
            [MillerSlot::Parent, MillerSlot::Active, MillerSlot::Preview]
        );
        assert_eq!(wide[wide.len() / 2], MillerSlot::Active);
        let threshold = 676.;
        assert_eq!(miller_slots(threshold, true).len(), 3);
        assert_eq!(
            miller_slots(threshold - 1.0, true),
            [MillerSlot::Active, MillerSlot::Preview]
        );
        assert_eq!(miller_slots(1200., false), miller_slots(448., true));
        assert_eq!(miller_slots(447., true), [MillerSlot::Active]);
    }

    #[test]
    fn click_previews_double_click_enters_and_left_reveals_the_branch() {
        use crate::test_support::{click, directory_rect, press, settle_for};
        let (dir, mut app) = fixture();
        app.state.set_view_mode(ViewMode::Miller);
        let mut ui = optics_ui::Ui::headless().unwrap();
        settle_for(&mut app, &mut ui, 3);
        let r = directory_rect(&app, "sub");
        let point = (r.x + 48., r.y + r.h / 2.);
        click(&mut app, &mut ui, (1040., 700.), point);
        assert_eq!(app.state.cwd(), dir.str());
        assert_eq!(app.state.selected_entry().unwrap().name, "sub");
        settle_for(&mut app, &mut ui, 2);
        assert!(app.state.miller_preview().is_some());
        click(&mut app, &mut ui, (1040., 700.), point);
        assert!(app.state.cwd().ends_with("/sub"));
        settle_for(&mut app, &mut ui, 3);
        let nodes = ui.snapshot().unwrap().accessibility_nodes();
        for name in ["New folder", "a.txt"] {
            assert!(
                nodes.iter().any(|n| n.name.as_deref() == Some(name)),
                "{name}"
            );
        }
        press(&mut app, &mut ui, optics_ui::key::LEFT, 0);
        assert_eq!(app.state.cwd(), dir.str());
        assert_eq!(app.state.selected_entry().unwrap().name, "sub");
    }

    #[test]
    fn clicking_a_side_column_centres_its_listing_and_previews_the_row() {
        use crate::test_support::{click, directory_rect, settle_for};
        let (dir, mut app) = fixture();
        std::fs::create_dir(dir.path().join("sub/nested")).unwrap();
        app.state.set_view_mode(ViewMode::Miller);
        app.state.navigate("sub");
        let mut ui = optics_ui::Ui::headless().unwrap();
        let size = (1040., 700.);
        for (name, expected) in [
            ("sub", dir.str().to_string()),
            ("nested", format!("{}/sub", dir.str())),
        ] {
            settle_for(&mut app, &mut ui, 3);
            let r = ui
                .snapshot()
                .unwrap()
                .accessibility_nodes()
                .into_iter()
                .find(|node| {
                    node.name.as_deref() == Some(name)
                        && node.bounds.y >= layout::BAR
                        && node.bounds.h >= 25.
                })
                .expect("side row")
                .bounds;
            click(&mut app, &mut ui, size, (r.x + 36., r.y + r.h / 2.));
            settle_for(&mut app, &mut ui, 3);
            assert_eq!(app.state.cwd(), expected);
            assert_eq!(app.state.selected_entry_names(), [name]);
            let active = directory_rect(&app, name);
            assert!(if name == "sub" {
                active.x > r.x
            } else {
                active.x < r.x
            });
        }
    }

    #[test]
    fn chevron_enters_directly_and_medium_width_retains_preview() {
        use crate::test_support::{click, directory_rect};
        let (_dir, mut app) = fixture();
        app.state.set_view_mode(ViewMode::Miller);
        let mut ui = optics_ui::Ui::headless().unwrap();
        let size = (800., 480.);
        let input = optics_ui::Input::new(size, 1. / 60.);
        app.state.select_visible(0);
        for _ in 0..3 {
            frame(&mut app, &mut ui, &input);
        }
        assert!(
            ui.snapshot()
                .unwrap()
                .accessibility_nodes()
                .iter()
                .any(|n| n.name.as_deref() == Some("Empty folder"))
        );
        app.state.clear_selection();
        let r = directory_rect(&app, "sub");
        click(&mut app, &mut ui, size, (r.x + r.w - 12., r.y + r.h / 2.));
        assert!(app.state.cwd().ends_with("/sub"));
    }

    #[test]
    fn idle_columns_have_no_header_or_preview_controls() {
        use crate::test_support::{directory_rect, settle_for};
        let (dir, mut app) = fixture();
        app.state.set_view_mode(ViewMode::Miller);
        let mut ui = optics_ui::Ui::headless().unwrap();
        settle_for(&mut app, &mut ui, 3);
        let r = directory_rect(&app, "sub");
        assert!(r.y < layout::BAR + INSET + layout::ROW_GAP + 0.1, "{r:?}");
        let nodes = ui.snapshot().unwrap().accessibility_nodes();
        for node in nodes.iter().filter(|n| n.bounds.y > layout::BAR) {
            let name = node.name.as_deref().unwrap_or_default();
            assert!(!matches!(
                name,
                "Filter folder" | "Select an item to preview"
            ));
            assert_ne!(name, dir.str());
        }
    }

    #[test]
    fn listing_insets_are_symmetric_at_both_window_edges_and_between_panes() {
        let (dir, mut app) = fixture();
        std::fs::create_dir(dir.join("sub/leaf")).unwrap();
        for i in 0..40 {
            std::fs::write(dir.join(format!("file-{i}")), b"x").unwrap();
        }
        app.state.refresh();
        app.state.set_view_mode(ViewMode::Miller);
        app.state.select_visible(0);
        let mut ui = optics_ui::Ui::headless().unwrap();
        for width in [1040., 800., 400.] {
            let input = optics_ui::Input::new((width, 650.), 1. / 60.);
            for _ in 0..3 {
                frame(&mut app, &mut ui, &input);
            }
            let nodes = ui.snapshot().unwrap().accessibility_nodes();
            let mut edges = vec![0., width];
            edges.extend(
                nodes
                    .iter()
                    .filter(|n| n.name.as_deref() == Some("Resize"))
                    .map(|n| n.bounds.x + n.bounds.w * 0.5),
            );
            edges.sort_by(f32::total_cmp);
            for name in ["sub", "leaf", dir.file_name().unwrap().to_str().unwrap()] {
                let Some(row) = nodes
                    .iter()
                    .find(|n| n.name.as_deref() == Some(name) && n.bounds.h == ROW)
                else {
                    assert!(name != "sub" && width < 1040.);
                    continue;
                };
                let r = row.bounds;
                let pair = edges.windows(2).find(|e| e[0] < r.x && e[1] > r.x).unwrap();
                assert!((r.x - pair[0] - INSET).abs() < 0.1, "{r:?} {edges:?}");
                assert!((pair[1] - r.x - r.w - INSET).abs() < 0.1, "{r:?} {edges:?}");
            }
        }
    }

    #[test]
    fn dividers_resize_adjacent_columns_without_moving_selection() {
        use crate::test_support::{press, settle_for};
        use optics_ui::{Input, MouseButton::Left};
        let (dir, mut app) = fixture();
        app.state.set_view_mode(ViewMode::Miller);
        app.state.select_visible(0);
        let mut ui = optics_ui::Ui::headless().unwrap();
        settle_for(&mut app, &mut ui, 3);
        let positions = |ui: &mut optics_ui::Ui| {
            let mut xs: Vec<_> = ui
                .snapshot()
                .unwrap()
                .accessibility_nodes()
                .into_iter()
                .filter(|n| n.name.as_deref() == Some("Resize") && n.bounds.x > 200.)
                .map(|n| n.bounds.x + n.bounds.w / 2.)
                .collect();
            xs.sort_by(f32::total_cmp);
            xs
        };
        let mut expected = positions(&mut ui);
        assert_eq!(expected.len(), 2);
        for (i, dx) in [(0, 28.), (1, 22.)] {
            let x = expected[i];
            for (delta, down, start) in [(0., true, true), (dx, true, false), (dx, false, false)] {
                let mut input = Input::new((1040., 700.), 1. / 60.);
                input.set_cursor(x + delta, 68.);
                input.set_mouse_down(Left, down);
                input.set_mouse_pressed(Left, start);
                input.set_mouse_released(Left, !down);
                frame(&mut app, &mut ui, &input);
            }
            settle_for(&mut app, &mut ui, 2);
            expected[i] += dx;
            assert_eq!(positions(&mut ui), expected);
            assert_eq!(app.state.cwd(), dir.str());
            assert_eq!(app.state.selected_entry_names(), ["sub"]);
        }
        for w in [800., 400., 1040.] {
            let input = Input::new((w, 600.), 1. / 60.);
            for _ in 0..3 {
                frame(&mut app, &mut ui, &input);
            }
            assert!(ui.stats().overflow.is_empty());
        }
        assert_eq!(positions(&mut ui), expected);
        press(&mut app, &mut ui, optics_ui::key::RIGHT, 0);
        assert!(app.state.cwd().ends_with("/sub"));
    }

    #[test]
    fn auto_widths_respect_content_and_preserve_room_for_preview() {
        let mut widths = ColumnWidths::default();
        assert_eq!(widths.resolve(800., 3), [144., 328., 328.]);
        widths.parent_fit = 800.;
        widths.active_fit = 900.;
        assert_eq!(widths.resolve(800., 3), [240., 336., 224.]);
        widths.preview = Some(500.);
        widths.parent = Some(390.);
        assert_eq!(widths.resolve(676., 3), [284., 200., 192.]);
        assert_eq!(widths.resolve(448., 2), [0., 200., 248.]);
        assert_eq!(widths.resolve(360., 1), [0., 360., 0.]);
        assert_eq!(widths.resolve(1200., 3), [390., 310., 500.]);
    }

    #[test]
    fn keyboard_range_and_escape_follow_the_filtered_listing() {
        use crate::test_support::{press, settle_for};
        use optics_ui::{key, mods};
        let (_dir, mut app) = fixture();
        app.state.set_view_mode(ViewMode::Miller);
        let mut ui = optics_ui::Ui::headless().unwrap();
        settle_for(&mut app, &mut ui, 3);
        press(&mut app, &mut ui, key::END, 0);
        assert_eq!(app.state.selected_entry_names(), ["a.txt"]);
        press(&mut app, &mut ui, key::HOME, mods::SHIFT);
        assert_eq!(app.state.selected_count(), 2);
        press(&mut app, &mut ui, key::ESCAPE, 0);
        assert_eq!(app.state.selected_count(), 0);
        app.state.set_filter("sub".into());
        press(&mut app, &mut ui, key::END, 0);
        assert_eq!(app.state.selected_entry_names(), ["sub"]);
    }

    #[test]
    fn miller_preview_column_follows_the_cursor() {
        let (_dir, mut app) = fixture();
        std::fs::write(app.state.cwd().to_string() + "/sub/inner.txt", b"x").unwrap();
        app.state.set_view_mode(arca_engine::ViewMode::Miller);
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1280.0, 760.0), 1.0 / 60.0);
        let select = |app: &mut UiApp, name: &str| {
            let visible = app.state.visible();
            let row = visible
                .iter()
                .position(|&i| app.state.entries()[i].name == name)
                .expect("entry is visible");
            app.state.select_visible(row);
        };

        // Directory under the cursor: its listing is the preview.
        select(&mut app, "sub");
        frame(&mut app, &mut ui, &input);
        let preview = app
            .state
            .miller_preview()
            .expect("preview loaded during build");
        let names: Vec<_> = preview
            .listing
            .as_ref()
            .unwrap()
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(names, ["inner.txt"]);

        // File under the cursor: details instead of a listing; still builds.
        select(&mut app, "a.txt");
        frame(&mut app, &mut ui, &input);
        assert!(app.state.miller_preview().is_none());

        // At the filesystem root the parent slot is omitted but the build holds.
        app.state.navigate("/");
        frame(&mut app, &mut ui, &input);
    }
}
