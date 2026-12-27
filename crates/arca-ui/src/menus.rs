//! Floating menus: the right-click context menu for file rows and the
//! toolbar settings popup. Both use the tessera popover material.
//!
//! Overlay ids hash per id-scope, so every `place_open`/`place`/
//! `place_close` for one menu must run in the same scope — these builders
//! (called from the root build scope) own all of them; the triggers deeper
//! in the tree only record anchor state on [`UiApp`]. optics-ui itself dismisses
//! an open overlay on Escape or an outside press (with a same-frame grace
//! for the opening click), which these builders mirror back into app state.

use arca_engine::{ViewMode, config::ThemeMode};
use optics_ui::patterns::{MenuItem, PopupMenu};
use optics_ui::{Align, Color, CornerRadii, Frame, Insets, LayoutOpts, PlaceOpts, Rect, Style};

use crate::app::{CTX_MENU_ID, SETTINGS_MENU_ID, SIDEBAR_MENU_ID, UiApp, VOLUME_MENU_ID};
use crate::icons::{AssetId, IconSet, ids};
use crate::layout::{CONTROL, INLINE_FORWARD, INLINE_UP};
use crate::theme::Tones;

/// Opaque Tessera popover with a painted shadow.
pub(crate) fn popover_opts(tones: &Tones, anchor: Rect) -> PlaceOpts {
    PlaceOpts {
        layout: LayoutOpts {
            gap: 2.0,
            padding: optics_ui::Insets::all(6.0),
            cross: Align::Stretch,
            bg: tones.popover,
            border: tones.popover_border,
            border_width: 1.0,
            corner_radii: CornerRadii::uniform(12.0),
            shadow: tones.popover_shadow,
            min_width: 180.0,
            ..Default::default()
        },
        ..PlaceOpts::anchored(anchor)
    }
}

/// Run the first open for a pending menu; returns false when the overlay is
/// (or has just been) closed, meaning the app-side state stays cleared.
fn ensure_open(f: &mut Frame, id: &str, opened: &mut bool) -> bool {
    if !*opened {
        if f.place_is_open(id) {
            // Re-anchored while open: cycle the open state so the dismissal
            // grace covers this frame's triggering click.
            f.place_close(id);
        }
        f.place_open(id);
        *opened = true;
    }
    f.place_is_open(id)
}

pub(crate) fn build_ctx_menu(app: &mut UiApp, f: &mut Frame, _tones: &Tones) {
    let icons = app.icons;
    let Some(mut menu) = app.ctx_menu.take() else {
        return;
    };
    if !ensure_open(f, CTX_MENU_ID, &mut menu.opened) {
        return;
    }

    enum Action {
        None,
        Open,
        QuickLook,
        OpenInNewTab(String),
        ToggleBookmark(String),
        Rename(String),
        Copy,
        Cut,
        Paste,
        CopyPath(String),
        OpenWith(arca_xdg::DesktopEntry),
        Restore,
        Purge(Vec<String>),
        Trash,
    }

    let mut items = Vec::new();
    let mut actions = Vec::new();

    items.push(MenuItem::new("Open").icon(icons.id(ids::Folder)));
    actions.push(Action::Open);

    items.push(
        MenuItem::new("Quick Look")
            .icon(icons.id(ids::Eye))
            .shortcut("Space"),
    );
    actions.push(Action::QuickLook);

    let selected_directory = app
        .state
        .selected_entry()
        .filter(|entry| entry.navigable)
        .and_then(|_| app.state.selected_path());
    if let Some(ref path) = selected_directory {
        items.push(MenuItem::new("Open in New Tab").icon(icons.id(ids::Plus)));
        actions.push(Action::OpenInNewTab(path.clone()));

        let is_bookmarked = app.state.is_bookmarked(path);
        let bookmark_label = if is_bookmarked {
            "Remove from Bookmarks"
        } else {
            "Add to Bookmarks"
        };
        items.push(MenuItem::new(bookmark_label).icon(icons.id(ids::Folder)));
        actions.push(Action::ToggleBookmark(path.clone()));
    }

    if let Some(name) = app.state.selected_entry().map(|e| e.name.clone()) {
        items.push(MenuItem::new("Rename").shortcut("F2"));
        actions.push(Action::Rename(name));
    }

    items.push(
        MenuItem::new("Copy")
            .icon(icons.id(ids::FileText))
            .shortcut("Ctrl+C"),
    );
    actions.push(Action::Copy);

    items.push(
        MenuItem::new("Cut")
            .icon(icons.id(ids::FileText))
            .shortcut("Ctrl+X"),
    );
    actions.push(Action::Cut);

    items.push(
        MenuItem::new("Paste")
            .icon(icons.id(ids::FileText))
            .shortcut("Ctrl+V"),
    );
    actions.push(Action::Paste);

    if let Some(path) = app.state.selected_path() {
        items.push(MenuItem::new("Copy Path").icon(icons.id(ids::Link2)));
        actions.push(Action::CopyPath(path));
    }

    for app_entry in menu.open_with.iter().take(3) {
        let label = format!("Open with {}", app_entry.name);
        items.push(MenuItem::new(label).icon(icons.id(ids::Terminal)));
        actions.push(Action::OpenWith(app_entry.clone()));
    }

    items.push(MenuItem::separator());
    actions.push(Action::None);

    if app.state.is_showing_trash() {
        let names = app.state.selected_entry_names();
        let label = if names.len() > 1 {
            format!("Restore {} items", names.len())
        } else {
            "Restore".to_string()
        };
        items.push(
            MenuItem::new(label)
                .icon(icons.id(ids::RefreshCw))
                .disabled(app.state.is_purging_trash()),
        );
        actions.push(Action::Restore);

        let purge_label = if names.len() > 1 {
            format!("Delete {} items permanently", names.len())
        } else {
            "Delete permanently".to_string()
        };
        items.push(
            MenuItem::new(purge_label)
                .icon(icons.id(ids::Trash))
                .disabled(app.state.is_purging_trash()),
        );
        actions.push(Action::Purge(names));
    } else {
        items.push(
            MenuItem::new("Move to Trash")
                .disabled(app.state.is_purging_trash())
                .icon(icons.id(ids::Trash))
                .shortcut("Delete"),
        );
        actions.push(Action::Trash);
    }

    let activated = PopupMenu::new(CTX_MENU_ID).show(f, menu.anchor, &items);

    if let Some(idx) = activated {
        match actions.get(idx) {
            Some(Action::Open) => {
                // The same token policy as Enter/double-click: directory
                // navigation never pays the synchronous token roundtrip.
                app.open_selected();
            }
            Some(Action::QuickLook) => {
                app.toggle_preview();
            }
            Some(Action::OpenInNewTab(path)) => {
                app.new_tab_at(path);
            }
            Some(Action::ToggleBookmark(path)) => {
                app.state.toggle_bookmark(path);
            }
            Some(Action::Rename(name)) => {
                app.begin_rename(name.clone());
            }
            Some(Action::Copy) => app.copy_files(f, arca_engine::TransferAction::Copy),
            Some(Action::Cut) => app.copy_files(f, arca_engine::TransferAction::Move),
            Some(Action::Paste) => app.paste_files(f),
            Some(Action::CopyPath(path)) => {
                f.copy(path);
                app.state.set_status("Path copied to clipboard".into());
            }
            Some(Action::OpenWith(app_entry)) => {
                if let Some(path_str) = app.state.selected_path() {
                    let token = optics_window::window_create_activation_token(Some(&app_entry.id));
                    let _ = app_entry
                        .spawn_with_token(&[std::path::Path::new(&path_str)], token.as_deref());
                }
            }
            Some(Action::Restore) => {
                app.state.restore_selected();
            }
            Some(Action::Purge(names)) => {
                app.state.begin_purge_trash_ids(names.clone());
            }
            Some(Action::Trash) => {
                app.state.trash_selected();
            }
            _ => {}
        }
        f.place_close(CTX_MENU_ID);
        app.ctx_menu = None;
    } else if f.place_is_open(CTX_MENU_ID) {
        app.ctx_menu = Some(menu);
    } else {
        app.ctx_menu = None;
    }
}

/// Context menu for items in the places / bookmarks sidebar.
pub(crate) fn build_sidebar_menu(app: &mut UiApp, f: &mut Frame, _tones: &Tones) {
    let icons = app.icons;
    let Some(mut menu) = app.sidebar_menu.take() else {
        return;
    };
    if !ensure_open(f, SIDEBAR_MENU_ID, &mut menu.opened) {
        return;
    }

    enum Action {
        None,
        OpenInNewTab,
        CopyPath,
        RemoveBookmark,
        EmptyTrash,
    }

    let mut items = Vec::new();
    let mut actions = Vec::new();

    items.push(MenuItem::new("Open in New Tab").icon(icons.id(ids::Plus)));
    actions.push(Action::OpenInNewTab);

    items.push(MenuItem::new("Copy Path").icon(icons.id(ids::Link2)));
    actions.push(Action::CopyPath);

    if menu.is_folder {
        items.push(MenuItem::separator());
        actions.push(Action::None);

        items.push(MenuItem::new("Remove from Bookmarks").icon(icons.id(ids::Folder)));
        actions.push(Action::RemoveBookmark);
    }

    if app.state.is_trash_location(&menu.path) {
        items.push(MenuItem::separator());
        actions.push(Action::None);

        items.push(
            MenuItem::new("Empty Trash")
                .icon(icons.id(ids::Trash))
                .disabled(app.state.is_purging_trash()),
        );
        actions.push(Action::EmptyTrash);
    }

    let activated = PopupMenu::new(SIDEBAR_MENU_ID).show(f, menu.anchor, &items);

    if let Some(idx) = activated {
        match actions.get(idx) {
            Some(Action::OpenInNewTab) => {
                app.new_tab_at(&menu.path);
            }
            Some(Action::CopyPath) => {
                f.copy(&menu.path);
                app.state.set_status("Path copied to clipboard".into());
            }
            Some(Action::RemoveBookmark) => {
                app.state.toggle_bookmark(&menu.path);
            }
            Some(Action::EmptyTrash) => {
                app.state.begin_empty_trash();
            }
            _ => {}
        }
        f.place_close(SIDEBAR_MENU_ID);
        app.sidebar_menu = None;
    } else if f.place_is_open(SIDEBAR_MENU_ID) {
        app.sidebar_menu = Some(menu);
    } else {
        app.sidebar_menu = None;
    }
}

/// Context menu for a removable volume row: mount, and the safe way to take a
/// stick back out.
pub(crate) fn build_volume_menu(app: &mut UiApp, f: &mut Frame, _tones: &Tones) {
    let icons = app.icons;
    let Some(mut menu) = app.volume_menu.take() else {
        return;
    };
    if !ensure_open(f, VOLUME_MENU_ID, &mut menu.opened) {
        return;
    }

    enum Action {
        None,
        Mount,
        Unmount,
        Eject,
        Open,
    }

    let volume = app
        .state
        .volumes
        .iter()
        .find(|volume| volume.device == menu.device)
        .cloned();
    let Some(volume) = volume else {
        // The stick was pulled while the menu was open.
        f.place_close(VOLUME_MENU_ID);
        app.volume_menu = None;
        return;
    };

    let mut items = Vec::new();
    let mut actions = Vec::new();
    // Without udisks2 nothing can be mounted or released; say so instead of
    // offering an item that can only fail.
    let can_manage = app.state.can_manage_volumes();

    if volume.is_mounted() {
        items.push(MenuItem::new("Open").icon(icons.id(ids::Folder)));
        actions.push(Action::Open);
        if can_manage {
            items.push(MenuItem::separator());
            actions.push(Action::None);
            items.push(MenuItem::new("Unmount").icon(icons.id(ids::Eject)));
            actions.push(Action::Unmount);
            items.push(MenuItem::new("Eject").icon(icons.id(ids::Eject)));
            actions.push(Action::Eject);
        }
    } else if can_manage {
        items.push(MenuItem::new("Mount").icon(icons.id(ids::Usb)));
        actions.push(Action::Mount);
    }

    if !can_manage {
        items.push(MenuItem::separator());
        actions.push(Action::None);
        items.push(MenuItem::new("Install udisks2 to mount media"));
        actions.push(Action::None);
    }

    let activated = PopupMenu::new(VOLUME_MENU_ID).show(f, menu.anchor, &items);

    if let Some(index) = activated {
        match actions.get(index) {
            Some(Action::Open) => {
                if let Some(mount_point) = &volume.mount_point {
                    let path = mount_point.to_string_lossy().into_owned();
                    if app.navigate_to(&path) {
                        app.location.set(&path);
                        app.location_focused = false;
                        app.location_focused_now = false;
                        app.location_completion = None;
                    }
                }
            }
            Some(Action::Mount) => app.open_volume(&volume.device),
            Some(Action::Unmount) => {
                app.state
                    .begin_volume_op(&volume.device, arca_engine::VolumeOp::Unmount);
            }
            Some(Action::Eject) => {
                app.state
                    .begin_volume_op(&volume.device, arca_engine::VolumeOp::Eject);
            }
            _ => {}
        }
        f.place_close(VOLUME_MENU_ID);
        app.volume_menu = None;
    } else if f.place_is_open(VOLUME_MENU_ID) {
        app.volume_menu = Some(menu);
    } else {
        app.volume_menu = None;
    }
}

const SECTION_HEIGHT: f32 = 22.0;
const CHOICE_HEIGHT: f32 = 52.0;
const SWITCH_PADDING: f32 = 4.0;

fn section(f: &mut Frame, tones: &Tones, title: &str) {
    f.row()
        .height(SECTION_HEIGHT)
        .padding_xy(8.0, 0.0)
        .items_center()
        .show(|f| {
            f.text(title)
                .size(12.0)
                .weight(600.0)
                .color(tones.muted)
                .show();
        });
}

/// The icon sits above a separate label, so "Columns" and "System" never
/// compete with their icons for horizontal space.
fn choice<T: Copy + Eq>(
    f: &mut Frame,
    tones: &Tones,
    icons: IconSet,
    title: &str,
    current: T,
    choices: [(T, AssetId, &str); 3],
) -> Option<T> {
    section(f, tones, title);
    let mut changed = None;
    f.grid(3)
        .row_height(CHOICE_HEIGHT)
        .col_gap(4.0)
        .align(Align::Stretch)
        .cross(Align::Stretch)
        .show(|f| {
            for (value, icon, label) in choices {
                let selected = value == current;
                let bg = if selected {
                    tones.nav_selected
                } else {
                    Color::TRANSPARENT
                };
                let (response, ()) = f
                    .column()
                    .id_label(label, label)
                    .gap(3.0)
                    .align(Align::Center)
                    .cross(Align::Center)
                    .corner_radii(CornerRadii::uniform(8.0))
                    .bg(bg)
                    .style(
                        Style::new()
                            .with_bg_hover(if selected { bg } else { tones.row_hover })
                            .with_bg_pressed(tones.nav_selected),
                    )
                    .show(|f| {
                        icons.icon(f, icon, 18.0);
                        f.text(label)
                            .size(12.0)
                            .weight(if selected { 600.0 } else { 400.0 })
                            .show();
                    });
                if response.clicked {
                    changed = Some(value);
                }
            }
        });
    changed
}

fn settings_items(app: &mut UiApp, f: &mut Frame, tones: &Tones) -> bool {
    let icons = app.icons;
    let mut close = false;
    if let Some(view) = choice(
        f,
        tones,
        icons,
        "View",
        app.state.view_mode,
        [
            (ViewMode::Grid, ids::Grid, "Grid"),
            (ViewMode::List, ids::List, "List"),
            (ViewMode::Miller, ids::Columns, "Columns"),
        ],
    ) {
        app.state.set_view_mode(view);
        close = true;
    }

    // Switches carry their own checked state and leave the menu open.
    f.column()
        .cross(Align::Stretch)
        .padding_xy(8.0, SWITCH_PADDING)
        .gap(0.)
        .show(|f| {
            let mut hidden = app.state.show_hidden;
            let mut thumbnails = app.state.show_thumbnails;
            f.size_next(0.0, CONTROL);
            if f.switch("Show hidden files", &mut hidden) {
                app.state.toggle_hidden();
            }
            f.size_next(0.0, CONTROL);
            if f.switch("Show thumbnails", &mut thumbnails) {
                app.state.toggle_thumbnails();
            }
        });

    if let Some(mode) = choice(
        f,
        tones,
        icons,
        "Theme",
        app.state.theme,
        [
            (ThemeMode::System, ids::Monitor, "System"),
            (ThemeMode::Light, ids::Sun, "Light"),
            (ThemeMode::Dark, ids::Moon, "Dark"),
        ],
    ) {
        app.state.set_theme(mode);
        close = true;
    }

    section(f, tones, "Actions");
    let mut action = |icon, label, shortcut, enabled| {
        icons
            .menu_action(f, icon, label, shortcut, enabled, tones)
            .clicked
    };
    if app.single_tab_window() && action(ids::Plus, "New tab", "Ctrl+T", true) {
        app.new_tab();
        close = true;
    }
    if app.viewport.0 < INLINE_FORWARD
        && action(
            ids::ArrowRight,
            "Forward",
            "Alt+→",
            app.state.can_go_forward(),
        )
    {
        app.go_forward();
        close = true;
    }
    if app.viewport.0 < INLINE_UP
        && action(
            ids::ArrowUp,
            "Parent folder",
            "Alt+↑",
            std::path::Path::new(app.state.display_path())
                .parent()
                .is_some(),
        )
    {
        app.go_up();
        close = true;
    }
    if action(ids::RefreshCw, "Refresh", "F5", true) {
        app.state.refresh();
        close = true;
    }
    close
}

/// Secondary actions, presentation and appearance share one menu.
pub(crate) fn build_settings_menu(app: &mut UiApp, f: &mut Frame, tones: &Tones) {
    let Some(mut menu) = app.settings_menu.take() else {
        // Toggled off this frame: keep the optics-ui overlay in sync.
        if f.place_is_open(SETTINGS_MENU_ID) {
            f.place_close(SETTINGS_MENU_ID);
        }
        return;
    };
    if !ensure_open(f, SETTINGS_MENU_ID, &mut menu.opened) {
        return;
    }

    let mut opts = popover_opts(tones, menu.anchor);
    opts.anchor_align = Align::Center;
    opts.bounds = Rect {
        x: 8.0,
        y: 8.0,
        w: app.viewport.0 - 16.0,
        h: app.viewport.1 - 16.0,
    };
    opts.rect.y += 6.0;
    opts.layout.width = 268.0_f32.min(opts.bounds.w);
    opts.layout.padding = Insets::all(8.0);
    opts.layout.border_width = 0.0;
    opts.layout.border = Color::TRANSPARENT;
    let room = app.viewport.1 - opts.rect.y - opts.rect.h - 24.0;
    // Three headings, two choice rows and one pair of switches.
    let gap = opts.layout.gap;
    let groups =
        3. * SECTION_HEIGHT + 2. * CHOICE_HEIGHT + 2. * (CONTROL + SWITCH_PADDING) + 5. * gap;
    let actions = 1.0
        + f32::from(app.single_tab_window())
        + f32::from(app.viewport.0 < INLINE_FORWARD)
        + f32::from(app.viewport.0 < INLINE_UP);
    let content_height = groups + actions * (CONTROL + gap);
    let mut close = false;
    f.place(SETTINGS_MENU_ID, &opts, |f| {
        if room < content_height {
            f.scroll_area("settings-scroll")
                .height(room.max(80.0))
                .show(|f| {
                    f.column().cross(Align::Stretch).gap(gap).show(|f| {
                        close = settings_items(app, f, tones);
                    });
                });
        } else {
            close = settings_items(app, f, tones);
        }
    });

    if !close {
        app.settings_menu = Some(menu);
    } else {
        f.place_close(SETTINGS_MENU_ID);
        app.settings_menu = None;
    }
}

#[cfg(test)]
mod tests {
    //! Behaviour tests for this module.
    //!
    //! Migrated out of the former monolithic `lib.rs::tests` block so each
    //! test lives next to the code it constrains.

    use crate::test_support::{fixture, frame};

    #[test]
    fn context_menu_and_sidebar_bookmark_flow() {
        let (dir, mut app) = fixture();
        let sub_dir = dir.join("subfolder");
        std::fs::create_dir(&sub_dir).unwrap();
        app.state.navigate(dir.to_str().unwrap());

        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        frame(&mut app, &mut ui, &input);

        // Add subfolder to bookmarks
        let sub_path = sub_dir.to_str().unwrap();
        assert!(!app.state.is_bookmarked(sub_path));
        app.state.toggle_bookmark(sub_path);
        assert!(app.state.is_bookmarked(sub_path));

        // Rebuild frames with bookmark visible
        frame(&mut app, &mut ui, &input);
        assert!(app.state.bookmarks.iter().any(|b| b.path == sub_path));

        // Remove from bookmarks
        app.state.toggle_bookmark(sub_path);
        assert!(!app.state.is_bookmarked(sub_path));
    }

    #[test]
    fn context_menu_open_with_stability() {
        let (dir, mut app) = fixture();
        let file_path = dir.join("test.txt");
        std::fs::write(&file_path, "sample text").unwrap();
        app.state.navigate(dir.to_str().unwrap());

        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        frame(&mut app, &mut ui, &input);

        // Right click row 0
        app.row_right_clicked(
            0,
            optics_ui::Rect {
                x: 100.0,
                y: 100.0,
                w: 10.0,
                h: 10.0,
            },
        );
        assert!(app.ctx_menu.is_some());

        let open_with_snapshot: Vec<String> = app
            .ctx_menu
            .as_ref()
            .unwrap()
            .open_with
            .iter()
            .map(|a| a.id.clone())
            .collect();

        // Build multiple frames while context menu is open; menu content must stay stable
        for _ in 0..5 {
            frame(&mut app, &mut ui, &input);
            assert!(app.ctx_menu.is_some());
            let current_ids: Vec<String> = app
                .ctx_menu
                .as_ref()
                .unwrap()
                .open_with
                .iter()
                .map(|a| a.id.clone())
                .collect();
            assert_eq!(current_ids, open_with_snapshot);
        }
    }

    #[test]
    fn context_menu_escape_dismissal() {
        let (dir, mut app) = fixture();
        let file_path = dir.join("test.txt");
        std::fs::write(&file_path, "sample text").unwrap();
        app.state.navigate(dir.to_str().unwrap());

        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        frame(&mut app, &mut ui, &input);

        // Right click row 0
        app.row_right_clicked(
            0,
            optics_ui::Rect {
                x: 100.0,
                y: 100.0,
                w: 10.0,
                h: 10.0,
            },
        );
        assert!(app.ctx_menu.is_some());

        // Frame with menu open
        frame(&mut app, &mut ui, &input);
        assert!(app.ctx_menu.is_some());

        // Press Escape to dismiss
        let mut esc = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        esc.push_key(optics_ui::key::ESCAPE, true, false);
        frame(&mut app, &mut ui, &esc);

        assert!(app.ctx_menu.is_none());
    }

    #[test]
    fn sidebar_menu_escape_dismissal() {
        let (dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        frame(&mut app, &mut ui, &input);

        // Open sidebar menu
        app.open_sidebar_menu(
            dir.to_str().unwrap(),
            true,
            optics_ui::Rect {
                x: 50.0,
                y: 50.0,
                w: 10.0,
                h: 10.0,
            },
        );
        assert!(app.sidebar_menu.is_some());

        // Frame with sidebar menu open
        frame(&mut app, &mut ui, &input);
        assert!(app.sidebar_menu.is_some());

        // Press Escape to dismiss
        let mut esc = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        esc.push_key(optics_ui::key::ESCAPE, true, false);
        frame(&mut app, &mut ui, &esc);

        assert!(app.sidebar_menu.is_none());
    }
}
