//! Shared behaviour for entries in the active directory. Ancestor and
//! preview columns only navigate and never address the active selection.
use super::*;
use optics_ui::Response;

pub(super) struct FileItem {
    pub id: String,
    pub path: String,
    index: usize,
    pub selected: bool,
    pub dragged: bool,
    cut: bool,
    pub drop_hovered: bool,
    pub grid_hit: Option<GridHit>,
}

impl FileItem {
    pub fn new(app: &mut UiApp, f: &mut Frame, entry: &Entry, index: usize) -> Self {
        let path = arca_engine::entry::child_path(app.state.cwd(), &entry.name);
        let id = format!("{}:{path}", app.state.active_tab_id());
        let grid = app.state.view_mode == ViewMode::Grid;
        let drop = (entry.navigable && !grid)
            .then(|| f.dnd_drop_target(&id, 1))
            .flatten();
        if let Some(payload) = drop.as_ref().and_then(|d| d.payload.as_ref()) {
            app.state.drop_into(payload, &path, app.drop_action());
        }
        let dragged = app
            .active_drag
            .as_ref()
            .is_some_and(|d| d.started && d.path == path);
        let cut = app.state.clipboard.as_ref().is_some_and(|clip| {
            clip.action == arca_engine::TransferAction::Move
                && clip.paths.iter().any(|p| p == std::path::Path::new(&path))
        });
        Self {
            grid_hit: None,
            cut,
            id,
            path,
            index,
            selected: app.state.is_selected(index),
            dragged,
            drop_hovered: app.active_drag.as_ref().is_some_and(|d| d.started)
                && if grid {
                    entry.navigable && app.hovered_grid_index == Some(index)
                } else {
                    drop.is_some_and(|d| d.is_hovered)
                },
        }
    }

    pub fn keyboard_cursor(&self, app: &UiApp) -> bool {
        app.keyboard_navigation && app.state.selected() == Some(self.index)
    }

    pub fn row_appearance(&self, app: &UiApp, f: &Frame, tones: &Tones) -> LayoutOpts {
        let accent = f.theme().accent();
        LayoutOpts {
            bg: if self.drop_hovered {
                accent.with_alpha(84)
            } else if self.selected {
                tones.selected
            } else {
                Color::TRANSPARENT
            },
            style: optics_ui::Style::new().with_bg_hover(tones.row_hover),
            border: accent,
            border_width: if self.drop_hovered || self.keyboard_cursor(app) {
                2.0
            } else {
                0.0
            },
            corner_radii: CornerRadii::uniform(8.0),
            ..Default::default()
        }
    }

    pub fn artwork<R>(&self, f: &mut Frame, draw: impl FnOnce(&mut Frame) -> R) -> R {
        let opacity = f.opacity();
        if self.cut {
            f.set_opacity(opacity * 0.45);
        }
        let result = draw(f);
        if self.cut {
            f.set_opacity(opacity);
        }
        result
    }

    pub fn finish(self, app: &mut UiApp, f: &mut Frame, entry: &Entry, response: Response) {
        if let Some(selection) = &mut app.marquee {
            selection.record(self.index, response.rect, self.grid_hit);
        }
        // Snapshot the selection once at press. Keep publishing that payload
        // through the threshold crossing, even when the pointer leaves the row.
        if response.pressed && app.active_drag.is_none() {
            let payload = drag_payload(app, self.selected, &self.path);
            app.start_drag_candidate(entry, self.path.clone(), response.rect.w, payload);
        }
        if let Some(drag) = &app.active_drag
            && drag.path == self.path
        {
            f.dnd_source(&self.id, &drag.pending_payload, DND_ACTIONS);
        }
        if entry.navigable {
            if let Some(hit) = self.grid_hit
                && hit.accepts_drop(f, &response)
                && let Some(payload) = f.dnd_drop_target(&self.id, 1).and_then(|d| d.payload)
            {
                app.state.drop_into(&payload, &self.path, app.drop_action());
            }
            app.drop_targets.push(crate::app::DropTargetZone {
                rect: response.rect,
                grid: self.grid_hit,
                target_path: self.path,
                is_bookmark_zone: false,
            });
        }
        if response.clicked {
            app.row_clicked(self.index, &entry.name);
        } else if response.right_clicked {
            app.row_right_clicked(self.index, app.pointer_anchor());
        }
        suppress_item_pointer_cursor(f, response.hovered);
    }
}

pub(super) fn rename(app: &mut UiApp, frame: &mut Frame, label: &str, width: Option<f32>) {
    let field = frame
        .field(label, &mut app.rename)
        .height(28.0)
        .submit_on_enter(true);
    let resp = if let Some(w) = width {
        field.width(w)
    } else {
        field.flex(1.0)
    }
    .show();
    capture_rename(app, frame, label, resp.focused);
    if resp.submitted {
        app.commit_rename(frame);
    }
}

/// Drag-and-drop action bitmask advertised to the compositor
/// (`optics_ui_dnd_source_desc.actions`: 1 = copy, 2 = move).
const DND_ACTIONS: u32 = 1 | 2;

/// The interchange payload for a drag started on `row_path`.
///
/// A pointer press that lands inside an existing multi-selection starts a
/// drag of the *whole* selection; otherwise just that row. The payload is an
/// RFC 2483 `text/uri-list`, which is what both the Wayland host and every
/// external file manager speak, and what [`arca_engine::AppState::drop_into`] parses.
fn drag_payload(app: &UiApp, row_selected: bool, row_path: &str) -> String {
    let paths: Vec<PathBuf> = if row_selected && app.state.selected_count() > 1 {
        app.state
            .selected_paths()
            .into_iter()
            .map(PathBuf::from)
            .collect()
    } else {
        vec![PathBuf::from(row_path)]
    };
    arca_xdg::FileClipboard::new(paths, arca_xdg::TransferAction::Copy).to_uri_list()
}

fn capture_rename(app: &mut UiApp, frame: &mut Frame, label: &str, focused: bool) {
    app.rename_focused_now = focused;
    if app.pending_focus == Some(FocusTarget::Rename)
        && let Some(name) = &app.renaming
    {
        let stem_len = if let Some(dot_idx) = name.rfind('.') {
            if dot_idx > 0 { dot_idx } else { name.len() }
        } else {
            name.len()
        };
        frame.textedit_set_selection(label, 0, stem_len as u32);
        if frame.focus(label) {
            app.pending_focus = None;
            app.rename_focused_now = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::{fixture, press, settle_for};
    use arca_engine::ViewMode;
    use optics_ui::{Ui, key};

    #[test]
    fn selected_rows_keep_their_fill_and_keyboard_focus() {
        let (_dir, mut app) = fixture();
        let mut ui = Ui::headless().unwrap();
        let input = optics_ui::Input::new((1040., 700.), 1. / 60.);
        app.state.select_visible(0);
        let entry = app.state.selected_entry().unwrap().clone();
        ui.frame(&input, |f| {
            let tones = crate::theme::Tones::from_theme(&f.theme());
            let item = super::FileItem::new(&mut app, f, &entry, 0);
            assert!(item.selected);
            for mode in [ViewMode::List, ViewMode::Miller] {
                app.state.override_view_mode(mode);
                app.keyboard_navigation = false;
                let row = item.row_appearance(&app, f, &tones);
                assert_eq!(row.bg, tones.selected);
                assert_eq!(row.border_width, 0.);
                app.keyboard_navigation = true;
                assert!(item.row_appearance(&app, f, &tones).border_width > 0.);
            }
        });
    }

    #[test]
    fn rename_and_selection_survive_the_three_presentations() {
        let (dir, mut app) = fixture();
        let mut ui = Ui::headless().unwrap();
        app.state.select_visible(1);
        for mode in [ViewMode::List, ViewMode::Grid, ViewMode::Miller] {
            app.state.override_view_mode(mode);
            settle_for(&mut app, &mut ui, 3);
            assert_eq!(app.state.selected_entry().unwrap().name, "a.txt");
            press(&mut app, &mut ui, key::F2, 0);
            settle_for(&mut app, &mut ui, 2);
            assert!(app.rename_focused, "{mode:?}");
            if mode == ViewMode::Miller {
                app.rename.set("after.txt");
                press(&mut app, &mut ui, key::RETURN, 0);
                assert!(dir.join("after.txt").is_file());
            } else {
                press(&mut app, &mut ui, key::ESCAPE, 0);
            }
        }
    }
}
