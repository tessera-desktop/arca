//! Drag selection in the active scroll area. Keep visited item bounds in
//! content coordinates so scrolling a virtualized row away retains its hit.
use super::*;
use crate::app::rect_contains;
use optics_ui::{Input, MouseButton, PlaceOpts, Rect, mods};
use std::collections::{BTreeMap, BTreeSet};

const ID: &str = "file-marquee";

pub(crate) struct Marquee {
    tab: u64,
    cwd: String,
    mode: ViewMode,
    count: usize,
    viewport: Rect,
    offset: f32,
    start: (f32, f32),
    original: BTreeSet<usize>,
    modifiers: u32,
    items: BTreeMap<usize, (Rect, Option<GridHit>)>,
    pressed_item: bool,
    dragging: bool,
}

impl Marquee {
    pub(super) fn begin(
        app: &UiApp,
        f: &Frame,
        input: &Input,
        previous: Option<Self>,
        count: usize,
    ) -> Option<Self> {
        let mode = app.state.view_mode;
        let id = match mode {
            ViewMode::Grid => "grid-files",
            ViewMode::List => "list-files",
            ViewMode::Miller => return None,
        };
        let mut viewport = f.node_bounds(id)?;
        let offset = f.scroll_offset(id)?.1;
        if app.active_drag.is_some()
            || app.renaming.is_some()
            || app.sidebar.drawer
            || app.preview.modal()
            || !app.allows_multi_selection()
            || app.state.is_navigating()
        {
            return None;
        }
        // Include the side margins even when full-width rows fill the list.
        let right = viewport.x + viewport.w;
        viewport.x -= layout::CONTENT_PAD;
        viewport.w += 2.0 * layout::CONTENT_PAD;
        if !input.mouse_pressed(MouseButton::Left) {
            let mut selection = previous?;
            if selection.tab != app.state.active_tab_id()
                || selection.cwd != app.state.cwd()
                || selection.mode != mode
                || selection.count != count
                || selection.viewport.w != viewport.w
            {
                return None;
            }
            selection.offset = offset;
            selection.viewport = viewport;
            return Some(selection);
        }
        let (x, y) = input.cursor();
        let theme = f.theme();
        if f.has_open_overlay()
            || !rect_contains(&viewport, (x, y))
            || (x <= right && x >= right - theme.scrollbar_width() - theme.scrollbar_edge_inset())
        {
            return None;
        }
        Some(Self {
            tab: app.state.active_tab_id(),
            cwd: app.state.cwd().to_owned(),
            mode,
            count,
            viewport,
            offset,
            start: (x, y + offset),
            original: app.state.selected_indices().clone(),
            pressed_item: false,
            modifiers: input.mods(),
            items: BTreeMap::new(),
            dragging: false,
        })
    }

    pub(crate) fn cancel(self, app: &mut UiApp) {
        if self.tab == app.state.active_tab_id() && self.cwd == app.state.cwd() {
            app.state.select_visible_indices(self.original);
        }
    }

    pub(super) fn record(&mut self, index: usize, mut rect: Rect, grid: Option<GridHit>) {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        rect.y += self.offset;
        let grid = grid.map(|hit| hit.scrolled(self.offset));
        self.pressed_item |= grid.map_or_else(
            || rect_contains(&rect, self.start),
            |hit| hit.contains(self.start),
        );
        self.items.insert(index, (rect, grid));
    }

    pub(super) fn finish(mut self, app: &mut UiApp, f: &mut Frame, input: &Input) {
        // Let the normal item press take precedence, including multi-file drags.
        if app.active_drag.is_some()
            || (input.mouse_pressed(MouseButton::Left) && self.pressed_item)
        {
            return;
        }
        app.last_click = None;
        let v = self.viewport;
        let (x, y) = input.cursor();
        let x = x.clamp(v.x, v.x + v.w);
        let y = y.clamp(v.y, v.y + v.h) + self.offset;
        let (sx, sy) = self.start;
        let w = (sx - x).abs();
        let h = (sy - y).abs();
        self.dragging |= w.max(h) >= 4.0;
        let down = input.mouse_down(MouseButton::Left);
        if self.dragging {
            let mut selected = if self.modifiers & (mods::CTRL | mods::SHIFT) != 0 {
                self.original.clone()
            } else {
                BTreeSet::new()
            };
            let area = Rect {
                x: sx.min(x),
                y: sy.min(y),
                w,
                h,
            };
            for (&index, (r, grid)) in &self.items {
                let hit = area.x < r.x + r.w
                    && area.x + w > r.x
                    && area.y < r.y + r.h
                    && area.y + h > r.y
                    && grid.is_none_or(|g| g.intersects(area));
                if hit && (self.modifiers & mods::CTRL == 0 || !selected.remove(&index)) {
                    selected.insert(index);
                }
            }
            if app.state.select_visible_indices(selected) {
                // Hit rectangles become available after the items are painted.
                optics_app::Application::request_frame();
            }
            if down {
                let top = (sy - self.offset).clamp(v.y, v.y + v.h);
                let end = y - self.offset;
                let rect = Rect {
                    x: sx.min(x),
                    y: top.min(end),
                    w: w.max(1.0),
                    h: (top - end).abs().max(1.0),
                };
                let accent = f.theme().accent();
                f.place(
                    ID,
                    &PlaceOpts {
                        band: optics_ui::Band::Tooltip,
                        interactive: false,
                        layout: LayoutOpts {
                            bg: accent.with_alpha(40),
                            border: accent,
                            border_width: 1.0,
                            ..Default::default()
                        },
                        ..PlaceOpts::exact(rect)
                    },
                    |_| {},
                );
            }
        } else if !down && self.modifiers & (mods::CTRL | mods::SHIFT) == 0 {
            app.state.clear_selection();
            optics_app::Application::request_frame();
        }
        if down {
            app.marquee = Some(self);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{fixture, frame};
    use optics_ui::Ui;

    fn pointer(
        app: &mut UiApp,
        ui: &mut Ui,
        point: (f32, f32),
        pressed: bool,
        down: bool,
        mods: u32,
    ) {
        let mut input = Input::new((1040., 700.), 1. / 60.);
        input
            .set_cursor(point.0, point.1)
            .set_mouse_pressed(MouseButton::Left, pressed)
            .set_mouse_down(MouseButton::Left, down)
            .set_mouse_released(MouseButton::Left, !down)
            .set_mods(mods);
        frame(app, ui, &input);
        let stats = ui.stats();
        assert!(
            stats.overflow.is_empty() && stats.duplicate_count == 0,
            "{stats:?}"
        );
    }

    #[test]
    fn drag_from_blank_space_selects_shrinks_and_preserves_file_drags() {
        for mode in [ViewMode::Grid, ViewMode::List] {
            let (dir, mut app) = fixture();
            app.state.set_view_mode(mode);
            let mut ui = Ui::headless().unwrap();
            let input = Input::new((1040., 700.), 1. / 60.);
            for _ in 0..3 {
                frame(&mut app, &mut ui, &input);
            }
            let first = app
                .drop_targets
                .iter()
                .find(|t| t.target_path == dir.join("sub").to_str().unwrap())
                .unwrap()
                .rect;
            let blank = (
                first.x + if mode == ViewMode::Grid { 4. } else { -6. },
                first.y + 4.,
            );
            let one = (first.x + first.w * 0.5, first.y + 32.);
            let both = (
                first.x + first.w * if mode == ViewMode::Grid { 1.6 } else { 0.6 },
                first.y + first.h + 50.,
            );
            pointer(&mut app, &mut ui, blank, true, true, 0);
            assert!(app.marquee.is_some(), "{mode:?} {first:?}");
            pointer(&mut app, &mut ui, both, false, true, 0);
            assert_eq!(app.state.selected_count(), 2, "{mode:?}");
            pointer(&mut app, &mut ui, one, false, true, 0);
            assert_eq!(app.state.selected_entry_names(), ["sub"]);
            pointer(&mut app, &mut ui, one, false, false, 0);
            assert!(app.marquee.is_none());
            pointer(&mut app, &mut ui, blank, true, true, mods::CTRL);
            assert!(app.marquee.is_some(), "ctrl {mode:?}");
            pointer(&mut app, &mut ui, both, false, true, mods::CTRL);
            pointer(&mut app, &mut ui, both, false, false, 0);
            assert_eq!(app.state.selected_entry_names(), ["a.txt"]);
            pointer(&mut app, &mut ui, both, true, true, mods::SHIFT);
            pointer(&mut app, &mut ui, blank, false, true, mods::SHIFT);
            assert_eq!(app.state.selected_count(), 2);
            crate::test_support::press(&mut app, &mut ui, optics_ui::key::ESCAPE, 0);
            assert!(app.marquee.is_none());
            assert_eq!(app.state.selected_entry_names(), ["a.txt"]);
            pointer(&mut app, &mut ui, blank, true, true, 0);
            pointer(&mut app, &mut ui, blank, false, false, 0);
            assert_eq!(app.state.selected_count(), 0);
            pointer(&mut app, &mut ui, one, true, true, 0);
            assert!(app.marquee.is_none());
            pointer(&mut app, &mut ui, blank, false, true, 0);
            assert!(app.active_drag.as_ref().is_some_and(|drag| drag.started));
        }
    }
}
