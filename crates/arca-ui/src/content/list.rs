//! Virtual list and its fixed, sortable header.
use super::*;

pub(super) const TOP_PAD: f32 = 4.0;
const HEADER_HEIGHT: f32 = 24.0;
pub(super) const COLUMN_GAP: f32 = 16.0;

// Test-only record of the last `build_list` virtualized window, so a test can
// assert scrolling advances `(first, last)` instead of freezing on the
// first-frame fallback.
#[cfg(test)]
thread_local! {
    static LIST_WINDOW: std::cell::Cell<Option<(usize, usize)>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn record_list_window(window: (usize, usize)) {
    LIST_WINDOW.with(|slot| slot.set(Some(window)));
}

#[cfg(test)]
fn last_list_window() -> Option<(usize, usize)> {
    LIST_WINDOW.with(std::cell::Cell::get)
}

pub(super) fn build_list(app: &mut UiApp, frame: &mut Frame, tones: &Tones, visible: &Visible) {
    let geometry = active_geometry(app, frame, "list-files", LIST_ROW_PITCH, 1);
    build_list_header(
        app,
        frame,
        tones,
        header_trailing_inset(app, frame, geometry, visible.len()),
    );
    let fallback = (app.viewport.1 / LIST_ROW_PITCH).ceil() as usize + OVERSCAN_ROWS + 2;
    frame
        .scroll_area("list-files")
        .flex(1.0)
        .padding(2.0)
        .show(|frame| {
            frame.column().gap(2.0).cross(Align::Stretch).show(|frame| {
                let (first, last) = visible_rows(geometry, visible.len(), LIST_ROW_PITCH, fallback);
                #[cfg(test)]
                record_list_window((first, last));
                frame.spacer(spacer_height(first, LIST_ROW_PITCH, 2.0));
                for visible_index in first..last {
                    let entry_index = visible.entry(visible_index);
                    build_list_row(app, frame, tones, entry_index, visible_index);
                }
                frame.spacer(spacer_height(visible.len() - last, LIST_ROW_PITCH, 2.0));
            });
        });
}

/// Trailing inset the header needs so its right-hand columns line up with
/// the scrolled rows: the scroll area pads content by 2 px, and when rows
/// overflow the layout pass reserves `max(pad_right, scrollbar_reserve)`.
fn header_trailing_inset(
    app: &UiApp,
    frame: &Frame,
    geometry: Option<(f32, f32)>,
    rows: usize,
) -> f32 {
    const SCROLL_PAD: f32 = 2.0;
    let chrome_h = app.header_height() + layout::BAR + layout::STATUS_BAR;
    let scroll_h = geometry
        .map(|(_, h)| h)
        .unwrap_or_else(|| (app.viewport.1 - chrome_h - TOP_PAD - HEADER_HEIGHT).max(0.0));
    let viewport_inner_h = (scroll_h - SCROLL_PAD * 2.0).max(0.0);
    let rows_h = if rows == 0 {
        0.0
    } else {
        rows as f32 * LIST_ROW_PITCH - 2.0
    };
    let theme = frame.theme();
    if rows_h > viewport_inner_h + 0.5 && !theme.scrollbar_auto_hide() {
        let reserve =
            theme.scrollbar_width() + theme.scrollbar_edge_inset() + theme.scrollbar_content_gap();
        reserve.max(SCROLL_PAD)
    } else {
        SCROLL_PAD
    }
}

fn build_list_header(app: &mut UiApp, frame: &mut Frame, tones: &Tones, trailing: f32) {
    frame
        .row()
        .height(HEADER_HEIGHT)
        // No container gap: every separation is an explicit spacer so the
        // scroll-geometry insets (2 px scroll pad, scrollbar gutter) land
        // exactly instead of being shifted by inter-child gaps.
        .gap(0.0)
        .padding(Insets::xy(7.0, 0.0))
        .cross(Align::Center)
        .show(|frame| {
            frame.spacer(2.0 + 19.0 + COLUMN_GAP); // scroll padding, glyph and gap
            sort_cell(app, frame, tones, SortKey::Name, "Name", 0.0, true);
            for (key, label, width) in columns(app) {
                frame.spacer(COLUMN_GAP);
                // The engine sorts by file size and mtime. Neither key
                // represents the original path or deletion timestamp.
                if app.state.is_showing_trash() {
                    metadata_label(frame, tones, label, width, key == SortKey::Size);
                } else {
                    sort_cell(app, frame, tones, key, label, width, false);
                }
            }
            frame.spacer(trailing);
        });
}

fn columns(app: &UiApp) -> impl Iterator<Item = (SortKey, &'static str, f32)> + use<> {
    let width = app.content_width();
    let sort = app.state.sort_key;
    let trash = app.state.is_showing_trash();
    [
        (SortKey::Size, if trash { "Origin" } else { "Size" }, 86.0),
        (
            SortKey::Mtime,
            if trash { "Deleted" } else { "Modified" },
            124.0,
        ),
    ]
    .into_iter()
    .filter(move |(key, _, _)| {
        width >= 500.0
            || *key == sort
            || (width >= 360.0 && *key == SortKey::Size && sort != SortKey::Mtime)
    })
}

fn build_list_row(
    app: &mut UiApp,
    frame: &mut Frame,
    tones: &Tones,
    entry_index: usize,
    visible_index: usize,
) {
    let icons = app.icons;
    // See build_grid_card: indices from the cloned `visible` list may be
    // stale after a mid-build navigation.
    let Some(entry) = app.state.entries().get(entry_index).cloned() else {
        return;
    };
    let item = FileItem::new(app, frame, &entry, visible_index);
    let options = LayoutOpts {
        height: layout::ROW,
        gap: COLUMN_GAP,
        padding: Insets::xy(7.0, 4.0),
        cross: Align::Center,
        ..item.row_appearance(app, frame, tones)
    };
    let prev_opacity = frame.opacity();
    if item.dragged {
        frame.set_opacity(0.35);
    }

    if app.renaming.as_deref() == Some(entry.name.as_str()) {
        frame.push_id(&entry.name);
        frame.row().with_opts(&options).show(|frame| {
            item.artwork(frame, |f| row_icon(f, &icons, &entry));
            item::rename(app, frame, "list-rename", None);
            metadata(app, frame, tones, &entry);
        });
        frame.pop_id();
        if item.dragged {
            frame.set_opacity(prev_opacity);
        }
        return;
    }

    let (response, ()) = frame
        .row()
        .id_label(&item.id, &entry.name)
        .with_opts(&options)
        .show(|frame| {
            item.artwork(frame, |f| {
                app.preview
                    .artwork(f, &item.path, 19., |f| row_icon(f, &icons, &entry))
            });
            let font_size = frame.theme().font_size();
            frame
                .text(&entry.name)
                .flex(1.0)
                .size(font_size)
                .ellipsis()
                .show();
            metadata(app, frame, tones, &entry);
        });
    if item.dragged {
        frame.set_opacity(prev_opacity);
    }
    item.finish(app, frame, &entry, response);
}

pub(super) fn metadata(app: &UiApp, frame: &mut Frame, tones: &Tones, entry: &Entry) {
    // A Trash listing is a view over `.trashinfo` records: the on-disk size
    // and mtime describe the trash copy, while what the user needs is where
    // the item came from and when it was deleted.
    let (size, modified) = match app.state.trash_record(&entry.name) {
        Some(item) => (
            item.original_path
                .parent()
                .map(|parent| parent.to_string_lossy().into_owned())
                .unwrap_or_default(),
            item.deletion_date.clone(),
        ),
        None if app.state.is_showing_trash() => ("—".into(), "—".into()),
        None => (
            if entry.file_type == FileType::Directory {
                "—".into()
            } else {
                format_size(entry.size)
            },
            format_time(entry.mtime),
        ),
    };
    for (key, _, width) in columns(app) {
        let size_column = key == SortKey::Size;
        metadata_label(
            frame,
            tones,
            if size_column { &size } else { &modified },
            width,
            size_column,
        );
    }
}

fn row_icon(frame: &mut Frame, icons: &IconSet, entry: &Entry) {
    icons.icon(frame, entry_icon(entry), 19.0);
}

fn metadata_label(frame: &mut Frame, tones: &Tones, text: &str, width: f32, right: bool) {
    frame
        .text(text)
        .width(width)
        .height(18.0)
        .ellipsis()
        .align(if right { Align::End } else { Align::Start })
        .size(12.0)
        .color(tones.muted)
        .show();
}

/// Keep the whole column clickable, with feedback confined to the label.
fn sort_cell(
    app: &mut UiApp,
    frame: &mut Frame,
    tones: &Tones,
    key: SortKey,
    label: &str,
    width: f32,
    grow: bool,
) {
    let icons = app.icons;
    let active = app.state.sort_key == key;
    let ascending = app.state.sort_ascending;
    let sort_id = format!("sort-{label}");
    let motion = frame.motion(&sort_id);
    let mut row = frame
        .row()
        .id_label(&sort_id, label)
        .width(width)
        .height(HEADER_HEIGHT)
        .gap(4.0)
        .cross(Align::Center)
        .style(
            optics_ui::Style::new()
                .with_bg_hover(Color::TRANSPARENT)
                .with_bg_pressed(Color::TRANSPARENT),
        );
    if key == SortKey::Size {
        row = row.align(Align::End);
    }
    if grow {
        row = row.flex(1.0);
    }
    let (response, ()) = row.show(|frame| {
        let theme = frame.theme();
        let base = if active { theme.fg() } else { tones.muted };
        let highlight = theme.fg().lerp(theme.accent(), 0.45);
        let fg = base
            .lerp(highlight, motion.hover_t)
            .lerp(theme.accent(), motion.active_t);
        let icon = if ascending {
            ids::ChevronUp
        } else {
            ids::ChevronDown
        };
        // Place the arrow on the inside edge so sorting never shifts the label.
        if active && key == SortKey::Size {
            icons.icon(frame, icon, 12.0);
        }
        theme::label_colored_sized(frame, label, 12.0, fg);
        if active && key != SortKey::Size {
            icons.icon(frame, icon, 12.0);
        }
    });
    suppress_item_pointer_cursor(frame, response.hovered);
    if response.clicked {
        app.state.toggle_sort(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{fixture, frame};
    /// The virtualized list window must follow the scroll offset. The offset
    /// and viewport are only resolvable from the scroll's parent scope; when
    /// they were queried inside the scroll closure the lookup always failed,
    /// pinning the window to the first frame's fallback so scrolling a long
    /// directory showed blank rows.
    #[test]
    fn scrolling_advances_the_virtualized_list_window() {
        let (dir, mut app) = fixture();
        for i in 0..200 {
            std::fs::write(dir.join(format!("file-{i:04}.txt")), b"x").unwrap();
        }
        app.state.refresh();
        app.state.set_view_mode(ViewMode::List);

        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..3 {
            ui.frame(&settle, |f| app.build(f, &settle));
            if let Ok(snap) = ui.snapshot() {
                let _ = ui.activate(&snap);
            }
        }
        let before = last_list_window().expect("list window recorded");
        assert_eq!(before.0, 0, "unscrolled list starts at the top");

        // Wheel down over the list area; optics-ui scrolls with negative scroll_y.
        let mut wheel = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        wheel.set_cursor(600.0, 420.0);
        wheel.set_scroll(0.0, -2.0);
        for _ in 0..4 {
            ui.frame(&wheel, |f| app.build(f, &wheel));
            if let Ok(snap) = ui.snapshot() {
                let _ = ui.activate(&snap);
            }
        }
        let after = last_list_window().expect("list window recorded");
        assert!(
            after.0 > before.0,
            "scroll must advance the window: {before:?} -> {after:?}"
        );
    }

    #[test]
    fn keyboard_navigation_reveals_the_selected_row_without_pinning_it() {
        let (dir, mut app) = fixture();
        for i in 0..100 {
            std::fs::write(dir.join(format!("{i}.txt")), b"").unwrap();
        }
        app.state.refresh();
        app.state.override_view_mode(ViewMode::List);
        let mut ui = optics_ui::Ui::headless().unwrap();
        let input = optics_ui::Input::new((640.0, 480.0), 1.0 / 60.0);
        for _ in 0..3 {
            frame(&mut app, &mut ui, &input);
        }
        app.state.select_visible(80);
        let mut down = optics_ui::Input::new((640.0, 480.0), 1.0 / 60.0);
        down.push_key(optics_ui::key::DOWN, true, false);
        frame(&mut app, &mut ui, &down);
        for _ in 0..3 {
            frame(&mut app, &mut ui, &input);
        }
        let (first, last) = last_list_window().unwrap();
        assert!((first..last).contains(&81), "{first}..{last}");
        assert!(!app.reveal_selection);
    }
}
