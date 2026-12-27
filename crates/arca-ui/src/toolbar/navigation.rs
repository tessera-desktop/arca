//! History and directory hierarchy are separate groups. Inside a group the
//! buttons share a background, with independent hit areas and hover feedback.
use super::*;
use crate::icons::{AssetId, IconSet};
use optics_ui::{CornerRadii, Response};
use std::path::Path;

const ARROW: f32 = 28.0;
const MENU: f32 = 24.0;
const GROUP_GAP: f32 = 8.0;
const RADIUS: f32 = 8.0;

struct Buttons<'a> {
    icons: IconSet,
    tones: &'a Tones,
    arrow: f32,
    menu_open: bool,
}

type Action = (AssetId, &'static str, bool);

impl Buttons<'_> {
    fn button(
        &self,
        f: &mut Frame,
        (asset, name, enabled): Action,
        width: f32,
        corners: CornerRadii,
    ) -> Response {
        let chevron = asset == ids::ChevronDown;
        let active = chevron && self.menu_open;
        let tones = self.tones;
        let bg = if active {
            tones.nav_selected
        } else {
            Color::TRANSPARENT
        };
        let ink = if !enabled {
            tones.toolbar.lerp(tones.muted, 0.4)
        } else if chevron && !active {
            tones.muted
        } else {
            f.theme().fg()
        };
        let button = f
            .row()
            .id_label(name, name)
            .width(width)
            .height(CONTROL)
            .align(Align::Center)
            .cross(Align::Center)
            .disabled(!enabled)
            .corner_radii(corners)
            .bg(bg)
            .style(
                Style::new()
                    .with_bg_hover(if active { bg } else { tones.row_hover })
                    .with_bg_pressed(tones.nav_selected),
            );
        let button = if self.menu_open || !enabled {
            button
        } else {
            button.tooltip(name)
        };
        button
            .show(|f| {
                f.push_style(Style::new().with_fg(ink));
                self.icons.icon(f, asset, if chevron { 14. } else { 18. });
                f.pop_style();
            })
            .0
    }

    fn group(
        &self,
        f: &mut Frame,
        main: Action,
        other: Option<Action>,
    ) -> (Response, Option<Response>) {
        let extra = match other {
            Some((ids::ChevronDown, ..)) => MENU,
            Some(_) => self.arrow,
            None => 0.0,
        };
        let corners = if other.is_some() {
            CornerRadii::left(RADIUS)
        } else {
            CornerRadii::uniform(RADIUS)
        };
        f.row()
            .width(self.arrow + extra)
            .height(CONTROL)
            .gap(0.0)
            .bg(self.tones.nav_group)
            .corner_radii(CornerRadii::uniform(RADIUS))
            .show_flat(|f| {
                let first = self.button(f, main, self.arrow, corners);
                let second =
                    other.map(|action| self.button(f, action, extra, CornerRadii::right(RADIUS)));
                (first, second)
            })
    }
}

pub(super) fn build(app: &mut UiApp, f: &mut Frame, tones: &Tones, left: f32) -> f32 {
    let width = app.viewport.0;
    let forward = width >= crate::layout::INLINE_FORWARD;
    let up = width >= crate::layout::INLINE_UP;
    let menu = width >= 480.0;
    let (space, arrow, gap, trailing) = if app.sidebar_inline() {
        // Keep the address aligned with the grid. Even at the narrowest
        // sidebar, each control retains a 24 × 32 target.
        let space = app.pane_start() + PANE_INSET - PAD - GAP - left;
        let gap = (space - MENU - 3.0 * 24.0).min(GROUP_GAP);
        let arrow = ((space - MENU - gap - PAD) / 3.0)
            .floor()
            .clamp(24.0, ARROW);
        let trailing = (space - MENU - gap - 3.0 * arrow).min(PAD);
        (space, arrow, gap, trailing)
    } else {
        let arrows = 1.0 + f32::from(forward) + f32::from(up);
        let space = arrows * ARROW
            + if up { GROUP_GAP } else { 0.0 }
            + if menu { MENU } else { 0.0 }
            + 2.0 * GAP;
        (space, ARROW, GROUP_GAP, GAP)
    };

    let buttons = Buttons {
        icons: app.icons,
        tones,
        arrow,
        menu_open: app.ancestors.is_some(),
    };
    if !menu {
        app.ancestors = None;
    }
    f.row()
        .width(space)
        .height(CONTROL)
        .gap(gap)
        .padding(Insets {
            right: trailing,
            ..Insets::ZERO
        })
        .align(Align::End)
        .cross(Align::Center)
        .show(|f| {
            let (back, forward) = buttons.group(
                f,
                (ids::ArrowLeft, "Back", app.state.can_go_back()),
                forward.then_some((ids::ArrowRight, "Forward", app.state.can_go_forward())),
            );
            if back.clicked {
                app.go_back();
            }
            if forward.is_some_and(|r| r.clicked) {
                app.go_forward();
            }
            if !up {
                return;
            }
            let parent = Path::new(app.state.display_path()).parent();
            let (up, more) = buttons.group(
                f,
                (ids::ArrowUp, "Go up one level", parent.is_some()),
                menu.then_some((ids::ChevronDown, "Choose a parent folder", parent.is_some())),
            );
            if up.clicked {
                app.go_up();
            } else if let Some(more) = more {
                // Keep the popover attached to the full pair during resize.
                let mut anchor = up.rect;
                anchor.w += more.rect.w;
                anchor.h += GAP;
                if more.clicked {
                    app.ancestors = parent
                        .filter(|_| !buttons.menu_open)
                        .map(|p| (anchor, p.to_owned(), true));
                } else if let Some((position, root, _)) = &mut app.ancestors {
                    if Some(root.as_path()) == parent {
                        *position = anchor;
                    } else {
                        app.ancestors = None;
                    }
                }
            }
        });
    left + space + GAP
}

#[cfg(test)]
mod tests {
    use crate::layout::{CONTROL, MAX_SIDEBAR, MIN_SIDEBAR};
    use crate::test_support::{click, fixture, settle_for};
    use optics_ui::{A11yNode, Ui, a11y_flags};

    fn control(ui: &mut Ui, label: &str) -> A11yNode {
        ui.snapshot()
            .unwrap()
            .accessibility_nodes()
            .into_iter()
            .find(|node| node.name.as_deref() == Some(label))
            .unwrap_or_else(|| panic!("missing {label}"))
    }

    #[test]
    fn groups_share_edges_only_inside_each_pair() {
        let (_dir, mut app) = fixture();
        let mut ui = Ui::headless().unwrap();
        for width in [MIN_SIDEBAR, 176., MAX_SIDEBAR] {
            app.sidebar_width = width;
            settle_for(&mut app, &mut ui, 3);
            let [toggle, back, forward, up, more] = [
                "Toggle sidebar",
                "Back",
                "Forward",
                "Go up one level",
                "Choose a parent folder",
            ]
            .map(|name| control(&mut ui, name).bounds);
            assert!(back.x - (toggle.x + toggle.w) >= 4.);
            assert_eq!(back.x + back.w, forward.x);
            assert!(up.x - (forward.x + forward.w) >= 4.);
            assert_eq!(up.x + up.w, more.x);
            for r in [back, forward, up, more] {
                assert_eq!(r.h, CONTROL);
                assert_eq!(r.y, toggle.y);
                assert!(r.w >= 24.);
            }
        }
    }

    #[test]
    fn history_and_up_navigate_without_opening_the_menu_or_editing() {
        let (dir, mut app) = fixture();
        let sub = dir.join("sub");
        let sub = sub.to_str().unwrap();
        app.state.navigate(sub);
        let mut ui = Ui::headless().unwrap();
        settle_for(&mut app, &mut ui, 3);
        assert_ne!(control(&mut ui, "Forward").flags & a11y_flags::DISABLED, 0);
        for (label, destination) in [
            ("Back", dir.str()),
            ("Forward", sub),
            ("Go up one level", dir.str()),
        ] {
            let button = control(&mut ui, label);
            assert_eq!(button.flags & a11y_flags::DISABLED, 0, "{label}");
            let r = button.bounds;
            click(
                &mut app,
                &mut ui,
                (1040., 700.),
                (r.x + r.w / 2., r.y + r.h / 2.),
            );
            settle_for(&mut app, &mut ui, 3);
            assert_eq!(app.state.cwd(), destination);
            assert!(app.ancestors.is_none());
            assert!(!app.location_focused);
        }
    }
}
