//! Keep the information popover in the root ID scope in both preview hosts.
use super::{BUTTON, HEADER};
use crate::icons::{IconSet, ids};
use crate::theme::Tones;
use arca_engine::Preview;
use optics_ui::{Align, Band, Frame, Input, Insets, KeyEvent, Rect, Response, key};

const ID: &str = "quick-look-info";

pub(super) fn dismiss(f: &mut Frame) {
    if f.place_is_open(ID) {
        f.place_close(ID);
    }
}

pub(crate) fn handle_key(f: &mut Frame, input: &Input, event: KeyEvent) -> bool {
    if (event.key == key::char('i') && input.mods() == 0)
        || (event.key == key::ESCAPE && f.place_is_open(ID))
    {
        f.consume_key(event.key);
        if !event.repeat {
            f.place_toggle(ID);
        }
        return true;
    }
    false
}

pub(super) struct FileInfo {
    open: bool,
    trigger: Response,
}

impl FileInfo {
    pub(super) fn new(f: &Frame) -> Self {
        Self {
            open: f.place_is_open(ID),
            trigger: Response::default(),
        }
    }

    pub(super) fn button(&mut self, f: &mut Frame, icons: &IconSet) {
        self.trigger = icons.tool(f, ids::Info, "File information (I)", BUTTON, self.open);
    }

    pub(super) fn show(self, f: &mut Frame, tones: &Tones, data: &Preview, bounds: Rect) {
        if self.trigger.clicked {
            f.place_toggle(ID);
        }
        if !f.place_is_open(ID) {
            return;
        }

        const MARGIN: f32 = 8.;
        const PAD: f32 = 14.;
        const LABEL: f32 = 84.;
        let mut opts = crate::menus::popover_opts(tones, self.trigger.rect);
        // Keep the trigger inside the anchor for a second click to toggle it off.
        opts.rect.h += (HEADER - BUTTON) / 2.;
        opts.band = Band::Modal;
        opts.anchor_align = Align::Center;
        opts.bounds = Rect {
            x: bounds.x + MARGIN,
            y: bounds.y + HEADER,
            w: (bounds.w - 2. * MARGIN).max(1.),
            h: (bounds.h - HEADER - MARGIN).max(1.),
        };
        opts.layout.width = 284_f32.min(opts.bounds.w);
        opts.layout.min_width = 0.;
        opts.layout.max_height = opts.bounds.h;
        opts.layout.padding = Insets::ZERO;
        opts.layout.border_width = 0.;
        opts.layout.bg = tones.card;
        let width = (opts.layout.width - 2. * PAD).max(1.);

        f.place(ID, &opts, |f| {
            f.push_id(&data.path);
            f.scroll_area("preview-facts")
                .flex(1.)
                .padding(PAD)
                .show(|f| {
                    f.column().cross(Align::Stretch).gap(9.).show(|f| {
                        for (label, value) in &data.facts {
                            f.row().cross(Align::Start).show(|f| {
                                f.text(label)
                                    .width(LABEL)
                                    .size(12.)
                                    .color(tones.muted)
                                    .show();
                                f.text(value)
                                    .size(12.)
                                    .weight(500.)
                                    .wrap(true)
                                    .max_width((width - LABEL).max(1.))
                                    .show();
                            });
                        }
                        f.text(&data.path)
                            .size(12.)
                            .color(tones.muted)
                            .wrap(true)
                            .max_width(width)
                            .show();
                    });
                });
            f.pop_id();
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::{click, fixture, open_preview, press};
    use optics_ui::key;

    #[test]
    fn embedded_information_dismisses_before_the_preview_and_resets_on_space() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().unwrap();
        ui.set_reduced_motion(true);
        open_preview(&mut app, &mut ui);
        let button = ui
            .snapshot()
            .unwrap()
            .accessibility_nodes()
            .into_iter()
            .find(|n| n.name.as_deref() == Some("File information (I)"))
            .unwrap()
            .bounds;
        let info_visible = |ui: &mut optics_ui::Ui| {
            ui.snapshot()
                .unwrap()
                .accessibility_nodes()
                .iter()
                .any(|n| n.name.as_deref() == Some("Modified"))
        };
        assert!(!info_visible(&mut ui));
        click(
            &mut app,
            &mut ui,
            (1040., 700.),
            (button.x + 10., button.y + 10.),
        );
        assert!(info_visible(&mut ui));
        press(&mut app, &mut ui, key::ESCAPE, 0);
        assert!(app.preview.modal());
        assert!(!info_visible(&mut ui));
        press(&mut app, &mut ui, key::char('i'), 0);
        assert!(info_visible(&mut ui));
        press(&mut app, &mut ui, key::char(' '), 0);
        assert!(!app.preview.target_open);
        open_preview(&mut app, &mut ui);
        assert!(!info_visible(&mut ui));
    }
}
