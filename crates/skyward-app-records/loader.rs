//! Read-only bounded loading of package records; never changes Android state.
use crate::{parse, Package};
use anyhow::{ensure, Context, Result};
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub fn load(path: &Path) -> Result<Vec<Package>> {
    let file = File::open(path).context("open installed package records")?;
    let metadata = file.metadata().context("inspect package records")?;
    ensure!(metadata.is_file(), "package records are not a regular file");
    ensure!(metadata.len() <= 16 * 1024 * 1024, "package records exceed size limit");
    let mut bytes = Vec::new();
    file.take(16 * 1024 * 1024 + 1).read_to_end(&mut bytes).context("read installed package records")?;
    parse(&bytes)
}

/// Data must have been unlocked by the recovery before this function is called.
pub fn installed(data_unlocked: bool) -> Result<Vec<Package>> {
    ensure!(data_unlocked, "unlock data before listing applications");
    load(Path::new("/data/system/packages.xml"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locked_storage_does_not_attempt_loading() {
        assert!(installed(false).unwrap_err().to_string().contains("unlock data"));
    }
    #[test]
    fn file_loading_and_missing_file() {
        let folder = std::env::temp_dir().join(format!("skyward-app-records-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("packages.xml");
        std::fs::write(&path, br#"<packages><package name="com.example" codePath="/data/app/test" publicFlags="0"/></packages>"#).unwrap();
        let records = load(&path).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].name, "com.example");
        assert_eq!(records[0].category, crate::Category::User);
        assert!(load(&folder.join("missing.xml")).is_err());
        assert!(load(&folder).is_err());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }
}