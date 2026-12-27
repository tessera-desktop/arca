//! The browser and portal share one navigation surface.
mod navigation;
pub(crate) mod path;
pub(crate) mod window;
use crate::app::{FocusTarget, UiApp};
use crate::icons::ids;
use crate::layout::{BAR, CONTROL, INLINE_SIDEBAR, PANE_INSET};
use crate::theme::Tones;

#[cfg(test)]
use optics_ui::Rect;
use optics_ui::{Align, Color, Frame, Input, Insets, Style};

const GAP: f32 = 4.0;
const PAD: f32 = 10.0;
const SLOT: f32 = CONTROL + GAP;
const FILTER_WIDTH: f32 = 180.0;

fn search_width(inline: bool) -> f32 {
    if inline {
        FILTER_WIDTH + GAP + SLOT
    } else {
        SLOT
    }
}

// Plain Optics spacers have no interaction bounds. Measure from the right
// edge so path length and navigation overflow cannot move the drag target.
fn titlebar_hit(width: f32, end: f32, drag_width: f32, (x, y): (f32, f32)) -> bool {
    let inset = (BAR - CONTROL) / 2.0;
    (0.0..BAR).contains(&y)
        && (0.0..width).contains(&x)
        && (!(inset..BAR - inset).contains(&y) || (end - drag_width..end).contains(&x))
}

pub(crate) fn build_toolbar(
    app: &mut UiApp,
    frame: &mut Frame,
    events: &Input,
    tones: &Tones,
    single: bool,
) {
    let icons = app.icons;
    let width = app.viewport.0;
    let padding = if width < 360.0 { GAP } else { PAD };
    let controls = single.then(window::Controls::current);
    let window_width = controls.map_or(0.0, |controls| controls.width());
    let window_slot = if window_width > 0.0 {
        window_width + GAP
    } else {
        0.0
    };
    let filtering = app.filter_focused
        || app.pending_focus == Some(FocusTarget::Filter)
        || !app.state.filter().is_empty();
    let input = Style::new()
        .with_bg(tones.input_bg)
        .with_bg_hover(Color::TRANSPARENT)
        .with_border(Color::TRANSPARENT)
        .with_border_width(1.0)
        .with_corner_radius(8.0)
        .with_padding(PAD);

    frame
        .row()
        .height(BAR)
        .gap(GAP)
        .padding(Insets::xy(padding, 6.0))
        .cross(Align::Center)
        .bg(tones.toolbar)
        .show(|f| {
            if icons
                .tool(
                    f,
                    ids::Sidebar,
                    "Toggle sidebar",
                    CONTROL,
                    app.sidebar.drawer,
                )
                .clicked
            {
                if width >= INLINE_SIDEBAR {
                    app.sidebar.hidden = !app.sidebar.hidden;
                } else {
                    app.sidebar.drawer = !app.sidebar.drawer;
                    app.sidebar.opening = app.sidebar.drawer;
                }
            }
            let start = navigation::build(app, f, tones, padding + SLOT);
            let filter_inline = filtering && width >= crate::layout::INLINE_FILTER;
            let end = width - padding - window_slot - SLOT - search_width(filter_inline);
            let space = (end - start - GAP).max(0.0);
            let min_drag = if single {
                (width * 0.1).min(112.0).min((space - 72.0).max(0.0))
            } else {
                0.0
            };
            let path_width = (space - min_drag).clamp(24.0, 560.0);
            path::editor(app, f, events, input, tones, path_width);
            let drag_width = (space - path_width).max(0.0);
            f.spacer(drag_width);
            if let Some(controls) = controls
                && !f.has_open_overlay()
                && titlebar_hit(width, end, drag_width, events.cursor())
            {
                controls.titlebar(events);
            }
            if filter_inline {
                filter(app, f, input, true);
            } else if icons
                .tool(
                    f,
                    ids::Search,
                    "Filter this folder (Ctrl+F)",
                    CONTROL,
                    filtering,
                )
                .clicked
            {
                app.focus_filter();
                optics_app::Application::request_frame();
            }
            let settings = icons.tool(
                f,
                ids::Settings,
                "View and appearance",
                CONTROL,
                app.settings_menu.is_some(),
            );
            if settings.clicked {
                app.toggle_settings_menu(settings.rect);
            }
            if controls.is_some_and(|controls| controls.show(f, icons)) {
                optics_app::Application::quit();
            }
        });
    if let Some(error) = &app.location_error {
        let ink = frame.theme().error();
        frame
            .row()
            .height(28.0)
            .padding(Insets::xy(12.0, 2.0))
            .cross(Align::Center)
            .bg(tones.toolbar)
            .show(|f| {
                f.text(error)
                    .size(12.0)
                    .color(ink)
                    .flex(1.0)
                    .ellipsis()
                    .show();
            });
    }
    if width < crate::layout::INLINE_FILTER && filtering {
        frame
            .row()
            .height(40.0)
            .padding(Insets::xy(10.0, 4.0))
            .cross(Align::Center)
            .gap(4.0)
            .bg(tones.toolbar)
            .show(|f| {
                filter(app, f, input, false);
            });
    }
}

fn filter(app: &mut UiApp, f: &mut Frame, style: Style, inline: bool) {
    if !app.filter_focused && app.filter.as_str() != app.state.filter() {
        app.filter.set(app.state.filter());
    }
    let field = f
        .field("filter", &mut app.filter)
        .height(CONTROL)
        .style(style)
        .leading(app.icons.id(ids::Search), 16.0)
        .placeholder("Filter this folder");
    let response = if inline {
        field.width(FILTER_WIDTH)
    } else {
        field.flex(1.0)
    }
    .show();
    app.filter_focused_now = response.focused;
    if app.pending_focus == Some(FocusTarget::Filter) && f.focus("filter") {
        app.pending_focus = None;
        app.filter_focused_now = true;
    }
    if response.changed {
        app.state.set_filter(app.filter.as_str().into_owned());
    }
    if app.icons.button(f, ids::X, "Clear filter", CONTROL) {
        app.clear_filter(f);
    }
}

impl UiApp {
    pub(crate) fn clear_filter(&mut self, frame: &mut Frame) {
        self.filter.set("");
        self.state.set_filter(String::new());
        self.filter_focused_now = false;
        self.filter_focused = false;
        crate::clear_focus(frame);
    }
}
#[cfg(test)]
mod tests {
    //! Behaviour tests for this module.
    //!
    //! Migrated out of the former monolithic `lib.rs::tests` block so each
    //! test lives next to the code it constrains.

    use super::*;
    use crate::test_support::{fixture, frame};

    #[test]
    fn single_tab_menu_exposes_actions_and_restores_the_strip() {
        use crate::test_support::click;
        for width in [300., 1040.] {
            let (_dir, mut app) = fixture();
            let mut ui = optics_ui::Ui::headless().unwrap();
            let size = (width, 480.);
            let idle = Input::new(size, 1.0 / 60.0);
            let settle = |app: &mut UiApp, ui: &mut optics_ui::Ui| {
                for _ in 0..3 {
                    frame(app, ui, &idle);
                }
            };
            let bounds = |ui: &mut optics_ui::Ui, label: &str| {
                let nodes = ui.snapshot().unwrap().accessibility_nodes();
                nodes
                    .iter()
                    .find(|n| n.name.as_deref() == Some(label))
                    .unwrap_or_else(|| panic!("{label} missing at width {width}"))
                    .bounds
            };
            let hit = |app: &mut UiApp, ui: &mut optics_ui::Ui, label: &str| {
                let r = bounds(ui, label);
                click(app, ui, size, (r.x + r.w / 2., r.y + r.h / 2.));
                settle(app, ui);
            };
            settle(&mut app, &mut ui);
            let gear = "View and appearance";
            let top = bounds(&mut ui, gear).y;
            let check_controls = |ui: &mut optics_ui::Ui, height: f32| {
                let mut edge = 0.0;
                for name in ["Minimize", "Maximize", "Close"] {
                    let r = bounds(ui, name);
                    assert!(
                        r.w > 0.0
                            && r.h > 0.0
                            && r.x >= edge
                            && r.x + r.w <= width
                            && r.y + r.h <= height,
                        "{name} at {width}: {r:?}"
                    );
                    edge = r.x + r.w;
                }
            };
            check_controls(&mut ui, BAR);
            assert!(top < BAR);
            hit(&mut app, &mut ui, gear);
            for label in [
                "Refresh",
                "Show hidden files",
                "Show thumbnails",
                "System",
                "Dark",
                "List",
                "Columns",
            ] {
                let r = bounds(&mut ui, label);
                assert!(
                    r.x >= 0. && r.x + r.w <= width && r.y + r.h <= size.1,
                    "{label}: {r:?}"
                );
            }
            assert!(bounds(&mut ui, "Columns").y < bounds(&mut ui, "Show hidden files").y);
            assert!(bounds(&mut ui, "Show thumbnails").y < bounds(&mut ui, "Dark").y);
            assert!(bounds(&mut ui, "Dark").y < bounds(&mut ui, "New tab").y);
            if width < crate::layout::INLINE_UP {
                assert!(!app.state.can_go_forward());
                hit(&mut app, &mut ui, "Forward");
                assert!(
                    app.settings_menu.is_some(),
                    "disabled action closed the menu"
                );
                assert!(bounds(&mut ui, "Parent folder").y < bounds(&mut ui, "Refresh").y);
            }
            let (label, mode) = if app.state.view_mode == arca_engine::ViewMode::List {
                ("Grid", arca_engine::ViewMode::Grid)
            } else {
                ("List", arca_engine::ViewMode::List)
            };
            hit(&mut app, &mut ui, label);
            assert_eq!(app.state.view_mode, mode);
            hit(&mut app, &mut ui, gear);
            hit(&mut app, &mut ui, "Dark");
            assert_eq!(app.state.theme, arca_engine::config::ThemeMode::Dark);
            hit(&mut app, &mut ui, gear);
            let hidden = app.state.show_hidden;
            hit(&mut app, &mut ui, "Show hidden files");
            assert_ne!(hidden, app.state.show_hidden);
            let thumbnails = app.state.show_thumbnails;
            hit(&mut app, &mut ui, "Show thumbnails");
            assert_ne!(thumbnails, app.state.show_thumbnails);
            // The shortcut at the right edge is part of the same action.
            let new_tab = bounds(&mut ui, "New tab");
            click(
                &mut app,
                &mut ui,
                size,
                (new_tab.x + new_tab.w - 18., new_tab.y + new_tab.h / 2.),
            );
            settle(&mut app, &mut ui);
            assert_eq!(app.state.tabs().len(), 2);
            check_controls(&mut ui, crate::layout::TAB_BAR);
            assert_eq!(bounds(&mut ui, gear).y, top + crate::layout::TAB_BAR);
            app.close_active_tab();
            settle(&mut app, &mut ui);
            assert_eq!(bounds(&mut ui, gear).y, top);
        }
    }

    #[test]
    fn toolbar_keeps_settings_reachable_across_breakpoints() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().unwrap();
        app.state.set_filter("never-match".into());
        for width in [
            300., 359., 360., 419., 420., 640., 719., 720., 799., 800., 959., 960., 1040., 1440.,
        ] {
            let input = optics_ui::Input::new((width, 480.), 1.0 / 60.0);
            for _ in 0..3 {
                frame(&mut app, &mut ui, &input);
            }
            let stats = ui.stats();
            assert!(
                stats.overflow.is_empty() && stats.duplicate_count == 0,
                "{width}"
            );
            let nodes = ui.snapshot().unwrap().accessibility_nodes();
            let gear = nodes
                .iter()
                .find(|n| n.name.as_deref() == Some("View and appearance"))
                .unwrap()
                .bounds;
            assert!(
                gear.w > 0. && gear.x + gear.w <= width + 1.,
                "width {width}, settings {gear:?}"
            );
        }
    }

    /// The window close button sits at the right edge of the 48px toolbar; `Application::quit` outside an active app run is a no-op.
    #[test]
    fn window_close_button_is_clickable() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &settle);
        }
        let close = (1019.0, 21.0);
        let mut press = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        press.set_cursor(close.0, close.1);
        press.set_mouse_down(optics_ui::MouseButton::Left, true);
        press.set_mouse_pressed(optics_ui::MouseButton::Left, true);
        frame(&mut app, &mut ui, &press);
        let mut release = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        release.set_cursor(close.0, close.1);
        release.set_mouse_released(optics_ui::MouseButton::Left, true);
        frame(&mut app, &mut ui, &release);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &settle);
        }
    }

    #[test]
    fn move_target_tracks_search_without_stealing_control_presses() {
        for (inline, center, search) in [(false, 850., 886.), (true, 640., 800.)] {
            let end = 1040.
                - PAD
                - window::Controls::current().width()
                - GAP
                - SLOT
                - search_width(inline);
            let hit = |x, y| titlebar_hit(1040., end, 104., (x, y));
            assert!(hit(center, 24.));
            assert!(hit(400., 4.));
            for x in [26., 400., search, 922., 956., 986., 1016.] {
                assert!(!hit(x, 24.));
            }
            assert!(!hit(center, BAR));
        }
    }

    /// The toolbar drag region sits between the path and search;
    /// pressing it triggers `optics_window_start_move` (a safe no-op headless).
    #[test]
    fn titlebar_drag_region_is_interactive() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &settle);
        }
        // Middle of the top bar in the drag region
        let drag_point = (850.0, 21.0);
        let mut press = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        press.set_cursor(drag_point.0, drag_point.1);
        press.set_mouse_down(optics_ui::MouseButton::Left, true);
        press.set_mouse_pressed(optics_ui::MouseButton::Left, true);
        frame(&mut app, &mut ui, &press);
        let mut release = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        release.set_cursor(drag_point.0, drag_point.1);
        release.set_mouse_released(optics_ui::MouseButton::Left, true);
        frame(&mut app, &mut ui, &release);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &settle);
        }
    }

    /// Hovering either toolbar text field shows the I-beam in a full app
    /// frame. The listing, sidebar and sort headers are built after the
    /// toolbar and restore the arrow cursor over their own items; that
    /// override must not reach widgets the pointer is not over.
    #[test]
    fn toolbar_text_fields_show_text_cursor_in_full_frame() {
        let (_dir, mut app) = fixture();
        app.state.set_filter("a".into());
        app.focus_location();
        assert!(
            !app.state.entries().is_empty(),
            "fixture must populate the listing so content rows follow the toolbar"
        );
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &settle);
        }

        // Both fields sit in the 48px toolbar in single-tab mode. The
        // filter follows the location field, left of the trailing buttons.
        for (name, point) in [("location", (400.0, 24.0)), ("filter", (800.0, 24.0))] {
            let mut hover = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
            hover.set_cursor(point.0, point.1);
            frame(&mut app, &mut ui, &hover);
            assert_eq!(
                ui.cursor_hint(),
                optics_ui::CursorHint::Text,
                "hovering the {name} field must show the text cursor"
            );
        }
    }

    #[test]
    fn settings_button_toggles_appearance_popup() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &settle);
        }
        assert!(app.settings_menu.is_none());

        // The settings button is the 32px icon before the window controls in single-tab mode.
        let gear = (922.0, 24.0);
        let click = |app: &mut UiApp, ui: &mut optics_ui::Ui| {
            let mut press = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
            press.set_cursor(gear.0, gear.1);
            press.set_mouse_down(optics_ui::MouseButton::Left, true);
            press.set_mouse_pressed(optics_ui::MouseButton::Left, true);
            frame(app, ui, &press);
            let mut release = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
            release.set_cursor(gear.0, gear.1);
            release.set_mouse_released(optics_ui::MouseButton::Left, true);
            frame(app, ui, &release);
        };

        click(&mut app, &mut ui);
        assert!(app.settings_menu.is_some(), "gear click opens the popup");
        for _ in 0..2 {
            frame(&mut app, &mut ui, &settle);
        }
        assert!(
            app.settings_menu.is_some(),
            "popup stays open across quiet frames"
        );

        click(&mut app, &mut ui);
        assert!(app.settings_menu.is_none(), "second gear click closes it");
    }

    #[test]
    fn switching_focus_repaints_the_address_background_and_filter_ring() {
        let (_dir, mut app) = fixture();
        app.state.set_filter("a".into());
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..3 {
            frame(&mut app, &mut ui, &settle);
        }

        // 1. Focus `location` via Ctrl+L; programmatic focus after build must
        // request a follow-up frame so the selection renders without waiting for
        // key release.
        let mut ctrl_l = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        ctrl_l.set_mods(optics_ui::mods::CTRL);
        ctrl_l.push_key(optics_ui::key::char('l'), true, false);
        frame(&mut app, &mut ui, &ctrl_l);
        assert!(
            ui.anim_pending(),
            "Ctrl+L focus change must request a follow-up frame"
        );
        for _ in 0..2 {
            frame(&mut app, &mut ui, &settle);
        }
        assert!(app.location_focused, "location field must be focused");

        // 2. Click `filter` at (800, 24) to switch focus from `location` to
        // `filter`: the press frame must request a follow-up frame so
        // `location` un-highlights immediately even before mouse release.
        let mut click_filter = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        click_filter.set_cursor(800.0, 24.0);
        click_filter.set_mouse_down(optics_ui::MouseButton::Left, true);
        click_filter.set_mouse_pressed(optics_ui::MouseButton::Left, true);
        frame(&mut app, &mut ui, &click_filter);
        assert!(
            ui.anim_pending(),
            "switching focus to filter must request a follow-up frame"
        );

        // Next frame: `location` builds with its resting background. Capture
        // damage BEFORE activating, matching the Wayland host lifecycle.
        ui.frame(&settle, |f| app.build(f, &settle));
        assert!(!app.location_focused, "location field must lose focus");
        assert!(app.filter_focused_now, "filter field must gain focus");

        let mut rects = [Rect::default(); 32];
        let count = ui.damage_rects(&mut rects);
        assert!(count >= 1, "blurring location field must emit damage");

        assert!(
            rects[..count]
                .iter()
                .any(|r| { r.x <= 400. && r.x + r.w >= 400. && r.y <= 8. && r.y + r.h >= 40. }),
            "location blur must repaint the field background: {:?}",
            &rects[..count]
        );
        if let Ok(snap) = ui.snapshot() {
            let _ = ui.activate(&snap);
        }
        frame(&mut app, &mut ui, &settle);
        assert!(app.filter_focused, "filter field must remain focused");

        // 3. Dismiss `filter` via Escape: `handle_shortcuts` clears focus
        // before `build_toolbar`, so `filter` builds unfocused on the Escape
        // frame itself and must emit damage covering its outer focus halo.
        let mut esc = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        esc.push_key(optics_ui::key::ESCAPE, true, false);
        ui.frame(&esc, |f| app.build(f, &esc));
        assert!(!app.filter_focused_now, "filter field must lose focus");
        let count = ui.damage_rects(&mut rects);
        assert!(count >= 1, "blurring filter field must emit damage");
        let covers_filter_halo = rects[..count].iter().any(|r| {
            r.x <= 800.0 && r.x + r.w >= 800.0 && r.y <= 7.0 && r.y + r.h >= 41.0 && r.h > 32.0
        });
        assert!(
            covers_filter_halo,
            "filter blur damage {:?} must cover outer border halo (y <= 7..>= 41)",
            &rects[..count]
        );
    }
}
