//! Browser tab strip using the optics-ui TabStrip pattern.

use optics_ui::patterns::{ComboBox, ComboBoxItem, TabAction, TabItem, TabStrip};
use optics_ui::{Align, Frame, Input, Insets};

use crate::app::UiApp;
use crate::icons::ids;
use crate::theme::Tones;

/// Add just enough path components to distinguish different locations.
fn tab_title(cwd: &str, tabs: &[arca_engine::state::TabState]) -> String {
    let full = std::path::Path::new(cwd);
    let mut start = full;
    while let Some(parent) = start.parent() {
        let suffix = full.strip_prefix(parent).expect("ancestor");
        if !tabs
            .iter()
            .any(|other| other.cwd != cwd && std::path::Path::new(&other.cwd).ends_with(suffix))
        {
            return suffix.to_string_lossy().into_owned();
        }
        start = parent;
    }
    cwd.to_owned()
}

// Tab strip padding and new-tab button, row margins, gaps and drag spacer.
const RESERVED: f32 = 60.0;
const PICKER: f32 = 76.0;

/// The caller has already set aside the CSD group. Keep the active tab
/// visible even when a narrow viewport also needs the overflow picker.
fn tab_window(width: f32, count: usize, active: usize) -> (std::ops::Range<usize>, f32) {
    let space = (width - RESERVED).max(1.0);
    let overflow = count as f32 * 104.0 > space;
    let available = if overflow { space - PICKER } else { space };
    let n = ((available / 104.0).floor() as usize).max(1).min(count);
    let first = (active.saturating_sub(n / 2)).min(count - n);
    (
        first..first + n,
        (available / n as f32 - 4.0).clamp(64.0, 180.0),
    )
}

pub(crate) fn build_tabs(app: &mut UiApp, frame: &mut Frame, input: &Input, tones: &Tones) {
    let icons = app.icons;
    let controls = crate::toolbar::window::Controls::current();
    frame
        .row()
        .height(crate::layout::TAB_BAR)
        .bg(tones.tab_bar)
        .gap(6.0)
        .padding(Insets::all(4.0))
        .cross(Align::Center)
        .show(|frame| {
            let active = app.state.active_tab_index();
            let all = app.state.tabs();
            let (range, max_width) =
                tab_window(app.viewport.0 - controls.width(), all.len(), active);
            let offset = range.start;
            let overflow = range.len() < all.len();
            let tabs: Vec<_> = all[range]
                .iter()
                .map(|tab| {
                    TabItem::new(tab_title(&tab.cwd, all))
                        .icon(icons.id(ids::Folder))
                        .closable(all.len() > 1)
                })
                .collect();
            let strip = TabStrip::new("main-tabs")
                .height(30.0)
                .min_tab_width(max_width.min(100.0))
                .max_tab_width(max_width)
                .show_new_button(true)
                .close_icon(icons.id(ids::X))
                .new_icon(icons.id(ids::Plus));

            frame.push_id(&format!("offset-{offset}"));
            let action = strip.show(frame, &tabs, active - offset);
            frame.pop_id();
            let mut picker_pressed = false;
            if overflow {
                let items: Vec<_> = all
                    .iter()
                    .enumerate()
                    .map(|(i, tab)| ComboBoxItem::new(format!("{}  {}", i + 1, tab.cwd)))
                    .collect();
                let mut selected = -1;
                let result = ComboBox::new("tab-picker")
                    .placeholder(format!("{}", all.len()))
                    .width(68.0)
                    .height(28.0)
                    .popup_width((app.viewport.0 - 20.0).min(420.0))
                    .show(frame, &items, &mut selected);
                picker_pressed = frame.response().hovered || frame.has_open_overlay();
                if result.changed
                    && let Ok(index) = usize::try_from(selected)
                {
                    app.switch_tab(index);
                }
            }

            match action {
                TabAction::Select(index) => app.switch_tab(offset + index),
                TabAction::Close(index) => app.close_tab(offset + index),
                TabAction::NewTab => app.new_tab(),
                // Post-removal coordinates straight from the optics-ui strip;
                // engine applies remove-then-insert verbatim.
                TabAction::Move(from, to) => app.move_tab(offset + from, offset + to),
                // Press frame inside the strip: no model change; the CSD
                // logic below only reads the flag to suppress the move grab.
                TabAction::PressedOnTab => {}
                TabAction::None => {}
            }

            // Remainder space in the tab strip (pure layout flex spacer, not a widget)
            frame.flex(1.0);
            frame.spacer(0.0);

            if controls.show(frame, icons) {
                optics_app::Application::quit();
            }

            // A press on a tab, its close affordance or the new button
            // belongs to the strip and must never start a window drag.
            let (x, y) = input.cursor();
            if !picker_pressed
                && !frame.has_open_overlay()
                && !matches!(action, TabAction::PressedOnTab)
                && (0.0..crate::layout::TAB_BAR).contains(&y)
                && (0.0..app.viewport.0 - 4.0 - controls.width()).contains(&x)
            {
                controls.titlebar(input);
            }
        });
}

#[cfg(test)]
mod tests {
    //! Behaviour tests for this module.
    //!
    //! Migrated out of the former monolithic `lib.rs::tests` block so each
    //! test lives next to the code it constrains.

    use crate::test_support::{fixture, frame};

    #[test]
    fn overflow_keeps_the_active_tab_reachable() {
        for width in [300.0, 640.0, 1040.0, 1440.0] {
            for active in 0..32 {
                let controls = crate::toolbar::window::Controls::current().width();
                let (range, w) = super::tab_window(width - controls, 32, active);
                assert!(range.contains(&active));
                assert!(
                    range.end <= 32
                        && range.len() as f32 * (w + 4.0)
                            + super::RESERVED
                            + super::PICKER
                            + controls
                            <= width
                );
            }
        }
    }

    #[test]
    fn shared_basename_gets_the_shortest_unique_suffix() {
        let (dir, mut app) = fixture();
        for name in ["one/src", "two/src"] {
            let path = dir.join(name);
            std::fs::create_dir_all(&path).unwrap();
            app.new_tab_at(path.to_str().unwrap());
        }
        assert_eq!(
            super::tab_title(app.state.cwd(), app.state.tabs()),
            "two/src"
        );
    }

    /// Drag-to-reorder end-to-end through the headless UI: press on the
    /// first tab, move past the 14px threshold onto the second tab's slot,
    /// release. The engine model must reflect the new order and the dragged
    /// tab must stay active. Tab rows live in the 30px strip inside the 38px
    /// bar; with min width 100 + close button, tab centres sit near
    /// y = 21 and x ≈ 58 / 168.
    #[test]
    fn tab_drag_reorder_updates_tab_order() {
        let (_dir, mut app) = fixture();
        let cwd = app.state.cwd().to_string();
        app.new_tab_at(&cwd); // second tab, same directory
        assert_eq!(app.state.tabs().len(), 2);
        let original_ids: Vec<u64> = app.state.tabs().iter().map(|t| t.id).collect();

        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &settle);
        }

        let mk_input = |x: f32, down: bool, pressed: bool, released: bool| {
            let mut i = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
            i.set_cursor(x, 21.0);
            i.set_mouse_down(optics_ui::MouseButton::Left, down);
            i.set_mouse_pressed(optics_ui::MouseButton::Left, pressed);
            i.set_mouse_released(optics_ui::MouseButton::Left, released);
            i
        };

        // Press on tab 0, hold; frames advance the drag state machine.
        let press = mk_input(58.0, true, true, false);
        frame(&mut app, &mut ui, &press);
        // Cross the threshold while held.
        let drag = mk_input(58.0, true, false, false);
        frame(&mut app, &mut ui, &drag);
        // Move into tab 1's slot while still held.
        let drag = mk_input(168.0, true, false, false);
        frame(&mut app, &mut ui, &drag);
        // Release: MOVE(0 -> 1) applies and tab 0 remains active.
        let release = mk_input(168.0, false, false, true);
        frame(&mut app, &mut ui, &release);

        let ids: Vec<u64> = app.state.tabs().iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![original_ids[1], original_ids[0]]);
        // The active tab follows its document: the new tab was active before
        // the drag and simply moved with the reorder (no SELECT fires).
        assert_eq!(app.state.active_tab_id(), original_ids[1]);
    }

    /// Hovering over a tab's close button and clicking it closes that tab.
    #[test]
    fn tab_close_button_closes_tab() {
        let (_dir, mut app) = fixture();
        let cwd = app.state.cwd().to_string();
        app.new_tab_at(&cwd);
        assert_eq!(app.state.tabs().len(), 2);
        let remaining_id = app.state.tabs()[1].id;

        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &settle);
        }

        // Tab 0 has cwd "arca-ui-test-..." which maxes out at max_tab_width = 180.
        // It starts at x = 7, so it spans x = 7..187; its close button is at x ≈ 165..181, y ≈ 21.
        let close_pt = (173.0, 21.0);
        let mut hover = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        hover.set_cursor(close_pt.0, close_pt.1);
        frame(&mut app, &mut ui, &hover);

        let mut press = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        press.set_cursor(close_pt.0, close_pt.1);
        press.set_mouse_down(optics_ui::MouseButton::Left, true);
        press.set_mouse_pressed(optics_ui::MouseButton::Left, true);
        frame(&mut app, &mut ui, &press);

        let mut release = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        release.set_cursor(close_pt.0, close_pt.1);
        release.set_mouse_released(optics_ui::MouseButton::Left, true);
        frame(&mut app, &mut ui, &release);

        for _ in 0..2 {
            frame(&mut app, &mut ui, &settle);
        }

        assert_eq!(app.state.tabs().len(), 1);
        assert_eq!(app.state.tabs()[0].id, remaining_id);
    }
}
