//! Icon glyphs for files, folders and chrome.
//!
//! Arca owns its icon artwork as SVG in `assets/icons/*.svg` (see the README
//! there). Optics carries no format parsers (Optics ADR-0174), so
//! [`vector`] decodes each asset into format-agnostic vector commands and
//! [`IconSet::register`] registers the whole set on one `optics_ui` context
//! (ADR-0025). Icon ids are generational handles owned by that context: an
//! [`IconSet`] is valid only for the [`Ui`] it was registered on, and is
//! released with [`IconSet::unregister`] before the context goes away. Glyphs
//! are drawn through the native icon widgets: vector-crisp at any size,
//! theme-tinted where the artwork uses `currentColor`, no raster assets.

mod vector;

use arca_engine::bookmarks::BookmarkKind;
use arca_engine::entry::{Entry, FileType};
use optics_ui::{Frame, IconId, Ui};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArtworkState {
    Normal,
    Hovered,
    Selected,
}

/// One glyph of arca's icon set; the variant name is the PascalCase of
/// the SVG file name in `assets/icons/`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum AssetId {
    AlertCircle,
    Aperture,
    Archive,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ChevronDown,
    ChevronRight,
    ChevronUp,
    Code,
    Columns,
    Download,
    Eject,
    Eye,
    EyeOff,
    File,
    FileLarge,
    FileText,
    Film,
    Folder,
    FolderLarge,
    GitBranch,
    Grid,
    Home,
    Image,
    Info,
    Link2,
    List,
    Monitor,
    Moon,
    Music,
    Plus,
    RefreshCw,
    Search,
    Settings,
    Sidebar,
    Sun,
    Terminal,
    TextLines,
    Trash,
    Usb,
    Maximize,
    Minimize,
    Restore,
    X,
}

pub(crate) mod ids {
    //! Keeps call sites reading `ids::X`.
    pub(crate) use super::AssetId::*;
}

/// In folder-large.svg the front panel occupies y=7..20 of the 24-unit box.
/// Measure the mark against that panel so the tab never affects its balance.
fn folder_mark_layout(kind: AssetId, size: f32) -> (f32, f32) {
    let unit = size / 24.0;
    let face_height = 13.0 * unit;
    // Enclosed shapes carry more visual weight than open strokes.
    let fraction = match kind {
        ids::Image | ids::Film | ids::Monitor => 0.50,
        _ => 0.55,
    };
    (face_height * fraction, 7.0 * unit + face_height * 0.5)
}

/// The sheet spans y=2.5..21.5. Keep the mark just below its centre,
/// allowing one unit between the top ink and the fold ending at y=8.5.
fn file_mark_layout(size: f32) -> (f32, f32) {
    let unit = size / 24.0;
    (9.0 * unit, 13.125 * unit)
}

impl AssetId {
    /// Number of glyphs in the set.
    pub(crate) const COUNT: usize = AssetId::X as usize + 1;

    pub(crate) const ALL: [AssetId; Self::COUNT] = [
        AssetId::AlertCircle,
        AssetId::Aperture,
        AssetId::Archive,
        AssetId::ArrowLeft,
        AssetId::ArrowRight,
        AssetId::ArrowUp,
        AssetId::ChevronDown,
        AssetId::ChevronRight,
        AssetId::ChevronUp,
        AssetId::Code,
        AssetId::Columns,
        AssetId::Download,
        AssetId::Eject,
        AssetId::Eye,
        AssetId::EyeOff,
        AssetId::File,
        AssetId::FileLarge,
        AssetId::FileText,
        AssetId::Film,
        AssetId::Folder,
        AssetId::FolderLarge,
        AssetId::GitBranch,
        AssetId::Grid,
        AssetId::Home,
        AssetId::Image,
        AssetId::Info,
        AssetId::Link2,
        AssetId::List,
        AssetId::Monitor,
        AssetId::Moon,
        AssetId::Music,
        AssetId::Plus,
        AssetId::RefreshCw,
        AssetId::Search,
        AssetId::Settings,
        AssetId::Sidebar,
        AssetId::Sun,
        AssetId::Terminal,
        AssetId::TextLines,
        AssetId::Trash,
        AssetId::Usb,
        AssetId::Maximize,
        AssetId::Minimize,
        AssetId::Restore,
        AssetId::X,
    ];

    /// The SVG source, embedded at compile time.
    fn svg(self) -> &'static str {
        match self {
            AssetId::AlertCircle => include_str!("../../../assets/icons/alert-circle.svg"),
            AssetId::Aperture => include_str!("../../../assets/icons/aperture.svg"),
            AssetId::Archive => include_str!("../../../assets/icons/archive.svg"),
            AssetId::ArrowLeft => include_str!("../../../assets/icons/arrow-left.svg"),
            AssetId::ArrowRight => include_str!("../../../assets/icons/arrow-right.svg"),
            AssetId::ArrowUp => include_str!("../../../assets/icons/arrow-up.svg"),
            AssetId::ChevronDown => include_str!("../../../assets/icons/chevron-down.svg"),
            AssetId::ChevronRight => include_str!("../../../assets/icons/chevron-right.svg"),
            AssetId::ChevronUp => include_str!("../../../assets/icons/chevron-up.svg"),
            AssetId::Code => include_str!("../../../assets/icons/code.svg"),
            AssetId::Columns => include_str!("../../../assets/icons/columns.svg"),
            AssetId::Download => include_str!("../../../assets/icons/download.svg"),
            AssetId::Eject => include_str!("../../../assets/icons/eject.svg"),
            AssetId::Eye => include_str!("../../../assets/icons/eye.svg"),
            AssetId::EyeOff => include_str!("../../../assets/icons/eye-off.svg"),
            AssetId::File => include_str!("../../../assets/icons/file.svg"),
            AssetId::FileLarge => include_str!("../../../assets/icons/file-large.svg"),
            AssetId::FileText => include_str!("../../../assets/icons/file-text.svg"),
            AssetId::Film => include_str!("../../../assets/icons/film.svg"),
            AssetId::Folder => include_str!("../../../assets/icons/folder.svg"),
            AssetId::FolderLarge => include_str!("../../../assets/icons/folder-large.svg"),
            AssetId::GitBranch => include_str!("../../../assets/icons/git-branch.svg"),
            AssetId::Grid => include_str!("../../../assets/icons/grid.svg"),
            AssetId::Home => include_str!("../../../assets/icons/home.svg"),
            AssetId::Image => include_str!("../../../assets/icons/image.svg"),
            AssetId::Info => include_str!("../../../assets/icons/info.svg"),
            AssetId::Link2 => include_str!("../../../assets/icons/link-2.svg"),
            AssetId::List => include_str!("../../../assets/icons/list.svg"),
            AssetId::Monitor => include_str!("../../../assets/icons/monitor.svg"),
            AssetId::Moon => include_str!("../../../assets/icons/moon.svg"),
            AssetId::Music => include_str!("../../../assets/icons/music.svg"),
            AssetId::Plus => include_str!("../../../assets/icons/plus.svg"),
            AssetId::RefreshCw => include_str!("../../../assets/icons/refresh-cw.svg"),
            AssetId::Search => include_str!("../../../assets/icons/search.svg"),
            AssetId::Sidebar => include_str!("../../../assets/icons/sidebar.svg"),
            AssetId::Settings => include_str!("../../../assets/icons/settings.svg"),
            AssetId::Sun => include_str!("../../../assets/icons/sun.svg"),
            AssetId::Terminal => include_str!("../../../assets/icons/terminal.svg"),
            AssetId::TextLines => include_str!("../../../assets/icons/text-lines.svg"),
            AssetId::Trash => include_str!("../../../assets/icons/trash.svg"),
            AssetId::Usb => include_str!("../../../assets/icons/usb.svg"),
            AssetId::Maximize => include_str!("../../../assets/icons/maximize.svg"),
            AssetId::Minimize => include_str!("../../../assets/icons/minimize.svg"),
            AssetId::Restore => include_str!("../../../assets/icons/restore.svg"),
            AssetId::X => include_str!("../../../assets/icons/x.svg"),
        }
    }
}

/// Arca's glyphs registered on one `optics_ui` context.
///
/// A plain table of generational ids, `Copy` so builders can hold it across
/// closures that also borrow the app mutably. [`IconSet::EMPTY`] maps every
/// glyph to [`IconId::NONE`], for which widgets draw no glyph.
///
/// Generational ids do not name their context: two fresh contexts hand out
/// the same first ids. The set therefore records the address of the context
/// it was registered on, so releasing it on a different context (which would
/// free that context's same-numbered glyphs) is caught instead of silent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IconSet {
    ids: [IconId; AssetId::COUNT],
    /// Address of the owning `optics_ui`, or 0 for [`IconSet::EMPTY`]. Kept
    /// as an address, never dereferenced.
    owner: usize,
}

impl Default for IconSet {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl IconSet {
    pub(crate) const EMPTY: IconSet = IconSet {
        ids: [IconId::NONE; AssetId::COUNT],
        owner: 0,
    };

    /// Decode every asset and register it on `ui`. A glyph that fails to
    /// decode or register is logged and left as [`IconId::NONE`]; the
    /// `every_asset_registers` test keeps that from shipping.
    pub(crate) fn register(ui: &mut Ui) -> IconSet {
        let mut set = IconSet {
            owner: ui.as_raw() as usize,
            ..IconSet::EMPTY
        };
        for asset in AssetId::ALL {
            let registered = vector::decode(asset.svg())
                .map_err(|e| e.to_string())
                .and_then(|icon| {
                    ui.register_icon(&icon)
                        .ok_or_else(|| "optics-ui rejected the vector icon".to_owned())
                });
            match registered {
                Ok(id) => set.ids[asset as usize] = id,
                Err(e) => log::warn!(target: "arca_ui", "icon {asset:?} unavailable: {e}"),
            }
        }
        set
    }

    /// Release every glyph from `ui` and reset to [`IconSet::EMPTY`].
    ///
    /// # Panics
    ///
    /// If `ui` is not the context the set was registered on. An empty set
    /// may be released on any context.
    pub(crate) fn unregister(&mut self, ui: &mut Ui) {
        if self.owner == 0 {
            return;
        }
        assert_eq!(
            self.owner,
            ui.as_raw() as usize,
            "IconSet released on a context it was not registered on"
        );
        for id in self.ids {
            ui.unregister_icon(id);
        }
        *self = IconSet::EMPTY;
    }

    /// Whether every glyph is live on `ui` itself. The address check rules
    /// out ids from another context. The registry lookup rules out a new
    /// context allocated at a dropped one's address.
    #[cfg(test)]
    pub(crate) fn is_registered_on(&self, ui: &mut Ui) -> bool {
        let raw = ui.as_raw();
        self.owner == raw as usize
            && self.ids.iter().all(|&id| {
                // SAFETY: `raw` is live for this borrow; icon_info only reads
                // the context's registry.
                !unsafe { optics_ui::sys::optics_ui_icon_info(raw, id.raw()) }.is_null()
            })
    }

    /// The context-local icon id for `asset`.
    pub(crate) fn id(&self, asset: AssetId) -> IconId {
        self.ids[asset as usize]
    }

    pub(crate) fn icon(&self, frame: &mut Frame, asset: AssetId, size: f32) {
        frame.icon(self.id(asset), size);
    }

    /// Keep the silhouette independent of the type mark. The mark is a
    /// separate widget so Optics scales its stroke to its own smaller box.
    pub(crate) fn artwork(
        &self,
        frame: &mut Frame,
        directory: bool,
        kind: AssetId,
        size: f32,
        state: ArtworkState,
    ) -> optics_ui::Rect {
        use optics_ui::{Align, Color, Insets, Style};

        // A translucent shade over the same base keeps the tab and fold
        // responsive to the selection colour without flattening the artwork.
        let (base, face) = if directory {
            (ids::FolderLarge, Color::rgba(148, 172, 197, 255))
        } else {
            (ids::FileLarge, Color::rgba(180, 191, 205, 255))
        };
        let face = match state {
            ArtworkState::Normal => face,
            ArtworkState::Hovered => face.lerp(frame.theme().fg(), 0.32),
            ArtworkState::Selected => face.lerp(frame.theme().accent(), 0.88),
        };
        let draw_base = |f: &mut Frame| {
            f.push_style(Style::new().with_fg(face));
            self.icon(f, base, size);
            f.pop_style();
            f.response().rect
        };
        let mark = match kind {
            ids::Folder | ids::File => return draw_base(frame),
            ids::FileText => ids::TextLines,
            other => other,
        };
        let (mark_size, center_y) = if directory {
            folder_mark_layout(mark, size)
        } else {
            file_mark_layout(size)
        };
        let top = center_y - mark_size * 0.5;
        frame.stack().width(size).height(size).show(|f| {
            let bounds = draw_base(f);
            f.column()
                .width(size)
                .height(size)
                .cross(Align::Center)
                .padding(Insets {
                    top,
                    ..Insets::ZERO
                })
                .show(|f| {
                    let ink = match state {
                        ArtworkState::Normal => Color::rgba(66, 88, 113, 255),
                        ArtworkState::Hovered => Color::rgba(30, 47, 70, 255),
                        ArtworkState::Selected => Color::rgba(248, 251, 255, 255),
                    };
                    f.push_style(Style::new().with_fg(ink));
                    self.icon(f, mark, mark_size);
                    f.pop_style();
                });
            bounds
        })
    }

    /// Pressable Optics containers expose their name to the semantic tree
    /// without painting a text label beside the glyph.
    pub(crate) fn button(&self, frame: &mut Frame, asset: AssetId, tip: &str, size: f32) -> bool {
        self.tool(frame, asset, tip, size, false).clicked
    }

    pub(crate) fn tool(
        &self,
        frame: &mut Frame,
        asset: AssetId,
        tip: &str,
        size: f32,
        active: bool,
    ) -> optics_ui::Response {
        let theme = frame.theme();
        let bg = if active {
            theme.active()
        } else {
            optics_ui::Color::TRANSPARENT
        };
        let button = frame
            .row()
            .id_label(tip, tip)
            .height(size)
            .width(size)
            .align(optics_ui::Align::Center)
            .cross(optics_ui::Align::Center)
            .corner_radii(optics_ui::CornerRadii::uniform(7.0))
            .bg(bg)
            .style(
                optics_ui::Style::new()
                    .with_bg_hover(if active { bg } else { theme.hover() })
                    .with_bg_pressed(theme.active()),
            );
        // A tooltip anchored to a menu trigger would cover the open menu.
        let button = if active { button } else { button.tooltip(tip) };
        button.show(|f| self.icon(f, asset, 18.0)).0
    }

    /// Keep the shortcut inside the same hit target as the action.
    pub(crate) fn menu_action(
        &self,
        frame: &mut Frame,
        asset: AssetId,
        label: &str,
        shortcut: &str,
        enabled: bool,
        tones: &crate::theme::Tones,
    ) -> optics_ui::Response {
        let ink = if enabled {
            frame.theme().fg()
        } else {
            tones.popover.lerp(tones.muted, 0.65)
        };
        frame
            .row()
            .id_label(label, label)
            .height(crate::layout::CONTROL)
            .padding_xy(8., 0.)
            .gap(8.)
            .items_center()
            .disabled(!enabled)
            .style(
                optics_ui::Style::new()
                    .with_corner_radius(8.)
                    .with_bg_hover(tones.row_hover)
                    .with_bg_pressed(tones.nav_selected),
            )
            .show(|f| {
                f.push_style(optics_ui::Style::new().with_fg(ink));
                self.icon(f, asset, 18.);
                f.text(label).flex(1.).ellipsis().show();
                f.pop_style();
                f.text(shortcut)
                    .size(12.)
                    .color(if enabled { tones.muted } else { ink })
                    .show();
            })
            .0
    }

    /// Full-width desktop sidebar row with a leading icon, compact 32px height,
    /// 18px icon size, ellipsis overflow, and native `CursorPolicy::Arrow`
    /// (Optics v0.0.94).
    pub(crate) fn selectable_arrow(
        &self,
        frame: &mut Frame,
        asset: AssetId,
        label: &str,
        selected: bool,
        tones: &crate::theme::Tones,
    ) -> optics_ui::Response {
        let ink = if selected {
            frame.theme().fg()
        } else {
            tones.muted
        };
        frame
            .item(label)
            .id("drop")
            // Optics paints the selected item with its pressed background.
            .style(
                optics_ui::Style::new()
                    .with_padding(8.0)
                    .with_corner_radius(7.0)
                    .with_bg_hover(tones.nav_hover)
                    .with_bg_pressed(tones.nav_selected)
                    .with_fg(ink),
            )
            .selected(selected)
            .icon(self.id(asset), 18.0)
            .height(crate::layout::CONTROL)
            .arrow()
            .ellipsis()
            .show()
    }
}

/// Icon for a directory entry (type glyph + MIME / extension mapping).
pub fn entry_icon(e: &Entry) -> AssetId {
    match e.file_type {
        FileType::Directory => dir_icon(&e.name),
        FileType::Symlink => {
            if e.navigable {
                dir_icon(&e.name)
            } else {
                ids::Link2
            }
        }
        _ => {
            let mime = &e.mime_type;
            if mime.starts_with("image/") {
                ids::Image
            } else if mime.starts_with("audio/") {
                ids::Music
            } else if mime.starts_with("video/") {
                ids::Film
            } else if mime == "application/x-desktop" {
                ids::Monitor
            } else if mime == "application/x-executable" || mime == "text/x-script" {
                ids::Terminal
            } else if mime == "application/zip"
                || mime == "application/x-tar"
                || mime == "application/gzip"
                || mime == "application/x-xz"
                || mime == "application/x-7z-compressed"
            {
                ids::Archive
            } else {
                file_icon(&e.name)
            }
        }
    }
}

pub fn bookmark_icon(kind: BookmarkKind) -> AssetId {
    match kind {
        BookmarkKind::Home => ids::Home,
        BookmarkKind::Desktop => ids::Monitor,
        BookmarkKind::Documents => ids::FileText,
        BookmarkKind::Downloads => ids::Download,
        BookmarkKind::Music => ids::Music,
        BookmarkKind::Pictures => ids::Image,
        BookmarkKind::Videos => ids::Film,
        BookmarkKind::Trash => ids::Trash,
        BookmarkKind::Folder => ids::Folder,
    }
}

/// Glyph for a removable volume in the sidebar.
///
/// One glyph regardless of state: a mounted stick is still the same stick, and
/// the row's own label already says whether it needs mounting.
pub fn volume_icon() -> AssetId {
    ids::Usb
}

fn file_icon(name: &str) -> AssetId {
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    let icon = match ext {
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "svg" | "webp" | "ico" => ids::Image,
        "mp3" | "wav" | "ogg" | "flac" | "aac" | "m4a" | "wma" => ids::Music,
        "mp4" | "avi" | "mkv" | "mov" | "wmv" | "flv" | "webm" => ids::Film,
        "zip" | "tar" | "gz" | "bz2" | "xz" | "7z" | "rar" => ids::Archive,
        "c" | "h" | "cpp" | "hpp" | "py" | "js" | "ts" | "rs" | "go" | "java" => ids::Code,
        "sh" | "bash" | "zsh" | "fish" => ids::Terminal,
        "txt" | "md" | "org" | "rst" | "pdf" | "doc" | "docx" | "json" | "xml" | "yaml" | "yml"
        | "toml" | "ini" | "cfg" | "conf" | "log" => ids::FileText,
        _ => ids::File,
    };
    // No extension (or the extension is the whole name, e.g. ".gitignore").
    if ext == lower { ids::File } else { icon }
}

fn dir_icon(name: &str) -> AssetId {
    match name {
        "Desktop" => ids::Monitor,
        "Documents" => ids::FileText,
        "Downloads" => ids::Download,
        "Music" => ids::Music,
        "Pictures" => ids::Image,
        "Videos" => ids::Film,
        ".git" => ids::GitBranch,
        ".config" => ids::Settings,
        _ => ids::Folder,
    }
}

#[cfg(test)]
mod tests {
    //! Behaviour tests for this module.

    use super::*;

    #[test]
    fn file_marks_clear_the_fold_and_stay_near_the_sheet_centre() {
        for size in [48.0, 60.0, 120.0] {
            let unit = size / 24.0;
            let (edge, center) = file_mark_layout(size);
            assert!(center - edge / 2.0 > 8.5 * unit);
            assert!(center <= 13.25 * unit);
            // Include the image glyph's 1-unit stroke on its y=3.5 edge.
            let image_top = center - edge * 9.5 / 24.0;
            assert!(image_top >= 9.5 * unit);
        }
    }

    #[test]
    fn folder_marks_leave_balanced_space_on_the_front_panel() {
        for size in [48.0, 60.0, 120.0] {
            let face_top = size * 7.0 / 24.0;
            let face_bottom = size * 20.0 / 24.0;
            for kind in AssetId::ALL {
                let (edge, center) = folder_mark_layout(kind, size);
                let above = center - edge / 2.0 - face_top;
                let below = face_bottom - center - edge / 2.0;
                assert!((above - below).abs() < 0.001);
                assert!(above >= (face_bottom - face_top) * 0.225 - 0.001);
            }
            assert!(
                folder_mark_layout(ids::Image, size).0 < folder_mark_layout(ids::Settings, size).0
            );
        }
    }

    #[test]
    fn every_asset_decodes() {
        for asset in AssetId::ALL {
            let icon = vector::decode(asset.svg()).unwrap_or_else(|e| panic!("{asset:?}: {e}"));
            assert!(!icon.is_empty(), "{asset:?}: decoded icon has geometry");
        }
    }

    #[test]
    fn all_is_complete_and_ordered() {
        for (i, asset) in AssetId::ALL.into_iter().enumerate() {
            assert_eq!(
                asset as usize, i,
                "ALL must list variants in declaration order"
            );
        }
    }

    #[test]
    fn every_asset_registers() {
        let mut ui = Ui::headless().expect("headless ui");
        let mut set = IconSet::register(&mut ui);
        for asset in AssetId::ALL {
            let id = set.id(asset);
            assert!(!id.is_none(), "{asset:?} failed to register");
            assert!(
                id.raw().0 >= optics_ui::sys::optics_ui_icon_id::OPTICS_UI_ICON_BUILTIN_COUNT.0,
                "{asset:?} aliases a built-in"
            );
        }
        set.unregister(&mut ui);
        assert_eq!(set, IconSet::EMPTY);
    }

    #[test]
    fn icon_sets_are_per_context() {
        let mut a = Ui::headless().expect("headless ui");
        let mut b = Ui::headless().expect("headless ui");
        let mut set_a = IconSet::register(&mut a);
        let mut set_b = IconSet::register(&mut b);
        assert!(set_a.is_registered_on(&mut a) && set_b.is_registered_on(&mut b));
        assert!(
            !set_a.is_registered_on(&mut b),
            "ids alone must not pass for another context"
        );
        // Unregistering from one context leaves the other's glyphs intact.
        set_a.unregister(&mut a);
        // SAFETY: `b` is live; icon_info only reads its registry.
        let desc =
            unsafe { optics_ui::sys::optics_ui_icon_info(b.as_raw(), set_b.id(ids::Folder).raw()) };
        assert!(!desc.is_null(), "context b still owns its folder glyph");
        set_b.unregister(&mut b);
    }

    #[test]
    #[should_panic(expected = "not registered on")]
    fn releasing_on_another_context_panics() {
        let mut a = Ui::headless().expect("headless ui");
        let mut b = Ui::headless().expect("headless ui");
        let mut set = IconSet::register(&mut a);
        set.unregister(&mut b);
    }
}
