//! Route keyboard input before building the focused Optics widgets.
use super::*;

impl UiApp {
    fn text_editing(&self) -> bool {
        self.location_focused
            || self.filter_focused
            || self.rename_focused
            || self.renaming.is_some()
            || self.chooser.as_ref().is_some_and(|c| c.save_name_focused)
    }

    pub(crate) fn copy_files(&mut self, frame: &mut Frame, action: arca_engine::TransferAction) {
        self.pending_paste = None;
        self.state.yank_selected(action);
        if let Some(payload) = self.state.clipboard_payload() {
            frame.copy(&payload);
        }
    }

    pub(crate) fn paste_files(&mut self, frame: &mut Frame) {
        self.pending_paste = None;
        if let Some(text) = frame.take_paste() {
            self.state.paste_text(&text);
        } else if self.state.clipboard.is_some() {
            self.state.paste();
        } else {
            self.pending_paste = Some((self.state.active_tab_id(), self.state.cwd().to_owned()));
            frame.request_paste();
        }
    }

    pub(super) fn handle_keys(&mut self, frame: &mut Frame, input: &Input) {
        let mods = input.mods();
        let shortcut_mod = frame.key_convention().shortcut_mod();
        let text_editing = self.text_editing();
        if let Some((tab, cwd)) = &self.pending_paste {
            // A file paste belongs to the listing that requested it. Never
            // consume a reply meant for a newly focused text widget.
            if text_editing
                || self.preview.modal()
                || *tab != self.state.active_tab_id()
                || cwd != self.state.cwd()
            {
                self.pending_paste = None;
            } else if let Some(text) = frame.take_paste() {
                self.pending_paste = None;
                self.state.paste_text(&text);
            }
        }

        for ev in input.pressed_keys() {
            let key = ev.key;
            if self.preview.modal() && crate::preview::handle_info_key(frame, input, ev) {
                continue;
            }

            if key == optics_ui::key::ESCAPE {
                if let Some(selection) = self.marquee.take() {
                    selection.cancel(self);
                    frame.consume_key(key);
                    continue;
                }
                // Dismissal order is innermost-first, and every layer that
                // handles Escape consumes the key so optics-ui's transient pass
                // (which runs after the build) cannot dismiss a *different*
                // overlay in the same keystroke.
                if self.sidebar.drawer {
                    frame.consume_key(key);
                    self.sidebar.drawer = false;
                    continue;
                }
                if self
                    .chooser
                    .as_ref()
                    .is_some_and(|c| c.overwrite_confirm.is_some())
                {
                    frame.consume_key(key);
                    if let Some(c) = &mut self.chooser {
                        c.overwrite_confirm = None;
                    }
                    continue;
                }
                if frame.has_open_overlay() && !self.preview.modal() {
                    continue;
                }
                if self.renaming.is_some() {
                    frame.consume_key(optics_ui::key::ESCAPE);
                    self.renaming = None;
                    crate::clear_focus(frame);
                    continue;
                }
                if self.location_focused {
                    frame.consume_key(optics_ui::key::ESCAPE);
                    self.cancel_location_request();
                    if let Some(comp) = self.location_completion.take() {
                        self.location.set(&comp.original_input);
                        frame.textedit_set_caret("location", comp.original_input.len() as u32);
                        self.state.set_status(String::new());
                    } else {
                        self.location.set(self.state.cwd());
                        crate::clear_focus(frame);
                        self.location_focused = false;
                        self.location_focused_now = false;
                    }
                    continue;
                }
                if self.filter_focused {
                    frame.consume_key(optics_ui::key::ESCAPE);
                    crate::clear_focus(frame);
                    self.filter_focused = false;
                    self.filter_focused_now = false;
                    continue;
                }
                // Dismiss the preview card or stop inline playback first.
                if self.preview.target_open || self.preview.audio_active() {
                    frame.consume_key(optics_ui::key::ESCAPE);
                    self.preview.close();
                    continue;
                }
                if self.state.navigation_target().is_some() {
                    frame.consume_key(key);
                    self.state.cancel_navigation();
                    continue;
                }
                // A long transfer is cancellable; cancellation outranks any
                // remaining dismissal layer because it is the only way to
                // stop disk work the user started.
                if self.state.is_transferring() {
                    frame.consume_key(optics_ui::key::ESCAPE);
                    self.state.cancel_transfer();
                    continue;
                }
                if let Some(chooser) = &mut self.chooser {
                    frame.consume_key(key);
                    chooser.cancel();
                    optics_app::Application::quit();
                    continue;
                }
                if !text_editing && self.state.view_mode == ViewMode::Miller {
                    frame.consume_key(key);
                    self.last_click = None;
                    self.state.clear_selection();
                    continue;
                }
            }

            let modal = self.preview.modal();
            if !modal && frame.has_open_overlay() {
                continue;
            }
            if self.preview.target_open
                && (modal || (!text_editing && !self.sidebar.drawer && mods == 0))
            {
                if key == optics_ui::key::char(' ') {
                    frame.consume_key(key);
                    if !ev.repeat {
                        self.preview.close();
                    }
                    continue;
                }
                // A compositor may leave the browser focused on opening Quick Look.
                if let Some(step) = crate::preview::navigation_step(key) {
                    frame.consume_key(key);
                    self.keyboard_navigation = true;
                    self.reveal_selection = true;
                    self.state.move_selection_ext(step, false);
                    continue;
                }
                if modal {
                    continue;
                }
            }
            if self.sidebar.drawer
                || (self
                    .chooser
                    .as_ref()
                    .is_some_and(|c| c.overwrite_confirm.is_some()))
            {
                continue;
            }
            if (self.location_focused || self.filter_focused)
                && mods & shortcut_mod != 0
                && (key == optics_ui::key::char('l') || key == optics_ui::key::char('f'))
            {
                frame.consume_key(key);
                crate::clear_focus(frame);
                if key == optics_ui::key::char('l') {
                    self.focus_location();
                } else {
                    self.focus_filter();
                }
                self.location_focused = false;
                self.filter_focused = false;
                continue;
            }
            if text_editing {
                if key == optics_ui::key::RETURN {
                    frame.consume_key(optics_ui::key::RETURN);
                    if self.location_focused {
                        self.submit_location(frame);
                    } else if self.filter_focused {
                        self.filter_focused = false;
                        crate::clear_focus(frame);
                    } else if self.rename_focused {
                        self.commit_rename(frame);
                    } else if self.chooser.as_ref().is_some_and(|c| c.save_name_focused) {
                        chooser::trigger_accept(self);
                    }
                } else if key == optics_ui::key::TAB && self.location_focused {
                    frame.consume_key(optics_ui::key::TAB);
                }
                continue;
            }

            // Optics handles these keys on a keyboard-focused divider.
            if self.column_widths.split_focused
                && self.state.view_mode == ViewMode::Miller
                && mods == 0
                && matches!(
                    key,
                    optics_ui::key::LEFT
                        | optics_ui::key::RIGHT
                        | optics_ui::key::HOME
                        | optics_ui::key::END
                )
            {
                continue;
            }
            let shortcut = mods & shortcut_mod != 0;
            let ctrl = mods & optics_ui::mods::CTRL != 0;
            let alt = mods & optics_ui::mods::ALT != 0;
            let shift = mods & optics_ui::mods::SHIFT != 0;
            let extend_selection = shift && self.allows_multi_selection();
            if matches!(
                key,
                optics_ui::key::UP
                    | optics_ui::key::DOWN
                    | optics_ui::key::LEFT
                    | optics_ui::key::RIGHT
            ) {
                self.keyboard_navigation = true;
                self.reveal_selection = true;
            }

            const KEY_SPACE: i32 = optics_ui::key::char(' ');
            const KEY_R: i32 = optics_ui::key::char('r');
            const KEY_H: i32 = optics_ui::key::char('h');
            const KEY_L: i32 = optics_ui::key::char('l');
            const KEY_F: i32 = optics_ui::key::char('f');
            const KEY_T: i32 = optics_ui::key::char('t');
            const KEY_W: i32 = optics_ui::key::char('w');
            const KEY_Z: i32 = optics_ui::key::char('z');
            const KEY_Y: i32 = optics_ui::key::char('y');
            const KEY_A: i32 = optics_ui::key::char('a');
            const KEY_N: i32 = optics_ui::key::char('n');
            const KEY_E: i32 = optics_ui::key::char('e');
            const KEY_C: i32 = optics_ui::key::char('c');
            const KEY_X: i32 = optics_ui::key::char('x');
            const KEY_V: i32 = optics_ui::key::char('v');
            const KEY_Q: i32 = optics_ui::key::char('q');
            const KEY_1: i32 = optics_ui::key::char('1');
            const KEY_9: i32 = optics_ui::key::char('9');

            match key {
                optics_ui::key::TAB if ctrl && self.chooser.is_none() => {
                    frame.consume_key(optics_ui::key::TAB);
                    self.state.cycle_tab(shift);
                    self.sync_active_tab();
                }
                optics_ui::key::LEFT if alt => self.go_back(),
                optics_ui::key::RIGHT if alt => self.go_forward(),
                optics_ui::key::UP if alt => self.go_up(),
                optics_ui::key::BACKSPACE if !shortcut && !alt => self.go_up(),
                KEY_L if shortcut && !shift => self.focus_location(),
                KEY_T if shortcut && !shift && self.chooser.is_none() => self.new_tab(),
                KEY_W if shortcut && !shift && self.chooser.is_none() => self.close_active_tab(),
                KEY_Q if shortcut && !shift => self.close_requested = true,
                k if shortcut
                    && !shift
                    && self.chooser.is_none()
                    && (KEY_1..=KEY_9).contains(&k) =>
                {
                    self.switch_tab((k - KEY_1) as usize)
                }
                // The displayed path already changed, but the previous
                // selection still belongs to the last successful listing.
                _ if self.state.navigation_target().is_some() => {
                    frame.consume_key(key);
                    continue;
                }
                optics_ui::key::HOME | optics_ui::key::END if !shortcut && !alt => {
                    frame.consume_key(key);
                    self.keyboard_navigation = true;
                    self.reveal_selection = true;
                    self.last_click = None;
                    let count = if self.state.has_active_filter() {
                        self.state.visible().len()
                    } else {
                        self.state.entries().len()
                    };
                    if count > 0 {
                        let row = if key == optics_ui::key::HOME {
                            0
                        } else {
                            count - 1
                        };
                        if extend_selection {
                            self.state.select_range_visible(row);
                        } else {
                            self.state.select_visible(row);
                        }
                    }
                }
                optics_ui::key::LEFT
                    if !shortcut && !alt && self.state.view_mode == ViewMode::Grid =>
                {
                    self.state.move_selection_ext(-1, extend_selection)
                }
                optics_ui::key::RIGHT
                    if !shortcut && !alt && self.state.view_mode == ViewMode::Grid =>
                {
                    self.state.move_selection_ext(1, extend_selection)
                }
                optics_ui::key::LEFT
                    if !shortcut && !alt && self.state.view_mode == ViewMode::Miller =>
                {
                    self.go_up()
                }
                optics_ui::key::RIGHT
                    if !shortcut && !alt && self.state.view_mode == ViewMode::Miller =>
                {
                    self.preview.close();
                    if self.chooser.is_some() {
                        // In chooser mode, Right descends into a directory but
                        // never launches an external application for a file.
                        if let Some(name) = self
                            .state
                            .selected_entry()
                            .filter(|e| e.navigable)
                            .map(|e| e.name.clone())
                        {
                            self.open_child(&name);
                        }
                    } else {
                        self.open_selected();
                    }
                }
                optics_ui::key::UP if !shortcut && !alt => {
                    let step = if self.state.view_mode == ViewMode::Grid {
                        self.grid_columns() as i64
                    } else {
                        1
                    };
                    self.state.move_selection_ext(-step, extend_selection);
                }
                optics_ui::key::DOWN if !shortcut && !alt => {
                    let step = if self.state.view_mode == ViewMode::Grid {
                        if self.state.selected().is_none() {
                            1
                        } else {
                            self.grid_columns() as i64
                        }
                    } else {
                        1
                    };
                    self.state.move_selection_ext(step, extend_selection);
                }
                optics_ui::key::RETURN if !shortcut && !alt => {
                    if self.chooser.is_some() {
                        chooser::trigger_accept(self);
                    } else {
                        self.preview.close();
                        self.open_selected();
                    }
                }
                optics_ui::key::DELETE if shift && !shortcut && !alt => {
                    self.preview.close();
                    if self.state.is_showing_trash() {
                        self.state
                            .begin_purge_trash_ids(self.state.selected_entry_names());
                    } else {
                        self.state.delete_selected_permanently();
                    }
                }
                optics_ui::key::DELETE if !shortcut && !alt => {
                    self.preview.close();
                    self.state.trash_selected();
                }
                optics_ui::key::F2 if !shortcut && !alt => {
                    if let Some(name) = self.state.selected_entry().map(|entry| entry.name.clone())
                    {
                        self.begin_rename(name);
                    }
                }
                optics_ui::key::F3 if !shortcut && !alt => self.focus_filter(),
                optics_ui::key::F5 if !alt => self.state.refresh(),
                optics_ui::key::F11 if !shortcut && !alt => {
                    self.fullscreen = !self.fullscreen;
                    if self.fullscreen {
                        optics_window::window_fullscreen();
                    } else {
                        optics_window::window_windowed();
                    }
                }
                KEY_SPACE if !shortcut && !alt => {
                    // Optics also maps Space to a click on a focused row.
                    // Letting it through here can complete a double-click.
                    frame.consume_key(key);
                    if !ev.repeat {
                        self.toggle_preview();
                    }
                }
                KEY_R if shortcut && !shift => self.state.refresh(),
                KEY_H if shortcut && !shift => self.state.toggle_hidden(),
                KEY_F if shortcut && !shift => self.focus_filter(),
                KEY_Z if shortcut && !shift => self.state.undo(),
                KEY_Z if shortcut && shift => self.state.redo(),
                KEY_Y if shortcut && !shift => self.state.redo(),
                KEY_A if shortcut && !shift && self.allows_multi_selection() => {
                    self.state.select_all()
                }
                KEY_N if shortcut && shift => {
                    if let Some(name) = self.state.create_folder() {
                        self.begin_rename(name);
                    }
                }
                KEY_E if shortcut && !shift => {
                    if let Some(name) = self.state.selected_entry().map(|entry| entry.name.clone())
                    {
                        self.begin_rename(name);
                    }
                }
                KEY_C if shortcut && !shift => {
                    self.copy_files(frame, arca_engine::TransferAction::Copy)
                }
                KEY_X if shortcut && !shift => {
                    self.copy_files(frame, arca_engine::TransferAction::Move)
                }
                KEY_V if shortcut && !shift => self.paste_files(frame),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::{fixture, open_preview, press, settle};
    use optics_ui::{Ui, key, mods};

    #[test]
    fn shortcut_switches_editors_and_enter_navigates_once() {
        let (dir, mut app) = fixture();
        let mut ui = Ui::headless().unwrap();
        settle(&mut app, &mut ui);
        press(&mut app, &mut ui, key::char('f'), mods::CTRL);
        settle(&mut app, &mut ui);
        assert!(app.filter_focused);
        press(&mut app, &mut ui, key::char('l'), mods::CTRL);
        settle(&mut app, &mut ui);
        assert!(app.location_focused && !app.filter_focused);
        app.location.set(dir.join("sub").to_str().unwrap());
        press(&mut app, &mut ui, key::RETURN, 0);
        assert_eq!(std::path::Path::new(app.state.cwd()), dir.join("sub"));
        assert!(!app.location_focused);
        app.go_back();
        assert_eq!(app.state.cwd(), dir.str());
    }

    #[test]
    fn modal_preview_owns_destructive_keys() {
        let (dir, mut app) = fixture();
        let mut ui = Ui::headless().unwrap();
        open_preview(&mut app, &mut ui);
        press(&mut app, &mut ui, key::F2, 0);
        assert!(app.renaming.is_none());
        press(&mut app, &mut ui, key::DELETE, 0);
        assert!(dir.join("a.txt").exists());
        press(&mut app, &mut ui, key::ESCAPE, 0);
        assert!(!app.preview.target_open);
    }

    #[test]
    fn invalid_async_path_keeps_the_editor_and_the_original_folder() {
        let (dir, mut app) = fixture();
        app.set_async_navigation(true);
        let mut ui = Ui::headless().unwrap();
        settle(&mut app, &mut ui);
        press(&mut app, &mut ui, key::char('l'), mods::CTRL);
        settle(&mut app, &mut ui);
        app.location.set("missing-folder");
        press(&mut app, &mut ui, key::RETURN, 0);
        for _ in 0..120 {
            settle(&mut app, &mut ui);
            if !app.state.is_navigating() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(app.state.cwd(), dir.str());
        assert_eq!(app.location.as_str(), "missing-folder");
        assert!(app.location_focused && app.location_error.is_some());
        press(&mut app, &mut ui, key::ESCAPE, 0);
        assert!(!app.location_focused && app.location_error.is_none());
    }
}
