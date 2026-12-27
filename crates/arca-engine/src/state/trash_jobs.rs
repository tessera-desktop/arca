//! Emptying a single trashed directory can involve millions of unlinks.
//! Keep enumeration, validation and recursive removal off the window thread.
use super::*;
use std::collections::HashSet;
use std::ffi::OsString;
use std::io;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) struct PendingPurge {
    pub(super) root: PathBuf,
    result: Receiver<PurgeResult>,
}

struct PurgeResult {
    all: bool,
    removed: HashSet<OsString>,
    result: io::Result<usize>,
}

fn run_purge(root: &Path, scope: trash::Purge<'_>, track_undo: bool) -> PurgeResult {
    let _span = crate::telemetry::span("io.purge_trash");
    let mut removed = HashSet::new();
    let result = scope.run(root, |id| {
        if track_undo {
            removed.insert(id.to_owned());
        }
    });
    PurgeResult {
        all: matches!(scope, trash::Purge::All),
        removed,
        result,
    }
}

impl AppState {
    fn configured_trash(&self) -> PathBuf {
        self.trash_root
            .clone()
            .unwrap_or_else(trash::home_trash_root)
    }

    /// A mounted volume's selected files and metadata belong to that
    /// volume, even if the home Trash contains the same ids.
    pub(super) fn listed_trash_root(&self) -> Option<&Path> {
        let cwd = Path::new(self.cwd());
        if cwd.file_name()? != "files" {
            return None;
        }
        let root = cwd.parent()?;
        let matches = match &self.trash_root {
            Some(configured) => root == configured,
            None => root == trash::home_trash_root() || trash::is_user_mount_trash(root),
        };
        matches.then_some(root)
    }

    pub(super) fn item_trash_root(&self) -> PathBuf {
        self.listed_trash_root()
            .map(Path::to_owned)
            .unwrap_or_else(|| self.configured_trash())
    }

    /// Only offer Empty Trash for the configured root. A bookmark that happens
    /// to end in Trash/files must never empty a different directory.
    #[must_use]
    pub fn is_trash_location(&self, path: &str) -> bool {
        let root = self.configured_trash();
        let path = Path::new(path);
        path == root || path == root.join("files")
    }

    #[must_use]
    pub fn is_purging_trash(&self) -> bool {
        self.pending_purge.is_some()
    }

    /// Begin clearing the configured Trash, regardless of the current tab.
    pub fn begin_empty_trash(&mut self) -> bool {
        self.begin_purge(self.configured_trash(), None)
    }

    /// Snapshot the selection at activation. Changing tabs while this runs
    /// cannot retarget the deletion.
    pub fn begin_purge_trash_ids(&mut self, ids: Vec<String>) -> bool {
        let Some(root) = self.listed_trash_root() else {
            return false;
        };
        !ids.is_empty() && self.begin_purge(root.to_owned(), Some(ids))
    }

    fn begin_purge(&mut self, root: PathBuf, ids: Option<Vec<String>>) -> bool {
        if self.is_purging_trash() {
            return false;
        }
        let worker_root = root.clone();
        let wake = self.fs_wake.clone();
        let (tx, rx) = mpsc::channel();
        let track_undo = self.undo_stack.can_undo();
        let status = if ids.is_some() {
            "Deleting from Trash…"
        } else {
            "Emptying Trash…"
        };
        let spawned = std::thread::Builder::new()
            .name("arca-trash".into())
            .spawn(move || {
                let scope = ids
                    .as_deref()
                    .map_or(trash::Purge::All, trash::Purge::Selected);
                let result = run_purge(&worker_root, scope, track_undo);
                if tx.send(result).is_ok()
                    && let Some(wake) = wake
                {
                    wake();
                }
            });
        if let Err(error) = spawned {
            self.set_status(format!("Cannot start Trash operation — {error}"));
            return false;
        }
        self.pending_purge = Some(PendingPurge { root, result: rx });
        self.set_status(status.into());
        true
    }

    pub(super) fn poll_purge(&mut self) -> bool {
        let Some(job) = &self.pending_purge else {
            return false;
        };
        let result = match job.result.try_recv() {
            Err(TryRecvError::Empty) => return false,
            result => result,
        };
        let root = self.pending_purge.take().unwrap().root;
        match result {
            Ok(done) => {
                self.finish_purge(&root, done);
            }
            Err(_) => {
                self.set_status("Trash worker stopped before completion".into());
                self.refresh_trash_tabs(&root);
            }
        }
        true
    }

    fn finish_purge(&mut self, root: &Path, done: PurgeResult) -> usize {
        self.undo_stack.forget_trashed(root, &done.removed);
        let count = match done.result {
            Ok(count) => {
                let unit = if count == 1 { "item" } else { "items" };
                let message = if done.all {
                    format!("Emptied Trash ({count} {unit} deleted)")
                } else {
                    format!("Permanently deleted {count} {unit}")
                };
                self.set_status(message);
                count
            }
            Err(error) => {
                self.set_status(format!("Trash cleanup incomplete — {error}"));
                0
            }
        };
        self.refresh_trash_tabs(root);
        count
    }

    fn refresh_trash_tabs(&mut self, root: &Path) {
        for index in 0..self.tabs.len() {
            if Path::new(&self.tabs[index].cwd).starts_with(root) {
                if index == self.active_tab {
                    self.refresh();
                } else {
                    self.reload_tab(index);
                }
            }
        }
    }

    /// Synchronous counterpart for embedders. The interactive window uses
    /// `begin_empty_trash` and drains completion with `poll_async_jobs`.
    pub fn empty_trash(&mut self) -> usize {
        if self.is_purging_trash() {
            return 0;
        }
        let root = self.configured_trash();
        self.finish_purge(
            &root,
            run_purge(&root, trash::Purge::All, self.undo_stack.can_undo()),
        )
    }

    pub fn purge_trash_ids(&mut self, ids: &[String]) -> usize {
        if self.is_purging_trash() || ids.is_empty() {
            return 0;
        }
        let root = self.item_trash_root();
        self.finish_purge(
            &root,
            run_purge(
                &root,
                trash::Purge::Selected(ids),
                self.undo_stack.can_undo(),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use test_support::fs::TestDir;

    fn fixture() -> (TestDir, AppState) {
        let dir = TestDir::new("trash-job");
        let root = dir.subdir("bin");
        let src = dir.subdir("src");
        dir.write("src/folder/nested/file.txt", b"data");
        dir.write("src/second", b"data");
        let mut state = AppState::with_config_and_trash_root(
            dir.join("cfg/arca.conf").to_string_lossy().into_owned(),
            Config::default(),
            src.to_str().unwrap(),
            Some(root),
        );
        state.watcher = None;
        state.select_all();
        state.trash_selected();
        assert!(state.undo_stack.can_undo());
        state.navigate(dir.join("bin/files").to_str().unwrap());
        assert_eq!(state.entries().len(), 2);
        (dir, state)
    }

    #[test]
    fn worker_wakes_the_host_and_duplicate_clicks_do_not_queue_another_purge() {
        let (dir, mut state) = fixture();
        let (tx, rx) = mpsc::channel();
        state.set_fs_event_listener(Some(Arc::new(move || {
            tx.send(std::thread::current().id()).unwrap();
        })));
        assert!(state.begin_empty_trash());
        assert!(state.is_purging_trash());
        assert!(!state.begin_empty_trash());
        assert!(!state.begin_purge_trash_ids(vec!["folder".into()]));
        state.new_tab(Some(dir.join("src").to_str().unwrap()));
        let tab = state.active_tab_id();
        let worker = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_ne!(worker, std::thread::current().id());
        assert!(state.poll_async_jobs());
        assert!(!state.poll_async_jobs());
        assert!(!state.is_purging_trash());
        assert_eq!(state.active_tab_id(), tab);
        assert_eq!(
            state.status.as_deref(),
            Some("Emptied Trash (2 items deleted)")
        );
        assert!(state.tabs[0].entries.is_empty());
        assert!(!state.undo_stack.can_undo());
        assert_eq!(std::fs::read_dir(dir.join("bin/info")).unwrap().count(), 0);
    }

    #[test]
    fn purge_selection_preserves_the_other_item_and_its_undo() {
        let (dir, mut state) = fixture();
        state.select_all();
        assert!(!state.begin_purge_trash_ids(vec![]));
        assert!(state.begin_purge_trash_ids(vec!["folder".into()]));
        assert!(test_support::poll::wait_until(|| state.poll_async_jobs()));
        assert!(state.trash_record("folder").is_none());
        assert!(state.trash_record("second").is_some());
        assert_eq!(state.selected_entry_names(), ["second"]);
        state.undo();
        assert!(dir.join("src/second").is_file());
        assert!(!dir.join("src/folder").exists());
    }

    #[test]
    fn a_missing_record_reports_partial_failure_and_retains_only_valid_undo_targets() {
        let (dir, mut state) = fixture();
        std::fs::remove_file(dir.join("bin/info/second.trashinfo")).unwrap();
        assert!(state.begin_empty_trash());
        assert!(test_support::poll::wait_until(|| state.poll_async_jobs()));
        assert!(
            state
                .status
                .as_deref()
                .unwrap()
                .contains("1 deleted, 1 failed")
        );
        assert_eq!(state.entries().len(), 1);
        assert!(dir.join("bin/files/second").is_file());
        assert!(!dir.join("bin/files/folder").exists());
        assert!(state.undo_stack.can_undo());
        // Reuse the purged name. Undo must not touch the new occupant.
        dir.write("bin/files/folder", b"new");
        state.undo();
        assert_eq!(std::fs::read(dir.join("bin/files/folder")).unwrap(), b"new");
    }

    #[test]
    fn selected_ids_on_a_volume_stay_on_that_volume() {
        use std::os::unix::fs::MetadataExt;
        let dir = TestDir::new("mount-trash");
        let root = dir.subdir(format!(".Trash-{}", dir.metadata().unwrap().uid()));
        let victim = dir.write("local", b"data");
        trash::trash_paths(&[victim], Some(&root)).unwrap();
        let mut state = AppState::with_config(
            dir.join("cfg/arca.conf").to_string_lossy().into_owned(),
            Config::default(),
            root.join("files").to_str().unwrap(),
        );
        assert_eq!(state.listed_trash_root(), Some(root.as_path()));
        assert!(state.trash_record("local").is_some());
        assert!(state.begin_purge_trash_ids(vec!["local".into()]));
        assert!(test_support::poll::wait_until(|| state.poll_async_jobs()));
        assert!(!root.join("files/local").exists());
        assert!(!root.join("info/local.trashinfo").exists());
    }

    #[test]
    fn unrelated_bookmarks_cannot_target_the_configured_trash() {
        let (dir, mut state) = fixture();
        let other = dir.subdir("unrelated/Trash/files");
        assert!(!state.is_trash_location(other.to_str().unwrap()));
        state.navigate(other.to_str().unwrap());
        assert!(!state.begin_purge_trash_ids(vec!["folder".into()]));
        assert!(dir.join("bin/files/folder").is_dir());
    }
}
