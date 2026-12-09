//! Explicitly confirmed installation-file removal; not Android package uninstall.
use crate::{Category, Package};
use anyhow::{ensure, Context, Result};
use std::path::{Component, Path, PathBuf};

/// Reject shared parent directories, traversal and symlinked installation paths.
/// Success validates a candidate path only; it does not authorize removal.
pub fn candidate(package: &Package) -> Result<PathBuf> {
    ensure!(package.category == Category::User, "仅用户应用可作为实验候选");
    let path = Path::new(&package.code_path);
    let parts: Vec<_> = path.components().collect();
    ensure!(parts.iter().all(|p| matches!(p, Component::RootDir | Component::Normal(_))), "安装路径包含非标准组件");
    ensure!(path.starts_with("/data/app") && parts.len() >= 5, "拒绝应用根目录及共享父目录");
    let canonical = path.canonicalize().context("检查安装路径")?;
    ensure!(canonical == path, "拒绝包含符号链接的安装路径");
    ensure!(canonical.is_dir(), "安装路径不是目录");
    ensure!(canonical.join("base.apk").is_file(), "未找到 base.apk");
    Ok(canonical)
}

/// Called only after the recovery's explicit swipe confirmation.
pub fn force_remove(name: &str, expected_path: &str) -> Result<()> {
    let rows = crate::loader::load(Path::new("/data/system/packages.xml"))?;
    let row = rows.iter().find(|row| row.name == name).context("应用记录已变化")?;
    ensure!(row.code_path == expected_path, "安装路径已变化，请重新选择应用");
    let path = candidate(row)?;
    ensure!(!rows.iter().any(|other| other.name != name && Path::new(&other.code_path).starts_with(&path)), "目录包含其他应用记录");
    let apk = path.join("base.apk");
    let info = apk_info::Apk::new(&apk).context("验证 APK 身份")?;
    ensure!(info.get_package_name().as_deref() == Some(name), "APK 包名与记录不符");
    drop(info);
    // Do not follow links or traverse nested mount points.
    fn inspect(path: &Path, device: u64) -> Result<()> {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::symlink_metadata(path)?;
        ensure!(!meta.file_type().is_symlink() && meta.dev() == device, "拒绝符号链接或跨文件系统目录");
        if meta.is_dir() {
            for entry in std::fs::read_dir(path)? { inspect(&entry?.path(), device)?; }
        } else { ensure!(meta.is_file(), "拒绝特殊文件"); }
        Ok(())
    }
    use std::os::unix::fs::MetadataExt;
    inspect(&path, std::fs::metadata(&path)?.dev())?;
    std::fs::remove_dir_all(&path).context("移除安装目录失败；可能已移除部分文件")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(path: &str, category: Category) -> Package {
        Package {name:"com.example".into(),label:None,version:"1".into(),code_path:path.into(),category}
    }
    #[test]
    fn rejects_protected_records_and_parent_paths() {
        for category in [Category::System,Category::Unknown] {
            assert!(candidate(&row("/data/app/~~group/com.example-random",category)).is_err());
        }
        for path in ["/data/app","/data/app/~~group","/system/app/Test","/data/app/../system/app"] {
            assert!(candidate(&row(path,Category::User)).is_err());
        }
    }
}