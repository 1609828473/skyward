//! File-level forced removal. Never edits package-manager records or runs scripts.
use crate::{removal, Package};
use anyhow::{ensure, Context, Result};
use std::{fs, path::{Path, PathBuf}};
#[derive(Debug, Default)]
pub struct Outcome {
    pub removed: Vec<PathBuf>,
    pub absent: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
}
/// Refuse symlinked ancestors rather than letting a root process escape the plan.
fn check_directory(path: &Path) -> Result<bool> {
    let mut current = PathBuf::new();
    for part in path.components() {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(meta) => ensure!(meta.is_dir() && !meta.file_type().is_symlink(), "Not a real directory: {}", current.display()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e).with_context(|| format!("Inspect {}", current.display())),
        }
    }
    Ok(true)
}
/// Caller must re-read packages.xml and compare the exact expected record first.
/// All targets are inspected before the first deletion. No rollback is promised.
pub fn execute(expected: &Package, data: bool) -> Result<Outcome> {
    let plan = removal::plan(expected, data)?;
    let mut paths = vec![plan.install_directory];
    paths.extend(plan.data_directories);
    remove_paths(paths)
}

fn remove_paths(paths: Vec<PathBuf>) -> Result<Outcome> {
    for path in &paths { check_directory(path)?; }
    let mut outcome = Outcome::default();
    for path in paths {
        match check_directory(&path) {
            Ok(false) => outcome.absent.push(path),
            Err(e) => outcome.failed.push((path, format!("{e:#}"))),
            Ok(true) => match fs::remove_dir_all(&path) {
                Ok(()) => outcome.removed.push(path),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => outcome.absent.push(path),
                Err(e) => outcome.failed.push((path, e.to_string())),
            },
        }
    }
    Ok(outcome)
}
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!("skyward-removal-{}-{tag}", std::process::id()));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn removes_only_selected_and_reports_missing() {
        let root = Scratch::new("selected");
        let selected = root.0.join("selected");
        let sibling = root.0.join("sibling");
        let missing = root.0.join("missing");
        fs::create_dir(&selected).unwrap();
        fs::create_dir(&sibling).unwrap();
        fs::write(selected.join("base.apk"), b"fixture").unwrap();
        let outcome = remove_paths(vec![selected.clone(), missing.clone()]).unwrap();
        assert_eq!(outcome.removed, vec![selected.clone()]);
        assert_eq!(outcome.absent, vec![missing]);
        assert!(outcome.failed.is_empty());
        assert!(!selected.exists() && sibling.is_dir());
    }

    #[test]
    fn symlinked_ancestor_rejects_entire_plan_before_removal() {
        let root = Scratch::new("link");
        let selected = root.0.join("selected");
        let real = root.0.join("real");
        let link = root.0.join("link");
        fs::create_dir(&selected).unwrap();
        fs::create_dir_all(real.join("data")).unwrap();
        symlink(&real, &link).unwrap();
        assert!(remove_paths(vec![selected.clone(), link.join("data")]).is_err());
        assert!(selected.is_dir() && real.join("data").is_dir());
    }
}
