//! Chooser / Picker implementation for portal interactions.
//!
//! Provides the complete UI and interaction layer for
//! `org.freedesktop.impl.portal.FileChooser` requests.

use std::path::{Path, PathBuf};

use arca_engine::chooser::{
    BytePath, Choice, FileChooserMode, FileChooserRequest, FileChooserResponse, FileFilter,
};
use arca_engine::state::AppState;
use optics_ui::patterns::{ComboBox, ComboBoxItem, Dialog, DialogSize};
use optics_ui::{Align, Frame, Input, Insets, TextBuf};

use crate::app::UiApp;
use crate::icons::ids;
use crate::theme::Tones;

const CHOOSER_OVERWRITE_MODAL: &str = "chooser-overwrite-modal";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChooserAcceptAction {
    /// Submit these absolute paths and close the chooser.
    Accept(Vec<PathBuf>),
    /// Descend into the named child directory instead of submitting.
    Descend(String),
    /// Nothing eligible to accept yet; keep the chooser open.
    Ignore,
}

pub struct ChooserState {
    pub request: FileChooserRequest,
    pub save_name: TextBuf,
    pub save_name_focused: bool,
    pub save_name_focused_now: bool,
    pub filter_index: usize,
    pub filters: Vec<FileFilter>,
    pub choices: Vec<(String, String)>,
    pub overwrite_confirm: Option<PathBuf>,
    pub result: Option<FileChooserResponse>,
}

impl ChooserState {
    pub fn new(request: FileChooserRequest) -> ChooserState {
        let initial_save_name = if let Some(name) = request.current_name.as_deref() {
            name.to_string()
        } else if let Some(file) = &request.current_file {
            file.to_path_buf()
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let save_name = TextBuf::new(1024, &initial_save_name);

        let mut filters = request.filters.clone();
        if filters.is_empty()
            && let Some(cf) = &request.current_filter
        {
            filters.push(cf.clone());
        }

        let filter_index = if let Some(cf) = &request.current_filter {
            filters.iter().position(|f| f == cf).unwrap_or(0)
        } else {
            0
        };

        // Per freedesktop FileChooser spec, an empty `selected` string means
        // "pick a default": `"false"` for boolean checkbuttons, or the first
        // option id for comboboxes. Normalizing upfront guarantees that
        // accepting without editing the control still emits a contract-valid
        // answer.
        let choices = request
            .choices
            .iter()
            .map(|c| {
                let value = if c.options.is_empty() {
                    if c.selected == "true" {
                        "true".to_owned()
                    } else {
                        "false".to_owned()
                    }
                } else if c.selected.is_empty() {
                    c.options
                        .first()
                        .map(|(id, _)| id.clone())
                        .unwrap_or_default()
                } else {
                    c.selected.clone()
                };
                (c.id.clone(), value)
            })
            .collect();

        ChooserState {
            request,
            save_name,
            save_name_focused: false,
            save_name_focused_now: false,
            filter_index,
            filters,
            choices,
            overwrite_confirm: None,
            result: None,
        }
    }

    /// Whether this chooser request permits selecting more than one item.
    ///
    /// Only `OpenFile` and `OpenDirectory` honour `request.multiple`; save
    /// requests always enforce single-item selection.
    pub fn allows_multiple(&self) -> bool {
        self.request.multiple
            && matches!(
                self.request.mode,
                FileChooserMode::OpenFile | FileChooserMode::OpenDirectory
            )
    }

    /// Number of currently highlighted entries in `state` that are eligible
    /// for submission under the active chooser mode.
    pub fn eligible_selection_count(&self, state: &AppState) -> usize {
        match self.request.mode {
            FileChooserMode::OpenFile => state
                .selected_entries()
                .into_iter()
                .filter(|entry| !entry.navigable)
                .count(),
            FileChooserMode::OpenDirectory => state
                .selected_entries()
                .into_iter()
                .filter(|entry| entry.navigable)
                .count(),
            FileChooserMode::SaveFile | FileChooserMode::SaveFiles => 0,
        }
    }

    /// Resolve what accepting the current `AppState` selection means for an
    /// `OpenFile` or `OpenDirectory` request (ADR-0029).
    ///
    /// `AppState` is the sole authoritative selection source; the returned
    /// paths are always a subset of what is visibly highlighted in `cwd` (or
    /// `cwd` itself for `OpenDirectory` when no subfolder is selected).
    pub(crate) fn resolve_open_action(&self, state: &AppState) -> ChooserAcceptAction {
        let cwd = Path::new(state.cwd());
        match self.request.mode {
            FileChooserMode::OpenFile => {
                if self.allows_multiple() {
                    let files: Vec<PathBuf> = state
                        .selected_entries()
                        .into_iter()
                        .filter(|entry| !entry.navigable)
                        .map(|entry| cwd.join(&entry.name))
                        .collect();
                    if !files.is_empty() {
                        return ChooserAcceptAction::Accept(files);
                    }
                    // No files selected: if a single directory is focused, descend into it.
                    if state.selected_count() == 1
                        && let Some(entry) = state.selected_entry().filter(|e| e.navigable)
                    {
                        return ChooserAcceptAction::Descend(entry.name.clone());
                    }
                    ChooserAcceptAction::Ignore
                } else {
                    match state.selected_entry() {
                        Some(entry) if entry.navigable => {
                            ChooserAcceptAction::Descend(entry.name.clone())
                        }
                        Some(entry) => ChooserAcceptAction::Accept(vec![cwd.join(&entry.name)]),
                        None => ChooserAcceptAction::Ignore,
                    }
                }
            }
            FileChooserMode::OpenDirectory => {
                if self.allows_multiple() {
                    let dirs: Vec<PathBuf> = state
                        .selected_entries()
                        .into_iter()
                        .filter(|entry| entry.navigable)
                        .map(|entry| cwd.join(&entry.name))
                        .collect();
                    if !dirs.is_empty() {
                        return ChooserAcceptAction::Accept(dirs);
                    }
                    ChooserAcceptAction::Accept(vec![cwd.to_path_buf()])
                } else {
                    let path = state
                        .selected_entry()
                        .filter(|entry| entry.navigable)
                        .map(|entry| cwd.join(&entry.name))
                        .unwrap_or_else(|| cwd.to_path_buf());
                    ChooserAcceptAction::Accept(vec![path])
                }
            }
            FileChooserMode::SaveFile | FileChooserMode::SaveFiles => ChooserAcceptAction::Ignore,
        }
    }

    pub fn active_filter(&self) -> Option<FileFilter> {
        self.filters.get(self.filter_index).cloned()
    }

    pub fn accept_paths(&mut self, paths: Vec<PathBuf>) {
        if self.result.is_some() {
            return;
        }
        let byte_paths: Vec<BytePath> = paths.into_iter().map(BytePath::from_path).collect();
        let current_filter = self.active_filter();
        self.result = Some(FileChooserResponse::Selected {
            paths: byte_paths,
            current_filter,
            choices: self.choices.clone(),
        });
    }

    pub fn cancel(&mut self) {
        if self.result.is_some() {
            return;
        }
        self.result = Some(FileChooserResponse::Cancelled);
    }
}

/// Build the top header for Chooser dialog mode (titlebar and window controls).
pub(crate) fn build_chooser_header(
    app: &mut UiApp,
    frame: &mut Frame,
    input: &Input,
    tones: &Tones,
) {
    let icons = app.icons;
    let title = app
        .chooser
        .as_ref()
        .map(|c| c.request.title.as_str())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| match app.chooser.as_ref().map(|c| c.request.mode) {
            Some(FileChooserMode::SaveFile | FileChooserMode::SaveFiles) => "Save File",
            Some(FileChooserMode::OpenDirectory) => "Select Folder",
            _ => "Open File",
        });

    let controls = crate::toolbar::window::Controls::current();
    let mut close_clicked = false;
    frame
        .row()
        .height(crate::layout::CHOOSER_HEADER)
        .padding(Insets::all(6.0))
        .gap(8.0)
        .cross(Align::Center)
        .bg(tones.tab_bar)
        .show(|frame| {
            frame.spacer(4.0);

            icons.icon(frame, ids::Folder, 18.0);
            frame.text(title).weight(600.0).flex(1.0).ellipsis().show();

            close_clicked = controls.show(frame, icons);
        });

    if close_clicked {
        if let Some(chooser) = &mut app.chooser {
            chooser.cancel();
        }
        optics_app::Application::quit();
    } else if !frame.has_open_overlay() {
        let (cx, cy) = input.cursor();
        let (dw, _) = input.display_size();
        if (0.0..=crate::layout::CHOOSER_HEADER).contains(&cy)
            && cx >= 0.0
            && cx < dw - 6.0 - controls.width()
        {
            controls.titlebar(input);
        }
    }
}

/// Build the bottom action bar for Chooser mode (filename field, filters, choices, cancel & accept buttons).
pub(crate) fn build_chooser_footer(app: &mut UiApp, frame: &mut Frame, tones: &Tones) {
    let eligible_count = app
        .chooser
        .as_ref()
        .filter(|c| c.allows_multiple())
        .map(|c| c.eligible_selection_count(&app.state))
        .unwrap_or(0);
    let Some(chooser) = &mut app.chooser else {
        return;
    };

    let mode = chooser.request.mode;
    let allows_multiple = chooser.allows_multiple();
    let accept_label = chooser
        .request
        .accept_label
        .clone()
        .unwrap_or_else(|| match mode {
            FileChooserMode::SaveFile | FileChooserMode::SaveFiles => "Save".into(),
            FileChooserMode::OpenDirectory => "Select Folder".into(),
            FileChooserMode::OpenFile => "Open".into(),
        });
    let (width, height) = app.viewport;
    let accept_width = (frame.measure_text(&accept_label, 14.0).width + 32.0).clamp(100.0, 180.0);
    let inline_filter = width >= 520.0;

    let mut trigger_accepted = false;
    let mut cancel_clicked = false;
    let mut filter_changed = false;

    frame
        .column()
        .padding(Insets::xy(12.0, 10.0))
        .gap(8.0)
        .cross(Align::Stretch)
        .bg(tones.toolbar)
        .show(|frame| {
            // In SaveFile mode, show save name input row
            if mode == FileChooserMode::SaveFile {
                frame.row().gap(8.0).cross(Align::Center).show(|frame| {
                    frame.label("File name:");
                    let resp = frame
                        .field("save-name", &mut chooser.save_name)
                        .flex(1.0)
                        .height(32.0)
                        .select_all_on_focus(true)
                        .submit_on_enter(true)
                        .show();
                    chooser.save_name_focused_now = resp.focused;
                    if resp.submitted {
                        trigger_accepted = true;
                    }
                });
            }

            // In SaveFiles mode, show summary of files to be saved
            if mode == FileChooserMode::SaveFiles {
                frame.row().gap(8.0).cross(Align::Center).show(|frame| {
                    let count = chooser.request.files.len();
                    let text = if count == 1 {
                        "Saving 1 file to selected folder".to_string()
                    } else {
                        format!("Saving {count} files to selected folder")
                    };
                    frame.label(&text);
                });
            }

            // Keep the submit row outside the options scroll area. IDs belong to
            // the request, so even choices with identical labels are independent.
            if !chooser.request.choices.is_empty() {
                let options_height = (chooser.request.choices.len() as f32 * 38.0 + 4.0)
                    .min((height * 0.22).clamp(40.0, 152.0));
                frame
                    .scroll_area("chooser-options")
                    .height(options_height)
                    .show(|f| {
                        f.column().gap(6.0).cross(Align::Stretch).show(|f| {
                            for (choice, (_, value)) in
                                chooser.request.choices.iter().zip(&mut chooser.choices)
                            {
                                f.push_id(&choice.id);
                                build_choice_widget(f, choice, value);
                                f.pop_id();
                            }
                        });
                    });
            }
            if !inline_filter && !chooser.filters.is_empty() {
                filter_changed = filter_menu(chooser, frame, (width - 24.0).max(60.0));
            }
            frame.row().gap(8.0).cross(Align::Center).show(|frame| {
                if inline_filter && !chooser.filters.is_empty() {
                    filter_changed = filter_menu(
                        chooser,
                        frame,
                        ((width - accept_width - 180.0) * 0.65).clamp(120.0, 220.0),
                    );
                }
                if allows_multiple && eligible_count > 0 {
                    let summary = match mode {
                        FileChooserMode::OpenDirectory => {
                            if eligible_count == 1 {
                                "1 folder selected".to_string()
                            } else {
                                format!("{eligible_count} folders selected")
                            }
                        }
                        _ => {
                            if eligible_count == 1 {
                                "1 file selected".to_string()
                            } else {
                                format!("{eligible_count} files selected")
                            }
                        }
                    };
                    frame
                        .text(&summary)
                        .flex(1.0)
                        .size(12.0)
                        .color(tones.muted)
                        .ellipsis()
                        .show();
                } else {
                    frame.flex(1.0);
                    frame.spacer(0.0);
                }

                // Cancel button
                if frame.action("Cancel").size(84.0, 32.0).show().clicked {
                    cancel_clicked = true;
                }

                // Accept button
                let accepted = frame
                    .action(&accept_label)
                    .id("chooser-accept")
                    .primary()
                    .size(accept_width.min((width - 124.0).max(60.0)), 32.0)
                    .tooltip(&accept_label)
                    .show()
                    .clicked;

                if accepted {
                    trigger_accepted = true;
                }
            });
        });

    if filter_changed && let Some(chooser) = &app.chooser {
        let filter = chooser.active_filter();
        app.state.set_file_filter(filter);
    }

    if cancel_clicked {
        if let Some(chooser) = &mut app.chooser {
            chooser.cancel();
        }
        optics_app::Application::quit();
    } else if trigger_accepted {
        trigger_accept(app);
    }
}

fn filter_menu(chooser: &mut ChooserState, frame: &mut Frame, width: f32) -> bool {
    let items: Vec<_> = chooser
        .filters
        .iter()
        .map(|filter| ComboBoxItem::new(&filter.label))
        .collect();
    let mut selected = chooser.filter_index as i32;
    if ComboBox::new("chooser-filter")
        .width(width)
        .show(frame, &items, &mut selected)
        .changed
        && let Ok(index) = usize::try_from(selected)
        && index < items.len()
    {
        chooser.filter_index = index;
        return true;
    }
    false
}

fn build_choice_widget(frame: &mut Frame, choice: &Choice, value: &mut String) {
    frame
        .row()
        .height(32.0)
        .gap(8.0)
        .cross(Align::Center)
        .show(|f| {
            if choice.options.is_empty() {
                let mut checked = value == "true";
                if f.checkbox(&choice.label, &mut checked) {
                    *value = checked.to_string();
                }
            } else {
                f.text(&choice.label).flex(1.0).ellipsis().show();
                let items: Vec<_> = choice
                    .options
                    .iter()
                    .map(|(_, label)| ComboBoxItem::new(label))
                    .collect();
                let mut selected = choice
                    .options
                    .iter()
                    .position(|(id, _)| id == value)
                    .map_or(0, |i| i as i32);
                if ComboBox::new("option")
                    .width(160.0)
                    .show(f, &items, &mut selected)
                    .changed
                    && let Ok(index) = usize::try_from(selected)
                    && let Some((id, _)) = choice.options.get(index)
                {
                    value.clone_from(id);
                }
            }
        });
}

/// Render the overwrite confirmation modal if needed.
pub(crate) fn build_overwrite_modal(app: &mut UiApp, frame: &mut Frame, tones: &Tones) {
    let icons = app.icons;
    let display = app.viewport;
    let Some(chooser) = &app.chooser else {
        return;
    };
    let Some(target) = chooser.overwrite_confirm.clone() else {
        return;
    };

    let target_name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    let Some((chrome, action)) = Dialog::new(CHOOSER_OVERWRITE_MODAL, "Replace existing file?")
        .size(DialogSize::new(460.0, 216.0))
        .close_icon(icons.id(ids::X))
        .scrim_color(tones.scrim)
        .show(frame, display, |frame| {
            let mut action = None;
            frame.row().gap(10.0).cross(Align::Center).show(|frame| {
                icons.icon(frame, ids::AlertCircle, 24.0);
                frame
                    .column()
                    .flex(1.0)
                    .cross(Align::Stretch)
                    .gap(4.0)
                    .show(|f| {
                        f.text(&target_name).weight(600.0).ellipsis().show();
                        if let Some(parent) = target.parent() {
                            f.text(&parent.to_string_lossy())
                                .color(tones.muted)
                                .size(12.0)
                                .ellipsis()
                                .show();
                        }
                    });
            });
            frame
                .text("Replacing this file will overwrite its contents.")
                .wrap(true)
                .show();
            frame.flex(1.0);
            frame.spacer(0.0);

            frame.row().gap(8.0).cross(Align::Center).show(|frame| {
                frame.flex(1.0);
                frame.spacer(0.0);

                if frame.button("Cancel") {
                    action = Some(false);
                }

                if frame
                    .action("Replace")
                    .primary()
                    .size(90.0, 32.0)
                    .show()
                    .clicked
                {
                    action = Some(true);
                }
            });
            action
        })
    else {
        return;
    };

    if chrome.close_clicked || action == Some(false) {
        if let Some(chooser) = &mut app.chooser {
            chooser.overwrite_confirm = None;
        }
    } else if action == Some(true) {
        let Some(chooser) = &mut app.chooser else {
            return;
        };
        chooser.overwrite_confirm = None;
        chooser.accept_paths(vec![target]);
        optics_app::Application::quit();
    }
}

/// Trigger accept logic depending on current chooser mode.
pub(crate) fn trigger_accept(app: &mut UiApp) {
    let Some(mode) = app.chooser.as_ref().map(|c| c.request.mode) else {
        return;
    };

    match mode {
        FileChooserMode::OpenFile | FileChooserMode::OpenDirectory => {
            let action = app
                .chooser
                .as_ref()
                .expect("checked above")
                .resolve_open_action(&app.state);
            match action {
                ChooserAcceptAction::Accept(paths) => {
                    if let Some(chooser) = &mut app.chooser {
                        chooser.accept_paths(paths);
                    }
                    optics_app::Application::quit();
                }
                ChooserAcceptAction::Descend(name) => {
                    app.open_child(&name);
                }
                ChooserAcceptAction::Ignore => {}
            }
        }
        FileChooserMode::SaveFile => {
            let Some(chooser) = &mut app.chooser else {
                return;
            };
            let mut name = chooser.save_name.as_str().trim().to_string();
            if name.is_empty() || name.contains('/') || name.contains('\0') {
                return;
            }
            if !name.contains('.')
                && let Some(filter) = chooser.active_filter()
            {
                for rule in &filter.rules {
                    if rule.kind == arca_engine::chooser::FilterRuleKind::Glob
                        && let Some(ext) = rule.value.strip_prefix("*.")
                        && !ext.contains('*')
                        && !ext.contains('?')
                    {
                        name = format!("{name}.{ext}");
                        break;
                    }
                }
            }
            let target = Path::new(app.state.cwd()).join(&name);
            if target.exists() {
                chooser.overwrite_confirm = Some(target);
            } else {
                chooser.accept_paths(vec![target]);
                optics_app::Application::quit();
            }
        }
        FileChooserMode::SaveFiles => {
            let Some(chooser) = &mut app.chooser else {
                return;
            };
            let folder = if let Some(entry) = app.state.selected_entry() {
                if entry.navigable {
                    Path::new(app.state.cwd()).join(&entry.name)
                } else {
                    PathBuf::from(app.state.cwd())
                }
            } else {
                PathBuf::from(app.state.cwd())
            };
            match chooser.request.finish_paths(vec![folder]) {
                Ok(paths) => {
                    chooser.accept_paths(paths);
                    optics_app::Application::quit();
                }
                Err(e) => {
                    app.state.set_status(format!("Save error: {e}"));
                }
            }
        }
    }
}

/// Run Arca in FileChooser portal mode.
pub fn run_chooser(
    request: FileChooserRequest,
) -> Result<FileChooserResponse, optics_app::RunError> {
    let start_dir = if let Some(folder) = &request.current_folder {
        folder.to_path_buf().to_string_lossy().into_owned()
    } else if let Some(file) = &request.current_file {
        file.to_path_buf()
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(arca_engine::path::home_dir)
    } else {
        arca_engine::path::home_dir()
    };

    let config_file = arca_engine::config::config_path();
    let cfg = arca_engine::config::load(&config_file);

    let mut state = AppState::with_config(config_file, cfg, &start_dir);
    let chooser_state = ChooserState::new(request.clone());
    if let Some(filter) = chooser_state.active_filter() {
        state.set_file_filter(Some(filter));
    }

    let mut app = UiApp::new(state).sync_navigation();
    app.chooser = Some(chooser_state);

    let window_title = if !request.title.is_empty() {
        request.title.clone()
    } else {
        match request.mode {
            FileChooserMode::SaveFile | FileChooserMode::SaveFiles => "Save File".into(),
            FileChooserMode::OpenDirectory => "Select Folder".into(),
            FileChooserMode::OpenFile => "Open File".into(),
        }
    };

    let app_id = if !request.app_id.is_empty() {
        request.app_id.clone()
    } else {
        "io.arca.Chooser".into()
    };

    let config = optics_app::Config::new(&window_title)?
        .app_id(&app_id)?
        .size(960, 640)
        .client_side_decorations();

    crate::run_browser(&mut app, config)?;
    Ok(app
        .chooser
        .and_then(|chooser| chooser.result)
        .unwrap_or(FileChooserResponse::Cancelled))
}

#[cfg(test)]
mod tests {
    //! Behaviour tests for this module.
    //!
    //! Migrated out of the former monolithic `lib.rs::tests` block so each
    //! test lives next to the code it constrains.

    use super::*;
    use crate::test_support::{fixture, fixture_two_files, frame};

    #[test]
    fn chooser_renders_headless_open_mode() {
        let (dir, mut app) = fixture();
        let req = arca_engine::chooser::FileChooserRequest {
            mode: arca_engine::chooser::FileChooserMode::OpenFile,
            app_id: "org.test.App".into(),
            title: "Select Document".into(),
            accept_label: Some("Pick".into()),
            modal: true,
            parent_window: None,
            multiple: false,
            current_folder: Some(arca_engine::chooser::BytePath::from_path(dir.path())),
            current_name: None,
            current_file: None,
            filters: vec![arca_engine::chooser::FileFilter::new(
                "Text Files (*.txt)",
                vec![arca_engine::chooser::FilterRule {
                    kind: arca_engine::chooser::FilterRuleKind::Glob,
                    value: "*.txt".into(),
                }],
            )],
            current_filter: None,
            choices: vec![
                arca_engine::chooser::Choice {
                    id: "read_only".into(),
                    label: "Read only".into(),
                    options: Vec::new(),
                    selected: "false".into(),
                },
                arca_engine::chooser::Choice {
                    id: "encoding".into(),
                    label: "Encoding".into(),
                    options: vec![
                        ("utf8".into(), "UTF-8".into()),
                        ("latin1".into(), "Latin-1".into()),
                    ],
                    selected: "utf8".into(),
                },
            ],
            files: Vec::new(),
        };
        app.chooser = Some(ChooserState::new(req));
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((960.0, 640.0), 1.0 / 60.0);
        for _ in 0..3 {
            frame(&mut app, &mut ui, &input);
        }

        assert!(app.chooser.is_some());
        assert!(app.chooser.as_ref().unwrap().result.is_none());
    }

    #[test]
    fn chooser_renders_headless_save_mode_and_accepts() {
        let (dir, mut app) = fixture();
        let req = arca_engine::chooser::FileChooserRequest {
            mode: arca_engine::chooser::FileChooserMode::SaveFile,
            app_id: "org.test.App".into(),
            title: "Save Report".into(),
            accept_label: Some("Save Report".into()),
            modal: true,
            parent_window: None,
            multiple: false,
            current_folder: Some(arca_engine::chooser::BytePath::from_path(dir.path())),
            current_name: Some("report.pdf".into()),
            current_file: None,
            filters: Vec::new(),
            current_filter: None,
            choices: Vec::new(),
            files: Vec::new(),
        };
        app.chooser = Some(ChooserState::new(req));
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((960.0, 640.0), 1.0 / 60.0);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &input);
        }

        assert_eq!(
            app.chooser.as_ref().unwrap().save_name.as_str(),
            "report.pdf"
        );

        // Press Return to accept
        let mut enter = optics_ui::Input::new((960.0, 640.0), 1.0 / 60.0);
        enter.push_key(optics_ui::key::RETURN, true, false);
        frame(&mut app, &mut ui, &enter);

        let res = app.chooser.as_ref().unwrap().result.as_ref().unwrap();
        match res {
            arca_engine::chooser::FileChooserResponse::Selected { paths, .. } => {
                assert_eq!(paths.len(), 1);
                assert_eq!(paths[0].to_path_buf(), dir.join("report.pdf"));
            }
            _ => panic!("Expected Selected response, got {res:?}"),
        }
    }

    #[test]
    fn chooser_save_overwrite_modal_triggers() {
        let (dir, mut app) = fixture();
        let req = arca_engine::chooser::FileChooserRequest {
            mode: arca_engine::chooser::FileChooserMode::SaveFile,
            app_id: "org.test.App".into(),
            title: "Save File".into(),
            accept_label: None,
            modal: true,
            parent_window: None,
            multiple: false,
            current_folder: Some(arca_engine::chooser::BytePath::from_path(dir.path())),
            current_name: Some("a.txt".into()), // "a.txt" already exists in fixture!
            current_file: None,
            filters: Vec::new(),
            current_filter: None,
            choices: Vec::new(),
            files: Vec::new(),
        };
        app.chooser = Some(ChooserState::new(req));
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((960.0, 640.0), 1.0 / 60.0);
        for _ in 0..2 {
            frame(&mut app, &mut ui, &input);
        }

        // Trigger accept (Return key)
        let mut enter = optics_ui::Input::new((960.0, 640.0), 1.0 / 60.0);
        enter.push_key(optics_ui::key::RETURN, true, false);
        frame(&mut app, &mut ui, &enter);

        // Since a.txt exists, overwrite_confirm modal should be set
        assert_eq!(
            app.chooser.as_ref().unwrap().overwrite_confirm,
            Some(dir.join("a.txt"))
        );
        assert!(app.chooser.as_ref().unwrap().result.is_none());

        // Escape dismisses the overwrite modal without cancelling the chooser
        let mut esc = optics_ui::Input::new((960.0, 640.0), 1.0 / 60.0);
        esc.push_key(optics_ui::key::ESCAPE, true, false);
        frame(&mut app, &mut ui, &esc);

        assert_eq!(app.chooser.as_ref().unwrap().overwrite_confirm, None);
        assert!(app.chooser.as_ref().unwrap().result.is_none());

        // Another Escape cancels the chooser
        frame(&mut app, &mut ui, &esc);
        assert_eq!(
            app.chooser.as_ref().unwrap().result,
            Some(arca_engine::chooser::FileChooserResponse::Cancelled)
        );
    }

    fn open_request(
        mode: arca_engine::chooser::FileChooserMode,
        multiple: bool,
    ) -> arca_engine::chooser::FileChooserRequest {
        arca_engine::chooser::FileChooserRequest {
            mode,
            app_id: "io.arca.Test".into(),
            title: "Pick".into(),
            accept_label: None,
            modal: true,
            parent_window: None,
            multiple,
            current_folder: None,
            current_name: None,
            current_file: None,
            filters: Vec::new(),
            current_filter: None,
            choices: Vec::new(),
            files: Vec::new(),
        }
    }

    #[test]
    fn first_chooser_response_is_final() {
        let request = open_request(FileChooserMode::OpenFile, false);
        let mut accepted = ChooserState::new(request.clone());
        accepted.accept_paths(vec!["/first".into()]);
        accepted.cancel();
        assert!(matches!(
            accepted.result,
            Some(FileChooserResponse::Selected { .. })
        ));

        let mut cancelled = ChooserState::new(request);
        cancelled.cancel();
        cancelled.accept_paths(vec!["/second".into()]);
        assert_eq!(cancelled.result, Some(FileChooserResponse::Cancelled));
    }

    fn accepted_names(app: &UiApp) -> Vec<String> {
        let result = app
            .chooser
            .as_ref()
            .and_then(|c| c.result.clone())
            .expect("a response must be produced");
        match result {
            arca_engine::chooser::FileChooserResponse::Selected { paths, .. } => paths
                .iter()
                .map(|p| {
                    p.to_path_buf()
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect(),
            other => panic!("expected a selection, got {other:?}"),
        }
    }

    /// Plain clicks replace the selection (WYSIWYG), never silently staging
    /// previously clicked files.
    #[test]
    fn chooser_multiple_plain_click_replaces_selection() {
        let (_dir, mut app) = fixture_two_files();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        app.chooser = Some(ChooserState::new(open_request(
            FileChooserMode::OpenFile,
            true,
        )));
        frame(&mut app, &mut ui, &settle);

        // Plain-click a.txt then b.txt: only b.txt stays highlighted and submitted.
        app.row_clicked(1, "a.txt");
        app.row_clicked(2, "b.txt");
        assert_eq!(app.state.selected_count(), 1);
        assert!(app.state.is_selected(2));

        trigger_accept(&mut app);
        assert_eq!(accepted_names(&app), vec!["b.txt"]);
    }

    /// `Ctrl+Click` toggles individual files in `OpenFile { multiple: true }`,
    /// and Accept returns every highlighted file.
    #[test]
    fn chooser_multiple_ctrl_click_submits_all_selected_files() {
        let (_dir, mut app) = fixture_two_files();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        app.chooser = Some(ChooserState::new(open_request(
            FileChooserMode::OpenFile,
            true,
        )));
        frame(&mut app, &mut ui, &settle);

        app.row_clicked(1, "a.txt");
        app.mods = optics_ui::mods::CTRL;
        app.row_clicked(2, "b.txt");
        app.mods = 0;

        assert_eq!(app.state.selected_count(), 2);
        trigger_accept(&mut app);
        assert_eq!(accepted_names(&app), vec!["a.txt", "b.txt"]);
    }

    /// `Shift+Click` range-selects from the anchor and submits every file in
    /// the range, while `Ctrl+Shift+Click` adds a second range without dropping
    /// earlier non-contiguous files.
    #[test]
    fn chooser_multiple_shift_and_ctrl_shift_click_submit_ranges() {
        let (dir, mut app) = fixture_two_files();
        std::fs::write(dir.join("c.txt"), b"c").unwrap();
        std::fs::write(dir.join("d.txt"), b"d").unwrap();
        app.state.refresh();
        // Visible rows: 0=sub/, 1=a.txt, 2=b.txt, 3=c.txt, 4=d.txt
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        app.chooser = Some(ChooserState::new(open_request(
            FileChooserMode::OpenFile,
            true,
        )));
        frame(&mut app, &mut ui, &settle);

        // Select a.txt (row 1), Ctrl+Click c.txt (row 3, moves anchor), Ctrl+Shift+Click d.txt (row 4).
        app.row_clicked(1, "a.txt");
        app.mods = optics_ui::mods::CTRL;
        app.row_clicked(3, "c.txt");
        app.mods = optics_ui::mods::CTRL | optics_ui::mods::SHIFT;
        app.row_clicked(4, "d.txt");
        app.mods = 0;

        assert_eq!(app.state.selected_count(), 3);
        trigger_accept(&mut app);
        assert_eq!(accepted_names(&app), vec!["a.txt", "c.txt", "d.txt"]);
    }

    /// `Shift+Arrow` (including Grid `Shift+Right`) and `Ctrl+A` both feed the
    /// unified `AppState` selection, and `OpenFile` strips directories when
    /// accepting a mixed selection.
    #[test]
    fn chooser_multiple_ctrl_a_and_shift_arrow_exclude_directories() {
        let (_dir, mut app) = fixture_two_files();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        app.chooser = Some(ChooserState::new(open_request(
            FileChooserMode::OpenFile,
            true,
        )));
        frame(&mut app, &mut ui, &settle);

        // Ctrl+A selects sub/, a.txt, b.txt.
        let mut ctrl_a = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        ctrl_a.set_mods(optics_ui::mods::CTRL);
        ctrl_a.push_key(optics_ui::key::char('a'), true, false);
        frame(&mut app, &mut ui, &ctrl_a);
        assert_eq!(app.state.selected_count(), 3);

        // Accept returns only the two files, never the folder.
        trigger_accept(&mut app);
        assert_eq!(accepted_names(&app), vec!["a.txt", "b.txt"]);
    }

    /// `Shift+Right` in Grid view extends the selection horizontally.
    #[test]
    fn chooser_multiple_grid_shift_right_extends_selection() {
        let (_dir, mut app) = fixture_two_files();
        app.state.view_mode = arca_engine::ViewMode::Grid;
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        app.chooser = Some(ChooserState::new(open_request(
            FileChooserMode::OpenFile,
            true,
        )));
        frame(&mut app, &mut ui, &settle);

        // Start on a.txt (row 1), Shift+Right extends to b.txt (row 2).
        app.state.select_visible(1);
        let mut shift_right = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        shift_right.set_mods(optics_ui::mods::SHIFT);
        shift_right.push_key(optics_ui::key::RIGHT, true, false);
        frame(&mut app, &mut ui, &shift_right);

        assert_eq!(app.state.selected_count(), 2);
        trigger_accept(&mut app);
        assert_eq!(accepted_names(&app), vec!["a.txt", "b.txt"]);
    }

    /// Double-clicking a file in `OpenFile` accepts that file immediately.
    #[test]
    fn chooser_double_click_accepts_clicked_file() {
        let (_dir, mut app) = fixture_two_files();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        app.chooser = Some(ChooserState::new(open_request(
            FileChooserMode::OpenFile,
            true,
        )));
        frame(
            &mut app,
            &mut ui,
            &optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0),
        );

        app.row_clicked(2, "b.txt");
        app.row_clicked(2, "b.txt");

        assert_eq!(accepted_names(&app), vec!["b.txt"]);
    }

    /// `OpenDirectory { multiple: true }` accepts every selected folder via
    /// `Ctrl+Click` / `Shift+Click`, and falls back to `cwd` when no folder is
    /// selected.
    #[test]
    fn chooser_multiple_directories_submits_every_selected_folder() {
        let (dir, mut app) = fixture_two_files();
        std::fs::create_dir(dir.join("sub2")).unwrap();
        app.state.refresh();
        // Visible rows: 0=sub/, 1=sub2/, 2=a.txt, 3=b.txt
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        app.chooser = Some(ChooserState::new(open_request(
            FileChooserMode::OpenDirectory,
            true,
        )));
        frame(&mut app, &mut ui, &settle);

        app.row_clicked(0, "sub");
        app.mods = optics_ui::mods::SHIFT;
        app.row_clicked(1, "sub2");
        app.mods = 0;

        trigger_accept(&mut app);
        assert_eq!(accepted_names(&app), vec!["sub", "sub2"]);
    }

    /// Single-select choosers (`multiple: false`) clamp `Ctrl+Click`,
    /// `Shift+Click`, `Shift+Arrow`, and disable `Ctrl+A` so visual selection
    /// and submitted paths never exceed one item.
    #[test]
    fn chooser_single_clamps_multi_select_gestures() {
        let (_dir, mut app) = fixture_two_files();
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        app.chooser = Some(ChooserState::new(open_request(
            FileChooserMode::OpenFile,
            false,
        )));
        frame(&mut app, &mut ui, &settle);

        app.row_clicked(1, "a.txt");
        app.mods = optics_ui::mods::CTRL;
        app.row_clicked(2, "b.txt");
        assert_eq!(app.state.selected_count(), 1, "Ctrl+Click clamped");

        app.mods = optics_ui::mods::SHIFT;
        app.row_clicked(1, "a.txt");
        app.mods = 0;
        assert_eq!(app.state.selected_count(), 1, "Shift+Click clamped");

        // Ctrl+A must be a no-op in single-select chooser.
        let mut ctrl_a = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        ctrl_a.set_mods(optics_ui::mods::CTRL);
        ctrl_a.push_key(optics_ui::key::char('a'), true, false);
        frame(&mut app, &mut ui, &ctrl_a);
        assert_eq!(
            app.state.selected_count(),
            1,
            "Ctrl+A disabled in single mode"
        );

        trigger_accept(&mut app);
        assert_eq!(accepted_names(&app), vec!["a.txt"]);
    }

    /// Miller view active column routes `Ctrl+Click` and `Shift+Click` through
    /// the unified selection model.
    #[test]
    fn chooser_multiple_works_in_miller_view() {
        let (_dir, mut app) = fixture_two_files();
        app.state.view_mode = arca_engine::ViewMode::Miller;
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        app.chooser = Some(ChooserState::new(open_request(
            FileChooserMode::OpenFile,
            true,
        )));
        frame(&mut app, &mut ui, &settle);

        app.row_clicked(1, "a.txt");
        app.mods = optics_ui::mods::CTRL;
        app.row_clicked(2, "b.txt");
        app.mods = 0;

        assert_eq!(app.state.selected_count(), 2);
        trigger_accept(&mut app);
        assert_eq!(accepted_names(&app), vec!["a.txt", "b.txt"]);
    }

    /// Pressing `Right` in Miller view while a file is focused in Chooser mode
    /// must never launch an external application; on a directory it descends.
    #[test]
    fn chooser_miller_right_arrow_descends_folders_never_launches_files() {
        let (_dir, mut app) = fixture_two_files();
        app.state.view_mode = arca_engine::ViewMode::Miller;
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let settle = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        app.chooser = Some(ChooserState::new(open_request(
            FileChooserMode::OpenFile,
            false,
        )));
        frame(&mut app, &mut ui, &settle);

        // Select a.txt (row 1) and press Right: must NOT request an activation token or close chooser.
        app.state.select_visible(1);
        let mut right = optics_ui::Input::new((1040.0, 700.0), 1.0 / 60.0);
        right.push_key(optics_ui::key::RIGHT, true, false);
        frame(&mut app, &mut ui, &right);
        assert_eq!(
            app.activation_token_requests, 0,
            "chooser must never launch a file on Miller Right arrow"
        );
        assert!(app.chooser.as_ref().unwrap().result.is_none());

        // Select sub/ (row 0) and press Right: descends into sub/.
        app.state.select_visible(0);
        frame(&mut app, &mut ui, &right);
        assert!(
            app.state.cwd().ends_with("sub"),
            "Miller Right arrow on a folder should descend into it"
        );
    }

    #[test]
    fn chooser_normalizes_empty_initial_choice_values_for_validation() {
        let req = arca_engine::chooser::FileChooserRequest {
            mode: arca_engine::chooser::FileChooserMode::OpenFile,
            app_id: "io.arca.Test".into(),
            title: "Open".into(),
            accept_label: None,
            modal: true,
            parent_window: None,
            multiple: false,
            current_folder: None,
            current_name: None,
            current_file: None,
            filters: Vec::new(),
            current_filter: None,
            choices: vec![
                Choice {
                    id: "read_only".into(),
                    label: "Read only".into(),
                    options: Vec::new(),
                    selected: String::new(),
                },
                Choice {
                    id: "encoding".into(),
                    label: "Encoding".into(),
                    options: vec![
                        ("utf8".into(), "UTF-8".into()),
                        ("latin1".into(), "Latin-1".into()),
                    ],
                    selected: String::new(),
                },
            ],
            files: Vec::new(),
        };
        let mut state = ChooserState::new(req.clone());
        state.accept_paths(vec![PathBuf::from("/tmp/example.txt")]);
        let response = state.result.expect("response recorded");
        assert!(
            response.validate_for(&req).is_ok(),
            "normalized empty initial choices must satisfy contract validation: {response:?}"
        );
    }
}
