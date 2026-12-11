//! Worker task adapter for selected shared files. Destination must already be a writable USB mount.
use anyhow::{Context, Result};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use skyward_files::personal_backup::{self, Item};
use skyward_files::Progress;

pub struct Plan { pub items: Vec<Item>, pub destination: PathBuf }

pub fn run(plan: Plan, cancel: &AtomicBool, report: &mut dyn FnMut(Progress)) -> Result<()> {
    personal_backup::copy_plan(&plan.items, &plan.destination, cancel, report).context("copy selected shared files")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, sync::atomic::AtomicBool};
    #[test]
    fn plan_copy_keeps_source_and_progress_finishes() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("phone"); let target = root.path().join("usb");
        fs::create_dir_all(&source).unwrap(); fs::create_dir_all(&target).unwrap();
        let file=source.join("photo.jpg"); fs::write(&file,b"image").unwrap();
        let items=personal_backup::plan(&source,&[file.clone()],&target).unwrap();
        let mut last=Progress::default(); run(Plan{items,destination:target.clone()},&AtomicBool::new(false),&mut |p|last=p).unwrap();
        assert_eq!(fs::read(target.join("photo.jpg")).unwrap(),b"image");assert_eq!(fs::read(file).unwrap(),b"image");assert_eq!(last.entries,1);
    }
}