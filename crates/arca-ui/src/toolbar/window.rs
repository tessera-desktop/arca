//! Window controls shared by the single-tab toolbar, tab strip and chooser.
use crate::icons::{IconSet, ids};
use optics_ui::{Align, CursorHint, Frame, Input, MouseButton};
use optics_window::{DecorationMode, ResizeEdge, WindowState};

const SIZE: f32 = 28.0;
const GAP: f32 = 2.0;

/// Read the applied configuration on each frame. The compositor can change
/// capabilities or maximize the window without a click inside Arca.
#[derive(Clone, Copy)]
pub(crate) struct Controls(WindowState);

impl Controls {
    pub(crate) fn current() -> Self {
        let mut state = optics_window::window_state();
        // Headless frames have no native configuration. Exercise the full
        // client layout there too.
        if state.decoration == DecorationMode::None {
            state.decoration = DecorationMode::Client;
            state.can_minimize = true;
            state.can_maximize = true;
        }
        Self(state)
    }

    pub(crate) fn width(self) -> f32 {
        if !self.0.needs_client_frame() {
            return 0.0;
        }
        SIZE + (SIZE + GAP) * (f32::from(self.0.can_minimize) + f32::from(self.0.can_maximize))
    }

    /// Return a close request to the owner so the portal can cancel first.
    pub(crate) fn show(self, f: &mut Frame, icons: IconSet) -> bool {
        if !self.0.needs_client_frame() {
            return false;
        }
        f.row()
            .width(self.width())
            .height(SIZE)
            .cross(Align::Center)
            .gap(GAP)
            .show_flat(|f| {
                if self.0.can_minimize && icons.button(f, ids::Minimize, "Minimize", SIZE) {
                    optics_window::window_minimize();
                }
                if self.0.can_maximize {
                    if self.0.maximized {
                        if icons.button(f, ids::Restore, "Restore", SIZE) {
                            optics_window::window_unmaximize();
                        }
                    } else if icons.button(f, ids::Maximize, "Maximize", SIZE) {
                        optics_window::window_maximize();
                    }
                }
                icons.button(f, ids::X, "Close", SIZE)
            })
    }

    /// Only call for a press in the title bar outside all interactive targets.
    pub(crate) fn titlebar(self, input: &Input) {
        if !self.0.needs_client_frame() {
            return;
        }
        if !self.0.maximized && resize_hit(input).is_some() {
            return;
        }
        if input.mouse_pressed(MouseButton::Left) {
            optics_window::window_start_move();
        } else if input.mouse_pressed(MouseButton::Right) && self.0.can_show_window_menu {
            let (x, y) = input.cursor();
            let _ = optics_window::window_show_window_menu(x as i32, y as i32);
        }
    }
}

/// A client-decorated Wayland window must initiate its own edge grabs.
pub(crate) fn resize(frame: &mut Frame, input: &Input) {
    let state = optics_window::window_state();
    if state.needs_client_frame()
        && !state.maximized
        && let Some((edge, cursor)) = resize_hit(input)
    {
        frame.set_cursor_hint(cursor);
        if input.mouse_pressed(MouseButton::Left) {
            optics_window::window_start_resize(edge);
        }
    }
}

pub(crate) fn resize_hit(input: &Input) -> Option<(ResizeEdge, CursorHint)> {
    use ResizeEdge::*;
    let (x, y) = input.cursor();
    let (w, h) = input.display_size();
    if !(0.0..w).contains(&x) || !(0.0..h).contains(&y) {
        return None;
    }
    Some(match (x < 5., x >= w - 5., y < 5., y >= h - 5.) {
        (true, _, true, _) => (TopLeft, CursorHint::ResizeNwse),
        (_, true, _, true) => (BottomRight, CursorHint::ResizeNwse),
        (true, _, _, true) => (BottomLeft, CursorHint::ResizeNesw),
        (_, true, true, _) => (TopRight, CursorHint::ResizeNesw),
        (true, _, _, _) => (Left, CursorHint::ResizeEw),
        (_, true, _, _) => (Right, CursorHint::ResizeEw),
        (_, _, true, _) => (Top, CursorHint::ResizeNs),
        (_, _, _, true) => (Bottom, CursorHint::ResizeNs),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_frames_and_window_capabilities_control_chrome() {
        let mut state = WindowState {
            decoration: DecorationMode::Native,
            can_minimize: true,
            can_maximize: true,
            ..Default::default()
        };
        assert_eq!(Controls(state).width(), 0.0);
        state.decoration = DecorationMode::Client;
        assert_eq!(Controls(state).width(), 3.0 * SIZE + 2.0 * GAP);
        state.can_maximize = false;
        assert_eq!(Controls(state).width(), 2.0 * SIZE + GAP);
        state.can_minimize = false;
        assert_eq!(Controls(state).width(), SIZE);
        state.fullscreen = true;
        assert_eq!(Controls(state).width(), 0.0);
    }
}
