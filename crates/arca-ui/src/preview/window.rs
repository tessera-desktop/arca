//! The Quick Look toplevel owns its UI and its single full-size picture.
//! It does not open a directory model, register single-instance IPC, or save
//! preferences. Selection and the lifetime of the window belong to the browser.
use super::{
    BUTTON, HEADER, INSET, build_body, build_header,
    connection::{read_request, read_viewport},
    info, size,
};
use crate::icons::IconSet;
use crate::theme::{self, Tones};
use crate::thumbs::Picture;
use crate::toolbar::window::resize_hit;
use arca_engine::{Preview, PreviewKind, config::ThemeMode};
use optics_app::{Application, Config};
use optics_ui::{Align, Frame, Input, Rect, key};
use std::cell::RefCell;
use std::io::{self, Write};
use std::sync::mpsc;

pub fn run_preview_window() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let browser = read_viewport(&mut input)?;
    let Some((path, mut theme)) = read_request(&mut input)? else {
        return Ok(());
    };
    drop(input);
    let mut data = Preview::load(&path);
    let (width, height) = size::initial(&data, size::window_limits(browser));
    let config = Config::new(title(&data))
        .map_err(io::Error::other)?
        .app_id("io.arca.Arca")
        .map_err(io::Error::other)?
        .size(width as i32, height as i32)
        .client_side_decorations()
        .devtools(crate::devtools_mode());
    let (tx, updates) = mpsc::channel();
    std::thread::Builder::new()
        .name("arca-preview-input".into())
        .spawn(move || {
            let mut input = io::stdin().lock();
            while let Ok(Some((path, mode))) = read_request(&mut input) {
                if tx.send((Preview::load(&path), mode)).is_err() {
                    return;
                }
                let _ = Application::post(|| {});
            }
            drop(tx);
            // An obscured preview may not be drawing frames. Also handle EOF
            // in the first build if the browser closed before loop startup.
            let _ = Application::post(Application::quit);
        })?;

    let icons = RefCell::new(IconSet::EMPTY);
    let picture = RefCell::new(Picture::default());
    let mut applied_dark = None;
    Application::builder(config)
        .on_start(|host| {
            picture.borrow_mut().device = host.try_optics_gfx_device();
            *icons.borrow_mut() = IconSet::register(&mut host.ui());
            optics_window::window_set_min_size(size::MIN.0, size::MIN.1);
            true
        })
        .on_stop(|host| {
            picture.borrow_mut().clear();
            icons.borrow_mut().unregister(&mut host.ui());
            picture.borrow_mut().device = None;
        })
        .run(|frame, input| {
            loop {
                match updates.try_recv() {
                    Ok((next, mode)) => {
                        data = next;
                        theme = mode;
                        optics_window::set_title(&title(&data));
                        if data.kind != PreviewKind::Image {
                            picture.borrow_mut().clear();
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Application::quit();
                        return;
                    }
                }
            }
            let dark = match theme {
                ThemeMode::Dark => true,
                ThemeMode::Light => false,
                ThemeMode::System => Application::prefers_dark(),
            };
            if applied_dark != Some(dark) {
                frame.set_theme(theme::branded_theme(dark));
                applied_dark = Some(dark);
            }
            if keys(frame, input, &mut io::stdout().lock())
                || draw(
                    frame,
                    input,
                    &icons.borrow(),
                    &mut picture.borrow_mut(),
                    &data,
                )
            {
                Application::quit();
            }
        })
        .map_err(io::Error::other)
}

fn title(data: &Preview) -> String {
    format!("{} — Quick Look", data.title)
}

fn keys(f: &mut Frame, input: &Input, out: &mut impl Write) -> bool {
    for event in input.pressed_keys() {
        if info::handle_key(f, input, event) {
            continue;
        }
        let key = event.key;
        if key == key::ESCAPE
            || key == key::char(' ')
            || (key == key::char('w') && input.mods() & f.key_convention().shortcut_mod() != 0)
        {
            f.consume_key(key);
            if !event.repeat {
                return true;
            }
        } else if let Some(step) = super::navigation_step(key) {
            f.consume_key(key);
            let direction = if step < 0 { "previous" } else { "next" };
            if writeln!(out, "{direction}").is_err() || out.flush().is_err() {
                return true;
            }
        }
    }
    false
}

fn draw(
    frame: &mut Frame,
    input: &Input,
    icons: &IconSet,
    picture: &mut Picture,
    data: &Preview,
) -> bool {
    let (width, height) = input.display_size();
    let tones = Tones::from_theme(&frame.theme());
    let bounds = Rect {
        w: width,
        h: height,
        ..Rect::ZERO
    };
    let mut info = info::FileInfo::new(frame);
    let (_, close) = frame
        .column()
        .width(width)
        .height(height)
        .cross(Align::Stretch)
        .bg(tones.preview_well)
        .show(|frame| {
            let close = build_header(frame, icons, &tones, data, &mut info, Some(input));
            build_body(picture, frame, icons, &tones, data, bounds);
            close
        });
    info.show(frame, &tones, data, bounds);
    crate::toolbar::window::resize(frame, input);
    close
}

pub(super) fn titlebar_hit(input: &Input, controls: f32) -> bool {
    let (x, y) = input.cursor();
    let width = input.display_size().0;
    let right = INSET + BUTTON + if controls > 0. { INSET + controls } else { 0. };
    (0.0..HEADER).contains(&y) && (0.0..width - right).contains(&x) && resize_hit(input).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_drag_excludes_controls_and_resize_handles() {
        let mut input = Input::new((800., 560.), 1. / 60.);
        input.set_cursor(250., 32.);
        assert!(titlebar_hit(&input, 88.));
        for point in [
            (775., 32.),
            (702., 30.),
            (674., 20.),
            (20., HEADER),
            (415., 3.),
            (1., 20.),
        ] {
            input.set_cursor(point.0, point.1);
            assert!(!titlebar_hit(&input, 88.));
        }
        input.set_cursor(799., 558.);
        assert_eq!(
            resize_hit(&input).unwrap().0,
            optics_window::ResizeEdge::BottomRight
        );
    }

    #[test]
    fn preview_forwards_only_navigation_and_closes_on_a_fresh_space() {
        let mut ui = optics_ui::Ui::headless().unwrap();
        let mut input = Input::new((800., 560.), 1. / 60.);
        let mut out = Vec::new();
        for key in [key::UP, key::RIGHT, key::DELETE, key::RETURN] {
            input.push_key(key, true, false);
        }
        input.push_key(key::char(' '), true, true);
        ui.frame(&input, |frame| assert!(!keys(frame, &input, &mut out)));
        assert_eq!(out, b"previous\nnext\n");
        for key in [key::char(' '), key::ESCAPE] {
            let mut input = Input::new((800., 560.), 1. / 60.);
            input.push_key(key, true, false);
            ui.frame(&input, |frame| assert!(keys(frame, &input, &mut out)));
        }
    }

    #[test]
    fn information_is_optional_at_every_width_and_follows_the_preview() {
        let (dir, _app) = crate::test_support::fixture();
        let mut text = Preview::load(dir.join("a.txt").to_str().unwrap());
        text.title = format!("{}.txt", "long filename ".repeat(12));
        text.path = format!("/{}{}", "many/folders/".repeat(16), text.title);
        let folder = Preview::load(dir.join("sub").to_str().unwrap());
        let mut ui = optics_ui::Ui::headless().unwrap();
        let mut icons = IconSet::register(&mut ui);
        let mut picture = Picture::default();
        for (w, h) in [(800., 560.), (320., 240.), (620., 310.)] {
            let mut render = |data: &Preview, pressed: Option<i32>| {
                let mut input = Input::new((w, h), 1. / 60.);
                if let Some(key) = pressed {
                    input.push_key(key, true, false);
                }
                ui.frame(&input, |f| {
                    assert!(!keys(f, &input, &mut io::sink()));
                    assert!(!draw(f, &input, &icons, &mut picture, data));
                });
                let snapshot = ui.snapshot().unwrap();
                ui.activate(&snapshot).unwrap();
                assert!(ui.stats().overflow.is_empty(), "{w}x{h} {:?}", ui.stats());
                snapshot.accessibility_nodes()
            };
            let clean = render(&text, None);
            for name in ["File information (I)", "Close"] {
                let button = clean
                    .iter()
                    .find(|n| n.name.as_deref() == Some(name))
                    .unwrap()
                    .bounds;
                assert!(button.x > 0. && button.x + button.w <= w && button.h > 0.);
                assert!(button.y + button.h <= HEADER);
            }
            for name in [
                "Size",
                "Modified",
                &text.path,
                &text.subtitle,
                "SPACE  Close preview",
            ] {
                assert!(!clean.iter().any(|n| n.name.as_deref() == Some(name)));
            }
            let info = render(&text, Some(key::char('i')));
            assert!(info.iter().any(|n| n.name.as_deref() == Some("Size")));
            assert!(info.iter().any(|n| n.name.as_deref() == Some(&text.path)));
            let next = render(&folder, None);
            assert!(next.iter().any(|n| n.name.as_deref() == Some(&folder.path)));
            assert!(!next.iter().any(|n| n.name.as_deref() == Some(&text.path)));
            let dismissed = render(&folder, Some(key::ESCAPE));
            assert!(
                !dismissed
                    .iter()
                    .any(|n| n.name.as_deref() == Some("Modified"))
            );
            assert!(
                dismissed
                    .iter()
                    .any(|n| n.name.as_deref() == Some(&folder.subtitle))
            );
        }
        icons.unregister(&mut ui);
    }
}
