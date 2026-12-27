//! Arca's visual system. Colours and geometry mirror the tessera-design
//! application tokens (`../tessera-local/crates/tessera-design`) — Arca ships as a
//! companion application for the tessera desktop, so both colour schemes read
//! as the same product while remaining contrast-safe.

use optics_ui::{Color, Frame, Shadow, Theme};

#[derive(Clone, Copy)]
pub struct Tones {
    pub window: Color,
    pub tab_bar: Color,
    pub toolbar: Color,
    pub sidebar: Color,
    pub nav_group: Color,
    pub nav_selected: Color,
    pub nav_hover: Color,
    pub content: Color,
    pub column_parent: Color,
    pub column_active: Color,
    pub card: Color,
    pub elevated: Color,
    pub selected: Color,
    /// Application hover wash for full-width rows.
    pub row_hover: Color,
    pub muted: Color,
    pub preview_well: Color,
    pub popover: Color,
    pub popover_border: Color,
    /// Analytic drop shadow for floating menus and dropdowns (Optics ADR-0180).
    pub popover_shadow: Shadow,
    /// Deeper analytic drop shadow for modal dialogs and Quick Look (Optics ADR-0180).
    pub modal_shadow: Shadow,
    pub scrim: Color,
    pub input_bg: Color,
    pub location_focus_bg: Color,
    /// File-name text on a content surface at rest.
    pub file_label: Color,
    /// File-name text on a hovered card (must stay legible on `content`).
    pub file_label_hover: Color,
    pub file_label_selected: Color,
}

impl Tones {
    pub fn from_theme(theme: &Theme) -> Tones {
        let (r, g, b, _) = theme.bg().components();
        let is_dark = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) < 128.0;
        let ink = if is_dark {
            Color::rgba(255, 255, 255, 255)
        } else {
            Color::rgba(28, 32, 44, 255)
        };
        let surface = theme.surface_elevated();
        Tones {
            window: theme.bg(),
            tab_bar: theme.surface(),
            toolbar: theme.surface(),
            sidebar: if is_dark {
                theme.surface_sunken()
            } else {
                theme.surface()
            },
            nav_group: if is_dark {
                Color::rgba(54, 54, 59, 255)
            } else {
                Color::rgba(221, 221, 224, 255)
            },
            // Tessera SettingsColors::nav_selected uses the resolved opaque
            // accent.subtle. A translucent press tint varies with its backdrop.
            nav_selected: if is_dark {
                Color::rgba(44, 59, 94, 255)
            } else {
                Color::rgba(217, 221, 244, 255)
            },
            content: theme.bg(),
            // Step up from the sidebar through parent and preview to the
            // active listing. Keep the accent for selection and focus.
            column_parent: if is_dark {
                theme.surface_sunken().lerp(theme.bg(), 0.5)
            } else {
                theme.surface().lerp(theme.bg(), 0.4)
            },
            column_active: if is_dark {
                theme.bg().lerp(theme.surface(), 0.7)
            } else {
                theme.surface_sunken()
            },
            card: theme.surface(),
            elevated: surface,
            row_hover: theme.hover(),
            selected: theme.active(),
            muted: if is_dark {
                Color::rgba(188, 190, 194, 255)
            } else {
                Color::rgba(91, 91, 93, 255)
            },
            preview_well: theme.surface_sunken(),
            popover: surface,
            popover_border: ink.with_alpha(if is_dark { 34 } else { 26 }),
            popover_shadow: theme.overlay_shadow(),
            modal_shadow: if is_dark {
                Shadow::new(0.0, 12.0, 32.0, 0.0, Color::rgba(0, 0, 0, 140))
            } else {
                Shadow::new(0.0, 12.0, 28.0, 0.0, Color::rgba(15, 20, 35, 56))
            },
            scrim: if is_dark {
                Color::rgba(10, 10, 10, 118)
            } else {
                ink.with_alpha(104)
            },
            input_bg: if is_dark {
                theme.bg()
            } else {
                theme.surface_sunken()
            },
            location_focus_bg: if is_dark {
                theme.surface().lerp(theme.fg(), 0.06)
            } else {
                theme.surface_sunken()
            },
            file_label: theme
                .bg()
                .lerp(theme.fg(), if is_dark { 0.54 } else { 0.95 }),
            file_label_hover: theme.fg(),
            nav_hover: if is_dark {
                Color::rgba(48, 56, 74, 255)
            } else {
                Color::rgba(220, 228, 241, 255)
            },
            file_label_selected: if is_dark {
                Color::rgba(142, 190, 255, 255)
            } else {
                Color::rgba(28, 84, 190, 255)
            },
        }
    }
}

/// Shared scrollbar geometry (tessera `Strokes::scrollbar`).
const SCROLLBAR_W: f32 = 5.0;

/// Default normal-contrast roles from tessera-theme ThemePalette::resolve
/// and tessera-design ProductColors. Keep standalone Wayland builds independent.
pub fn branded_theme(dark: bool) -> Theme {
    let base = if dark { Theme::dark() } else { Theme::light() };
    let accent_col = if dark {
        Color::rgba(102, 156, 255, 255)
    } else {
        Color::rgba(43, 101, 232, 255)
    };

    let colored = if dark {
        // Use Quick Look's surround for the listing and its header tone for window controls.
        let charcoal = Color::rgba(30, 30, 34, 255);
        base.with_bg(charcoal)
            .with_fg(Color::rgba(244, 246, 252, 255))
            .with_accent(accent_col)
            .with_border(Color::rgba(255, 255, 255, 42))
            .with_hover(Color::rgba(255, 255, 255, 24))
            .with_active(accent_col.with_alpha(56))
            .with_surface(Color::rgba(40, 40, 44, 255))
            .with_surface_sunken(Color::rgba(21, 21, 25, 255))
            .with_surface_elevated(charcoal)
            .with_error(Color::rgba(255, 128, 127, 255))
            .with_success(Color::rgba(64, 210, 104, 255))
            .with_warning(Color::rgba(255, 166, 38, 255))
            .with_overlay_shadow(Shadow::new(0.0, 6.0, 18.0, 0.0, Color::rgba(0, 0, 0, 110)))
    } else {
        base.with_bg(Color::rgba(243, 245, 249, 255))
            .with_fg(Color::rgba(29, 33, 44, 255))
            .with_accent(accent_col)
            .with_border(Color::rgba(28, 32, 44, 32))
            .with_hover(Color::rgba(28, 32, 44, 12))
            .with_active(accent_col.with_alpha(44))
            .with_surface(Color::rgba(234, 234, 236, 255))
            .with_surface_sunken(Color::rgba(255, 255, 255, 255))
            .with_surface_elevated(Color::rgba(246, 246, 248, 255))
            .with_error(Color::rgba(186, 0, 37, 255))
            .with_success(Color::rgba(0, 106, 44, 255))
            .with_warning(Color::rgba(144, 72, 0, 255))
            .with_overlay_shadow(Shadow::new(
                0.0,
                6.0,
                16.0,
                0.0,
                Color::rgba(15, 20, 35, 38),
            ))
    };
    // Geometry follows the tessera control/scrollbar tokens. Arca is
    // borderless: border_width 0 drops the outlines optics-ui draws from the
    // theme (menus, segmented controls, buttons, inputs, tooltips); floating
    // surfaces separate by shadow. No active_indicator_width: the accent rail
    // is off-language for tessera applications, and it defaults to 0.
    colored
        .with_corner_radius(8.0)
        .with_border_width(0.0)
        .with_scrollbar_width(SCROLLBAR_W)
        .with_scrollbar_radius(2.5)
        .with_font_size(14.0)
        .with_icon_size(18.0)
}

/// Muted/coloured text for fixed-height chrome (status bar, section
/// headers, list metadata). The compact variant draws vertically centred in
/// its slot — the regular padded label would overflow small boxes downward.
pub fn label_colored_sized(frame: &mut Frame, text: &str, size: f32, color: Color) {
    frame.text(text).size(size).color(color).show();
}

/// Like [`label_colored_sized`], truncating with post-layout ellipsis when its
/// flex container narrows (Optics ADR-0180).
pub fn label_colored_sized_ellipsis(frame: &mut Frame, text: &str, size: f32, color: Color) {
    frame.text(text).size(size).color(color).ellipsis().show();
}

/// Split `text` into at most `max_lines` lines that each fit `max_width`.
/// Breaks prefer whitespace, fall back to CJK-style per-character breaks,
/// and a still-overflowing final line is ellipsized.
pub(crate) fn break_lines(
    frame: &Frame,
    text: &str,
    size: f32,
    max_width: f32,
    max_lines: usize,
) -> Vec<String> {
    if frame.measure_text(text, size).width <= max_width {
        return vec![text.to_string()];
    }
    // Keep a short extension intact when wrapping or truncating a name.
    let suffix = text
        .rfind('.')
        .filter(|&i| i > 0)
        .map(|i| &text[i..])
        .filter(|s| {
            s.len() > 1
                && s.len() <= 16
                && !s.contains(char::is_whitespace)
                && frame.measure_text(&format!("…{s}"), size).width <= max_width
        })
        .unwrap_or("");
    let mut lines: Vec<String> = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() && lines.len() < max_lines {
        let mut fit = fitting_prefix(frame, rest, size, max_width);
        if fit < rest.len() && rest.ends_with(suffix) && rest.len() > suffix.len() {
            fit = fit.min(rest.len() - suffix.len());
        }
        if fit >= rest.len() {
            lines.push(rest.to_string());
            rest = "";
            break;
        }
        // Prefer a word boundary; an unbroken token (CJK names, URLs) is
        // hard-cut at the fitting character.
        let (line, next) = match rest[..fit].rfind(char::is_whitespace).filter(|&sp| sp > 0) {
            Some(sp) => (rest[..sp].trim_end(), rest[sp..].trim_start()),
            None => (rest[..fit].trim_end(), rest[fit..].trim_start()),
        };
        if line.is_empty() {
            // A space-rich prefix fit nothing usable; hard-cut instead.
            lines.push(rest[..fit].to_string());
            rest = rest[fit..].trim_start();
        } else {
            lines.push(line.to_string());
            rest = next;
        }
    }
    if !rest.is_empty() {
        let last = lines.last_mut().expect("max_lines >= 1");
        while !last.is_empty()
            && frame.measure_text(&format!("{last}…{suffix}"), size).width > max_width
        {
            last.pop();
        }
        let trimmed = last.trim_end().len();
        last.truncate(trimmed);
        last.push('…');
        last.push_str(suffix);
    }
    lines
}

/// Longest char-boundary byte prefix of `text` measuring at most
/// `max_width` (binary search; widths are monotonic enough for layout).
fn fitting_prefix(frame: &Frame, text: &str, size: f32, max_width: f32) -> usize {
    let bounds: Vec<usize> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .collect();
    let (mut lo, mut hi) = (0usize, bounds.len() - 1); // lo fits, hi unknown
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if frame.measure_text(&text[..bounds[mid]], size).width <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    bounds[lo]
}

#[cfg(test)]
mod contrast_tests {
    //! WCAG 2.1 relative-luminance contrast floors for body text.
    //!
    //! These exist because the grid label was once a hard-coded near-white:
    //! it read at 1.04:1 against the light content surface (i.e. invisible)
    //! and no test noticed, because the only theme test asserted "does not
    //! panic".

    use super::*;

    fn channel(value: u8) -> f32 {
        let v = value as f32 / 255.0;
        if v <= 0.039_28 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(color: Color) -> f32 {
        let (r, g, b, _) = color.components();
        0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
    }

    fn contrast(foreground: Color, background: Color) -> f32 {
        let (a, b) = (luminance(foreground), luminance(background));
        let (hi, lo) = if a > b { (a, b) } else { (b, a) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn dark_listing_uses_quick_look_charcoal_and_a_neutral_scrim() {
        let theme = branded_theme(true);
        let tones = Tones::from_theme(&theme);
        assert_eq!(tones.content, tones.elevated);
        assert_eq!(tones.content.components(), (30, 30, 34, 255));
        assert_eq!(tones.window, tones.content);
        assert_eq!(tones.toolbar, tones.card);
        assert_eq!(tones.card.components(), (40, 40, 44, 255));
        assert_eq!(tones.scrim.components(), (10, 10, 10, 118));
        let light = branded_theme(false);
        assert_eq!(Tones::from_theme(&light).content, light.bg());
    }

    #[test]
    fn chrome_uses_application_roles_and_opaque_popovers() {
        for dark in [true, false] {
            let theme = branded_theme(dark);
            let tones = Tones::from_theme(&theme);
            assert_eq!(tones.popover.a(), 255);
            assert_eq!(tones.popover_border.a(), if dark { 34 } else { 26 });
            assert_eq!(tones.selected, theme.active());
            assert_eq!(tones.row_hover, theme.hover());
            assert_eq!(tones.toolbar, tones.tab_bar);
            assert!(luminance(tones.sidebar) < luminance(tones.content));
            assert_ne!(tones.input_bg, tones.toolbar);
            assert_eq!(theme.focus_ring_width(), 0.);
            assert!(luminance(tones.location_focus_bg) > luminance(tones.content));
            assert!(luminance(tones.location_focus_bg) > luminance(tones.toolbar));
            assert_ne!(tones.toolbar, tones.content);
            assert_eq!(
                tones.nav_selected.components(),
                if dark {
                    (44, 59, 94, 255)
                } else {
                    (217, 221, 244, 255)
                }
            );
            assert!(contrast(theme.fg(), tones.nav_selected) >= AA_NORMAL);
        }
    }

    /// WCAG AA for normal-size text.
    const AA_NORMAL: f32 = 4.5;

    fn schemes() -> [(&'static str, Tones); 2] {
        [
            ("dark", Tones::from_theme(&branded_theme(true))),
            ("light", Tones::from_theme(&branded_theme(false))),
        ]
    }

    #[test]
    fn file_labels_meet_wcag_aa_on_the_content_surface() {
        for (name, tones) in schemes() {
            for (label, color) in [
                ("file_label", tones.file_label),
                ("file_label_hover", tones.file_label_hover),
                ("file_label_selected", tones.file_label_selected),
            ] {
                let ratio = contrast(color, tones.content);
                assert!(
                    ratio >= AA_NORMAL,
                    "{name} {label} on its background is {ratio:.2}:1, below the {AA_NORMAL}:1 floor"
                );
            }
        }
    }

    #[test]
    fn selected_grid_names_keep_a_distinct_blue_foreground() {
        for (_, tones) in schemes() {
            let (r, _, b, _) = tones.file_label_selected.components();
            assert!(b.saturating_sub(r) >= 80);
        }
    }

    #[test]
    fn hovered_labels_stay_at_least_as_legible_as_resting() {
        for (name, tones) in schemes() {
            let resting = contrast(tones.file_label, tones.content);
            let hovered = contrast(tones.file_label_hover, tones.content);
            assert!(
                hovered >= resting,
                "{name}: hover contrast {hovered:.2}:1 is worse than resting {resting:.2}:1"
            );
        }
    }

    /// Muted status/label text must remain readable too.
    #[test]
    fn muted_text_meets_a_relaxed_floor() {
        // Muted text is used for secondary metadata at ~11.5px; 4.5:1 is the
        // requirement, and these tokens clear it.
        for (name, tones) in schemes() {
            for surface in [tones.content, tones.toolbar, tones.popover, tones.sidebar] {
                let ratio = contrast(tones.muted, surface);
                assert!(
                    ratio >= AA_NORMAL,
                    "{name} muted text is {ratio:.2}:1 on its surface"
                );
            }
        }
    }

    #[cfg(test)]
    mod theme_behaviour_tests {
        //! Layout and metric behaviour that the visual tokens alone cannot express.

        use super::*;
        use crate::test_support::fixture;

        #[test]
        fn centered_label_breaks_and_ellipsizes() {
            let (_dir, mut app) = fixture();
            let mut ui = optics_ui::Ui::headless().expect("headless ui");
            let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
            ui.frame(&input, |f| {
                app.build(f, &input);
                // A short name stays one line.
                let lines = break_lines(f, "a.txt", 12.5, 114.0, 2);
                assert_eq!(lines, ["a.txt"]);
                // A long CJK name clamps to two lines; the last is ellipsized
                // and every line fits the card's text width.
                let long = "龍猛寺寛度 - 武家坡2021 (Official Music Video) extra long suffix.flac";
                let lines = break_lines(f, long, 12.5, 114.0, 2);
                assert_eq!(lines.len(), 2, "clamped to two lines: {lines:?}");
                assert!(
                    lines[1].ends_with("….flac"),
                    "second line ellipsized: {lines:?}"
                );
                for line in &lines {
                    assert!(
                        f.measure_text(line, 12.5).width <= 114.0,
                        "line fits: {line:?}"
                    );
                }
                // A single unbreakable token hard-cuts without panicking.
                let token = "supercalifragilisticexpialidocious-supercalifragilisticexpialidocious";
                let lines = break_lines(f, token, 12.5, 114.0, 2);
                assert_eq!(lines.len(), 2);
            });
        }

        #[test]
        fn theme_orthogonal_icon_size_and_menu_action_geometry() {
            let dark_theme = crate::theme::branded_theme(true);
            let light_theme = crate::theme::branded_theme(false);
            assert_eq!(dark_theme.icon_size(), 18.0);
            assert_eq!(light_theme.icon_size(), 18.0);
            assert_eq!(dark_theme.font_size(), 14.0);
            assert_eq!(light_theme.font_size(), 14.0);

            let mut ui = optics_ui::Ui::headless().expect("headless ui");
            let input = optics_ui::Input::new((800.0, 600.0), 1.0 / 60.0);
            let mut row_height = 0.0;
            let mut clicked = false;
            let icons = crate::icons::IconSet::register(&mut ui);
            for _ in 0..2 {
                ui.frame(&input, |f| {
                    f.push_id("test-selectable");
                    let tones = crate::theme::Tones::from_theme(&f.theme());
                    let response = icons.menu_action(
                        f,
                        crate::icons::ids::RefreshCw,
                        "Refresh",
                        "F5",
                        true,
                        &tones,
                    );
                    clicked = response.clicked;
                    row_height = response.rect.h;
                    f.pop_id();
                });
                if let Ok(snap) = ui.snapshot() {
                    let _ = ui.activate(&snap);
                }
            }
            assert!(!clicked);
            assert_eq!(row_height, crate::layout::CONTROL);
        }
    }
}
