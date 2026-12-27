//! Pick a floating size once, before opening Quick Look. The compositor and
//! user own the window from then on, including while browsing other files.
use super::{HEADER, IMAGE_PAD, INSET, TEXT_GUTTER, TEXT_SIZE};
use arca_engine::{Preview, PreviewKind};

pub(super) const MIN: (i32, i32) = (320, 240);

/// The browser is a useful reference on a small display. A narrow split
/// should still allow a readable detached preview. Optics also honors the
/// compositor's initial configure bounds.
pub(super) fn window_limits(browser: Option<(f32, f32)>) -> (f32, f32) {
    let (w, h) = browser.unwrap_or((1040., 700.));
    ((w * 0.9).clamp(600., 1120.), (h * 0.9).clamp(440., 800.))
}

pub(super) fn initial(data: &Preview, limit: (f32, f32)) -> (f32, f32) {
    let (w, h) = if let Some(text) = &data.text {
        text_size(text, limit)
    } else if data.kind == PreviewKind::Image {
        match data.image_size {
            Some((w, h)) if w > 0 && h > 0 => {
                let margin = 2. * IMAGE_PAD;
                let (w, h) = fit_image((w, h), (limit.0 - margin, limit.1 - HEADER - margin));
                (w + margin, h + HEADER + margin)
            }
            // A short or unsupported header may still yield a valid picture
            // once the background decoder has the entire file.
            _ => (600., 440.),
        }
    } else {
        // Folder counts, file types and errors share one icon and one caption.
        (360., 256.)
    };
    (
        w.round().max(MIN.0 as f32).min(limit.0.floor()),
        h.round().max(MIN.1 as f32).min(limit.1.floor()),
    )
}

pub(super) fn fit_image((w, h): (u32, u32), available: (f32, f32)) -> (f32, f32) {
    let (w, h) = (w as f32, h as f32);
    let scale = (available.0.max(1.) / w)
        .min(available.1.max(1.) / h)
        .min(1.);
    (w * scale, h * scale)
}

fn text_size(text: &str, limit: (f32, f32)) -> (f32, f32) {
    // The font context isn't available until the first frame. Estimate line
    // lengths from the bounded excerpt, including tabs and wide characters.
    let inset = 2. * INSET + TEXT_GUTTER;
    let column = (limit.0 - inset).clamp(1., 720.);
    let mut widest = 0_f32;
    let mut rows = 0.;
    for line in text.lines() {
        let width: f32 = line
            .chars()
            .map(|ch| match ch {
                '\t' => 28.,
                c if c.is_ascii() => 7.,
                _ => TEXT_SIZE,
            })
            .sum();
        widest = widest.max(width.min(column));
        rows += (width / column).ceil().max(1.);
    }
    ((widest + inset).max(420.), rows * 19. + HEADER + 2. * INSET)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_window_wraps_the_fitted_picture_and_its_chrome() {
        let (dir, _app) = crate::test_support::fixture();
        let mut data = Preview::load(dir.str());
        data.kind = PreviewKind::Image;
        let limit = window_limits(Some((1000., 700.)));
        for (w, h) in [(1200, 1500), (1920, 1080), (800, 800), (400, 300)] {
            data.image_size = Some((w, h));
            let (width, height) = initial(&data, limit);
            assert!(width <= limit.0 && height <= limit.1);
            let inner = (width - 2. * IMAGE_PAD, height - HEADER - 2. * IMAGE_PAD);
            let fitted = fit_image((w, h), inner);
            assert!((inner.0 - fitted.0).abs() < 1.);
            assert!((inner.1 - fitted.1).abs() < 1.);
            assert!(fitted.0 <= w as f32 && fitted.1 <= h as f32);
        }
        data.image_size = Some((64, 64));
        assert_eq!(initial(&data, limit), (320., 240.));
        data.image_size = None;
        assert_eq!(initial(&data, limit), (600., 440.));
        assert_eq!(initial(&data, (260., 180.)), (260., 180.));
    }

    #[test]
    fn text_uses_both_line_length_and_wrapped_height() {
        let (dir, _app) = crate::test_support::fixture();
        let limit = window_limits(Some((1000., 700.)));
        let folder = initial(&Preview::load(dir.str()), limit);
        let mut data = Preview::load(dir.join("a.txt").to_str().unwrap());
        let short = initial(&data, limit);
        data.text = Some("A short line\n".repeat(20));
        let tall = initial(&data, limit);
        data.text = Some("文件预览".repeat(800));
        let wide = initial(&data, limit);
        assert!(short.1 < tall.1 && tall.1 < wide.1);
        assert!(short.0 < wide.0 && folder.0 < wide.0);
        assert_eq!(wide.1, limit.1);
        assert!(wide.0 <= limit.0 && folder.1 < tall.1);
    }

    #[test]
    fn embedded_preview_holds_size_until_reopened() {
        use crate::test_support::{fixture, open_preview, press};
        use optics_ui::{Ui, key};
        let (_dir, mut app) = fixture();
        let mut ui = Ui::headless().unwrap();
        ui.set_reduced_motion(true);
        open_preview(&mut app, &mut ui);
        let first = app.preview.card_size;
        press(&mut app, &mut ui, key::LEFT, 0);
        assert_eq!(
            app.preview.data.as_ref().unwrap().kind,
            PreviewKind::Directory
        );
        assert_eq!(app.preview.card_size, first);
        press(&mut app, &mut ui, key::char(' '), 0);
        press(&mut app, &mut ui, key::char(' '), 0);
        assert_ne!(app.preview.card_size, first);
        assert!(app.preview.target_open);
    }
}
