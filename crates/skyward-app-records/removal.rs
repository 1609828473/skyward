//! Explicit file-removal plans, not Android PackageManager uninstall.
//! Planning does not touch the filesystem. Execution belongs to the recovery.
use crate::{Category, Package};
use anyhow::{ensure, Result};
use std::path::{Component, Path, PathBuf};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub package: String,
    pub install_directory: PathBuf,
    pub data_directories: Vec<PathBuf>,
}
/// The directory is an exact package installation leaf, never its shared parent.
/// Data is the primary user's private data only; external files are not selected.
pub fn plan(package: &Package, data: bool) -> Result<Plan> {
    ensure!(package.category == Category::User, "Only identified user applications may be removed");
    ensure!(!package.name.is_empty() && package.name.len() <= 255
        && package.name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))
        && !package.name.split('.').any(str::is_empty), "Invalid package name");
    let code = Path::new(&package.code_path);
    ensure!(code.is_absolute() && !code.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        && !package.code_path.contains("//"), "Unsafe installation path");
    let directory = if code.extension().is_some_and(|s| s == "apk") {
        ensure!(code.file_name().is_some_and(|s| s == "base.apk"), "Only a base APK identifies an installation");
        code.parent().expect("absolute APK has a parent")
    } else { code };
    let relative = directory.strip_prefix("/data/app").map_err(|_| anyhow::anyhow!("Not in /data/app"))?;
    let parts: Vec<_> = relative.iter().collect();
    ensure!(!parts.is_empty() && parts.len() <= 2, "Not an installation leaf");
    let leaf = parts.last().expect("nonempty").to_str().ok_or_else(|| anyhow::anyhow!("Invalid directory encoding"))?;
    ensure!(leaf.starts_with(&format!("{}-", package.name)) && leaf.len() > package.name.len() + 1,
        "Installation directory does not match package");
    if parts.len() == 2 {
        ensure!(parts[0].to_str().is_some_and(|s| s.starts_with("~~") && s.len() > 2), "Unexpected installation parent");
    }
    Ok(Plan {
        package: package.name.clone(), install_directory: directory.to_path_buf(),
        data_directories: if data { vec![PathBuf::from(format!("/data/user/0/{}", package.name)),
            PathBuf::from(format!("/data/user_de/0/{}", package.name))] } else { Vec::new() },
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn package(path: &str) -> Package {
        Package { name: "com.example.app".into(), label: None, version: "1".into(), code_path: path.into(),
            category: Category::User, installed_ms: None, updated_ms: None }
    }
    #[test]
    fn only_the_package_leaf_is_selected() {
        let p=plan(&package("/data/app/~~token/com.example.app-code/base.apk"),true).unwrap();
        assert_eq!(p.install_directory,Path::new("/data/app/~~token/com.example.app-code"));
        assert_eq!(p.data_directories.len(),2);
        assert!(plan(&package("/data/app/com.example.app-1"),false).unwrap().data_directories.is_empty());
    }
    #[test]
    fn parents_other_packages_and_traversal_are_rejected() {
        for path in ["/data/app", "/data/app/~~token", "/data/app/com.other-1", "/data/app/../app/com.example.app-1", "/data/application/com.example.app-1", "/data/app/~~token/com.example.app-1/split.apk"] {
            assert!(plan(&package(path),true).is_err(),"{path}");
        }
    }
    #[test]
    fn protected_categories_never_produce_plans() {
        for category in [Category::System,Category::Unknown] {
            let mut p=package("/data/app/com.example.app-1");p.category=category;
            assert!(plan(&p,true).is_err());
        }
    }
}
