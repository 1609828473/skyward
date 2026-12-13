//! Read-only root-module inventory, separate from kernel driver loading.
use anyhow::{ensure, Context, Result};
use std::{fs, io::Read, path::Path};
const MAX_PROP: u64 = 64 * 1024;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub directory: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub disabled: bool,
    pub pending_update: bool,
    pub pending_removal: bool,
    pub problem: Option<String>,
}
fn marker(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
    }
}
fn properties(path: &Path) -> Result<String> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = fs::OpenOptions::new().read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
    let meta = file.metadata()?;
    ensure!(meta.is_file() && meta.len() <= MAX_PROP, "module.prop must be a regular file of at most 64 KiB");
    let mut bytes = Vec::new();
    file.take(MAX_PROP + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_PROP, "module.prop grew past the size limit");
    String::from_utf8(bytes).context("module.prop is not UTF-8")
}
/// Missing module storage is an empty inventory; permission errors remain errors.
/// Symlink directories are never followed. Broken metadata stays visible.
pub fn scan(root: &Path, updates: &Path) -> Result<Vec<Entry>> {
    for path in [root, updates] {
        match fs::symlink_metadata(path) {
            Ok(meta) => ensure!(meta.is_dir() && !meta.file_type().is_symlink(), "{} is not a real directory", path.display()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
        }
    }
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).context("read root modules"),
    };
    let mut result = Vec::new();
    for item in entries {
        let item = item?;
        if !item.file_type()?.is_dir() { continue; }
        let directory = item.file_name().into_string().map_err(|_| anyhow::anyhow!("module directory is not UTF-8"))?;
        let path = item.path();
        let mut row = Entry {
            id: directory.clone(), name: directory.clone(), directory,
            version: String::new(), author: String::new(), description: String::new(),
            disabled: marker(&path.join("disable"))?,
            pending_update: marker(&updates.join(item.file_name()))?,
            pending_removal: marker(&path.join("remove"))?, problem: None,
        };
        match properties(&path.join("module.prop")) {
            Err(e) => row.problem = Some(format!("{e:#}")),
            Ok(text) => {
                let mut has_id = false;
                for line in text.lines() {
                    let line = line.trim().trim_start_matches('\u{feff}');
                    if line.starts_with('#') { continue; }
                    let Some((key, value)) = line.split_once('=') else { continue; };
                    let value = value.trim().to_owned();
                    match key.trim() {
                        "id" if !value.is_empty() => { row.id = value; has_id = true; }
                        "name" if !value.is_empty() => row.name = value,
                        "version" => row.version = value,
                        "author" => row.author = value,
                        "description" => row.description = value,
                        _ => (),
                    }
                }
                if !has_id { row.problem = Some("module.prop has no id".into()); }
            }
        }
        result.push(row);
    }
    result.sort_by(|a, b| a.directory.cmp(&b.directory));
    Ok(result)
}
/// Change a disable marker using directory-relative, no-follow operations.
/// Refuse stale UI state, broken metadata and pending update/removal.
pub fn set_enabled(root: &Path, updates: &Path, expected: &Entry, enabled: bool) -> Result<()> {
    use std::os::{fd::{AsRawFd, FromRawFd}, unix::fs::OpenOptionsExt};
    use std::ffi::CString;
    ensure!(!expected.directory.is_empty() && expected.directory != "." && expected.directory != ".."
        && !expected.directory.contains('/') && !expected.directory.contains('\\'), "invalid module directory");
    let current = scan(root, updates)?.into_iter().find(|m| m.directory == expected.directory)
        .context("module no longer exists; refresh the list")?;
    ensure!(current == *expected, "module changed; refresh the list");
    ensure!(current.problem.is_none() && !current.pending_update && !current.pending_removal,
        "module metadata is invalid or an update/removal is pending");
    let base = fs::OpenOptions::new().read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(root)?;
    let name = CString::new(expected.directory.as_str())?;
    let fd = unsafe { libc::openat(base.as_raw_fd(), name.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
    ensure!(fd >= 0, "open module directory: {}", std::io::Error::last_os_error());
    let directory = unsafe { fs::File::from_raw_fd(fd) };
    // Check markers again against the opened directory, never following a link.
    for marker in [c"remove", c"disable"] {
        let mut meta: libc::stat = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::fstatat(fd, marker.as_ptr(), &mut meta, libc::AT_SYMLINK_NOFOLLOW) };
        if rc == 0 {
            ensure!(marker != c"remove", "module removal is pending");
            ensure!(meta.st_mode & libc::S_IFMT == libc::S_IFREG, "disable marker is not a regular file");
        } else {
            ensure!(std::io::Error::last_os_error().kind() == std::io::ErrorKind::NotFound,
                "cannot inspect module marker");
        }
    }
    if enabled {
        let rc = unsafe { libc::unlinkat(fd, c"disable".as_ptr(), 0) };
        if rc != 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() != std::io::ErrorKind::NotFound { return Err(e).context("enable module"); }
        }
    } else {
        let marker_fd = unsafe { libc::openat(fd, c"disable".as_ptr(), libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC, 0o644) };
        if marker_fd < 0 {
            return Err(std::io::Error::last_os_error()).context("disable module");
        }
        unsafe { fs::File::from_raw_fd(marker_fd) }.sync_all()?;
    }
    directory.sync_all().context("persist module state")
}

/// Request removal on the next boot; do not execute module scripts in recovery.
pub fn request_removal(root: &Path, updates: &Path, expected: &Entry) -> Result<()> {
    use std::os::{fd::{AsRawFd, FromRawFd}, unix::fs::OpenOptionsExt};
    use std::ffi::CString;
    ensure!(!expected.directory.is_empty() && expected.directory != "." && expected.directory != ".."
        && !expected.directory.contains('/') && !expected.directory.contains('\\'), "invalid module directory");
    let current = scan(root, updates)?.into_iter().find(|m| m.directory == expected.directory)
        .context("module no longer exists; refresh the list")?;
    ensure!(current == *expected, "module changed; refresh the list");
    ensure!(!current.pending_update && !current.pending_removal, "module update/removal is pending");
    let base = fs::OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(root)?;
    let name = CString::new(expected.directory.as_str())?;
    let fd = unsafe { libc::openat(base.as_raw_fd(), name.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
    ensure!(fd >= 0, "open module directory: {}", std::io::Error::last_os_error());
    let directory = unsafe { fs::File::from_raw_fd(fd) };
    let marker = unsafe { libc::openat(fd, c"remove".as_ptr(), libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC, 0o644) };
    ensure!(marker >= 0, "create removal marker: {}", std::io::Error::last_os_error());
    unsafe { fs::File::from_raw_fd(marker) }.sync_all()?;
    directory.sync_all().context("persist removal request")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removal_marks_only_the_selected_module_and_preserves_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("modules");
        let updates = tmp.path().join("updates");
        for id in ["one", "two"] {
            fs::create_dir_all(root.join(id)).unwrap();
            fs::write(root.join(id).join("module.prop"), format!("id={id}\n")).unwrap();
            fs::write(root.join(id).join("uninstall.sh"), "not executed").unwrap();
        }
        let selected = scan(&root, &updates).unwrap().remove(0);
        request_removal(&root, &updates, &selected).unwrap();
        assert!(root.join("one/remove").is_file());
        assert!(!root.join("two/remove").exists());
        assert_eq!(fs::read_to_string(root.join("one/uninstall.sh")).unwrap(), "not executed");
        assert!(request_removal(&root, &updates, &selected).is_err());
    }
    #[test]
    fn pending_update_blocks_removal() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("modules");
        let updates = tmp.path().join("updates");
        fs::create_dir_all(root.join("one")).unwrap();
        fs::write(root.join("one/module.prop"), "id=one\n").unwrap();
        fs::create_dir_all(updates.join("one")).unwrap();
        let selected = scan(&root, &updates).unwrap().remove(0);
        assert!(request_removal(&root, &updates, &selected).is_err());
        assert!(!root.join("one/remove").exists());
    }
    #[test]
    fn toggles_refuse_stale_and_pending_state() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("modules");
        let updates = tmp.path().join("updates");
        let folder = root.join("example");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("module.prop"), "id=example\nname=Example\n").unwrap();
        let original = scan(&root, &updates).unwrap().remove(0);
        set_enabled(&root, &updates, &original, false).unwrap();
        assert!(folder.join("disable").exists());
        assert!(set_enabled(&root, &updates, &original, true).is_err());
        let disabled = scan(&root, &updates).unwrap().remove(0);
        set_enabled(&root, &updates, &disabled, true).unwrap();
        assert!(!folder.join("disable").exists());
        fs::write(folder.join("remove"), "").unwrap();
        let pending = scan(&root, &updates).unwrap().remove(0);
        assert!(set_enabled(&root, &updates, &pending, false).is_err());
    }
    #[test]
    fn missing_and_broken_modules_are_not_confused() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("modules");
        let updates = tmp.path().join("updates");
        assert!(scan(&root, &updates).unwrap().is_empty());
        fs::create_dir_all(root.join("broken")).unwrap();
        let rows = scan(&root, &updates).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].problem.is_some());
    }
    #[test]
    fn status_flags_and_directory_identity_are_preserved() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("modules");
        let updates = tmp.path().join("updates");
        let folder = root.join("actual_directory");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(updates.join("actual_directory")).unwrap();
        fs::write(folder.join("module.prop"), "id=declared_id\r\nname=模块\nversion=1\ndescription=a=b\n").unwrap();
        fs::write(folder.join("disable"), "").unwrap();
        fs::write(folder.join("remove"), "").unwrap();
        let rows = scan(&root, &updates).unwrap();
        let row = &rows[0];
        assert_eq!(row.directory, "actual_directory");
        assert_eq!(row.id, "declared_id");
        assert_eq!(row.description, "a=b");
        assert!(row.disabled && row.pending_update && row.pending_removal);
        assert!(row.problem.is_none());
    }
    #[test]
    fn links_and_oversized_properties_are_not_read() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("modules");
        fs::create_dir_all(root.join("large")).unwrap();
        fs::write(root.join("large/module.prop"), vec![b'x'; MAX_PROP as usize + 1]).unwrap();
        symlink(tmp.path(), root.join("linked")).unwrap();
        let rows = scan(&root, &tmp.path().join("updates")).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].problem.is_some());
        assert!(scan(&root.join("linked"), &tmp.path().join("updates")).is_err());
    }
}
