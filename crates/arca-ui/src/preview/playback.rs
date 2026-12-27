//! The transport is a child of the original artwork so virtualization,
//! scrolling and clipping affect both in exactly the same way.
use crate::audio::AudioPreview;
use optics_ui::{Align, Color, Frame, IconId, IconPath, Ui, VectorIcon};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Playback {
    pub track: Option<AudioPreview>,
    // Quantized to one percent. Each of the 202 possible glyphs is
    // registered at most once per UI context, on first use.
    glyphs: HashMap<(bool, u8), IconId>,
}

impl Playback {
    pub fn release(&mut self, ui: &mut Ui) {
        self.track = None;
        for (_, id) in self.glyphs.drain() {
            ui.unregister_icon(id);
        }
    }

    pub fn artwork<R>(
        &mut self,
        f: &mut Frame,
        path: &str,
        size: f32,
        draw: impl FnOnce(&mut Frame) -> R,
    ) -> R {
        let Some(track) = self.track.as_mut().filter(|t| t.path() == path) else {
            return draw(f);
        };
        let paused = track.paused();
        let percent = (100.0 * track.progress()).round() as u8;
        let icon = *self.glyphs.entry((paused, percent)).or_insert_with(|| {
            f.register_icon(&transport(paused, percent))
                .unwrap_or_default()
        });
        f.stack()
            .width(size)
            .height(size)
            .align(Align::Center)
            .cross(Align::Center)
            .show(|f| {
                let opacity = f.opacity();
                f.set_opacity(opacity * 0.42);
                let art = draw(f);
                f.set_opacity(opacity);
                let label = if paused {
                    "Play preview"
                } else {
                    "Pause preview"
                };
                let diameter = size.min(38.0);
                let button = f
                    .row()
                    .id_label("audio-transport", label)
                    .width(diameter)
                    .height(diameter)
                    .align(Align::Center)
                    .cross(Align::Center)
                    .corner_radii(diameter / 2.0)
                    .tooltip(label)
                    .show(|f| f.icon(icon, diameter))
                    .0;
                if button.clicked {
                    track.toggle_pause();
                    optics_app::Application::request_frame();
                }
                art
            })
    }
}

fn transport(paused: bool, percent: u8) -> VectorIcon {
    let white = Color::rgba(255, 255, 255, 255);
    let symbol = if paused {
        IconPath::new()
            .move_to(9., 6.8)
            .line_to(17., 12.)
            .line_to(9., 17.2)
            .close()
    } else {
        IconPath::new().rect(8., 7.5, 3., 9.).rect(13., 7.5, 3., 9.)
    };
    let mut arc = IconPath::new().move_to(12., 1.5);
    for step in 1..=percent {
        let angle = std::f32::consts::TAU * f32::from(step) / 100.;
        arc = arc.line_to(12. + 10.5 * angle.sin(), 12. - 10.5 * angle.cos());
    }
    let icon = VectorIcon::new()
        .fill_colored(
            IconPath::new().circle(12., 12., 12.),
            Color::rgba(8, 14, 28, 220),
        )
        .stroke_colored(IconPath::new().circle(12., 12., 10.5), white.with_alpha(95))
        .fill_colored(symbol, white);
    if percent == 0 {
        icon
    } else {
        icon.stroke_colored(arc, white)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_and_both_transport_states_register_at_all_percentages() {
        let mut ui = Ui::headless().unwrap();
        for paused in [true, false] {
            for percent in 0..=100 {
                let icon = ui.register_icon(&transport(paused, percent));
                assert!(icon.is_some(), "{percent}% paused={paused}");
            }
        }
    }
}
