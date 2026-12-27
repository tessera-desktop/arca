//! Non-interactive copy of the source presentation. Never re-run a file
//! row's click, drop target or selection logic inside the drag surface.
use super::*;
use optics_ui::{Band, PlaceOpts, Rect};

pub(crate) fn build_drag_preview(app: &mut UiApp, f: &mut Frame, tones: &Tones) {
    let Some(drag) = app.active_drag.as_ref().filter(|d| d.started) else {
        return;
    };
    f.set_cursor_hint(optics_ui::CursorHint::Grabbing);
    let entry = &drag.entry;
    let art = (drag.mode == ViewMode::Grid && crate::thumbs::is_thumbable(&entry.name))
        .then(|| app.thumbs.cached(&drag.path))
        .flatten();
    let (w, h) = match drag.mode {
        ViewMode::Grid => (
            drag.width.clamp(GRID_MIN_CARD_WIDTH, GRID_MAX_CARD_WIDTH),
            grid::derive_grid_card_height(f),
        ),
        ViewMode::List => (drag.width.min(440.), layout::ROW),
        ViewMode::Miller => (drag.width.min(280.), layout::ROW),
    };
    let (x, y) = app.cursor_pos;
    let bounds = Rect {
        x: (x + 10.).min(app.viewport.0 - w).max(0.),
        y: (y + 10.).min(app.viewport.1 - h).max(0.),
        w,
        h,
    };
    f.place(
        "drag-ghost-preview",
        &PlaceOpts {
            band: Band::Tooltip,
            interactive: false,
            transient: false,
            layout: LayoutOpts {
                bg: tones.elevated.with_alpha(249),
                corner_radii: CornerRadii::uniform(9.),
                shadow: tones.popover_shadow,
                ..Default::default()
            },
            ..PlaceOpts::exact(bounds)
        },
        |f| {
            let opacity = f.opacity();
            f.set_opacity(opacity * 0.9);
            if drag.mode == ViewMode::Grid {
                f.column()
                    .width(w)
                    .height(h)
                    .gap(grid::GRID_ART_LABEL_GAP)
                    .padding(Insets::all(grid::GRID_CARD_PAD))
                    .cross(Align::Center)
                    .show(|f| {
                        f.column()
                            .height(grid::GRID_ICON_SIZE)
                            .cross(Align::Center)
                            .show(|f| {
                                draw_art(
                                    f,
                                    &app.icons,
                                    art,
                                    entry,
                                    grid::GRID_ICON_SIZE,
                                    ArtworkState::Selected,
                                );
                            });
                        grid::label(
                            f,
                            &entry.name,
                            w - grid::GRID_CARD_PAD * 2.,
                            tones.file_label_selected,
                            false,
                        );
                    });
            } else {
                let list = drag.mode == ViewMode::List;
                f.row()
                    .width(w)
                    .height(h)
                    .gap(if list { list::COLUMN_GAP } else { 7. })
                    .padding(Insets::xy(if list { 7. } else { 6. }, 4.))
                    .cross(Align::Center)
                    .show(|f| {
                        app.icons
                            .icon(f, entry_icon(entry), if list { 19. } else { 17. });
                        let size = f.theme().font_size();
                        f.text(&entry.name).size(size).flex(1.).ellipsis().show();
                        if list {
                            list::metadata(app, f, tones, entry);
                        } else if entry.navigable {
                            app.icons.icon(f, ids::ChevronRight, 13.);
                        }
                    });
            }
            f.set_opacity(opacity);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{directory_rect, fixture, frame, settle_for};
    use optics_ui::{Input, MouseButton, Ui};

    #[test]
    fn ghost_keeps_the_source_presentation_and_never_adds_a_drop_target() {
        for mode in [ViewMode::Grid, ViewMode::List, ViewMode::Miller] {
            let (_dir, mut app) = fixture();
            app.state.override_view_mode(mode);
            let mut ui = Ui::headless().unwrap();
            settle_for(&mut app, &mut ui, 4);
            let r = directory_rect(&app, "sub");
            let mut input = Input::new((1040., 700.), 1. / 60.);
            input.set_cursor(
                r.x + r.w / 2.,
                r.y + if mode == ViewMode::Grid { 30. } else { 16. },
            );
            input.set_mouse_down(MouseButton::Left, true);
            input.set_mouse_pressed(MouseButton::Left, true);
            frame(&mut app, &mut ui, &input);
            input.set_mouse_pressed(MouseButton::Left, false);
            input.set_cursor(1030., 690.);
            for _ in 0..3 {
                frame(&mut app, &mut ui, &input);
            }
            let drag = app.active_drag.as_ref().unwrap();
            assert!(drag.started);
            assert_eq!(drag.mode, mode);
            assert_eq!(drag.width, r.w);
            assert_eq!(
                app.drop_targets
                    .iter()
                    .filter(|t| t.target_path == drag.path)
                    .count(),
                1
            );
            assert!(ui.stats().overflow.is_empty(), "{mode:?} {:?}", ui.stats());
        }
    }
}
