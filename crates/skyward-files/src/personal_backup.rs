//! Copy selected regular shared files directly to a distinct destination.
use anyhow::{ensure, Context, Result};
use std::{fs, path::{Path, PathBuf}, sync::atomic::AtomicBool};
use crate::{Clash, Ownership, Progress};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item { pub source: PathBuf, pub relative: PathBuf, pub bytes: u64 }
/// Resolve, deduplicate and validate the complete selection before writing.
pub fn plan(root:&Path, selections:&[PathBuf], destination:&Path)->Result<Vec<Item>> {
 let root=root.canonicalize()?;let dest=destination.canonicalize()?;
 ensure!(!dest.starts_with(&root)&&!root.starts_with(&dest),"source and destination overlap");
 let mut paths=std::collections::BTreeSet::new();let mut stack=selections.to_vec();
 while let Some(path)=stack.pop(){
  let m=fs::symlink_metadata(&path)?;ensure!(!m.file_type().is_symlink(),"symbolic links are not backed up");
  let resolved=path.canonicalize()?;ensure!(resolved.starts_with(&root)&&resolved!=root,"selection is outside shared storage or selects the whole root");
  let relative=resolved.strip_prefix(&root)?;
  let parts:Vec<_>=relative.components().collect();ensure!(!parts.windows(2).any(|p|p[0].as_os_str()=="Android"&&(p[1].as_os_str()=="data"||p[1].as_os_str()=="obb")),"private application storage is excluded");
  if m.is_dir(){for e in fs::read_dir(&resolved)?{stack.push(e?.path());}}
  else {ensure!(m.is_file(),"special files cannot be backed up");paths.insert(resolved);}
  ensure!(paths.len()+stack.len()<=100_000,"too many selected entries");
 }
 let mut out=Vec::new();
 for source in paths{let relative=source.strip_prefix(&root)?.to_path_buf();let mut target=dest.clone();for component in relative.components(){target.push(component);if let Ok(meta)=fs::symlink_metadata(&target){ensure!(!meta.file_type().is_symlink(),"destination contains symbolic link");}}
 ensure!(!target.exists(),"destination name already exists: {}",relative.display());let bytes=fs::metadata(&source)?.len();out.push(Item{source,relative,bytes});}
 Ok(out)
}
pub fn copy_plan(items:&[Item], destination:&Path,cancel:&AtomicBool,progress:&mut dyn FnMut(Progress))->Result<()> {
 let total=items.iter().try_fold(0u64,|sum,item|sum.checked_add(item.bytes).context("backup size overflow"))?;
 let mut done=0;let mut count=0;
 for item in items {crate::going(cancel)?;let target=destination.join(&item.relative);let parent=target.parent().context("missing backup parent")?;fs::create_dir_all(parent)?;
 crate::copy(std::slice::from_ref(&item.source),parent,Clash::Refuse,Ownership::Folder,cancel,&mut |p|progress(Progress{bytes:done+p.bytes,total_bytes:total,entries:count+p.entries,total_entries:items.len() as u64}))?;
 fs::File::open(&target)?.sync_all().context("sync backup file")?;
 done+=item.bytes;count+=1;}
 progress(Progress{bytes:done,total_bytes:total,entries:count,total_entries:items.len() as u64});Ok(())
}
#[cfg(test)]mod tests{use super::*;
#[test]fn preserves_paths_and_originals_and_rejects_overwrite(){let r=tempfile::tempdir().unwrap();let src=r.path().join("phone");let dst=r.path().join("usb");fs::create_dir_all(src.join("DCIM")).unwrap();fs::create_dir_all(&dst).unwrap();let image=src.join("DCIM/test.jpg");fs::write(&image,b"photo").unwrap();let items=plan(&src,&[src.join("DCIM"),image.clone()],&dst).unwrap();assert_eq!(items.len(),1);copy_plan(&items,&dst,&AtomicBool::new(false),&mut |_|{}).unwrap();assert_eq!(fs::read(dst.join("DCIM/test.jpg")).unwrap(),b"photo");assert_eq!(fs::read(&image).unwrap(),b"photo");assert!(plan(&src,&[image],&dst).is_err());}
#[test]fn rejects_overlap_and_outside(){let r=tempfile::tempdir().unwrap();let src=r.path().join("phone");fs::create_dir_all(src.join("inside")).unwrap();assert!(plan(&src,&[],&src.join("inside")).is_err());}
#[test]
fn cancel_before_copy_writes_no_files() {
 let r=tempfile::tempdir().unwrap();let src=r.path().join("phone");let dst=r.path().join("usb");fs::create_dir(&src).unwrap();fs::create_dir(&dst).unwrap();let file=src.join("a.mp4");fs::write(&file,b"video").unwrap();let items=plan(&src,std::slice::from_ref(&file),&dst).unwrap();assert!(copy_plan(&items,&dst,&AtomicBool::new(true),&mut |_|{}).is_err());assert!(!dst.join("a.mp4").exists());assert_eq!(fs::read(file).unwrap(),b"video");
}
#[test]
fn rejects_symlinks_outside_and_private_directories() {
 use std::os::unix::fs::symlink;
 let r=tempfile::tempdir().unwrap();let src=r.path().join("phone");let dst=r.path().join("usb");fs::create_dir_all(src.join("Android/data/pkg")).unwrap();fs::create_dir(&dst).unwrap();let secret=r.path().join("outside");fs::write(&secret,b"secret").unwrap();symlink(&secret,src.join("linked")).unwrap();assert!(plan(&src,&[src.join("linked")],&dst).is_err());assert!(plan(&src,&[secret],&dst).is_err());assert!(plan(&src,&[src.join("Android/data")],&dst).is_err());
}
#[test]
fn destination_symlink_is_rejected() {
 use std::os::unix::fs::symlink;
 let r=tempfile::tempdir().unwrap();let src=r.path().join("phone");let dst=r.path().join("usb");let other=r.path().join("other");fs::create_dir_all(src.join("DCIM")).unwrap();fs::create_dir(&dst).unwrap();fs::create_dir(&other).unwrap();fs::write(src.join("DCIM/a.jpg"),b"photo").unwrap();symlink(&other,dst.join("DCIM")).unwrap();assert!(plan(&src,&[src.join("DCIM")],&dst).is_err());assert!(!other.join("a.jpg").exists());
}

#[test]
fn cancel_between_files_keeps_originals_and_stops_remaining_files() {
 use std::sync::atomic::Ordering;
 let root=tempfile::tempdir().unwrap();let src=root.path().join("phone");let dst=root.path().join("usb");fs::create_dir(&src).unwrap();fs::create_dir(&dst).unwrap();
 let a=src.join("a.jpg");let b=src.join("b.mp4");fs::write(&a,b"first").unwrap();fs::write(&b,b"second").unwrap();
 let items=plan(&src,&[a.clone(),b.clone()],&dst).unwrap();let cancel=AtomicBool::new(false);
 let result=copy_plan(&items,&dst,&cancel,&mut |p|{if p.entries>=1 {cancel.store(true,Ordering::Relaxed);}});
 assert!(result.is_err());assert_eq!(fs::read(&a).unwrap(),b"first");assert_eq!(fs::read(&b).unwrap(),b"second");assert!(!dst.join("b.mp4").exists());
}

}