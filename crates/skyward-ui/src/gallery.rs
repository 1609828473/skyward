//! Bounded wallpaper directory listing. No decoding or writes.
use std::{fs, io, path::{Path, PathBuf}};
const MAX_IMAGES: usize = 2048;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gallery {
    pub directory: PathBuf,
    pub images: Vec<PathBuf>,
    pub truncated: bool,
}
pub fn is_image(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
        ["png", "jpg", "jpeg"].iter().any(|kind| ext.eq_ignore_ascii_case(kind))
    })
}
pub fn read(directory: &Path) -> io::Result<Gallery> {
    let metadata = fs::symlink_metadata(directory)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "wallpaper source must be a real directory"));
    }
    let mut images = Vec::new();
    let mut truncated = false;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if !is_image(&entry.path()) || !entry.file_type()?.is_file() { continue; }
        if images.len() == MAX_IMAGES { truncated = true; break; }
        images.push(entry.path());
    }
    images.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    Ok(Gallery { directory: directory.to_owned(), images, truncated })
}
impl Gallery {
    /// At most one page is rendered; no image is decoded while enumerating.
    pub fn page(&self, index: usize, page_size: usize) -> &[PathBuf] {
        let size = page_size.clamp(1, 48);
        let start = index.saturating_mul(size).min(self.images.len());
        let end = start.saturating_add(size).min(self.images.len());
        &self.images[start..end]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lists_images_without_following_links_or_subfolders() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        for name in ["b.PNG", "a.jpeg", "notes.txt"] { fs::write(dir.path().join(name), b"not decoded").unwrap(); }
        fs::create_dir(dir.path().join("folder.jpg")).unwrap();
        symlink(dir.path().join("b.PNG"), dir.path().join("linked.png")).unwrap();
        let listing = read(dir.path()).unwrap();
        assert_eq!(listing.images.len(), 2);
        assert_eq!(listing.images[0].file_name().unwrap(), "a.jpeg");
        assert!(!listing.truncated);
    }
    #[test]
    fn missing_and_empty_folders_are_distinct() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read(dir.path()).unwrap().images.is_empty());
        assert_eq!(read(&dir.path().join("missing")).unwrap_err().kind(), io::ErrorKind::NotFound);
    }
    #[test]
    fn page_bounds_cannot_overflow() {
        let gallery = Gallery { directory: "/example".into(), images: (0..55).map(|i| PathBuf::from(format!("{i}.png"))).collect(), truncated: false };
        assert_eq!(gallery.page(0, 500).len(), 48);
        assert_eq!(gallery.page(1, 48).len(), 7);
        assert!(gallery.page(usize::MAX, 48).is_empty());
    }
    #[test]
    fn limits_directory_results() {
        let dir = tempfile::tempdir().unwrap();
        for n in 0..MAX_IMAGES + 1 { fs::write(dir.path().join(format!("{n}.png")), b"").unwrap(); }
        let listing = read(dir.path()).unwrap();
        assert_eq!(listing.images.len(), MAX_IMAGES);
        assert!(listing.truncated);
    }
}
