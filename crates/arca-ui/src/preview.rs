//! Quick Look plays audio inline and follows the selection in a separate window.

mod connection;
mod info;
mod playback;
mod size;
mod window;

pub(crate) use info::handle_key as handle_info_key;
pub use window::run_preview_window;

use arca_engine::{AppState, Preview, PreviewKind};
use optics_ui::motion::{Spring, SpringParams};
use optics_ui::{Align, Band, CornerRadii, Frame, Input, Insets, LayoutOpts, PlaceOpts, Rect};

use crate::icons::{ArtworkState, AssetId, IconSet, ids};
use crate::theme::{self, Tones};
use crate::thumbs::Picture;
use crate::toolbar::window::Controls;

pub(crate) fn navigation_step(key: i32) -> Option<i64> {
    use optics_ui::key;
    match key {
        key::LEFT | key::UP => Some(-1),
        key::RIGHT | key::DOWN => Some(1),
        _ => None,
    }
}

const PREVIEW_SPRING: SpringParams = SpringParams::critically_damped(320.0);

pub(crate) struct PreviewOverlay {
    pub(crate) data: Option<Preview>,
    pub(crate) target_open: bool,
    pub(crate) spring: Spring,
    pub(crate) progress: f32,
    /// Whether this presentation has already been registered in optics-ui's
    /// transient open-set.
    registered: bool,
    card_size: (f32, f32),
    /// Desktop entrypoints opt in. Embedded UIs and startup failures retain
    /// the same content in an in-window card.
    pub windowed: bool,
    window: Option<connection::Window>,
    playback: playback::Playback,
}

impl PreviewOverlay {
    pub fn new() -> PreviewOverlay {
        PreviewOverlay {
            data: None,
            target_open: false,
            spring: Spring::new(0.0),
            progress: 0.0,
            registered: false,
            card_size: (0., 0.),
            windowed: false,
            window: None,
            playback: Default::default(),
        }
    }

    pub fn audio_active(&self) -> bool {
        self.playback.track.is_some()
    }

    pub fn release(&mut self, ui: &mut optics_ui::Ui) {
        self.reset();
        self.playback.release(ui);
    }

    pub fn artwork<R>(
        &mut self,
        f: &mut Frame,
        path: &str,
        size: f32,
        draw: impl FnOnce(&mut Frame) -> R,
    ) -> R {
        self.playback.artwork(f, path, size, draw)
    }

    pub fn toggle(&mut self, state: &mut AppState) {
        if self.target_open || self.audio_active() {
            self.close();
            return;
        }
        let Some(path) = state.selected_path() else {
            state.set_status("Select an item to preview".into());
            return;
        };
        self.present(state, &path);
    }

    fn present(&mut self, state: &mut AppState, path: &str) {
        // A listing already carries the file type. Skip synchronous metadata
        // and prefix reads entirely when starting an audio stream.
        if state.selected_entry().is_some_and(|e| {
            e.file_type == arca_engine::entry::FileType::Regular
                && e.mime_type.starts_with("audio/")
        }) {
            self.play(state, path);
            return;
        }
        if self.windowed {
            let result = match &mut self.window {
                Some(window) => window.update(path, state.theme),
                None => connection::Window::open(path, state.theme).map(|window| {
                    self.window = Some(window);
                }),
            };
            if result.is_ok() {
                self.target_open = true;
                return;
            }
            self.fallback();
        }
        let data = Preview::load(path);
        if data.kind == PreviewKind::Audio {
            self.play(state, path);
        } else {
            self.data = Some(data);
            self.target_open = true;
        }
    }

    fn play(&mut self, state: &mut AppState, path: &str) {
        self.reset();
        match crate::audio::AudioPreview::start(path) {
            Ok(track) => self.playback.track = Some(track),
            Err(error) => state.set_status(error),
        }
        optics_app::Application::request_frame();
    }

    fn fallback(&mut self) {
        self.windowed = false;
        self.window = None;
        self.data = None;
    }

    pub fn modal(&self) -> bool {
        self.target_open && self.window.is_none()
    }

    pub fn poll_window(&mut self, state: &mut AppState) -> bool {
        let mut moved = false;
        while let Some(window) = &self.window {
            match window.events.try_recv() {
                Ok(connection::Event::Step(step)) if !state.is_navigating() => {
                    state.move_selection_ext(step, false);
                    moved = true;
                }
                Ok(connection::Event::Step(_)) => (),
                Ok(connection::Event::Closed) => self.close(),
                Ok(connection::Event::Failed)
                | Err(std::sync::mpsc::TryRecvError::Disconnected) => self.fallback(),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
            }
        }
        moved
    }

    /// Drop the window connection or start the embedded close animation.
    ///
    /// The optics-ui transient entry is closed by the next `build_preview` (it
    /// only exists while the node is on screen), so no frame handle is
    /// needed here.
    pub fn close(&mut self) {
        self.window = None;
        self.playback.track = None;
        self.target_open = false;
        self.registered = false;
    }

    pub fn reset(&mut self) {
        self.close();
        self.data = None;
        self.spring = Spring::new(0.0);
        self.progress = 0.0;
    }

    pub fn sync_selection(&mut self, state: &mut AppState) {
        if let Some(track) = &mut self.playback.track {
            if state.is_navigating() || state.selected_path().as_deref() != Some(track.path()) {
                self.close();
            } else {
                match track.poll() {
                    Ok(true) => return,
                    Ok(false) => self.close(),
                    Err(error) => {
                        self.close();
                        state.set_status(error);
                    }
                }
            }
            optics_app::Application::request_frame();
            return;
        }
        if !self.target_open {
            return;
        }
        if state.is_navigating() {
            self.close();
            return;
        }
        let Some(path) = state.selected_path() else {
            self.close();
            return;
        };
        if self
            .window
            .as_ref()
            .is_some_and(|window| window.showing(&path, state.theme))
        {
            return;
        }
        if self.data.as_ref().map(|preview| preview.path.as_str()) != Some(path.as_str()) {
            self.present(state, &path);
        }
    }

    fn advance(&mut self, input: &Input, reduced_motion: bool) {
        let target = if self.target_open { 1.0 } else { 0.0 };
        let dt = input.dt();
        self.spring
            .advance_substep(target, PREVIEW_SPRING, dt, 1.0 / 120.0, reduced_motion);
        if self.spring.settled(target, 0.002, 0.02) {
            self.spring.snap_to(target);
        }
        self.progress = self.spring.value.clamp(0.0, 1.0);
        if !self.spring.settled(target, 0.001, 0.001) {
            optics_app::Application::request_frame();
        } else if self.spring.value <= 0.0 && !self.target_open {
            self.data = None;
        }
    }
}

pub(crate) fn build_preview(
    preview: &mut PreviewOverlay,
    picture: &mut Picture,
    frame: &mut Frame,
    icons: &IconSet,
    input: &Input,
    tones: &Tones,
) {
    if !preview.modal() && frame.has_open_overlay() {
        info::dismiss(frame);
    }
    if preview.window.is_some() {
        return;
    }
    let reduced = frame.reduced_motion();
    preview.advance(input, reduced);
    if preview
        .data
        .as_ref()
        .is_none_or(|p| p.kind != PreviewKind::Image)
    {
        picture.clear();
    }
    if preview.progress <= 0.0 {
        if frame.place_is_open(PREVIEW_OVERLAY_ID) {
            frame.place_close(PREVIEW_OVERLAY_ID);
        }
        return;
    }
    let Some(data) = preview.data.as_ref() else {
        return;
    };

    let (display_w, display_h) = input.display_size();
    let available = ((display_w - 32.).max(1.), (display_h - 32.).max(1.));

    // Quick Look is a dismissable modal: registering it in optics-ui's transient
    // open-set is what makes Escape and a press outside the card close it.
    // The open must happen exactly once per presentation — it is not a
    // per-frame "keep alive" — because optics-ui removes the slot on dismissal and
    // re-opening here would silently resurrect the overlay.
    if preview.target_open && !preview.registered {
        let (w, h) = size::window_limits(Some((display_w, display_h)));
        preview.card_size = size::initial(data, (w.min(available.0), h.min(available.1)));
        frame.place_open(PREVIEW_OVERLAY_ID);
        preview.registered = true;
    }

    if !preview.target_open && frame.place_is_open(PREVIEW_OVERLAY_ID) {
        frame.place_close(PREVIEW_OVERLAY_ID);
    }
    let ease = preview.progress;
    let scale = 0.97 + 0.03 * ease;
    let width = preview.card_size.0.min(available.0) * scale;
    let height = preview.card_size.1.min(available.1) * scale;
    let x = (display_w - width) * 0.5;
    let y = (display_h - height) * 0.5 + (1.0 - ease) * 10.0;

    let scrim_alpha = tones.scrim.a();
    frame.place(
        "preview-backdrop",
        &PlaceOpts {
            band: Band::Modal,
            layout: LayoutOpts {
                bg: tones
                    .scrim
                    .with_alpha((scrim_alpha as f32 * ease).round() as u8),
                ..Default::default()
            },
            transient: false,
            ..PlaceOpts::exact(Rect {
                x: 0.0,
                y: 0.0,
                w: display_w,
                h: display_h,
            })
        },
        |_| {},
    );

    let bounds = Rect {
        x,
        y,
        w: width,
        h: height,
    };
    let mut info = info::FileInfo::new(frame);
    let mut close = false;
    frame.place(
        PREVIEW_OVERLAY_ID,
        &PlaceOpts {
            band: Band::Modal,
            layout: LayoutOpts {
                gap: 0.0,
                cross: Align::Stretch,
                bg: tones.preview_well,
                corner_radii: CornerRadii::uniform(18.0),
                shadow: tones.modal_shadow,
                min_width: width,
                ..Default::default()
            },
            transient: preview.target_open,
            interactive: preview.target_open,
            ..PlaceOpts::exact(bounds)
        },
        |frame| {
            let prev_opacity = frame.opacity();
            frame.set_opacity(ease);
            close = build_header(frame, icons, tones, data, &mut info, None);
            build_body(picture, frame, icons, tones, data, bounds);
            frame.set_opacity(prev_opacity);
        },
    );

    if preview.target_open && !close {
        info.show(frame, tones, data, bounds);
    }

    // The user pressed Escape or clicked outside: optics-ui removed the transient
    // without telling us, so mirror that dismissal into the app state and
    // animate out. `close()` clears `registered`, so the next presentation
    // registers afresh.
    if close || (preview.registered && !frame.place_is_open(PREVIEW_OVERLAY_ID)) {
        preview.close();
    }
}

/// Transient id of the Quick Look card (see `optics_ui_place_open`).
const PREVIEW_OVERLAY_ID: &str = "quick-look";

const HEADER: f32 = 40.;
const INSET: f32 = 12.;
const BUTTON: f32 = 28.;
const IMAGE_PAD: f32 = 8.;
const TEXT_SIZE: f32 = 13.;
const TEXT_GUTTER: f32 = 8.;

fn build_header(
    frame: &mut Frame,
    icons: &IconSet,
    tones: &Tones,
    data: &Preview,
    info: &mut info::FileInfo,
    window: Option<&Input>,
) -> bool {
    frame
        .row()
        .height(HEADER)
        .gap(INSET)
        .padding(Insets::xy(INSET, 0.))
        .cross(Align::Center)
        .show(|frame| {
            frame
                .text(&data.title)
                .flex(1.)
                .weight(500.)
                .size(13.)
                .color(tones.muted)
                .ellipsis()
                .show();
            info.button(frame, icons);
            if let Some(input) = window {
                let controls = Controls::current();
                if window::titlebar_hit(input, controls.width()) {
                    controls.titlebar(input);
                }
                controls.show(frame, *icons)
            } else {
                icons.button(frame, ids::X, "Close", BUTTON)
            }
        })
        .1
}

fn build_body(
    picture: &mut Picture,
    frame: &mut Frame,
    icons: &IconSet,
    tones: &Tones,
    data: &Preview,
    bounds: Rect,
) {
    let height = (bounds.h - HEADER).max(1.);
    frame.push_id(&data.path);
    if let Some(text) = &data.text {
        frame
            .scroll_area("preview-text")
            .height(height)
            .padding(INSET)
            .show(|frame| {
                frame
                    .text(text)
                    .size(TEXT_SIZE)
                    .wrap(true)
                    .max_width((bounds.w - 2. * INSET - TEXT_GUTTER).max(1.))
                    .show();
            });
    } else {
        let w = (bounds.w - 2. * IMAGE_PAD).max(1.);
        let h = (height - 2. * IMAGE_PAD).max(1.);
        frame
            .column()
            .height(height)
            .padding(Insets::all(IMAGE_PAD))
            .gap(10.)
            .align(Align::Center)
            .cross(Align::Center)
            .show(|frame| {
                if data.kind == PreviewKind::Image {
                    match picture.get(&data.path) {
                        Ok(art) => {
                            let (width, height) = size::fit_image((art.width, art.height), (w, h));
                            // SAFETY: Picture owns this texture through the frame.
                            unsafe { frame.image(art.raw.cast(), width, height) };
                        }
                        Err(message) => {
                            theme::label_colored_sized(frame, message, 13., tones.muted)
                        }
                    }
                } else {
                    icons.artwork(
                        frame,
                        data.kind == PreviewKind::Directory,
                        preview_icon(data.kind),
                        92.0_f32.min((h - 30.).max(1.)),
                        ArtworkState::Normal,
                    );
                    // For a folder, special file or unavailable preview the
                    // description is itself the useful preview.
                    theme::label_colored_sized(frame, &data.subtitle, 13., tones.muted);
                }
            });
    }
    frame.pop_id();
}

fn preview_icon(kind: PreviewKind) -> AssetId {
    match kind {
        PreviewKind::Directory => ids::Folder,
        PreviewKind::Text => ids::FileText,
        PreviewKind::Image => ids::Image,
        PreviewKind::Audio => ids::Music,
        PreviewKind::Video => ids::Film,
        PreviewKind::Archive => ids::Archive,
        PreviewKind::Special => ids::Terminal,
        PreviewKind::Generic => ids::File,
    }
}

#[cfg(test)]
mod tests {
    //! Behaviour tests for this module.
    //!
    //! Migrated out of the former monolithic `lib.rs::tests` block so each
    //! test lives next to the code it constrains.

    use crate::test_support::{fixture, frame, open_preview, press};

    #[test]
    fn preview_motion_reduced_motion_snaps_instantly() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        ui.set_reduced_motion(true);

        app.state.move_selection(1);
        let mut space = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        space.push_key(optics_ui::key::char(' '), true, false);
        frame(&mut app, &mut ui, &space);

        // Under reduced motion, the spring resolves to 1.0 in a single step.
        assert_eq!(app.preview.progress, 1.0);

        // Close preview
        let mut close_space = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        close_space.push_key(optics_ui::key::char(' '), true, false);
        frame(&mut app, &mut ui, &close_space);

        // Under reduced motion, closing resolves to 0.0 in a single step.
        assert_eq!(app.preview.progress, 0.0);
        assert!(app.preview.data.is_none());
    }

    /// Quick Look is documented as dismissing on `Esc`; it was pinned open
    /// because the placement was not registered as a transient.
    #[test]
    fn escape_closes_quick_look() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        open_preview(&mut app, &mut ui);

        press(&mut app, &mut ui, optics_ui::key::ESCAPE, 0);

        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..90 {
            frame(&mut app, &mut ui, &settle);
        }
        assert!(!app.preview.target_open, "Esc must close Quick Look");
        assert_eq!(
            app.preview.progress, 0.0,
            "the overlay must animate fully out and release its data"
        );
        assert!(app.preview.data.is_none(), "preview data must be released");
    }

    /// Quick Look is documented as dismissing on a click outside the card.
    #[test]
    fn clicking_outside_closes_quick_look() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        open_preview(&mut app, &mut ui);

        let mut click = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        click.set_cursor(4.0, 4.0);
        click.set_mouse_down(optics_ui::MouseButton::Left, true);
        click.set_mouse_pressed(optics_ui::MouseButton::Left, true);
        frame(&mut app, &mut ui, &click);
        let mut release = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        release.set_cursor(4.0, 4.0);
        release.set_mouse_released(optics_ui::MouseButton::Left, true);
        frame(&mut app, &mut ui, &release);

        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..90 {
            frame(&mut app, &mut ui, &settle);
        }
        assert!(!app.preview.target_open, "an outside press must dismiss");
        assert_eq!(app.preview.progress, 0.0, "the overlay must animate out");
    }

    #[test]
    fn inline_audio_control_does_not_activate_the_file() {
        use crate::test_support::{click, settle_for};
        use arca_engine::ViewMode;
        for mode in [ViewMode::Grid, ViewMode::List, ViewMode::Miller] {
            let (dir, mut app) = fixture();
            std::fs::write(dir.join("song.mp3"), b"").unwrap();
            app.state.navigate(dir.str());
            app.state.override_view_mode(mode);
            app.state.select_visible(2);
            let path = app.state.selected_path().unwrap();
            let (track, _sender) = crate::audio::pending_track(path);
            app.preview.playback.track = Some(track);
            let mut ui = optics_ui::Ui::headless().unwrap();
            settle_for(&mut app, &mut ui, 5);
            assert!(!app.preview.target_open);
            let nodes = ui.snapshot().unwrap().accessibility_nodes();
            let button = nodes
                .iter()
                .find(|n| n.name.as_deref() == Some("Pause preview"))
                .unwrap()
                .bounds;
            assert!(button.w > 0. && button.h > 0., "{mode:?} {button:?}");
            click(
                &mut app,
                &mut ui,
                (1040., 700.),
                (button.x + button.w / 2., button.y + button.h / 2.),
            );
            assert!(
                app.preview
                    .playback
                    .track
                    .as_ref()
                    .is_some_and(|track| track.paused()),
                "{mode:?}"
            );
            assert!(app.last_click.is_none(), "{mode:?}");
            press(&mut app, &mut ui, optics_ui::key::char(' '), 0);
            assert!(!app.preview.audio_active());
            assert!(!app.preview.target_open);
        }
    }

    #[test]
    fn space_after_click_cannot_reactivate_focused_entry_or_repeat() {
        use crate::test_support::{click, settle_for};
        let (dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().unwrap();
        app.state.override_view_mode(arca_engine::ViewMode::List);
        settle_for(&mut app, &mut ui, 4);
        let r = crate::test_support::directory_rect(&app, "sub");
        click(&mut app, &mut ui, (1040., 700.), (r.x + 40., r.y + 15.));
        press(&mut app, &mut ui, optics_ui::key::char(' '), 0);
        let mut repeat = optics_ui::Input::new((1040., 700.), 1. / 60.);
        repeat.push_key(optics_ui::key::char(' '), true, true);
        frame(&mut app, &mut ui, &repeat);
        assert_eq!(app.state.cwd(), dir.str());
        assert!(app.last_click.is_none());
        assert!(app.preview.target_open);
    }

    #[test]
    fn music_uses_inline_playback_and_selection_change_stops_it() {
        let (dir, mut app) = fixture();
        std::fs::write(dir.join("song.flac"), b"bad audio").unwrap();
        app.state.navigate(dir.str());
        app.state.select_visible(2);
        app.toggle_preview();
        assert!(app.preview.audio_active());
        assert!(!app.preview.target_open);
        assert!(app.preview.data.is_none());
        app.state.select_visible(1);
        app.preview.sync_selection(&mut app.state);
        assert!(!app.preview.audio_active());
        assert!(!app.preview.target_open);
    }

    #[test]
    fn image_space_preview_is_independent_of_grid_thumbnails() {
        let (dir, mut app) = fixture();
        std::fs::write(dir.join("sample.png"), b"corrupt").unwrap();
        app.state.navigate(dir.str());
        app.state.show_thumbnails = false;
        app.state.select_visible(2);
        let mut ui = optics_ui::Ui::headless().unwrap();
        ui.set_reduced_motion(true);
        press(&mut app, &mut ui, optics_ui::key::char(' '), 0);
        assert!(app.preview.target_open);
        let preview = app.preview.data.as_ref().unwrap();
        assert_eq!(preview.kind, arca_engine::PreviewKind::Image);
        assert!(preview.text.is_none());
        press(&mut app, &mut ui, optics_ui::key::ESCAPE, 0);
        assert!(!app.preview.target_open);
    }
}
