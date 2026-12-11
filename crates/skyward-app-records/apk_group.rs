//! Read-only enumeration of an installed application's APK set.
use anyhow::{ensure, Context, Result};
use std::{fs,path::{Path,PathBuf}};
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct ApkGroup { pub files:Vec<PathBuf>,pub bytes:u64 }
/// Enumerate base and split APKs together; this does not include app data.
pub fn enumerate(code_path:&Path)->Result<ApkGroup>{
 let meta=fs::symlink_metadata(code_path).context("inspect APK location")?;
 ensure!(!meta.file_type().is_symlink(),"APK location is a symbolic link");
 let mut files=Vec::new();
 if meta.is_dir(){
  for entry in fs::read_dir(code_path)?{let path=entry?.path();if path.extension().is_some_and(|ext|ext.eq_ignore_ascii_case("apk")){let m=fs::symlink_metadata(&path)?;ensure!(m.is_file()&&!m.file_type().is_symlink(),"invalid APK entry");files.push(path);}}
  ensure!(files.iter().any(|p|p.file_name().is_some_and(|n|n=="base.apk")),"base.apk missing");
 }else{ensure!(meta.is_file()&&code_path.extension().is_some_and(|e|e.eq_ignore_ascii_case("apk")),"invalid APK location");files.push(code_path.to_path_buf());}
 ensure!(files.len()<=1024,"too many split APKs");files.sort();
 let bytes=files.iter().try_fold(0u64,|total,p|->Result<u64>{total.checked_add(fs::metadata(p)?.len()).context("APK size overflow")})?;
 Ok(ApkGroup{files,bytes})
}
#[cfg(test)]mod tests{
 use super::*;
 fn fixture(name:&str)->PathBuf{let p=std::env::temp_dir().join(format!("skyward-apk-group-{}-{name}",std::process::id()));fs::create_dir_all(&p).unwrap();p}
 #[test]fn includes_splits_but_not_other_files(){let p=fixture("split");fs::write(p.join("base.apk"),b"base").unwrap();fs::write(p.join("split_config.zh.apk"),b"zh").unwrap();fs::write(p.join("ignored.txt"),b"ignore").unwrap();let g=enumerate(&p).unwrap();assert_eq!(g.files.len(),2);assert_eq!(g.bytes,6);fs::remove_dir_all(p).unwrap();}
 #[test]fn refuses_incomplete_and_linked_groups(){use std::os::unix::fs::symlink;let p=fixture("bad");fs::write(p.join("split.apk"),b"split").unwrap();assert!(enumerate(&p).is_err());fs::write(p.join("base.apk"),b"base").unwrap();symlink(p.join("base.apk"),p.join("linked.apk")).unwrap();assert!(enumerate(&p).is_err());fs::remove_dir_all(p).unwrap();}
}
