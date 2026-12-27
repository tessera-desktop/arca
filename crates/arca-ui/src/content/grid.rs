//! Virtual grid with font-measured file labels.
use super::*;
use optics_ui::Rect;

pub(crate) const GRID_MIN_CARD_WIDTH: f32 = 94.0;
pub(crate) const GRID_MAX_CARD_WIDTH: f32 = 116.0;
pub(crate) const GRID_GAP: f32 = 4.0;
pub(crate) const GRID_ICON_SIZE: f32 = 60.0;
pub(crate) const GRID_FONT_SIZE: f32 = 13.0;
pub(crate) const GRID_CARD_PAD: f32 = 2.0;
pub(crate) const GRID_ART_LABEL_GAP: f32 = 2.0;
pub(crate) const GRID_LABEL_LINE_GAP: f32 = 1.0;
pub(crate) const GRID_MAX_LABEL_LINES: usize = 2;

/// Canonical default resting card height for headless initial state and test assertions.
pub(crate) const GRID_DEFAULT_CARD_HEIGHT: f32 = 104.0;

/// Dynamically derive the card height required to fit `GRID_ICON_SIZE` art plus
/// `GRID_MAX_LABEL_LINES` of text based on the active theme font's line box metrics.
/// Measures both Latin ("Ag") and CJK ("永") glyph bounds to ensure universal multi-script clearance.
pub(crate) fn derive_grid_card_height(frame: &Frame) -> f32 {
    let m_latin = frame.measure_text("Ag", GRID_FONT_SIZE);
    let m_cjk = frame.measure_text("永", GRID_FONT_SIZE);
    let line_height = m_latin
        .height
        .max(m_cjk.height)
        .ceil()
        .max(GRID_FONT_SIZE * 1.4);
    let text_height = (line_height * GRID_MAX_LABEL_LINES as f32)
        + (GRID_LABEL_LINE_GAP * (GRID_MAX_LABEL_LINES - 1) as f32);
    (GRID_CARD_PAD * 2.0 + GRID_ICON_SIZE + GRID_ART_LABEL_GAP + text_height).ceil()
}

/// Dynamically derive the row pitch (card height + row gap) for the active frame.
#[cfg(test)]
pub(crate) fn derive_grid_row_pitch(frame: &Frame) -> f32 {
    derive_grid_card_height(frame) + GRID_GAP
}

pub(super) fn build_grid(app: &mut UiApp, frame: &mut Frame, tones: &Tones, visible: &Visible) {
    let available_w = app.grid_width();
    let card_height = derive_grid_card_height(frame);
    let row_pitch = card_height + GRID_GAP;
    let plan = optics_ui::patterns::virtual_grid_calc(
        available_w,
        app.viewport.1,
        0.0,
        visible.len(),
        GRID_MIN_CARD_WIDTH,
        GRID_MAX_CARD_WIDTH,
        card_height,
        GRID_GAP,
        OVERSCAN_ROWS,
    );
    let columns = (plan.columns as usize).max(1);
    if app.current_grid_columns != columns {
        app.reveal_selection = true;
    }
    app.current_grid_columns = columns;

    let card_width = plan
        .column_width
        .clamp(GRID_MIN_CARD_WIDTH, GRID_MAX_CARD_WIDTH);
    let row_count = visible.len().div_ceil(columns);
    let fallback = (app.viewport.1 / row_pitch).ceil() as usize + OVERSCAN_ROWS + 2;
    let geometry = active_geometry(app, frame, "grid-files", row_pitch, columns);
    frame
        .scroll_area("grid-files")
        .flex(1.0)
        .padding(layout::GRID_PAD)
        .show(|frame| {
            frame
                .column()
                .gap(GRID_GAP)
                .cross(Align::Stretch)
                .show(|frame| {
                    let (first, last) = visible_rows(geometry, row_count, row_pitch, fallback);
                    frame.spacer(spacer_height(first, row_pitch, GRID_GAP));
                    frame.for_each(
                        first..last,
                        |&row| row,
                        |frame, row| {
                            let start = row * columns;
                            let end = (start + columns).min(visible.len());
                            frame.row().gap(GRID_GAP).cross(Align::Start).show(|frame| {
                                for visible_index in start..end {
                                    let entry_index = visible.entry(visible_index);
                                    build_grid_card(
                                        app,
                                        frame,
                                        tones,
                                        entry_index,
                                        visible_index,
                                        card_width,
                                        card_height,
                                    );
                                }
                            });
                        },
                    );
                    frame.spacer(spacer_height(row_count - last, row_pitch, GRID_GAP));
                });
        });
}

/// Use the same previous-frame bounds as Optics pointer dispatch. A short
/// second line must not inherit the first line's width.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GridHit {
    art: Rect,
    shape: Shape,
    lines: [Rect; GRID_MAX_LABEL_LINES],
}

#[derive(Debug, Clone, Copy)]
enum Shape {
    Folder,
    File,
    Thumbnail,
}

impl GridHit {
    pub(crate) fn contains(self, point: (f32, f32)) -> bool {
        self.intersects(Rect {
            x: point.0,
            y: point.1,
            w: 0.,
            h: 0.,
        })
    }

    // The platform may deliver a drop after the pointer has moved. The safe
    // DndDropInfo omits its local position and consumes the payload, so
    // query the position first and only take drops on the actual target.
    pub(super) fn accepts_drop(self, f: &mut Frame, response: &optics_ui::Response) -> bool {
        use optics_ui::sys;
        let mut info = sys::optics_ui_dnd_drop_info::default();
        let opts = sys::optics_ui_dnd_drop_target_opts {
            id: response.id,
            accepted_actions: 1,
            out_info: &mut info,
        };
        // SAFETY: the frame and node are live. The synchronous query only
        // writes to the local info value and retains no pointers.
        unsafe { sys::optics_ui_dnd_drop_target(f.as_raw(), &opts) };
        info.is_dropped
            && self.contains((
                response.rect.x + info.drop_pos.x,
                response.rect.y + info.drop_pos.y,
            ))
    }

    pub(super) fn scrolled(mut self, offset: f32) -> Self {
        self.art.y += offset;
        for line in &mut self.lines {
            line.y += offset;
        }
        self
    }

    pub(super) fn intersects(self, area: Rect) -> bool {
        let overlaps = |r: &Rect| {
            r.w > 0.
                && r.h > 0.
                && area.x <= r.x + r.w
                && area.x + area.w >= r.x
                && area.y <= r.y + r.h
                && area.y + area.h >= r.y
        };
        if self.lines.iter().any(overlaps) {
            return true;
        }
        let r = self.art;
        if !overlaps(&r) {
            return false;
        }
        // Test the portion of the selection rectangle inside the SVG viewBox.
        // For a point the two endpoints coincide.
        let left = (area.x - r.x) * 24. / r.w;
        let right = (area.x + area.w - r.x) * 24. / r.w;
        let top = (area.y - r.y) * 24. / r.h;
        let bottom = (area.y + area.h - r.y) * 24. / r.h;
        // The large SVGs use quadratic 2-unit corners. At a given inset
        // from the side, compute how far the curve is from the top/bottom.
        let corner = |inset: f32| (2.0_f32.sqrt() - inset.clamp(0., 2.).sqrt()).powi(2);
        match self.shape {
            Shape::Thumbnail => true,
            Shape::Folder => {
                let inset = (right - 2.).min(22. - left);
                let roof = 4. + (left - 7.8).clamp(0., 2.);
                inset >= 0. && top <= 20. - corner(inset) && bottom >= roof + corner(inset)
            }
            Shape::File => {
                let inset = (right - 4.5).min(19.5 - left);
                inset >= 0.
                    && top <= 21.5 - corner(inset)
                    && bottom >= 2.5 + corner(right - 4.5)
                    && left - bottom <= 11.8
            }
        }
    }
}

/// Both the tile and its drag image use the same measured line breaks.
pub(super) fn label(
    frame: &mut Frame,
    name: &str,
    width: f32,
    color: Color,
    underline: bool,
) -> [Rect; GRID_MAX_LABEL_LINES] {
    let labels = theme::break_lines(frame, name, GRID_FONT_SIZE, width, GRID_MAX_LABEL_LINES);
    let mut lines = [Rect::default(); GRID_MAX_LABEL_LINES];
    frame
        .column()
        .gap(GRID_LABEL_LINE_GAP)
        .cross(Align::Center)
        .show(|f| {
            for (line, label) in lines.iter_mut().zip(labels) {
                let text = if underline {
                    f.rich_text(&[optics_ui::TextSpan::new(&label).underline()])
                } else {
                    f.text(&label)
                };
                *line = text.size(GRID_FONT_SIZE).color(color).show().rect;
            }
        });
    lines
}

fn build_grid_card(
    app: &mut UiApp,
    frame: &mut Frame,
    tones: &Tones,
    entry_index: usize,
    visible_index: usize,
    card_width: f32,
    card_height: f32,
) {
    let icons = app.icons;
    // A row handler earlier in this frame's build may have navigated and
    // re-read the directory; the cloned `visible` list then holds stale
    // indices. Skip such rows — the next frame is consistent again.
    let Some(entry) = app.state.entries().get(entry_index).cloned() else {
        return;
    };
    let mut item = FileItem::new(app, frame, &entry, visible_index);
    let (state, text_color) = if item.selected || item.drop_hovered {
        (ArtworkState::Selected, tones.file_label_selected)
    } else if app.hovered_grid_index == Some(visible_index) && !item.dragged {
        (ArtworkState::Hovered, tones.file_label_hover)
    } else {
        (ArtworkState::Normal, tones.file_label)
    };
    let text_width = card_width - (GRID_CARD_PAD * 2.0);
    let options = LayoutOpts {
        width: card_width,
        height: card_height,
        gap: GRID_ART_LABEL_GAP,
        padding: Insets::all(GRID_CARD_PAD),
        cross: Align::Center,
        // The pressable spans the layout cell. All feedback belongs to the
        // artwork and individual text lines, including the keyboard cue.
        style: optics_ui::Style::new()
            .with_bg_hover(Color::TRANSPARENT)
            .with_bg_pressed(Color::TRANSPARENT)
            .with_accent(Color::TRANSPARENT),
        ..Default::default()
    };

    let prev_opacity = frame.opacity();
    if item.dragged {
        frame.set_opacity(0.35);
    }

    if app.renaming.as_deref() == Some(entry.name.as_str()) {
        frame.push_id(&entry.name);
        frame
            .column()
            .with_opts(&LayoutOpts {
                gap: 0.0,
                ..options
            })
            .show(|frame| {
                icons.artwork(
                    frame,
                    entry.navigable,
                    entry_icon(&entry),
                    GRID_ICON_SIZE,
                    state,
                );
                frame.spacer(2.0);
                item::rename(app, frame, "grid-rename", Some(text_width));
            });
        frame.pop_id();
        if item.dragged {
            frame.set_opacity(prev_opacity);
        }
        return;
    }

    let (mut response, hit) = frame
        .column()
        .id_label(&item.id, &entry.name)
        .with_opts(&options)
        .show(|frame| {
            let underline =
                item.keyboard_cursor(app) || frame.response().focus_visible || item.drop_hovered;
            let (_, (art, thumbnail)) = frame
                .column()
                .width(text_width)
                .height(GRID_ICON_SIZE)
                .cross(Align::Center)
                .show(|frame| {
                    item.artwork(frame, |f| card_art(app, f, &entry, GRID_ICON_SIZE, state))
                });
            let shape = if thumbnail {
                Shape::Thumbnail
            } else if entry.navigable {
                Shape::Folder
            } else {
                Shape::File
            };
            let lines = label(frame, &entry.name, text_width, text_color, underline);
            GridHit { art, shape, lines }
        });
    item.grid_hit = Some(hit);
    // Keep the accessible button and keyboard path. Only pointer activation
    // requires both ends of the gesture to land on the artwork or a line.
    let inside = hit.contains(app.cursor_pos);
    suppress_item_pointer_cursor(frame, response.hovered && !inside);
    response.hovered &= inside;
    response.right_clicked &= inside;
    if let Some(start) = app.grid_press {
        let valid = inside && hit.contains(start);
        response.pressed &= valid;
        response.clicked &= valid;
    }
    if response.hovered {
        app.next_hovered_grid_index = Some(visible_index);
    }
    if item.dragged {
        frame.set_opacity(prev_opacity);
    }
    item.finish(app, frame, &entry, response);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{fixture, frame};

    #[test]
    fn grid_hover_and_selection_paint_only_the_icon_and_name() {
        let (_dir, mut app) = fixture();
        app.state.override_view_mode(ViewMode::Grid);
        let mut ui = optics_ui::Ui::headless().unwrap();
        crate::test_support::settle_for(&mut app, &mut ui, 3);
        let zone = app.drop_targets.iter().find(|z| z.grid.is_some()).unwrap();
        let tile = zone.rect;
        let hit = zone.grid.unwrap();
        let line = hit.lines[0];
        let x = hit.art.x + hit.art.w / 2.;
        let y = hit.art.y + hit.art.h / 2.;
        let sample = |ui: &mut optics_ui::Ui| {
            let mut canvas = optics_ui::gfx::Canvas::new_cpu(1040, 700, 1.).unwrap();
            let raw = canvas.as_raw();
            let session = canvas.begin_session((), Default::default()).unwrap();
            // SAFETY: this headless snapshot targets the live CPU canvas in its open session.
            unsafe { ui.snapshot().unwrap().submit(raw.cast()).unwrap() };
            session.end().unwrap();
            let pixels = canvas.pixels().unwrap();
            let pixel = |x: f32, y: f32| -> [u8; 4] {
                let start = (y as usize * 1040 + x as usize) * 4;
                pixels[start..start + 4].try_into().unwrap()
            };
            let background = pixel(tile.x - 2., y);
            assert_eq!(pixel(tile.x + 5., y), background, "tile margin");
            assert_eq!(pixel(x, hit.art.y + 2.), background, "above folder tab");
            assert_eq!(
                pixel(line.x - 2., line.y + line.h / 2.),
                background,
                "name margin"
            );
            pixel(x, y)
        };
        let resting = sample(&mut ui);
        let mut input = optics_ui::Input::new((1040., 700.), 1. / 60.);
        input.set_cursor(x, y);
        frame(&mut app, &mut ui, &input);
        frame(&mut app, &mut ui, &input);
        let hovered = sample(&mut ui);
        assert_ne!(resting, hovered);
        app.state.select_visible(0);
        frame(&mut app, &mut ui, &input);
        let selected = sample(&mut ui);
        assert_ne!(selected, hovered);
        assert_ne!(selected, resting);
        app.keyboard_navigation = true;
        crate::test_support::settle_for(&mut app, &mut ui, 2);
        assert_eq!(selected, sample(&mut ui));
    }

    #[test]
    fn only_artwork_and_rendered_lines_select_the_entry() {
        use crate::test_support::click;
        let (_dir, mut app) = fixture();
        app.state.override_view_mode(ViewMode::Grid);
        let mut ui = optics_ui::Ui::headless().unwrap();
        let size = (1040., 700.);
        let idle = optics_ui::Input::new(size, 1. / 60.);
        for _ in 0..3 {
            frame(&mut app, &mut ui, &idle);
        }
        let zone = app.drop_targets.iter().find(|z| z.grid.is_some()).unwrap();
        let hit = zone.grid.unwrap();
        let label = hit.lines[0];
        assert!(label.w > 0. && label.w < zone.rect.w / 2., "{hit:?}");
        let center = hit.art.x + hit.art.w / 2.;
        let icon = (center, hit.art.y + 30.);
        let name = (label.x + label.w / 2., label.y + label.h / 2.);
        let blank = (zone.rect.x + 4., icon.1);
        for p in [
            blank,
            (center, hit.art.y + 1.),
            (center, hit.art.y + 58.),
            (label.x - 4., name.1),
            (center, zone.rect.y + zone.rect.h - 3.),
        ] {
            assert!(!hit.contains(p), "{p:?} {hit:?}");
            click(&mut app, &mut ui, size, p);
            assert_eq!(app.state.selected_count(), 0, "{p:?}");
            assert!(app.next_hovered_grid_index.is_none());
        }
        click(&mut app, &mut ui, size, icon);
        assert_eq!(app.state.selected_entry_names(), ["sub"]);
        click(&mut app, &mut ui, size, blank);
        assert_eq!(app.state.selected_count(), 0);
        click(&mut app, &mut ui, size, name);
        assert_eq!(app.state.selected_entry_names(), ["sub"]);
    }

    #[test]
    fn grid_drop_uses_delivery_position_and_rejects_padding() {
        let (dir, mut app) = fixture();
        app.state.override_view_mode(ViewMode::Grid);
        let mut ui = optics_ui::Ui::headless().unwrap();
        let idle = optics_ui::Input::new((1040., 700.), 1. / 60.);
        for _ in 0..3 {
            frame(&mut app, &mut ui, &idle);
        }
        let tile = crate::test_support::directory_rect(&app, "sub");
        let file = dir.join("a.txt");
        ui.deliver_drop(file.to_str().unwrap(), (tile.x + 3., tile.y + 30.));
        frame(&mut app, &mut ui, &idle);
        assert!(file.exists());
        ui.deliver_drop(file.to_str().unwrap(), (tile.x + tile.w / 2., tile.y + 30.));
        frame(&mut app, &mut ui, &idle);
        assert!(dir.join("sub/a.txt").exists());
    }

    #[test]
    fn grid_hit_excludes_gaps_folded_corners_and_short_second_line_margins() {
        let mut hit = GridHit {
            art: Rect {
                x: 0.,
                y: 0.,
                w: 24.,
                h: 24.,
            },
            shape: Shape::Folder,
            lines: [
                Rect {
                    x: 0.,
                    y: 26.,
                    w: 24.,
                    h: 6.,
                },
                Rect {
                    x: 8.,
                    y: 34.,
                    w: 8.,
                    h: 6.,
                },
            ],
        };
        assert!(hit.contains((5., 5.)));
        assert!(!hit.contains((17., 5.)));
        assert!(!hit.contains((2.1, 19.9)));
        assert!(hit.contains((1., 29.)));
        assert!(!hit.contains((1., 36.)));
        assert!(hit.contains((12., 36.)));
        assert!(!hit.contains((12., 33.)));
        hit.shape = Shape::File;
        assert!(!hit.contains((19., 3.)));
        assert!(hit.contains((17., 8.)));
        hit.shape = Shape::Thumbnail;
        hit.art.h = 12.;
        assert!(!hit.contains((12., 16.)));
    }

    #[test]
    fn grid_cards_with_two_line_names_do_not_overlap_rows() {
        let (dir, mut app) = fixture();
        let names = [
            "浅影阿 - 牡丹亭.flac",
            "21 Savage,J. Cole - a lot.flac",
            "R. Kelly - The World's Greatest.mp3",
            "Janet Jackson - Together Again.flac",
            "Kanye West - Late Registration.mp3",
            "Kanye West - Graduation.mp3",
        ];
        for name in &names {
            std::fs::write(dir.join(name), b"audio data").unwrap();
        }
        app.state.navigate(dir.to_str().unwrap());
        app.state.set_view_mode(arca_engine::ViewMode::Grid);

        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((800.0, 600.0), 1.0 / 60.0);

        ui.frame(&input, |f| {
            app.build(f, &input);

            // Test derived typographic metrics on live Frame
            let derived_card_h = derive_grid_card_height(f);
            let derived_pitch = derive_grid_row_pitch(f);
            assert!(
                derived_card_h >= GRID_DEFAULT_CARD_HEIGHT,
                "derived height ({derived_card_h}) must cover default height"
            );
            assert_eq!(derived_pitch, derived_card_h + GRID_GAP);

            // Verify fluid column allocation
            assert!(
                app.current_grid_columns >= 6,
                "expected at least 6 fluid columns in 800px width, got {}",
                app.current_grid_columns
            );

            // Verify that CJK and Latin names wrap into two lines inside fluid width.
            let text_width = GRID_MIN_CARD_WIDTH
                - (GRID_CARD_PAD * 2.0);
            let cjk_lines = theme::break_lines(
                f,
                names[0],
                GRID_FONT_SIZE,
                text_width,
                GRID_MAX_LABEL_LINES,
            );
            assert_eq!(cjk_lines.len(), 2, "CJK name wraps into 2 lines");
            let cjk_h1 = f.measure_text(&cjk_lines[0], GRID_FONT_SIZE).height;
            let cjk_h2 = f.measure_text(&cjk_lines[1], GRID_FONT_SIZE).height;
            let total_text_h = cjk_h1 + GRID_LABEL_LINE_GAP + cjk_h2;

            let total_card_content = (GRID_CARD_PAD * 2.0)
                + GRID_ICON_SIZE
                + GRID_ART_LABEL_GAP
                + total_text_h;
            assert!(
                total_card_content <= derived_card_h,
                "card content ({total_card_content}px) must fit inside derived card height ({derived_card_h}px)"
            );

            // Clearance between row 0 text bottom and row 1 art top
            let row_0_text_bottom = GRID_CARD_PAD
                + GRID_ICON_SIZE
                + GRID_ART_LABEL_GAP
                + total_text_h;
            let row_1_art_top = derived_pitch + GRID_CARD_PAD;
            assert!(
                row_1_art_top > row_0_text_bottom,
                "row 1 preview ({row_1_art_top}px) must be below row 0 text ({row_0_text_bottom}px)"
            );
            let clearance = row_1_art_top - row_0_text_bottom;
            assert!(
                clearance >= 8.0,
                "clearance between row 0 text and row 1 preview should be comfortable, got {clearance}px"
            );
        });
    }

    #[test]
    fn grid_layout_edge_cases_and_interaction_integrity() {
        let (dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        app.state.set_view_mode(arca_engine::ViewMode::Grid);

        // 1. Edge Case: Empty Directory
        let empty_dir = dir.join("empty_folder");
        std::fs::create_dir(&empty_dir).unwrap();
        app.state.navigate(empty_dir.to_str().unwrap());
        let input_std = optics_ui::Input::new((800.0, 600.0), 1.0 / 60.0);
        frame(&mut app, &mut ui, &input_std);
        let stats = ui.stats();
        assert!(
            stats.overflow.is_empty() && stats.duplicate_count == 0,
            "empty directory in grid view should render clean placeholder: {stats:?}"
        );

        // 2. Edge Case: Single Item Directory (items < columns)
        let single_dir = dir.join("single_folder");
        std::fs::create_dir(&single_dir).unwrap();
        std::fs::write(single_dir.join("sole_file.txt"), b"only one").unwrap();
        app.state.navigate(single_dir.to_str().unwrap());
        frame(&mut app, &mut ui, &input_std);
        let stats = ui.stats();
        assert!(
            stats.overflow.is_empty() && stats.duplicate_count == 0,
            "single item directory in grid view should render properly: {stats:?}"
        );

        // 3. Edge Case: Extreme Viewport Resizing (Very Narrow vs Very Wide)
        let input_narrow = optics_ui::Input::new((300.0, 400.0), 1.0 / 60.0);
        frame(&mut app, &mut ui, &input_narrow);
        assert_eq!(
            app.current_grid_columns, 2,
            "collapsed sidebar must free enough space for two columns"
        );

        let input_wide = optics_ui::Input::new((2560.0, 1440.0), 1.0 / 60.0);
        frame(&mut app, &mut ui, &input_wide);
        assert!(
            app.current_grid_columns >= 15,
            "ultrawide viewport should allocate 15+ fluid columns"
        );

        // 4. Edge Case: Keyboard Navigation (2D Grid Step Movement)
        let nav_dir = dir.join("nav_folder");
        std::fs::create_dir(&nav_dir).unwrap();
        for i in 0..12 {
            std::fs::write(nav_dir.join(format!("track_{i:02}.flac")), b"audio").unwrap();
        }
        app.state.navigate(nav_dir.to_str().unwrap());
        let input_nav = optics_ui::Input::new((800.0, 600.0), 1.0 / 60.0);
        frame(&mut app, &mut ui, &input_nav);
        let cols = app.current_grid_columns;
        assert!(cols >= 4);

        // Move Down from None selects index 0
        let mut down = optics_ui::Input::new((800.0, 600.0), 1.0 / 60.0);
        down.push_key(optics_ui::key::DOWN, true, false);
        frame(&mut app, &mut ui, &down);
        assert_eq!(app.state.selected(), Some(0));

        // Move Down from 0 jumps by `cols`
        frame(&mut app, &mut ui, &down);
        assert_eq!(app.state.selected(), Some(cols));

        // Move Right moves by +1
        let mut right = optics_ui::Input::new((800.0, 600.0), 1.0 / 60.0);
        right.push_key(optics_ui::key::RIGHT, true, false);
        frame(&mut app, &mut ui, &right);
        assert_eq!(app.state.selected(), Some(cols + 1));

        // Move Left moves by -1
        let mut left = optics_ui::Input::new((800.0, 600.0), 1.0 / 60.0);
        left.push_key(optics_ui::key::LEFT, true, false);
        frame(&mut app, &mut ui, &left);
        assert_eq!(app.state.selected(), Some(cols));

        // Move Up jumps back by `cols` to 0
        let mut up = optics_ui::Input::new((800.0, 600.0), 1.0 / 60.0);
        up.push_key(optics_ui::key::UP, true, false);
        frame(&mut app, &mut ui, &up);
        assert_eq!(app.state.selected(), Some(0));

        // 5. Edge Case: Inline Renaming Workflow in Grid View
        app.begin_rename("track_00.flac".to_string());
        assert_eq!(app.renaming.as_deref(), Some("track_00.flac"));
        // Render frame with rename textfield active
        frame(&mut app, &mut ui, &input_nav);
        let stats = ui.stats();
        assert!(
            stats.overflow.is_empty() && stats.duplicate_count == 0,
            "rename textfield renders cleanly inside card: {stats:?}"
        );

        // Cancel rename with Escape
        let mut esc = optics_ui::Input::new((800.0, 600.0), 1.0 / 60.0);
        esc.push_key(optics_ui::key::ESCAPE, true, false);
        frame(&mut app, &mut ui, &esc);
        assert!(app.renaming.is_none());
    }

    #[test]
    fn visual_hierarchy_metrics_and_borderless_chrome() {
        assert_eq!(GRID_MIN_CARD_WIDTH, 94.0);
        assert_eq!(GRID_MAX_CARD_WIDTH, 116.0);
        assert_eq!(GRID_GAP, 4.0);
        assert_eq!(GRID_DEFAULT_CARD_HEIGHT, 104.0);
        assert_eq!(GRID_DEFAULT_CARD_HEIGHT + GRID_GAP, 108.0);

        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &input);
        }

        // Sidebar rows should have compact 32px height
        let places = app
            .drop_targets
            .iter()
            .filter(|t| !t.is_bookmark_zone && t.rect.x < app.sidebar_width)
            .collect::<Vec<_>>();
        assert!(!places.is_empty());
        for target in places {
            assert_eq!(
                target.rect.h,
                layout::CONTROL,
                "sidebar place/bookmark row height should be 32px"
            );
        }
    }

    #[test]
    fn grid_card_desktop_presentation_hover_and_selection_invariants() {
        let (dir, mut app) = fixture();
        let f1 = dir.join("vault");
        let f2 = dir.join("notes.txt");
        std::fs::create_dir(&f1).unwrap();
        std::fs::write(&f2, b"hello").unwrap();

        app.state.navigate(dir.to_str().unwrap());
        app.state.set_view_mode(arca_engine::ViewMode::Grid);

        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);

        // Frame 1: Resting state — build initial geometry and settle
        frame(&mut app, &mut ui, &input);
        frame(&mut app, &mut ui, &input);
        let stats = ui.stats();
        assert!(
            stats.overflow.is_empty() && stats.duplicate_count == 0,
            "grid cards render cleanly at rest: {stats:?}"
        );

        // Frame 2: Select the first item ("vault")
        app.state.select_visible(0);
        assert!(app.state.is_selected(0));
        assert!(!app.state.is_selected(1));

        frame(&mut app, &mut ui, &input);
        let stats = ui.stats();
        assert!(
            stats.overflow.is_empty() && stats.duplicate_count == 0,
            "selected grid card renders cleanly: {stats:?}"
        );

        // Frame 3: Hover over the first card's drop/hit target
        let f1_path = f1.to_string_lossy().into_owned();
        let target = app
            .drop_targets
            .iter()
            .find(|t| !t.is_bookmark_zone && t.target_path == f1_path)
            .cloned()
            .expect("must register navigable directory drop target for vault in grid");

        let vault_idx = app
            .state
            .entries()
            .iter()
            .position(|e| e.name == "vault")
            .expect("vault must exist in entries");

        let mut hover_in = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        hover_in.set_cursor(target.rect.x + target.rect.w / 2.0, target.rect.y + 30.0);
        frame(&mut app, &mut ui, &hover_in);

        assert_eq!(
            app.next_hovered_grid_index,
            Some(vault_idx),
            "hovering inside card hit zone must capture hovered grid index (entries: {:?}, target: {:?})",
            app.state
                .entries()
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            target.rect
        );
        let stats = ui.stats();
        assert!(
            stats.overflow.is_empty() && stats.duplicate_count == 0,
            "hovered grid card renders cleanly: {stats:?}"
        );

        // Frame 4: Run next frame with the hovered index applied
        frame(&mut app, &mut ui, &hover_in);
        assert_eq!(app.hovered_grid_index, Some(vault_idx));
        assert_eq!(ui.cursor_hint(), optics_ui::CursorHint::Default);
        assert!(!app.active_drag.as_ref().is_some_and(|d| d.started));
    }
}
