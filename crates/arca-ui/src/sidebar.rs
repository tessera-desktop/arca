//! Persistent places sidebar with interactive split dragging.

use arca_engine::bookmarks::BookmarkKind;
use optics_ui::patterns::{SplitOpts, split_handle};
use optics_ui::{Align, Color, CornerRadii, Frame, Insets};

use crate::app::UiApp;
use crate::icons::{bookmark_icon, ids};
use crate::layout::{MAX_SIDEBAR, MIN_SIDEBAR, SPLIT};
use crate::theme::{self, Tones};

fn folder_drop(app: &mut UiApp, frame: &mut Frame, path: &str, rect: optics_ui::Rect) {
    if let Some(drop) = frame.dnd_drop_target("drop", 1)
        && let Some(payload) = drop.payload
    {
        app.state.drop_into(&payload, path, app.drop_action());
    }
    app.drop_targets.push(crate::app::DropTargetZone {
        grid: None,
        rect,
        target_path: path.to_owned(),
        is_bookmark_zone: false,
    });
}

pub(crate) fn build_sidebar(app: &mut UiApp, frame: &mut Frame, tones: &Tones) {
    let icons = app.icons;
    let sidebar_w = app
        .sidebar_width
        .clamp(MIN_SIDEBAR, MAX_SIDEBAR)
        .min((app.viewport.0 - 16.0).max(1.0));
    frame
        .column()
        .width(sidebar_w)
        .gap(2.0)
        .padding(Insets::all(6.0))
        .cross(Align::Stretch)
        .bg(tones.sidebar)
        .show(|frame| {
            frame
                .scroll_area("sidebar-scroll")
                .flex(1.0)
                .padding(2.0)
                .show(|frame| {
                    frame.column().gap(2.0).cross(Align::Stretch).show(|frame| {
                        section_label(frame, tones, "Places");
                        let bookmarks = app.state.bookmarks.clone();
                        let mut target = None;
                        for pinned in [false, true] {
                            if pinned && bookmarks.iter().any(|b| b.kind == BookmarkKind::Folder) {
                                frame.spacer(6.0);
                                section_label(frame, tones, "Bookmarks");
                            }
                            let group = bookmarks
                                .iter()
                                .filter(|b| (b.kind == BookmarkKind::Folder) == pinned);
                            frame.for_each(
                                group,
                                |b| (pinned, b.path.as_str()),
                                |frame, bookmark| {
                                    let resp = icons.selectable_arrow(
                                        frame,
                                        bookmark_icon(bookmark.kind),
                                        &bookmark.name,
                                        app.state.display_path() == bookmark.path,
                                        tones,
                                    );
                                    if resp.clicked {
                                        target = Some(bookmark.path.clone());
                                    } else if resp.right_clicked {
                                        app.open_sidebar_menu(
                                            &bookmark.path,
                                            pinned,
                                            app.pointer_anchor(),
                                        );
                                    }
                                    folder_drop(app, frame, &bookmark.path, resp.rect);
                                },
                            );
                        }
                        // Removable volumes: what a plugged-in USB stick looks
                        // like before anything else on the desktop notices it.
                        // The row is the whole mount workflow — click mounts and
                        // browses, the trailing eject button unmounts a mounted
                        // stick, right-click offers unmount/eject.
                        let can_manage = app.state.can_manage_volumes();
                        let volumes = app.state.volumes.clone();
                        if !volumes.is_empty() {
                            frame.spacer(6.0);
                            section_label(frame, tones, "Devices");
                        }
                        frame.for_each(
                            &volumes,
                            |volume| ("volume", volume.device.as_str()),
                            |frame, volume| {
                                let label = if app.pending_volume_navigation.as_deref()
                                    == Some(volume.device.as_str())
                                {
                                    format!("{} · Mounting…", volume.name)
                                } else if volume.is_mounted() {
                                    volume.name.clone()
                                } else {
                                    format!("{} (not mounted)", volume.name)
                                };
                                let selected = volume.mount_point.as_ref().is_some_and(|path| {
                                    app.state.display_path() == path.to_string_lossy()
                                });
                                let show_unmount = volume.is_mounted() && can_manage;
                                let mut unmount_clicked = false;
                                let resp = frame
                                    .stack()
                                    .height(crate::layout::CONTROL)
                                    .align(Align::Stretch)
                                    .cross(Align::Stretch)
                                    .show(|frame| {
                                        let resp = icons.selectable_arrow(
                                            frame,
                                            crate::icons::volume_icon(),
                                            &label,
                                            selected,
                                            tones,
                                        );
                                        // Layered over the row's right edge so the
                                        // row keeps its full-width highlight.
                                        if show_unmount {
                                            frame
                                                .row()
                                                .padding(Insets::all(4.0))
                                                .cross(Align::Center)
                                                .show(|frame| {
                                                    frame.flex(1.0);
                                                    frame.spacer(0.0);
                                                    unmount_clicked = frame
                                                        .icon_action(
                                                            "volume-unmount",
                                                            icons.id(ids::Eject),
                                                        )
                                                        .size(22.0, 22.0)
                                                        .tooltip("Unmount")
                                                        .show()
                                                        .clicked;
                                                });
                                        }
                                        resp
                                    });
                                if unmount_clicked {
                                    // The button sits on top of the row: its click
                                    // must not also navigate into the volume.
                                    app.state.begin_volume_op(
                                        &volume.device,
                                        arca_engine::VolumeOp::Unmount,
                                    );
                                } else if resp.clicked {
                                    app.sidebar.drawer = false;
                                    app.open_volume(&volume.device);
                                } else if resp.right_clicked {
                                    app.open_volume_menu(&volume.device, app.pointer_anchor());
                                }
                                // A drop onto a mounted stick must work exactly like
                                // a drop onto its directory; an unmounted one has no
                                // directory to receive it yet.
                                if let Some(mount_point) = &volume.mount_point {
                                    let mount_path = mount_point.to_string_lossy().into_owned();
                                    folder_drop(app, frame, &mount_path, resp.rect);
                                }
                            },
                        );

                        let drop_id = "sidebar-bookmark-drop-zone";
                        let drop_info = frame.dnd_drop_target(drop_id, 1);
                        if let Some(drop) = &drop_info
                            && let Some(payload) = &drop.payload
                        {
                            app.state.add_bookmark(payload);
                        }

                        let is_drag_active = app
                            .active_drag
                            .as_ref()
                            .is_some_and(|d| d.started && d.entry.navigable);
                        let is_target_hovered = is_drag_active
                            && (drop_info.as_ref().map(|d| d.is_hovered).unwrap_or(false)
                                || app.bookmark_drop_rect.is_some_and(|r| {
                                    crate::app::rect_contains(&r, app.cursor_pos)
                                }));

                        let (resp, ()) = frame
                            .row()
                            .id(drop_id)
                            // External drops need retained bounds even while idle.
                            // Never let this empty target take clicks or tab focus.
                            .disabled(!is_drag_active)
                            .style(
                                optics_ui::Style::new()
                                    .with_bg_hover(Color::TRANSPARENT)
                                    .with_bg_pressed(Color::TRANSPARENT),
                            )
                            .height(28.0)
                            .padding(Insets::all(4.0))
                            .gap(6.0)
                            .cross(Align::Center)
                            .bg(if is_target_hovered {
                                tones.selected
                            } else {
                                Color::TRANSPARENT
                            })
                            .corner_radii(CornerRadii::uniform(6.0))
                            .show(|frame| {
                                if !is_drag_active {
                                    return;
                                }
                                icons.icon(frame, ids::Plus, 13.0);
                                theme::label_colored_sized(
                                    frame,
                                    "Drop to bookmark",
                                    11.0,
                                    tones.muted,
                                );
                            });
                        crate::content::suppress_item_pointer_cursor(frame, resp.hovered);

                        app.bookmark_drop_rect = is_drag_active.then_some(resp.rect);
                        if is_drag_active {
                            app.drop_targets.push(crate::app::DropTargetZone {
                                grid: None,
                                rect: resp.rect,
                                target_path: String::new(),
                                is_bookmark_zone: true,
                            });
                        }

                        if let Some(path) = target {
                            app.sidebar.drawer = false;
                            app.navigate_to(&path);
                            app.location.set(&path);
                            app.location_focused = false;
                            app.location_focused_now = false;
                            app.location_completion = None;
                        }
                    });
                });
        });

    if !app.sidebar_inline() {
        return;
    }
    // Interactive split divider: a pressable strip that drags relative to the
    // press and resizes from the keyboard (Optics v0.0.96, ADR-0195).
    let split_opts = SplitOpts {
        stacked: false,
        min_size: MIN_SIDEBAR,
        max_size: MAX_SIDEBAR,
        handle_width: SPLIT,
        hit_expand: 4.0,
    };
    split_handle(frame, "sidebar-split", &mut app.sidebar_width, &split_opts);
}

pub(crate) fn build_drawer(app: &mut UiApp, frame: &mut Frame, tones: &Tones) {
    use optics_ui::{LayoutOpts, PlaceOpts, Rect};
    const ID: &str = "places-drawer";
    if !app.sidebar.drawer {
        if frame.place_is_open(ID) {
            frame.place_close(ID);
        }
        return;
    }
    if std::mem::take(&mut app.sidebar.opening) {
        frame.place_open(ID);
    }
    if !frame.place_is_open(ID) {
        app.sidebar.drawer = false;
        return;
    }
    let top = app.header_height() + crate::layout::BAR;
    let bounds = Rect {
        x: 0.0,
        y: top,
        w: app.sidebar_width.min((app.viewport.0 - 16.0).max(1.0)),
        h: (app.viewport.1 - top).max(1.0),
    };
    frame.place(
        ID,
        &PlaceOpts {
            transient: true,
            interactive: true,
            band: optics_ui::Band::Popup,
            layout: LayoutOpts {
                bg: tones.sidebar,
                shadow: tones.popover_shadow,
                cross: Align::Stretch,
                ..Default::default()
            },
            ..PlaceOpts::exact(bounds)
        },
        |frame| {
            frame
                .row()
                .flex(1.0)
                .cross(Align::Stretch)
                .show(|frame| build_sidebar(app, frame, tones));
        },
    );
    if !frame.place_is_open(ID) {
        app.sidebar.drawer = false;
    }
}

fn section_label(frame: &mut Frame, tones: &Tones, title: &str) {
    frame
        .row()
        .height(26.0)
        .padding(Insets::xy(8.0, 2.0))
        .cross(Align::Center)
        .show(|frame| {
            frame
                .text(title)
                .size(12.0)
                .weight(600.0)
                .color(tones.muted)
                .show();
        });
}

#[cfg(test)]
mod tests {
    //! Behaviour tests for this module.
    //!
    //! Migrated out of the former monolithic `lib.rs::tests` block so each
    //! test lives next to the code it constrains.

    use crate::test_support::{fixture, frame};

    // Keep mock mount points below sub/ so watcher refreshes cannot add
    // a second drop target for them in the main directory listing.

    #[test]
    fn sidebar_lists_a_removable_volume_and_opens_it() {
        let (dir, mut app) = fixture();
        let stick = dir.path().join("sub/stick");
        std::fs::create_dir_all(stick.join("photos")).unwrap();
        std::fs::write(stick.join("photos/holiday.jpg"), b"x").unwrap();

        app.state
            .set_volume_service(arca_engine::VolumeService::sandboxed(
                "/nonexistent/sys",
                "/nonexistent/udev",
                "/nonexistent/mountinfo",
            ));
        app.state.apply_volume_snapshot(vec![arca_engine::Volume {
            device: "/dev/fake1".into(),
            name: "stick".into(),
            fs_type: "exfat".into(),
            size: 4096,
            drive_model: "Fake Stick".into(),
            mount_point: Some(stick.clone()),
            read_only: false,
        }]);

        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        frame(&mut app, &mut ui, &input);

        // The mounted volume is a drop target for its own directory, so a drag
        // onto the sidebar row lands in the stick exactly like a drop onto the
        // mount point would.
        let mount_path = stick.to_string_lossy().into_owned();
        assert!(
            app.drop_targets
                .iter()
                .any(|target| target.target_path == mount_path),
            "a mounted volume must be a drop target"
        );

        app.open_volume("/dev/fake1");
        frame(&mut app, &mut ui, &input);
        assert_eq!(app.state.cwd(), mount_path);
    }

    #[test]
    fn sidebar_marks_an_unmounted_volume_and_mounts_on_click() {
        use arca_engine::dbus::{
            Encoder, HeaderFields, MESSAGE_METHOD_RETURN, accept_external_auth, read_message,
            write_message,
        };
        use std::os::unix::net::{UnixListener, UnixStream};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let (dir, mut app) = fixture();
        let stick = dir.path().join("sub/stick");
        std::fs::create_dir_all(&stick).unwrap();

        let sock = dir.path().join("bus.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_server = Arc::clone(&stop);
        let mount_path = stick.to_string_lossy().into_owned();
        let server = std::thread::spawn(move || {
            while !stop_server.load(Ordering::SeqCst) {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                if stop_server.load(Ordering::SeqCst) {
                    break;
                }
                if accept_external_auth(&mut stream).is_err() {
                    continue;
                }
                let mut serial = 1u32;
                while let Ok(msg) = read_message(&mut stream) {
                    let member = msg.fields.member.as_deref().unwrap_or("");
                    let mut body = Encoder::new();
                    let sig = match member {
                        "Hello" => {
                            body.write_string(":1.9");
                            "s"
                        }
                        "ResolveDevice" => {
                            body.write_string_array(&[
                                "/org/freedesktop/UDisks2/block_devices/fake1",
                            ]);
                            "ao"
                        }
                        "Mount" => {
                            body.write_string(&mount_path);
                            "s"
                        }
                        _ => break,
                    };
                    let _ = write_message(
                        &mut stream,
                        MESSAGE_METHOD_RETURN,
                        0,
                        serial,
                        &HeaderFields {
                            reply_serial: Some(msg.serial),
                            signature: Some(sig.into()),
                            ..HeaderFields::default()
                        },
                        &body.into_bytes(),
                    );
                    serial += 1;
                }
            }
        });

        app.state.set_volume_service(
            arca_engine::VolumeService::sandboxed(
                "/nonexistent/sys",
                "/nonexistent/udev",
                "/nonexistent/mountinfo",
            )
            .with_dbus_socket(&sock),
        );
        app.state.apply_volume_snapshot(vec![arca_engine::Volume {
            device: "/dev/fake1".into(),
            name: "stick".into(),
            fs_type: "exfat".into(),
            size: 4096,
            drive_model: String::new(),
            mount_point: None,
            read_only: false,
        }]);

        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        frame(&mut app, &mut ui, &input);

        // An unmounted volume has no directory to receive a drop.
        assert!(
            !app.drop_targets
                .iter()
                .any(|target| target.target_path.ends_with("/stick"))
        );

        app.open_volume("/dev/fake1");
        let start = std::time::Instant::now();
        while app.state.is_managing_volume() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "mount did not finish"
            );
            frame(&mut app, &mut ui, &input);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        // The click remembers where it was headed: once the mount lands, the
        // listing opens there without a second click.
        app.state.apply_volume_snapshot(vec![arca_engine::Volume {
            device: "/dev/fake1".into(),
            name: "stick".into(),
            fs_type: "exfat".into(),
            size: 4096,
            drive_model: String::new(),
            mount_point: Some(stick.clone()),
            read_only: false,
        }]);
        frame(&mut app, &mut ui, &input);
        assert_eq!(app.state.cwd(), stick.to_string_lossy());

        stop.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&sock);
        server.join().unwrap();
    }

    #[test]
    fn sidebar_unmount_button_unmounts_without_navigating() {
        use arca_engine::dbus::{
            Encoder, HeaderFields, MESSAGE_METHOD_RETURN, accept_external_auth, read_message,
            write_message,
        };
        use std::os::unix::net::{UnixListener, UnixStream};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let (dir, mut app) = fixture();
        let stick = dir.path().join("sub/stick");
        std::fs::create_dir_all(&stick).unwrap();
        let start_cwd = app.state.cwd().to_string();

        let sock = dir.path().join("bus.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let unmounted = Arc::new(AtomicBool::new(false));
        let stop_server = Arc::clone(&stop);
        let unmounted_server = Arc::clone(&unmounted);
        let server = std::thread::spawn(move || {
            while !stop_server.load(Ordering::SeqCst) {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                if stop_server.load(Ordering::SeqCst) {
                    break;
                }
                if accept_external_auth(&mut stream).is_err() {
                    continue;
                }
                let mut serial = 1u32;
                while let Ok(msg) = read_message(&mut stream) {
                    let member = msg.fields.member.as_deref().unwrap_or("");
                    let mut body = Encoder::new();
                    let sig = match member {
                        "Hello" => {
                            body.write_string(":1.9");
                            Some("s")
                        }
                        "ResolveDevice" => {
                            body.write_string_array(&[
                                "/org/freedesktop/UDisks2/block_devices/fake1",
                            ]);
                            Some("ao")
                        }
                        "Unmount" => {
                            unmounted_server.store(true, Ordering::SeqCst);
                            None
                        }
                        _ => break,
                    };
                    let _ = write_message(
                        &mut stream,
                        MESSAGE_METHOD_RETURN,
                        0,
                        serial,
                        &HeaderFields {
                            reply_serial: Some(msg.serial),
                            signature: sig.map(Into::into),
                            ..HeaderFields::default()
                        },
                        &body.into_bytes(),
                    );
                    serial += 1;
                }
            }
        });

        app.state.set_volume_service(
            arca_engine::VolumeService::sandboxed(
                "/nonexistent/sys",
                "/nonexistent/udev",
                "/nonexistent/mountinfo",
            )
            .with_dbus_socket(&sock),
        );
        app.state.apply_volume_snapshot(vec![arca_engine::Volume {
            device: "/dev/fake1".into(),
            name: "stick".into(),
            fs_type: "exfat".into(),
            size: 4096,
            drive_model: String::new(),
            mount_point: Some(stick.clone()),
            read_only: false,
        }]);

        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &settle);
        }
        let mount_path = stick.to_string_lossy().into_owned();
        let row = app
            .drop_targets
            .iter()
            .find(|target| target.target_path == mount_path)
            .expect("mounted volume row")
            .rect;

        // The eject button sits at the row's right edge (22px box, 4px inset).
        let point = (row.x + row.w - 15.0, row.y + row.h * 0.5);
        let mut press = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        press.set_cursor(point.0, point.1);
        frame(&mut app, &mut ui, &press);
        press.set_mouse_down(optics_ui::MouseButton::Left, true);
        press.set_mouse_pressed(optics_ui::MouseButton::Left, true);
        frame(&mut app, &mut ui, &press);
        let mut release = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        release.set_cursor(point.0, point.1);
        release.set_mouse_released(optics_ui::MouseButton::Left, true);
        frame(&mut app, &mut ui, &release);

        let start = std::time::Instant::now();
        while app.state.is_managing_volume() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "unmount did not finish"
            );
            frame(&mut app, &mut ui, &settle);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(
            unmounted.load(Ordering::SeqCst),
            "the eject button must ask udisks2 to unmount"
        );
        // The button is layered over the row; its click must not also browse
        // into the volume it is releasing.
        assert_eq!(app.state.cwd(), start_cwd);

        stop.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&sock);
        server.join().unwrap();
    }

    #[test]
    fn drag_and_drop_to_bookmark_and_folder() {
        let (dir, mut app) = fixture();
        app.state.override_view_mode(arca_engine::ViewMode::List);
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &input);
        }

        let sub_path = dir.join("sub").to_str().unwrap().to_string();
        assert!(!app.state.is_bookmarked(&sub_path));

        // Test interactive drag: press on "sub" row, move past threshold to show floating preview
        let sub_r = crate::test_support::directory_rect(&app, "sub");
        let mut drag_in = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        drag_in.set_cursor(sub_r.x + 20.0, sub_r.y + 10.0);
        drag_in.set_mouse_down(optics_ui::MouseButton::Left, true);
        drag_in.set_mouse_pressed(optics_ui::MouseButton::Left, true);
        frame(&mut app, &mut ui, &drag_in);
        assert!(app.active_drag.is_some());

        // Move cursor by 30px to trigger drag preview
        drag_in.set_cursor(sub_r.x + 50.0, sub_r.y + 10.0);
        drag_in.set_mouse_pressed(optics_ui::MouseButton::Left, false);
        frame(&mut app, &mut ui, &drag_in);
        assert!(app.active_drag.as_ref().unwrap().started);

        // Move cursor down-left over the bookmark drop zone and release
        let b_r = app.bookmark_drop_rect.expect("bookmark drop rect captured");
        let mut release_in = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        release_in.set_cursor(b_r.x + 10.0, b_r.y + 10.0);
        release_in.set_mouse_down(optics_ui::MouseButton::Left, false);
        release_in.set_mouse_released(optics_ui::MouseButton::Left, true);
        frame(&mut app, &mut ui, &release_in);

        assert!(app.active_drag.is_none());
        assert!(app.state.is_bookmarked(&sub_path));

        // Test dropping a file onto a folder in the listing
        let file_path = dir.join("a.txt").to_str().unwrap().to_string();
        assert!(dir.join("a.txt").exists());
        assert!(!dir.join("sub").join("a.txt").exists());

        let sub_rect = crate::test_support::directory_rect(&app, "sub");
        let sub_pos = (sub_rect.x + sub_rect.w * 0.5, sub_rect.y + sub_rect.h * 0.5);
        ui.deliver_drop(&file_path, sub_pos);
        frame(&mut app, &mut ui, &input);

        assert!(!dir.join("a.txt").exists());
        assert!(dir.join("sub").join("a.txt").exists());

        app.state.toggle_bookmark(&sub_path); // clean up gtk bookmark
    }

    #[test]
    fn sidebar_hover_retains_desktop_arrow_cursor() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &input);
        }

        let place = app
            .drop_targets
            .iter()
            .find(|t| !t.is_bookmark_zone && t.rect.x < app.sidebar_width)
            .expect("must have at least one sidebar place");

        let mut hover_in = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        hover_in.set_cursor(place.rect.x + 10.0, place.rect.y + 10.0);
        frame(&mut app, &mut ui, &hover_in);

        assert_eq!(
            ui.cursor_hint(),
            optics_ui::CursorHint::Default,
            "hovering sidebar item must preserve standard desktop arrow cursor (not web pointer hand)"
        );
    }

    #[test]
    fn hovering_an_unselected_place_repaints_it() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &input);
        }

        let place = app
            .drop_targets
            .iter()
            .find(|t| {
                !t.is_bookmark_zone
                    && t.rect.x < app.sidebar_width
                    && t.target_path != app.state.cwd()
            })
            .expect("must have at least one unselected sidebar place")
            .clone();

        let mut hover = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        hover.set_cursor(place.rect.x + 10.0, place.rect.y + 10.0);
        for event in [&hover, &input] {
            ui.frame(event, |f| app.build(f, event));
            let mut rects = [optics_ui::Rect::default(); 32];
            let n = ui.damage_rects(&mut rects);
            assert!(
                rects[..n]
                    .iter()
                    .any(|r| crate::app::rect_contains(r, hover.cursor())),
                "pointer hover should highlight and release the place: {:?}",
                &rects[..n]
            );
            let snapshot = ui.snapshot().unwrap();
            ui.activate(&snapshot).unwrap();
        }
    }

    #[test]
    fn sidebar_click_shows_pending_location_and_hides_previous_listing() {
        use crate::test_support::{click, press, settle_for};
        let (dir, mut app) = fixture();
        let music = dir.join("Music");
        std::fs::create_dir(&music).unwrap();
        let path = music.to_str().unwrap();
        app.state.bookmarks = vec![arca_engine::Bookmark::for_path(path)];
        app.set_async_navigation(true);
        let mut ui = optics_ui::Ui::headless().unwrap();
        settle_for(&mut app, &mut ui, 3);
        let rect = app
            .drop_targets
            .iter()
            .find(|t| t.target_path == path && t.rect.x < app.sidebar_width)
            .unwrap()
            .rect;
        click(
            &mut app,
            &mut ui,
            (1040., 700.),
            (rect.x + 12., rect.y + 12.),
        );
        assert_eq!(app.state.display_path(), path);
        assert_eq!(app.state.cwd(), dir.str());
        assert!(
            !app.drop_targets
                .iter()
                .any(|t| t.target_path.ends_with("/sub"))
        );
        press(&mut app, &mut ui, optics_ui::key::ESCAPE, 0);
        assert!(!app.state.is_navigating());
        assert_eq!(app.state.display_path(), dir.str());
    }

    #[test]
    fn idle_bookmark_space_has_no_hover_or_drop_highlight() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().unwrap();
        crate::test_support::settle_for(&mut app, &mut ui, 3);
        let bottom = app
            .drop_targets
            .iter()
            .filter(|target| target.rect.x < app.sidebar_width)
            .map(|target| target.rect.y + target.rect.h)
            .fold(0.0, f32::max);
        let mut hover = optics_ui::Input::new((1040., 700.), 1. / 60.);
        hover.set_cursor(66., bottom + 15.);
        ui.frame(&hover, |f| app.build(f, &hover));
        assert!(app.bookmark_drop_rect.is_none());
        assert!(!app.drop_targets.iter().any(|t| t.is_bookmark_zone));
        let mut rects = [optics_ui::Rect::default(); 32];
        let n = ui.damage_rects(&mut rects);
        assert!(
            !rects[..n]
                .iter()
                .any(|r| crate::app::rect_contains(r, hover.cursor()))
        );
    }

    #[test]
    fn compact_drawer_dismisses_and_preserves_inline_width() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().unwrap();
        let size = (640.0, 480.0);
        let idle = optics_ui::Input::new(size, 1.0 / 60.0);
        app.sidebar_width = 284.0;
        for _ in 0..3 {
            frame(&mut app, &mut ui, &idle);
        }
        assert!(!app.sidebar_inline());
        crate::test_support::click(&mut app, &mut ui, size, (26.0, 24.0));
        frame(&mut app, &mut ui, &idle);
        assert!(app.sidebar.drawer);
        assert!(!app.drop_targets.is_empty());
        assert!(!app.drop_targets.iter().any(|t| t.is_bookmark_zone));
        let mut esc = optics_ui::Input::new(size, 1.0 / 60.0);
        esc.push_key(optics_ui::key::ESCAPE, true, false);
        frame(&mut app, &mut ui, &esc);
        assert!(!app.sidebar.drawer);
        crate::test_support::settle(&mut app, &mut ui);
        assert!(app.sidebar_inline());
        assert_eq!(app.sidebar_width, 284.0);
    }
}
