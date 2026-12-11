//! One batch owns the USB writable interval; sources remain untouched.
use anyhow::{ensure,Context,Result};
use std::{fs,path::{Path,PathBuf},sync::atomic::AtomicBool};
use skyward_files::{personal_backup,Progress};
pub fn execute(root:&Path,sources:&[PathBuf],mount:&Path,cancel:&AtomicBool,progress:&mut dyn FnMut(Progress))->Result<()> {
    ensure!(skyward_block::mount::is_mount_point(mount)?,"USB mount disappeared");
    ensure!(!sources.is_empty(),"no selected files");
    let original=fs::metadata(mount)?;
    use std::os::unix::fs::MetadataExt;
    let device=original.dev();
    skyward_block::mount::remount_writable(mount,true)?;
    let outcome=(||->Result<()> {
        ensure!(skyward_block::mount::is_mount_point(mount)? && fs::metadata(mount)?.dev()==device,"USB mount changed");
        let parent=mount.join("Skyward/FileBackup");
        // Reject symlinks before creating any destination directories.
        for dir in [mount.join("Skyward"),parent.clone()] {
            if let Ok(meta)=fs::symlink_metadata(&dir) {ensure!(meta.is_dir()&&!meta.file_type().is_symlink(),"invalid backup directory");}
        }
        fs::create_dir_all(&parent)?;
        let batch=parent.join(format!("backup-{}",std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()));
        fs::create_dir(&batch)?;
        let incomplete=batch.join("INCOMPLETE");
        fs::write(&incomplete,b"This batch has not completed. Do not treat it as a full backup.\n")?;
        let items=personal_backup::plan(root,sources,&batch)?;
        ensure!(!items.is_empty(),"selection contains no regular files");
        let needed=items.iter().try_fold(0u64,|sum,item|sum.checked_add(item.bytes).context("size overflow"))?;
        use std::{ffi::CString,os::unix::ffi::OsStrExt};
        let at=CString::new(mount.as_os_str().as_bytes())?;
        let mut stats:libc::statvfs=unsafe{std::mem::zeroed()};
        ensure!(unsafe{libc::statvfs(at.as_ptr(),&mut stats)}==0,"cannot read USB free space");
        let available=(stats.f_bavail as u128)*(stats.f_frsize as u128);
        ensure!((needed as u128)+16*1024*1024<=available,"USB space insufficient");
        personal_backup::copy_plan(&items,&batch,cancel,&mut |p|progress(p))?;
        ensure!(fs::metadata(mount)?.dev()==device,"USB mount changed during copy");
        fs::File::open(&batch)?.sync_all()?;
        fs::write(batch.join("COMPLETE.new"),b"Selected files copied; app private data is not included.\n")?;
        fs::File::open(batch.join("COMPLETE.new"))?.sync_all()?;
        fs::rename(batch.join("COMPLETE.new"), batch.join("COMPLETE"))?;
        fs::remove_file(&incomplete)?;
        fs::File::open(&batch)?.sync_all()?;
        Ok(())
    })();
    // Keep lookup failures inside the cleanup result so they never bypass
    // reporting of the original copy failure.
    let restored=(||->Result<()> {
        ensure!(skyward_block::mount::is_mount_point(mount)?,"USB removed; original mount cannot be restored");
        ensure!(fs::metadata(mount)?.dev()==device,"USB changed; refusing to remount another device");
        skyward_block::mount::remount_writable(mount,false)
    })();
    match (outcome,restored) {
        (Ok(()),Ok(()))=>Ok(()),
        (Err(error),Ok(()))=>Err(error),
        (Ok(()),Err(error))=>Err(error).context("copy finished but USB finalization failed"),
        (Err(error),Err(cleanup))=>Err(error.context(format!("USB finalization also failed: {cleanup:#}"))),
    }
}
