//! FreeDesktop.org (XDG) Trash Specification v1.0 implementation.
//!
//! Supports:
//! - Home trash (`$XDG_DATA_HOME/Trash`)
//! - Per-mount / top-level trash (`$topdir/.Trash-$UID`) avoiding cross-device copies
//! - RFC-compliant `.trashinfo` metadata generation and parsing
//! - Trash enumeration, item restoration, single-item deletion, and trash emptying.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirEntryExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::base::{data_home, home_dir};

/// Information about an item in the trash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashItem {
    pub id: String,
    pub original_name: String,
    pub original_path: PathBuf,
    pub deletion_date: String,
    pub file_path: PathBuf,
    pub info_path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
}

/// The home trash root (`$XDG_DATA_HOME/Trash`).
#[must_use]
pub fn home_trash_root() -> PathBuf {
    data_home().join("Trash")
}

/// Compatibility alias for home trash root.
#[must_use]
pub fn trash_root() -> PathBuf {
    home_trash_root()
}

/// The directory a "Trash" bookmark should open.
///
/// `…/Trash/files`, not `…/Trash`: the root only holds the `files/` and
/// `info/` bookkeeping directories, so opening it presents nothing the user
/// can restore or delete.
#[must_use]
pub fn home_trash_files_dir() -> PathBuf {
    home_trash_root().join("files")
}

/// Whether `path` is a Trash `files/` directory — the home trash or a
/// per-mount `.Trash-<uid>` — i.e. a listing made entirely of trashed items.
#[must_use]
pub fn is_trash_files_dir(path: &Path) -> bool {
    if path.file_name().is_none_or(|name| name != "files") {
        return false;
    }
    let Some(root) = path.parent() else {
        return false;
    };
    let root_name = root
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    root_name == "Trash" || root_name.starts_with(".Trash-")
}

/// The per-user top-level Trash name used by `trash_root_for`.
pub fn is_user_mount_trash(root: &Path) -> bool {
    root.file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|s| s == format!(".Trash-{}", getuid()))
}

/// Determine the appropriate trash directory for `path` according to XDG Trash Spec v1.0.
#[must_use]
pub fn trash_root_for(path: &Path) -> PathBuf {
    let Ok(target_meta) = fs::metadata(path) else {
        return home_trash_root();
    };
    let target_dev = target_meta.dev();

    let home_trash = home_trash_root();
    let home_dev = fs::metadata(home_dir()).map(|m| m.dev()).unwrap_or(0);

    if target_dev == home_dev {
        return home_trash;
    }

    let mut topdir = path.to_path_buf();
    while let Some(parent) = topdir.parent() {
        if let Ok(m) = fs::metadata(parent) {
            if m.dev() != target_dev {
                break;
            }
            topdir = parent.to_path_buf();
        } else {
            break;
        }
    }

    let uid = getuid();
    let user_trash = topdir.join(format!(".Trash-{uid}"));
    if user_trash.exists() || fs::create_dir_all(&user_trash).is_ok() {
        return user_trash;
    }

    home_trash
}

unsafe extern "C" {
    /// POSIX `getuid(2)`: always succeeds, is thread-safe, and has no
    /// preconditions, so it is declared `safe`.
    safe fn getuid() -> u32;
}

/// Move every path into the appropriate trash and return the recorded TrashItems.
pub fn trash_paths_record<P: AsRef<Path>>(
    paths: &[P],
    custom_root: Option<&Path>,
) -> io::Result<Vec<TrashItem>> {
    let mut trashed = Vec::new();

    for p in paths {
        let path = p.as_ref();
        let root = custom_root
            .map(Path::to_path_buf)
            .unwrap_or_else(|| trash_root_for(path));

        let files_dir = root.join("files");
        let info_dir = root.join("info");
        fs::create_dir_all(&files_dir)?;
        fs::create_dir_all(&info_dir)?;

        let is_dir = path.is_dir();
        let size = if is_dir {
            0
        } else {
            fs::metadata(path).map(|m| m.len()).unwrap_or(0)
        };

        let filename = path
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no filename"))?
            .to_string_lossy()
            .into_owned();

        let unique = unique_trash_name(&files_dir, &filename);
        let target = files_dir.join(&unique);
        let info_file = info_dir.join(format!("{unique}.trashinfo"));

        // The spec records the path *as the user deleted it*: resolve the
        // parent directory to an absolute path, but never follow the final
        // component, or a trashed symlink would be restored into the
        // directory of its target.
        let absolute = absolutize(path);
        let deletion_date = local_deletion_date_now();
        let info_content = format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            percent_encode(&absolute.to_string_lossy()),
            deletion_date
        );

        fs::write(&info_file, info_content)?;

        match fs::rename(path, &target) {
            Ok(()) => {}
            Err(_) => {
                if is_dir {
                    copy_dir_recursive(path, &target)?;
                    fs::remove_dir_all(path)?;
                } else {
                    fs::copy(path, &target)?;
                    fs::remove_file(path)?;
                }
            }
        }

        trashed.push(TrashItem {
            id: unique,
            original_name: filename,
            original_path: absolute,
            deletion_date,
            file_path: target,
            info_path: info_file,
            is_dir,
            size,
        });
    }

    Ok(trashed)
}

/// Move every path into the appropriate trash.
pub fn trash_paths<P: AsRef<Path>>(paths: &[P], custom_root: Option<&Path>) -> io::Result<usize> {
    trash_paths_record(paths, custom_root).map(|items| items.len())
}

/// List all items currently in the user's home trash.
pub fn list_trash() -> io::Result<Vec<TrashItem>> {
    list_trash_in_root(&home_trash_root())
}

/// List items in a specific trash root.
pub fn list_trash_in_root(root: &Path) -> io::Result<Vec<TrashItem>> {
    let info_dir = root.join("info");
    let files_dir = root.join("files");
    let mut items = Vec::new();

    let Ok(entries) = fs::read_dir(info_dir) else {
        return Ok(items);
    };

    for entry in entries.flatten() {
        let info_path = entry.path();
        if !info_path.extension().is_some_and(|ext| ext == "trashinfo") {
            continue;
        }

        let Some(stem) = info_path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if matches!(stem, "." | "..") || !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let file_path = files_dir.join(stem);
        let Ok(meta) = fs::symlink_metadata(&file_path) else {
            continue;
        };

        if let Ok(content) = fs::read_to_string(&info_path)
            && let Some((orig_path, date)) = parse_trashinfo(&content)
        {
            let orig_path = if orig_path.is_absolute() {
                orig_path
            } else if let Some(parent) = root.parent() {
                parent.join(orig_path)
            } else {
                continue;
            };
            let is_dir = meta.is_dir();
            let size = meta.len();
            let original_name = orig_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| stem.to_string());

            items.push(TrashItem {
                id: stem.to_string(),
                original_name,
                original_path: orig_path,
                deletion_date: date,
                file_path,
                info_path,
                is_dir,
                size,
            });
        }
    }

    items.sort_by(|a, b| b.deletion_date.cmp(&a.deletion_date));
    Ok(items)
}

/// Restore a trashed item back to its original location.
pub fn restore_trash_item(item: &TrashItem) -> io::Result<PathBuf> {
    if let Some(parent) = item.original_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let dest = if !item.original_path.exists() {
        item.original_path.clone()
    } else {
        let parent = item.original_path.parent().unwrap_or(Path::new("/"));
        unique_destination(parent, &item.original_name)
    };

    match fs::rename(&item.file_path, &dest) {
        Ok(()) => {}
        Err(_) => {
            if item.is_dir {
                copy_dir_recursive(&item.file_path, &dest)?;
                fs::remove_dir_all(&item.file_path)?;
            } else {
                fs::copy(&item.file_path, &dest)?;
                fs::remove_file(&item.file_path)?;
            }
        }
    }

    let _ = fs::remove_file(&item.info_path);
    Ok(dest)
}

/// Permanently delete a single item from the trash.
pub fn purge_trash_item(item: &TrashItem) -> io::Result<()> {
    if fs::symlink_metadata(&item.file_path)?.is_dir() {
        fs::remove_dir_all(&item.file_path)?;
    } else {
        fs::remove_file(&item.file_path)?;
    }
    fs::remove_file(&item.info_path)
}

/// Empty the entire home trash.
pub fn empty_trash() -> io::Result<usize> {
    empty_trash_in_root(&home_trash_root())
}

/// Remove all valid payload/metadata pairs in this home trash. Continue on
/// individual errors and report the number of successful and failed pairs.
pub fn empty_trash_in_root(root: &Path) -> io::Result<usize> {
    Purge::All.run(root, |_| {})
}

/// Only exact file names from the listing can match. An empty selection is
/// always a no-op, including when the trash directory is unavailable.
pub fn purge_trash_ids_in_root(root: &Path, ids: &[String]) -> io::Result<usize> {
    Purge::Selected(ids).run(root, |_| {})
}

/// The selection is explicit so an empty selection never means "all".
pub enum Purge<'a> {
    All,
    Selected(&'a [String]),
}

impl Purge<'_> {
    /// Report each removed payload, even if a later deletion fails. Callers
    /// can then retire only the Undo records that no longer have a file.
    pub fn run(&self, root: &Path, removed: impl FnMut(&OsStr)) -> io::Result<usize> {
        let selected = match self {
            Self::All => None,
            Self::Selected([]) => return Ok(0),
            Self::Selected(ids) => Some(ids.iter().map(OsStr::new).collect()),
        };
        purge_in_root(root, selected.as_ref(), removed)
    }
}

// Pin directories and metadata by Linux file descriptor. O_PATH opens even
// FIFOs and devices without invoking their drivers. With O_NOFOLLOW a link
// yields a handle to the link itself, so the type check rejects it.
fn pin(path: &Path) -> io::Result<fs::File> {
    const O_PATH: i32 = if cfg!(any(target_arch = "sparc", target_arch = "sparc64")) {
        0x1000000
    } else {
        0x200000
    };
    const O_NOFOLLOW: i32 = if cfg!(any(
        target_arch = "arm",
        target_arch = "aarch64",
        target_arch = "powerpc",
        target_arch = "powerpc64",
        target_arch = "m68k"
    )) {
        0x8000
    } else {
        0x20000
    };
    fs::File::options()
        .read(true)
        .custom_flags(O_PATH | O_NOFOLLOW)
        .open(path)
}

fn pin_directory(path: &Path) -> io::Result<fs::File> {
    let directory = pin(path)?;
    if !directory.metadata()?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected a real Trash directory",
        ));
    }
    Ok(directory)
}

fn fd_path(file: &fs::File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

fn purge_in_root(
    root: &Path,
    selected: Option<&HashSet<&OsStr>>,
    mut removed: impl FnMut(&OsStr),
) -> io::Result<usize> {
    // XDG_DATA_HOME itself may be reached through symlinks. Pin Trash
    // and the directories below it, leaving the user's base path alone.
    let root = match pin_directory(root) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        result => result?,
    };
    // A missing /proc mount must not be mistaken for an empty bin.
    fs::metadata(fd_path(&root))?;
    let files = match pin_directory(&fd_path(&root).join("files")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        result => result?,
    };
    let info = pin_directory(&fd_path(&root).join("info"));
    let mut deleted = 0;
    let mut failed = 0;
    let mut first = None;
    // Enumerate payloads. Never derive a deletion path from an untrusted
    // .trashinfo stem (which may be "." or "..") or the record's Path field.
    for entry in fs::read_dir(fd_path(&files))? {
        let result = entry.and_then(|entry| {
            let name = entry.file_name();
            if selected.is_some_and(|ids| !ids.contains(name.as_os_str())) {
                return Ok(false);
            }
            let result = match &info {
                Ok(info) => purge_pair(&entry, info, || removed(&name)),
                Err(e) => Err(io::Error::new(
                    e.kind(),
                    format!("cannot access .trashinfo directory: {e}"),
                )),
            };
            result
                .map(|()| true)
                .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", name.to_string_lossy())))
        });
        match result {
            Ok(true) => deleted += 1,
            Ok(false) => {}
            Err(error) => {
                failed += 1;
                first.get_or_insert(error);
            }
        }
    }
    if let Some(error) = first {
        return Err(io::Error::new(
            error.kind(),
            format!("{deleted} deleted, {failed} failed — {error}"),
        ));
    }
    Ok(deleted)
}

fn purge_pair(entry: &fs::DirEntry, info: &fs::File, removed: impl FnOnce()) -> io::Result<()> {
    let mut name = entry.file_name();
    name.push(".trashinfo");
    let record = fd_path(info).join(name);
    let handle = pin(&record)
        .map_err(|e| io::Error::new(e.kind(), format!("cannot open .trashinfo: {e}")))?;
    let meta = handle.metadata()?;
    const MAX_RECORD: u64 = 64 * 1024;
    let mut contents = String::new();
    if !meta.is_file()
        || meta.len() > MAX_RECORD
        || fs::File::open(fd_path(&handle))?
            .take(MAX_RECORD + 1)
            .read_to_string(&mut contents)?
            > MAX_RECORD as usize
        || !valid_record(&contents)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid .trashinfo",
        ));
    }
    let payload = entry.path();
    let current = fs::symlink_metadata(&payload)?;
    if current.ino() != entry.ino() {
        return Err(io::Error::other("Trash item changed during deletion"));
    }
    if current.is_dir() {
        fs::remove_dir_all(payload)?;
    } else {
        // Includes dangling links. The target is never opened.
        fs::remove_file(payload)?;
    }
    removed();
    // A new item could reuse this name once its payload has disappeared.
    let latest = fs::symlink_metadata(&record).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("payload deleted but cannot verify .trashinfo: {e}"),
        )
    })?;
    if latest.ino() != meta.ino() || latest.dev() != meta.dev() {
        return Err(io::Error::other("payload deleted but .trashinfo changed"));
    }
    fs::remove_file(record).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("payload deleted but cannot remove .trashinfo: {e}"),
        )
    })
}

fn valid_record(content: &str) -> bool {
    parse_trashinfo(content).is_some_and(|(_, date)| valid_date(&date))
}

fn valid_date(date: &str) -> bool {
    if date.len() != 19
        || !date.bytes().zip(b"0000-00-00T00:00:00").all(|(b, &mask)| {
            if mask == b'0' {
                b.is_ascii_digit()
            } else {
                b == mask
            }
        })
    {
        return false;
    }
    let year = date[..4].parse::<u32>().unwrap_or(0);
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match &date[5..7] {
        "02" => {
            if leap {
                "29"
            } else {
                "28"
            }
        }
        "04" | "06" | "09" | "11" => "30",
        _ => "31",
    };
    ("01"..="12").contains(&&date[5..7])
        && ("01"..=days).contains(&&date[8..10])
        && &date[11..13] <= "23"
        && &date[14..16] <= "59"
        && &date[17..19] <= "59"
}

fn parse_trashinfo(content: &str) -> Option<(PathBuf, String)> {
    let mut path = None;
    let mut date = None;

    let mut lines = content.lines();
    if lines.next() != Some("[Trash Info]") {
        return None;
    }
    // The Trash spec uses the first occurrence of each key and ignores
    // all other lines. A relative path is rooted beside the Trash directory.
    for line in lines {
        if path.is_none()
            && let Some(encoded) = line.strip_prefix("Path=")
        {
            let decoded = percent_decode(encoded)?;
            let original = PathBuf::from(decoded);
            if original.file_name().is_none()
                || original.as_os_str().as_encoded_bytes().contains(&0)
                || original
                    .components()
                    .any(|c| c == std::path::Component::ParentDir)
            {
                return None;
            }
            path = Some(original);
        } else if date.is_none()
            && let Some(d) = line.strip_prefix("DeletionDate=")
        {
            date = Some(d.to_owned());
        }
    }
    Some((path?, date?))
}

fn unique_trash_name(files_dir: &Path, name: &str) -> String {
    if !files_dir.join(name).exists() {
        return name.to_string();
    }
    for n in 1.. {
        let candidate = format!("{name}.{n}");
        if !files_dir.join(&candidate).exists() {
            return candidate;
        }
    }
    unreachable!()
}

fn unique_destination(dst_dir: &Path, name: &str) -> PathBuf {
    let first = dst_dir.join(name);
    if !first.exists() {
        return first;
    }
    for n in 1.. {
        let candidate = if n == 1 {
            format!("{name} (restored)")
        } else {
            format!("{name} (restored {n})")
        };
        let path = dst_dir.join(candidate);
        if !path.exists() {
            return path;
        }
    }
    unreachable!()
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(b as char);
            }
            _ => {
                use std::fmt::Write;
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

fn percent_decode(s: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let chars = s.as_bytes();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == b'%' {
            let digits = chars.get(i + 1..i + 3)?;
            let byte = u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?;
            bytes.push(byte);
            i += 3;
            continue;
        }
        bytes.push(chars[i]);
        i += 1;
    }
    String::from_utf8(bytes).ok()
}

/// Absolute form of `path` for `.trashinfo` metadata.
///
/// Only the *parent* directory is canonicalized: that resolves `..` segments
/// and symlinked directory components while leaving the final component
/// untouched. Canonicalizing the whole path would follow a trailing symlink
/// and record the target's location, so restoring the item would put it back
/// in the wrong directory and lose the link identity.
fn absolutize(path: &Path) -> PathBuf {
    let file_name = match path.file_name() {
        Some(name) => name,
        None => return fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
    };
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        // A bare relative name: anchor it at the process working directory.
        _ => return fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
    };
    let parent = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
    parent.join(file_name)
}

fn local_deletion_date_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        y,
        m,
        d,
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if ft.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn scratch_trash(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "arca-xdg-trash-{test}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("info")).unwrap();
        fs::create_dir(dir.join("files")).unwrap();
        dir
    }

    const RECORD: &str = "[Trash Info]\nPath=/original/item\nDeletionDate=2024-02-29T01:02:03\n";

    #[test]
    fn empty_removes_pairs_including_directories_and_dangling_links() {
        let root = scratch_trash("pairs");
        let outside = root.join("unrelated");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep"), b"untouched").unwrap();
        fs::create_dir(root.join("files/folder")).unwrap();
        fs::write(root.join("files/folder/nested"), b"x").unwrap();
        symlink(&outside, root.join("files/folder/external")).unwrap();
        symlink(&outside, root.join("files/link")).unwrap();
        symlink(outside.join("absent"), root.join("files/broken")).unwrap();
        fs::write(root.join("files/.hidden"), b"data").unwrap();
        for id in ["folder", "link", "broken", ".hidden", "orphan", ".", ".."] {
            fs::write(root.join(format!("info/{id}.trashinfo")), RECORD).unwrap();
        }
        assert_eq!(list_trash_in_root(&root).unwrap().len(), 4);
        assert_eq!(empty_trash_in_root(&root).unwrap(), 4);
        assert_eq!(fs::read_dir(root.join("files")).unwrap().count(), 0);
        assert_eq!(fs::read_dir(root.join("info")).unwrap().count(), 3);
        assert_eq!(fs::read(outside.join("keep")).unwrap(), b"untouched");
        assert_eq!(empty_trash_in_root(&root).unwrap(), 0);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn invalid_or_unpaired_payloads_are_retained_and_reported() {
        let root = scratch_trash("invalid");
        for name in [
            "ok",
            "missing",
            "malformed",
            "linked",
            "bad-date",
            "relative",
        ] {
            fs::write(root.join("files").join(name), b"data").unwrap();
        }
        fs::write(root.join("info/ok.trashinfo"), RECORD).unwrap();
        fs::write(root.join("info/malformed.trashinfo"), "bad").unwrap();
        fs::write(
            root.join("info/bad-date.trashinfo"),
            RECORD.replace("02-29", "02-31"),
        )
        .unwrap();
        fs::write(
            root.join("info/relative.trashinfo"),
            RECORD.replace("/original", ".."),
        )
        .unwrap();
        fs::write(root.join("record"), RECORD).unwrap();
        symlink(root.join("record"), root.join("info/linked.trashinfo")).unwrap();
        let error = empty_trash_in_root(&root).unwrap_err();
        assert!(error.to_string().contains("1 deleted, 5 failed"), "{error}");
        assert!(!root.join("files/ok").exists());
        assert!(!root.join("info/ok.trashinfo").exists());
        assert_eq!(fs::read_dir(root.join("files")).unwrap().count(), 5);
        assert_eq!(fs::read_dir(root.join("info")).unwrap().count(), 4);
        assert_eq!(fs::read_to_string(root.join("record")).unwrap(), RECORD);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn selected_ids_are_exact_names_and_an_empty_slice_is_harmless() {
        let root = scratch_trash("selection");
        for id in ["one", "two"] {
            fs::write(root.join("files").join(id), b"x").unwrap();
            fs::write(root.join(format!("info/{id}.trashinfo")), RECORD).unwrap();
        }
        assert_eq!(purge_trash_ids_in_root(&root, &[]).unwrap(), 0);
        let ids = ["one", "one", "files/two", "../files/two", "..", "."].map(String::from);
        assert_eq!(purge_trash_ids_in_root(&root, &ids).unwrap(), 1);
        assert!(!root.join("files/one").exists());
        assert!(root.join("files/two").is_file());
        assert!(root.join("info/two.trashinfo").is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn redirected_trash_directories_are_never_followed() {
        let root = scratch_trash("redirect");
        fs::write(root.join("files/keep"), b"x").unwrap();
        fs::write(root.join("info/keep.trashinfo"), RECORD).unwrap();
        symlink(&root, root.join("alias")).unwrap();
        assert!(empty_trash_in_root(&root.join("alias")).is_err());
        for sub in ["info", "files"] {
            let link = root.join(sub);
            let other = root.join("other");
            fs::rename(&link, &other).unwrap();
            symlink(&other, &link).unwrap();
            assert!(empty_trash_in_root(&root).is_err());
            fs::remove_file(&link).unwrap();
            fs::rename(&other, &link).unwrap();
        }
        assert!(root.join("files/keep").exists());
        assert!(root.join("info/keep.trashinfo").exists());
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(empty_trash_in_root(&root).unwrap(), 0);
    }

    #[test]
    fn relative_paths_and_duplicate_keys_follow_the_trash_spec() {
        let root = scratch_trash("relative");
        fs::write(root.join("files/one"), b"one").unwrap();
        fs::write(root.join("info/one.trashinfo"),
            "[Trash Info]\nPath=dir/file%20name\nExtra=ignored\nPath=/wrong\nDeletionDate=2024-02-29T01:02:03\nDeletionDate=ignored\n"
        ).unwrap();
        let item = list_trash_in_root(&root).unwrap().pop().unwrap();
        assert_eq!(
            item.original_path,
            root.parent().unwrap().join("dir/file name")
        );
        assert_eq!(empty_trash_in_root(&root).unwrap(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn test_trash_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("arca_xdg_trash_test_{}", std::process::id()));
        let victim = tmp.join("test file.txt");
        let root = tmp.join("TrashRoot");
        fs::create_dir_all(&tmp).unwrap();
        fs::write(&victim, b"hello trash").unwrap();

        let n = trash_paths(&[&victim], Some(&root)).unwrap();
        assert_eq!(n, 1);
        assert!(!victim.exists());

        let items = list_trash_in_root(&root).unwrap();
        assert_eq!(items.len(), 1);

        let restored = restore_trash_item(&items[0]).unwrap();
        assert_eq!(restored, victim);
        assert!(victim.exists());

        fs::remove_dir_all(&tmp).ok();
    }

    /// The bookmark target must be `files/`, and `files/` must be
    /// recognised as a trash listing (home trash and per-mount alike).
    #[test]
    fn trash_files_dir_detection() {
        assert!(is_trash_files_dir(&home_trash_files_dir()));
        assert_eq!(
            home_trash_files_dir(),
            home_trash_root().join("files"),
            "the listing directory is files/, not the bookkeeping root"
        );
        assert!(!is_trash_files_dir(&home_trash_root()));
        assert!(!is_trash_files_dir(Path::new("/tmp")));
        // The shape is structural, so a per-mount trash matches too.
        assert!(is_trash_files_dir(Path::new("/mnt/data/.Trash-1000/files")));
        assert!(!is_trash_files_dir(Path::new("/home/u/Documents/files")));
    }

    /// A trashed symlink must record the link's own path, not its target's.
    /// Canonicalizing the whole path used to restore the link into the
    /// target's directory.
    #[test]
    fn trashing_a_symlink_records_the_link_path() {
        let tmp = std::env::temp_dir().join(format!("arca_xdg_trash_link_{}", std::process::id()));
        let root = tmp.join("TrashRoot");
        let data_dir = tmp.join("data");
        let links_dir = tmp.join("links");
        fs::create_dir_all(&data_dir).unwrap();
        fs::create_dir_all(&links_dir).unwrap();
        let target = data_dir.join("real.txt");
        fs::write(&target, b"real").unwrap();
        let link = links_dir.join("mylink.txt");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let items = trash_paths_record(std::slice::from_ref(&link), Some(&root)).unwrap();
        assert_eq!(
            items[0].original_path, link,
            "the link path, not the target path, belongs in .trashinfo"
        );

        let restored = restore_trash_item(&items[0]).unwrap();
        assert_eq!(restored, link, "the link must return to its own directory");
        let meta = fs::symlink_metadata(&restored).unwrap();
        assert!(meta.file_type().is_symlink(), "still a symlink");
        assert_eq!(fs::read_link(&restored).unwrap(), target);

        fs::remove_dir_all(&tmp).ok();
    }
}
