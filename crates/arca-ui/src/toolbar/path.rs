//! The address is one text field. Folder navigation has separate controls.
use super::*;
use optics_ui::MouseButton::Left;
use std::path::Path;

pub(super) fn editor(
    app: &mut UiApp,
    f: &mut Frame,
    events: &Input,
    style: Style,
    tones: &Tones,
    width: f32,
) {
    let editing = (app.location_focused && app.pending_focus != Some(FocusTarget::Filter))
        || app.pending_focus == Some(FocusTarget::Location);
    let path = app.state.display_path();
    if !editing && app.location.as_str() != path {
        app.location.set(path);
    }
    let style = style
        .with_border_width(0.0)
        .with_accent(tones.muted)
        .with_bg(if editing {
            tones.location_focus_bg
        } else {
            tones.content
        });
    let field = f
        .field("location", &mut app.location)
        .width(width)
        .height(CONTROL)
        .style(style)
        .placeholder("Enter a path")
        .accept_tab(true)
        .submit_on_enter(true)
        .rest_at_end(true);
    let resp = if width >= 104.0 {
        field.leading(app.icons.id(ids::Folder), 16.0)
    } else {
        field
    }
    .show();
    // Optics selects on press if select_all_on_focus is enabled, which
    // prevents a drag from starting. Wait for a plain click to finish.
    if events.mouse_pressed(Left) {
        app.location_press =
            (resp.pressed && !editing && events.mods() == 0).then(|| events.cursor());
    }
    if let Some((x, y)) = app.location_press.take() {
        let (cx, cy) = events.cursor();
        if resp.focused
            && !resp.changed
            && events.pressed_keys().next().is_none()
            && (cx - x).hypot(cy - y) < 4.0
        {
            if events.mouse_released(Left) && resp.hovered {
                f.textedit_set_selection("location", 0, u32::MAX);
                optics_app::Application::request_frame();
            } else if events.mouse_down(Left) {
                app.location_press = Some((x, y));
            }
        }
    }
    app.location_focused_now = resp.focused;
    if app.pending_focus == Some(FocusTarget::Location) {
        if !app.location_focused {
            f.textedit_set_selection("location", 0, u32::MAX);
        }
        if f.focus("location") {
            app.pending_focus = None;
            app.location_focused_now = true;
        }
    }
    if resp.changed {
        app.cancel_location_request();
        app.location_completion = None;
    }
    if resp.submitted {
        app.submit_location(f);
    } else if resp.tabbed {
        app.complete_location(f);
    }
}

fn name(path: &Path) -> &str {
    path.file_name().and_then(|s| s.to_str()).unwrap_or("/")
}

pub(crate) fn parents(app: &mut UiApp, f: &mut Frame, tones: &Tones) {
    const ID: &str = "parent-folders";
    let Some((anchor, root, opening)) = app.ancestors.take() else {
        if f.place_is_open(ID) {
            f.place_close(ID);
        }
        return;
    };
    if opening {
        f.place_open(ID);
    }
    if !f.place_is_open(ID) {
        return;
    }
    let mut target = None;
    let mut opts = crate::menus::popover_opts(tones, anchor);
    opts.layout.border_width = 0.;
    let height =
        (root.ancestors().count() as f32 * 34.0 + 4.0).min((app.viewport.1 - 130.0).max(36.0));
    opts.layout.width = 240.0_f32.min(app.viewport.0 - 16.0);
    f.place(ID, &opts, |f| {
        f.scroll_area("parents-scroll").height(height).show(|f| {
            f.column().cross(Align::Stretch).gap(2.0).show(|f| {
                for path in root.ancestors() {
                    let full = path.to_string_lossy();
                    if f.item(name(path))
                        .id(&full)
                        .icon(app.icons.id(ids::Folder), 16.)
                        .height(CONTROL)
                        .ellipsis()
                        .show()
                        .clicked
                    {
                        target = Some(full.into_owned());
                    }
                }
            });
        });
    });
    if let Some(path) = target {
        f.place_close(ID);
        app.navigate_to(&path);
    } else {
        app.ancestors = Some((anchor, root, false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{click, fixture, frame, press, settle_for};
    use optics_ui::{A11yRole, Ui, key, mods};

    const SIZE: (f32, f32) = (1040., 700.);

    fn address(ui: &mut Ui) -> Rect {
        ui.snapshot()
            .unwrap()
            .accessibility_nodes()
            .into_iter()
            .find(|node| node.role == A11yRole::TextField)
            .expect("the path is editable even before it has focus")
            .bounds
    }

    fn type_text(app: &mut UiApp, ui: &mut Ui, text: &str) {
        let mut input = Input::new(SIZE, 1. / 60.);
        input.set_text(text);
        frame(app, ui, &input);
    }

    #[test]
    fn first_click_selects_the_path_after_each_blur() {
        let (dir, mut app) = fixture();
        let mut ui = Ui::headless().unwrap();
        settle_for(&mut app, &mut ui, 3);
        let field = address(&mut ui);
        for offset in [60., field.w - 16.] {
            click(&mut app, &mut ui, SIZE, (field.x + offset, 24.));
            type_text(&mut app, &mut ui, "new");
            assert_eq!(app.location.as_str(), "new");
            assert_eq!(app.state.cwd(), dir.str());
            press(&mut app, &mut ui, key::ESCAPE, 0);
            assert_eq!(app.location.as_str(), dir.str());
        }
    }

    #[test]
    fn double_click_selects_the_last_word_at_the_end_of_the_path() {
        let (dir, mut app) = fixture();
        app.state.navigate(dir.join("sub").to_str().unwrap());
        let mut ui = Ui::headless().unwrap();
        settle_for(&mut app, &mut ui, 3);
        let field = address(&mut ui);
        let end = (field.x + field.w - 16., 24.);
        click(&mut app, &mut ui, SIZE, end);
        click(&mut app, &mut ui, SIZE, end);
        type_text(&mut app, &mut ui, "other");
        assert_eq!(app.location.as_str(), dir.join("other").to_str().unwrap());
    }

    #[test]
    fn first_drag_keeps_the_partial_selection() {
        let (dir, mut app) = fixture();
        let mut ui = Ui::headless().unwrap();
        settle_for(&mut app, &mut ui, 3);
        let field = address(&mut ui);
        for (offset, pressed, down) in
            [(55., true, true), (100., false, true), (100., false, false)]
        {
            let mut input = Input::new(SIZE, 1. / 60.);
            input.set_cursor(field.x + offset, 24.);
            input.set_mouse_pressed(Left, pressed);
            input.set_mouse_down(Left, down);
            input.set_mouse_released(Left, !down);
            frame(&mut app, &mut ui, &input);
        }
        type_text(&mut app, &mut ui, "X");
        let draft = app.location.as_str();
        let (before, after) = draft.split_once('X').unwrap();
        assert!(!before.is_empty() && !after.is_empty());
        assert!(dir.str().starts_with(before) && dir.str().ends_with(after));
        assert!(before.len() + after.len() < dir.str().len());
    }

    #[test]
    fn blank_space_after_a_short_path_accepts_input_without_resizing() {
        let (_dir, mut app) = fixture();
        app.state.navigate("/");
        let mut ui = Ui::headless().unwrap();
        settle_for(&mut app, &mut ui, 3);
        let field = address(&mut ui);
        assert_eq!(field.w, 560.);
        let point = (field.x + field.w - 16., field.y + field.h / 2.);
        let mut hover = Input::new(SIZE, 1. / 60.);
        hover.set_cursor(point.0, point.1);
        frame(&mut app, &mut ui, &hover);
        assert_eq!(ui.cursor_hint(), optics_ui::CursorHint::Text);
        click(&mut app, &mut ui, SIZE, point);
        settle_for(&mut app, &mut ui, 2);
        assert!(app.location_focused);
        assert_eq!(address(&mut ui), field);
        click(&mut app, &mut ui, SIZE, (point.0 - 24., point.1));
        type_text(&mut app, &mut ui, "tmp");
        assert_eq!(app.location.as_str(), "/tmp");
        assert_eq!(app.state.cwd(), "/");
    }

    #[test]
    fn clicking_inside_the_path_places_the_caret_and_never_navigates() {
        let (dir, mut app) = fixture();
        let sub = dir.join("sub");
        let path = sub.to_str().unwrap();
        app.state.navigate(path);
        let mut ui = Ui::headless().unwrap();
        settle_for(&mut app, &mut ui, 3);
        let field = address(&mut ui);
        assert_eq!(app.location.as_str(), path);
        assert!(field.w > 0. && field.x + field.w < 800.);
        for offset in [55., 100.] {
            click(&mut app, &mut ui, SIZE, (field.x + 40., 24.));
            click(&mut app, &mut ui, SIZE, (field.x + offset, 24.));
            settle_for(&mut app, &mut ui, 2);
            assert!(app.location_focused);
            assert_eq!(address(&mut ui).x, field.x);
            type_text(&mut app, &mut ui, "X");
            let draft = app.location.as_str().into_owned();
            assert_eq!(draft.replace('X', ""), path);
            assert!(
                draft.contains('X') && !draft.starts_with('X') && !draft.ends_with('X'),
                "{draft}"
            );
            assert_eq!(app.state.cwd(), path);
            press(&mut app, &mut ui, key::ESCAPE, 0);
            assert!(!app.location_focused);
            assert_eq!(app.location.as_str(), path);
        }
    }

    #[test]
    fn shortcut_replaces_the_path_and_blur_discards_an_unsubmitted_edit() {
        let (dir, mut app) = fixture();
        let mut ui = Ui::headless().unwrap();
        settle_for(&mut app, &mut ui, 3);
        press(&mut app, &mut ui, key::char('l'), mods::CTRL);
        type_text(&mut app, &mut ui, "draft");
        press(&mut app, &mut ui, key::char('l'), mods::CTRL);
        assert_eq!(app.location.as_str(), "draft");
        type_text(&mut app, &mut ui, "sub");
        assert_eq!(app.location.as_str(), "sub");
        assert_eq!(app.state.cwd(), dir.str());
        press(&mut app, &mut ui, key::RETURN, 0);
        settle_for(&mut app, &mut ui, 2);
        assert_eq!(app.location.as_str(), dir.join("sub").to_str().unwrap());
        assert!(!app.location_focused);
        press(&mut app, &mut ui, key::char('l'), mods::CTRL);
        type_text(&mut app, &mut ui, "unsent");
        click(&mut app, &mut ui, SIZE, (580., 380.));
        settle_for(&mut app, &mut ui, 2);
        assert!(!app.location_focused);
        assert_eq!(app.location.as_str(), app.state.cwd());
    }

    #[test]
    fn parent_menu_navigates_independently_of_the_text_field() {
        let (dir, mut app) = fixture();
        let sub = dir.join("sub");
        app.state.navigate(sub.to_str().unwrap());
        let mut ui = Ui::headless().unwrap();
        settle_for(&mut app, &mut ui, 3);
        for label in [
            "Choose a parent folder",
            dir.file_name().unwrap().to_str().unwrap(),
        ] {
            let bounds = ui
                .snapshot()
                .unwrap()
                .accessibility_nodes()
                .into_iter()
                .find(|node| node.name.as_deref() == Some(label))
                .unwrap_or_else(|| panic!("missing {label}"))
                .bounds;
            click(
                &mut app,
                &mut ui,
                SIZE,
                (bounds.x + 8., bounds.y + bounds.h / 2.),
            );
            settle_for(&mut app, &mut ui, 3);
        }
        assert!(app.ancestors.is_none());
        assert_eq!(app.state.cwd(), dir.str());
        assert_eq!(app.location.as_str(), dir.str());
        assert!(!app.location_focused);
    }

    #[test]
    fn field_and_pane_stay_aligned_when_resizing_or_hiding_the_sidebar() {
        let (dir, mut app) = fixture();
        let deep = dir.join("long folder name ".repeat(12));
        std::fs::create_dir(&deep).unwrap();
        app.state.navigate(deep.to_str().unwrap());
        let mut ui = Ui::headless().unwrap();
        for (width, sidebar, hidden) in [
            (1040., 176., false),
            (720., 144., false),
            (720., 360., false),
            (1040., 280., true),
            (719., 280., false),
            (300., 176., false),
        ] {
            app.sidebar_width = sidebar;
            app.sidebar.hidden = hidden;
            let input = Input::new((width, 480.), 1. / 60.);
            for _ in 0..3 {
                frame(&mut app, &mut ui, &input);
            }
            let field = address(&mut ui);
            let nodes = ui.snapshot().unwrap().accessibility_nodes();
            let mut right = 0.;
            for name in [
                "Toggle sidebar",
                "Back",
                "Forward",
                "Go up one level",
                "Choose a parent folder",
            ] {
                if let Some(node) = nodes.iter().find(|node| node.name.as_deref() == Some(name)) {
                    let bounds = node.bounds;
                    assert!(
                        bounds.x >= right && bounds.w >= 24. && bounds.h == CONTROL,
                        "{name}: {bounds:?}"
                    );
                    right = bounds.x + bounds.w;
                }
            }
            assert!(right <= field.x, "navigation at {right}, address {field:?}");
            if app.sidebar_inline() {
                assert!(
                    (field.x + PAD - (sidebar + crate::layout::SPLIT + 16.)).abs() < 1.,
                    "{field:?}"
                );
            } else {
                assert!(field.x <= 180., "{field:?}");
            }
            assert!(
                field.w <= 560. && field.x + field.w < width - 160.,
                "{field:?}"
            );
            assert!(ui.stats().overflow.is_empty());
            assert_eq!(app.location.as_str(), deep.to_str().unwrap());
        }
    }
}
