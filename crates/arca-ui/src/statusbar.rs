//! Folder summary and operation feedback.

use optics_ui::{Align, Frame, Insets};

use arca_engine::AppState;

use crate::app::UiApp;
use crate::layout::{PANE_INSET, STATUS_BAR};
use crate::theme::Tones;

/// The trailing summary gives the listing size followed by the selection.
///
/// Pure so it can be asserted directly; the widget shell below only lays it
/// out.
fn summary(state: &AppState) -> String {
    if state.navigation_target().is_some() {
        return "Loading folder…".to_owned();
    }
    let total = state.entries().len();

    let unit = if total == 1 { "item" } else { "items" };
    let mut text = if state.read_error().is_some() {
        "Folder unavailable".to_string()
    } else if state.filter().is_empty() {
        format!("{total} {unit}")
    } else {
        format!("{} of {total} {unit}", state.visible().len())
    };

    let count = state.selected_count();
    if count > 1 {
        // Directories contribute no bytes: `Entry::size` for a directory is
        // its inode length, which the Size column already shows as "—".
        let total_size: u64 = state
            .selected_entries()
            .iter()
            .filter(|entry| entry.file_type == arca_engine::FileType::Regular)
            .map(|entry| entry.size)
            .sum();
        text.push_str(&format!(
            "  ·  {count} items selected ({})",
            arca_engine::format::format_size(total_size)
        ));
    } else if let Some(selected) = state.selected_entry() {
        text.push_str(&format!("  ·  {}", selected.name));
    }
    text
}

pub(crate) fn build_statusbar(app: &mut UiApp, frame: &mut Frame, tones: &Tones) {
    let available = app.grid_width();
    let progress = app.state.io_engine.current_progress.as_ref();
    let fraction = progress.map(|p| (p.percent() / 100.0).clamp(0.0, 1.0));
    let loading = app.state.navigation_target().is_some();
    let show_undo = !loading
        && !app.state.is_purging_trash()
        && progress.is_none()
        && app.state.undo_stack.can_undo();
    let message = if let Some(prog) = progress {
        // Keep the percentage visible when a long filename is ellipsized.
        format!(
            "{:.0}%  ·  {} / {}  ·  {}",
            prog.percent(),
            arca_engine::format::format_size(prog.bytes_copied),
            arca_engine::format::format_size(prog.total_bytes),
            prog.current_file,
        )
    } else if loading {
        "Esc to cancel".to_owned()
    } else {
        app.state.status.clone().unwrap_or_default()
    };
    frame
        .row()
        .height(STATUS_BAR)
        .gap(8.0)
        .padding(Insets::xy(PANE_INSET, 1.0))
        .align(Align::End)
        .cross(Align::Center)
        .bg(tones.toolbar)
        .show(|frame| {
            if let Some(fraction) = fraction
                && available >= 520.0
            {
                frame.progress(fraction, 96.0, 6.0);
            }
            if !message.is_empty() {
                frame
                    .text(&message)
                    .flex(1.0)
                    .ellipsis()
                    .size(12.0)
                    .color(tones.muted)
                    .show();
            }
            if fraction.is_some() {
                if frame
                    .action("Cancel")
                    .subtle()
                    .height(24.0)
                    .tooltip("Cancel transfer (Esc)")
                    .show()
                    .clicked
                {
                    app.state.cancel_transfer();
                }
            } else if show_undo
                && frame
                    .action("Undo")
                    .subtle()
                    .height(24.0)
                    .tooltip("Undo last operation (Ctrl+Z)")
                    .show()
                    .clicked
            {
                app.state.undo();
            }
            // On a narrow pane an active operation takes priority over counts.
            if message.is_empty() || loading || available >= 260.0 {
                let text = summary(&app.state);
                let summary = frame
                    .text(&text)
                    .align(Align::End)
                    .ellipsis()
                    .size(12.0)
                    .color(tones.muted);
                if message.is_empty() && show_undo {
                    summary.flex(1.0).show();
                } else if message.is_empty() {
                    summary.max_width(available).show();
                } else {
                    summary.max_width(available / 3.0).show();
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{fixture, frame};
    use arca_engine::config::Config;

    fn footer_nodes(app: &mut UiApp, width: f32) -> Vec<optics_ui::A11yNode> {
        let mut ui = optics_ui::Ui::headless().unwrap();
        let input = optics_ui::Input::new((width, 480.), 1. / 60.);
        for _ in 0..3 {
            frame(app, &mut ui, &input);
        }
        ui.snapshot()
            .unwrap()
            .accessibility_nodes()
            .into_iter()
            .filter(|node| node.bounds.y >= 454.0)
            .collect()
    }

    #[test]
    fn summary_sits_at_the_right_grid_gutter_with_and_without_a_sidebar() {
        let (_dir, mut app) = fixture();
        for width in [320., 1040.] {
            let nodes = footer_nodes(&mut app, width);
            let r = nodes
                .iter()
                .find(|node| node.name.as_deref() == Some("2 items"))
                .unwrap()
                .bounds;
            assert!(r.x > width - 100.0, "{r:?}");
            assert!((r.x + r.w - width + 16.).abs() <= 1., "{r:?}");
            assert!((r.y + r.h * 0.5 - 467.).abs() <= 1., "{r:?}");
        }
    }

    #[test]
    fn operation_feedback_leaves_room_for_undo_and_the_count() {
        let (_dir, mut app) = fixture();
        app.state.undo_stack.push(arca_engine::UndoAction::Copy {
            destinations: Vec::new(),
        });
        app.state.set_status("Copied 2 items".into());
        for width in [320., 1040.] {
            let nodes = footer_nodes(&mut app, width);
            let bounds = |name| {
                nodes
                    .iter()
                    .find(|n| n.name.as_deref() == Some(name))
                    .unwrap()
                    .bounds
            };
            let message = bounds("Copied 2 items");
            let undo = bounds("Undo");
            let count = bounds("2 items");
            assert!(
                message.w >= 90. && message.x + message.w <= undo.x,
                "{nodes:?}"
            );
            assert!(undo.x + undo.w <= count.x, "{nodes:?}");
            assert!((count.x + count.w - width + 16.).abs() <= 1., "{nodes:?}");
        }
    }

    #[test]
    fn long_transfer_names_leave_room_for_progress_and_cancel() {
        let (_dir, mut app) = fixture();
        app.state.io_engine.current_progress = Some(arca_engine::JobProgress {
            job_id: 1,
            bytes_copied: 1,
            total_bytes: 4,
            current_file: "long-file-name".repeat(16),
            files_completed: 0,
            total_files: 1,
            is_finished: false,
            error: None,
        });
        for width in [320., 1040.] {
            let nodes = footer_nodes(&mut app, width);
            let text = nodes
                .iter()
                .find(|n| n.name.as_deref().is_some_and(|s| s.starts_with("25%")))
                .unwrap()
                .bounds;
            let cancel = nodes
                .iter()
                .find(|n| n.name.as_deref() == Some("Cancel"))
                .unwrap()
                .bounds;
            assert!(text.w >= 100. && text.x + text.w <= cancel.x, "{nodes:?}");
            assert!(
                cancel.h >= 24.
                    && cancel.y + cancel.h <= 480.
                    && cancel.x + cancel.w <= width - 16.,
                "{nodes:?}"
            );
        }
    }

    #[test]
    fn counts_every_entry_when_unfiltered() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        frame(
            &mut app,
            &mut ui,
            &optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0),
        );

        // `sub`, `a.txt` (+ `.hidden`, which is filtered out by default).
        assert_eq!(summary(&app.state), "2 items");
    }

    #[test]
    fn reports_the_filtered_subset() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        frame(
            &mut app,
            &mut ui,
            &optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0),
        );

        app.state.set_filter("txt".into());
        assert_eq!(summary(&app.state), "1 of 2 items");
    }

    #[test]
    fn names_a_single_selection() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        frame(
            &mut app,
            &mut ui,
            &optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0),
        );

        app.state.select_visible(1);
        assert_eq!(summary(&app.state), "2 items  ·  a.txt");
    }

    #[test]
    fn aggregates_a_multi_selection_with_total_size() {
        let (_dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        frame(
            &mut app,
            &mut ui,
            &optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0),
        );

        app.state.select_all();
        // `sub` is a directory and contributes no bytes; `a.txt` holds one.
        assert_eq!(summary(&app.state), "2 items  ·  2 items selected (1 B)");
    }

    /// `navigate` refuses a path that is not a directory, so `read_error` is
    /// reachable only when a folder disappears *underneath* the view — which
    /// is exactly what a refresh after deletion does.
    #[test]
    fn a_vanished_folder_reports_unavailable() {
        let (dir, mut app) = fixture();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        frame(
            &mut app,
            &mut ui,
            &optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0),
        );

        app.state.navigate(dir.join("sub").to_str().unwrap());
        assert_eq!(summary(&app.state), "0 items");

        std::fs::remove_dir(dir.join("sub")).unwrap();
        app.state.refresh();
        assert!(app.state.read_error().is_some());
        assert_eq!(summary(&app.state), "Folder unavailable");
    }

    /// The summary must never claim an empty folder has items.
    #[test]
    fn an_empty_folder_says_zero() {
        let dir = crate::test_support::ScratchDir::new("arca-status-empty");
        let config_file = dir.path().join("cfg").join("arca.conf");
        let state = AppState::with_config(
            config_file.to_str().unwrap().into(),
            Config::default(),
            dir.str(),
        );
        let cache = dir.cache_path().to_path_buf();
        let mut app = UiApp::with_thumb_cache(state, cache).sync_navigation();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        frame(
            &mut app,
            &mut ui,
            &optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0),
        );

        assert_eq!(summary(&app.state), "0 items");
    }
}
