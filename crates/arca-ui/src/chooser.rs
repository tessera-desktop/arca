//! Chooser / Picker implementation for portal interactions.
//!
//! Provides the complete UI and interaction layer for
//! `org.freedesktop.impl.portal.FileChooser` requests.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use arca_engine::chooser::{
    BytePath, Choice, FileChooserMode, FileChooserRequest, FileChooserResponse, FileFilter,
};
use arca_engine::state::AppState;
use optics_ui::{
    Align, Band, CornerRadii, Frame, Input, LayoutOpts, PlaceMode, PlaceOpts, TextBuf, TextEditOpts,
};

use crate::app::UiApp;
use crate::icons::ids;
use crate::theme::{self, Tones};

pub(crate) const CHOOSER_OVERWRITE_MODAL: &str = "chooser-overwrite-modal";
pub(crate) const CHOOSER_FILTER_DROPDOWN: &str = "chooser-filter-dropdown";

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
    pub save_name_id: optics_ui_sys::optics_ui_id,
    pub save_name_focused: bool,
    pub save_name_focused_now: bool,
    pub filter_index: usize,
    pub filters: Vec<FileFilter>,
    pub filter_menu_open: bool,
    pub choices: Vec<(String, String)>,
    pub choice_menus_open: HashMap<String, bool>,
    pub overwrite_confirm: Option<PathBuf>,
    pub result: Option<FileChooserResponse>,
    pub done: bool,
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
            save_name_id: 0,
            save_name_focused: false,
            save_name_focused_now: false,
            filter_index,
            filters,
            filter_menu_open: false,
            choices,
            choice_menus_open: HashMap::new(),
            overwrite_confirm: None,
            result: None,
            done: false,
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
        if self.done {
            return;
        }
        let byte_paths: Vec<BytePath> = paths.into_iter().map(BytePath::from_path).collect();
        let current_filter = self.active_filter();
        self.result = Some(FileChooserResponse::Selected {
            paths: byte_paths,
            current_filter,
            choices: self.choices.clone(),
        });
        self.done = true;
    }

    pub fn cancel(&mut self) {
        if self.done {
            return;
        }
        self.result = Some(FileChooserResponse::Cancelled);
        self.done = true;
    }
}

/// Build the top header for Chooser dialog mode (titlebar + close button).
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

    let mut close_clicked = false;
    frame.size_next(0.0, 42.0);
    frame
        .row()
        .with_opts(&LayoutOpts {
            height: 42.0,
            padding: optics_ui::Insets::all(6.0),
            gap: 8.0,
            cross: Align::Center,
            bg: tones.tab_bar,
            ..Default::default()
        })
        .show(|frame| {
            frame.size_next(4.0, 0.0);
            frame.spacer(4.0);

            icons.icon(frame, ids::Folder, 18.0);
            frame.label(title);

            // Center drag region
            frame.flex(1.0);
            frame.spacer(0.0);

            close_clicked = icons.button(frame, ids::X, 26.0);
        });

    if close_clicked {
        if let Some(chooser) = &mut app.chooser {
            chooser.cancel();
        }
        optics_window::window_close();
    } else {
        let raw_in = input.as_raw();
        if raw_in.mouse_pressed[0] {
            let cursor = raw_in.cursor;
            let display = raw_in.display_size;
            if cursor.y >= 0.0 && cursor.y <= 42.0 && cursor.x >= 0.0 && cursor.x < display.x - 34.0
            {
                optics_window::window_start_move();
            }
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
    let choice_defs = chooser.request.choices.clone();

    let mut trigger_accepted = false;
    let mut cancel_clicked = false;

    frame
        .column()
        .with_opts(&LayoutOpts {
            padding: optics_ui::Insets::xy(12.0, 10.0),
            gap: 8.0,
            cross: Align::Stretch,
            bg: tones.toolbar,
            border: tones.popover_border,
            border_width: 1.0,
            border_edges: optics_ui::BorderEdges::TOP,
            ..Default::default()
        })
        .show(|frame| {
            // In SaveFile mode, show save name input row
            if mode == FileChooserMode::SaveFile {
                frame
                    .row()
                    .with_opts(&LayoutOpts {
                        gap: 8.0,
                        cross: Align::Center,
                        ..Default::default()
                    })
                    .show(|frame| {
                        frame.label("File name:");
                        frame.flex(1.0);
                        frame.size_next(0.0, 32.0);
                        let resp = frame.textedit(
                            "##save-name",
                            &mut chooser.save_name,
                            &TextEditOpts {
                                select_all_on_focus: true,
                                submit_on_enter: true,
                                ..Default::default()
                            },
                        );
                        capture_save_name(chooser, frame);
                        if resp.submitted {
                            trigger_accepted = true;
                        }
                    });
            }

            // In SaveFiles mode, show summary of files to be saved
            if mode == FileChooserMode::SaveFiles {
                frame
                    .row()
                    .with_opts(&LayoutOpts {
                        gap: 8.0,
                        cross: Align::Center,
                        ..Default::default()
                    })
                    .show(|frame| {
                        let count = chooser.request.files.len();
                        let text = if count == 1 {
                            "Saving 1 file to selected folder".to_string()
                        } else {
                            format!("Saving {count} files to selected folder")
                        };
                        frame.label(&text);
                    });
            }

            // Choices row (if choices are configured)
            if !choice_defs.is_empty() {
                frame
                    .row()
                    .with_opts(&LayoutOpts {
                        gap: 16.0,
                        cross: Align::Center,
                        ..Default::default()
                    })
                    .show(|frame| {
                        for choice in &choice_defs {
                            build_choice_widget(chooser, frame, choice, tones);
                        }
                    });
            }

            // Action row: Filter dropdown on left, Cancel / Accept buttons on right
            frame
                .row()
                .with_opts(&LayoutOpts {
                    gap: 8.0,
                    cross: Align::Center,
                    ..Default::default()
                })
                .show(|frame| {
                    // Filter dropdown
                    if !chooser.filters.is_empty() {
                        let current_label = chooser
                            .filters
                            .get(chooser.filter_index)
                            .map(|f| f.label.as_str())
                            .unwrap_or("All files");
                        let label_btn = format!("{current_label} ▾");
                        if frame.button(&label_btn) {
                            chooser.filter_menu_open = !chooser.filter_menu_open;
                        }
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
                        theme::label_colored_sized(frame, &summary, 12.0, tones.muted);
                    }

                    frame.flex(1.0);
                    frame.spacer(0.0);

                    // Cancel button
                    frame.size_next(84.0, 32.0);
                    if frame.button("Cancel") {
                        cancel_clicked = true;
                    }

                    // Accept button
                    frame.size_next(100.0, 32.0);
                    frame.push_style(
                        optics_ui::Style::new()
                            .with_bg(tones.selected)
                            .with_bg_pressed(tones.selected),
                    );
                    let accepted = frame.button(&accept_label);
                    frame.pop_style();

                    if accepted {
                        trigger_accepted = true;
                    }
                });
        });

    if cancel_clicked {
        if let Some(chooser) = &mut app.chooser {
            chooser.cancel();
        }
        optics_window::window_close();
    } else if trigger_accepted {
        trigger_accept(app);
    }
}

fn capture_save_name(chooser: &mut ChooserState, frame: &mut Frame) {
    let resp = frame.response();
    chooser.save_name_id = resp.id;
    chooser.save_name_focused_now = resp.focused;
}

fn build_choice_widget(
    chooser: &mut ChooserState,
    frame: &mut Frame,
    choice: &Choice,
    tones: &Tones,
) {
    let current_val = chooser
        .choices
        .iter()
        .find(|(id, _)| id == &choice.id)
        .map(|(_, v)| v.as_str())
        .unwrap_or(&choice.selected);

    if choice.options.is_empty() {
        // Boolean check button
        let mut checked = current_val == "true";
        if frame.checkbox(&choice.label, &mut checked) {
            let new_val = if checked { "true" } else { "false" };
            if let Some(pos) = chooser.choices.iter().position(|(id, _)| id == &choice.id) {
                chooser.choices[pos].1 = new_val.to_string();
            } else {
                chooser
                    .choices
                    .push((choice.id.clone(), new_val.to_string()));
            }
        }
    } else {
        // Combobox with options
        let opt_label = choice
            .options
            .iter()
            .find(|(id, _)| id == current_val)
            .map(|(_, l)| l.as_str())
            .unwrap_or(current_val);
        let btn_text = format!("{}: {} ▾", choice.label, opt_label);
        let popup_id = format!("choice-popup-{}", choice.id);
        if frame.button(&btn_text) {
            frame.place_toggle(&popup_id);
        }
        let anchor = frame.response().rect;
        frame.place(
            &popup_id,
            &PlaceOpts {
                mode: PlaceMode::Anchored,
                rect: anchor,
                layout: LayoutOpts {
                    gap: 2.0,
                    padding: optics_ui::Insets::all(4.0),
                    cross: Align::Stretch,
                    bg: tones.popover,
                    border: tones.popover_border,
                    border_width: 1.0,
                    corner_radii: CornerRadii::uniform(8.0),
                    shadow: tones.popover_shadow,
                    min_width: anchor.w.max(140.0),
                    ..Default::default()
                },
                transient: true,
                ..Default::default()
            },
            |frame| {
                for (opt_id, opt_label) in &choice.options {
                    if frame.button(opt_label) {
                        if let Some(pos) =
                            chooser.choices.iter().position(|(id, _)| id == &choice.id)
                        {
                            chooser.choices[pos].1 = opt_id.clone();
                        } else {
                            chooser.choices.push((choice.id.clone(), opt_id.clone()));
                        }
                        frame.place_close(&popup_id);
                    }
                }
            },
        );
    }
}

/// Render the filter dropdown popup if active.
pub(crate) fn build_filter_popover(app: &mut UiApp, frame: &mut Frame, tones: &Tones) {
    let Some(chooser) = &mut app.chooser else {
        return;
    };
    if !chooser.filter_menu_open {
        return;
    }

    if frame.place_is_open(CHOOSER_FILTER_DROPDOWN) {
        // Already open
    } else {
        frame.place_open(CHOOSER_FILTER_DROPDOWN);
    }

    let mut selected_idx = None;
    frame.place(
        CHOOSER_FILTER_DROPDOWN,
        &PlaceOpts {
            mode: PlaceMode::Centered,
            band: Band::Modal,
            layout: LayoutOpts {
                gap: 4.0,
                padding: optics_ui::Insets::all(8.0),
                cross: Align::Stretch,
                bg: tones.popover,
                border: tones.popover_border,
                border_width: 1.0,
                corner_radii: CornerRadii::uniform(12.0),
                shadow: tones.popover_shadow,
                min_width: 260.0,
                ..Default::default()
            },
            transient: true,
            ..Default::default()
        },
        |frame| {
            theme::label_colored(frame, "Select Filter", tones.muted);
            for (idx, filter) in chooser.filters.iter().enumerate() {
                if frame.button(&filter.label) {
                    selected_idx = Some(idx);
                }
            }
        },
    );

    if let Some(idx) = selected_idx {
        chooser.filter_index = idx;
        chooser.filter_menu_open = false;
        frame.place_close(CHOOSER_FILTER_DROPDOWN);
        let filter = chooser.active_filter();
        app.state.set_file_filter(filter);
    } else if !frame.place_is_open(CHOOSER_FILTER_DROPDOWN) {
        chooser.filter_menu_open = false;
    }
}

/// Render the overwrite confirmation modal if needed.
pub(crate) fn build_overwrite_modal(app: &mut UiApp, frame: &mut Frame, tones: &Tones) {
    let icons = app.icons;
    let Some(chooser) = &mut app.chooser else {
        return;
    };
    let Some(target) = chooser.overwrite_confirm.clone() else {
        return;
    };

    if !frame.place_is_open(CHOOSER_OVERWRITE_MODAL) {
        frame.place_open(CHOOSER_OVERWRITE_MODAL);
    }

    let target_name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    let mut action = None;
    frame.place(
        CHOOSER_OVERWRITE_MODAL,
        &PlaceOpts {
            mode: PlaceMode::Centered,
            band: Band::Modal,
            layout: LayoutOpts {
                gap: 12.0,
                padding: optics_ui::Insets::all(16.0),
                cross: Align::Stretch,
                bg: tones.card,
                border: tones.popover_border,
                border_width: 1.0,
                corner_radii: CornerRadii::uniform(14.0),
                shadow: tones.modal_shadow,
                min_width: 360.0,
                ..Default::default()
            },
            transient: true,
            ..Default::default()
        },
        |frame| {
            frame.row().with_opts(&LayoutOpts {
                    gap: 8.0,
                    cross: Align::Center,
                    ..Default::default()
                }).show(|frame| {
                    icons.icon(frame, ids::AlertCircle, 24.0);
                    frame.label("Replace existing file?");
                });

            frame.label(&format!(
                "A file named \"{target_name}\" already exists. Replacing it will overwrite its contents."
            ));

            frame.row().with_opts(&LayoutOpts {
                    gap: 8.0,
                    cross: Align::Center,
                    ..Default::default()
                }).show(|frame| {
                    frame.flex(1.0);
                    frame.spacer(0.0);

                    if frame.button("Cancel") {
                        action = Some(false);
                    }

                    frame.size_next(90.0, 32.0);
                    frame.push_style(optics_ui::Style::new().with_bg(tones.selected));
                    if frame.button("Replace") {
                        action = Some(true);
                    }
                    frame.pop_style();
                });
        },
    );

    match action {
        Some(true) => {
            frame.place_close(CHOOSER_OVERWRITE_MODAL);
            let Some(chooser) = &mut app.chooser else {
                return;
            };
            chooser.overwrite_confirm = None;
            chooser.accept_paths(vec![target]);
            optics_window::window_close();
        }
        Some(false) => {
            frame.place_close(CHOOSER_OVERWRITE_MODAL);
            let Some(chooser) = &mut app.chooser else {
                return;
            };
            chooser.overwrite_confirm = None;
        }
        None => {
            if !frame.place_is_open(CHOOSER_OVERWRITE_MODAL) {
                let Some(chooser) = &mut app.chooser else {
                    return;
                };
                chooser.overwrite_confirm = None;
            }
        }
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
                    optics_window::window_close();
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
                optics_window::window_close();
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
                    optics_window::window_close();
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

    let result_holder = Arc::new(Mutex::new(None));
    let result_clone = result_holder.clone();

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
        .size(960, 640);

    let app = std::rc::Rc::new(std::cell::RefCell::new(app));
    let app_start = app.clone();
    let app_build = app.clone();
    let app_stop = app.clone();

    optics_app::Application::run_with_lifecycle(
        config,
        Some(move |host: optics_app::StartHost| {
            crate::device::set_device(host.optics_gfx_device().as_raw());
            app_start.borrow_mut().start(&mut host.ui());
            true
        }),
        Some(move |host: optics_app::StopHost| {
            app_stop.borrow_mut().shutdown(&mut host.ui());
            crate::device::clear_device();
        }),
        move |frame, input| {
            let mut app = app_build.borrow_mut();
            app.build(frame, input);
            if let Some(chooser) = &app.chooser
                && chooser.done
                && chooser.result.is_some()
            {
                *result_clone.lock().unwrap() = chooser.result.clone();
            }
        },
        // Pure optics-ui chrome: no host canvas recording (Optics ADR-0127).
        None::<fn(optics_app::RecordHost)>,
    )?;

    let res = result_holder
        .lock()
        .unwrap()
        .take()
        .unwrap_or(FileChooserResponse::Cancelled);
    Ok(res)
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
            choices: vec![arca_engine::chooser::Choice {
                id: "read_only".into(),
                label: "Read only".into(),
                options: Vec::new(),
                selected: "false".into(),
            }],
            files: Vec::new(),
        };
        app.chooser = Some(ChooserState::new(req));
        let mut ui = optics_ui::Ui::headless().expect("headless ui");
        let input = optics_ui::Input::new((960.0, 640.0), 1.0 / 60.0);
        for _ in 0..3 {
            frame(&mut app, &mut ui, &input);
        }

        assert!(app.chooser.is_some());
        assert!(!app.chooser.as_ref().unwrap().done);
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
        assert!(!app.chooser.as_ref().unwrap().done);

        // Escape dismisses the overwrite modal without cancelling the chooser
        let mut esc = optics_ui::Input::new((960.0, 640.0), 1.0 / 60.0);
        esc.push_key(optics_ui::key::ESCAPE, true, false);
        frame(&mut app, &mut ui, &esc);

        assert_eq!(app.chooser.as_ref().unwrap().overwrite_confirm, None);
        assert!(!app.chooser.as_ref().unwrap().done);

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
        ctrl_a.push_key('a' as i32, true, false);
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
        ctrl_a.push_key('a' as i32, true, false);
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

        let cwd = app.state.cwd().to_string();
        app.miller_clicked(&cwd, "a.txt", Some(1));
        app.mods = optics_ui::mods::CTRL;
        app.miller_clicked(&cwd, "b.txt", Some(2));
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
        assert!(!app.chooser.as_ref().unwrap().done);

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
