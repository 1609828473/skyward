//! Persistent wallpaper copy, separate from credentials and source images.
use anyhow::{Context, Result};
use skyward_ui::wallpaper::{Wallpaper, MAX_FILE};
use std::{fs::{self, File, OpenOptions}, io::{Read, Write}, os::unix::fs::OpenOptionsExt, path::Path};
const DIR: &str = "/metadata/skyward";
const IMAGE: &str = "/metadata/skyward/wallpaper.png";
const TEMP: &str = "/metadata/skyward/wallpaper.png.new";
pub fn load(screen: (u32, u32)) -> Result<Option<Wallpaper>> {
    let file = match OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(IMAGE) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).context("open saved wallpaper"),
    };
    let meta = file.metadata()?;
    anyhow::ensure!(meta.is_file() && meta.len() <= MAX_FILE as u64, "invalid saved wallpaper");
    let mut bytes = Vec::new();
    file.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes)?;
    Ok(Some(Wallpaper::decode(&bytes, screen)?))
}
pub fn save(image: Option<&Wallpaper>) -> Result<()> {
    skyward_vab::metadata_writable(true).context("open wallpaper storage for writing")?;
    let written = (|| -> Result<()> {
        fs::create_dir_all(DIR)?;
        anyhow::ensure!(!fs::symlink_metadata(DIR)?.file_type().is_symlink(), "wallpaper directory is a link");
        if let Some(image) = image {
            // Remove only an abandoned temporary entry; never follow it.
            match fs::remove_file(TEMP) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
            let mut temp = OpenOptions::new().write(true).create_new(true).mode(0o600)
                .custom_flags(libc::O_NOFOLLOW).open(TEMP)?;
            image.write_png(&mut temp)?;
            temp.flush()?;
            temp.sync_all()?;
            fs::rename(TEMP, IMAGE)?;
        } else {
            match fs::remove_file(IMAGE) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        File::open(Path::new(DIR))?.sync_all()?;
        Ok(())
    })();
    if written.is_err() { let _ = fs::remove_file(TEMP); }
    let restored = skyward_vab::metadata_writable(false).context("restore wallpaper storage read-only");
    written?;
    restored
}
