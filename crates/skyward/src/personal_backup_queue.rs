//! Sequential shared-file backup queue. It never moves or deletes sources.
use anyhow::{ensure, Result};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use skyward_files::{Clash, Ownership, Progress};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job { pub source: PathBuf, pub relative: PathBuf, pub bytes: u64 }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Total { pub done: u64, pub bytes: u64, pub entries_done: u64, pub entries: u64 }
/// Execute a validated queue into an already-mounted writable destination.
pub fn run(jobs:&[Job], destination:&PathBuf, cancel:&AtomicBool, report:&mut dyn FnMut(Total))->Result<()> {
 let total: u64=jobs.iter().try_fold(0u64,|n,j|n.checked_add(j.bytes)).ok_or_else(||anyhow::anyhow!("backup size overflow"))?;
 let mut state=Total{bytes:total,entries:jobs.len() as u64,..Total::default()};
 for job in jobs {
  if cancel.load(Ordering::Relaxed){ensure!(false,"backup cancelled");}
  let target=destination.join(&job.relative);let parent=target.parent().ok_or_else(||anyhow::anyhow!("backup target has no parent"))?;std::fs::create_dir_all(parent)?;
  ensure!(!target.exists(),"backup target already exists: {}",target.display());
  let mut last=Progress::default();
  skyward_files::copy(std::slice::from_ref(&job.source),parent,Clash::Refuse,Ownership::Folder,cancel,&mut |p|{last=p;report(Total{done:state.done+p.bytes,bytes:total,entries_done:state.entries_done+p.entries,entries:state.entries});})?;
  state.done+=last.bytes;state.entries_done+=1;report(state);
 }
 Ok(())
}
#[cfg(test)]
mod tests {use super::*;use std::fs;#[test]fn queues_without_touching_sources(){let d=tempfile::tempdir().unwrap();let src=d.path().join("src");let dst=d.path().join("dst");fs::create_dir_all(&src).unwrap();fs::create_dir_all(&dst).unwrap();let a=src.join("a.jpg");let b=src.join("b.mp4");fs::write(&a,b"a").unwrap();fs::write(&b,b"bb").unwrap();let jobs=vec![Job{source:a.clone(),relative:"Pictures/a.jpg".into(),bytes:1},Job{source:b.clone(),relative:"Videos/b.mp4".into(),bytes:2}];let mut last=Total::default();run(&jobs,&dst,&AtomicBool::new(false),&mut|p|last=p).unwrap();assert_eq!(last,(Total{done:3,bytes:3,entries_done:2,entries:2}));assert_eq!(fs::read(a).unwrap(),b"a");assert_eq!(fs::read(dst.join("Pictures/a.jpg")).unwrap(),b"a");}
#[test]fn refuses_existing_target_and_cancellation(){let d=tempfile::tempdir().unwrap();let src=d.path().join("a");let dst=d.path().join("dst");fs::write(&src,b"a").unwrap();fs::create_dir(&dst).unwrap();fs::write(dst.join("a"),b"old").unwrap();let job=Job{source:src,relative:"a".into(),bytes:1};assert!(run(&[job],&dst,&AtomicBool::new(false),&mut |_|{}).is_err());assert!(run(&[],&dst,&AtomicBool::new(true),&mut |_|{}).is_ok());}}
