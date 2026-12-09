//! Wallpaper persistence, separate from lock-screen credentials and ordinary settings.
use anyhow::{Context, Result, ensure};
use skyward_ui::wallpaper::{Wallpaper, MAX_FILE};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

const DIRECTORY: &str = "/metadata/skyward";
const FILE: &str = "/metadata/skyward/wallpaper.png";
const TEMP: &str = "/metadata/skyward/wallpaper.png.new";

pub fn load(screen: (u32, u32)) -> Result<Option<Wallpaper>> {
    match fs::metadata(FILE) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).context("read saved wallpaper"),
        Ok(_) => Ok(Some(read_image(Path::new(FILE), screen)?)),
    }
}

pub fn read_image(path: &Path, screen: (u32, u32)) -> Result<Wallpaper> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path).context("open wallpaper")?;
    let metadata = file.metadata()?;
    ensure!(metadata.is_file() && metadata.len() <= MAX_FILE as u64, "wallpaper must be a bounded regular file");
    let mut bytes = Vec::new();
    file.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= MAX_FILE, "wallpaper too large");
    Wallpaper::decode(&bytes, screen)
}

pub fn apply(source: Option<&Path>, screen: (u32, u32)) -> Result<Option<Wallpaper>> {
    // Decode fully before replacing the last usable image or remounting metadata.
    let image = source.map(|path| read_image(path, screen)).transpose()?;
    skyward_vab::metadata_writable(true).context("make wallpaper storage writable")?;
    let wrote = (|| -> Result<()> {
        fs::create_dir_all(DIRECTORY)?;
        if let Some(image) = &image {
            let mut file = OpenOptions::new().write(true).create(true).truncate(true)
                .mode(0o600).custom_flags(libc::O_NOFOLLOW).open(TEMP)?;
            image.write_png(&mut file)?;
            file.flush()?;
            file.sync_all()?;
            fs::rename(TEMP, FILE)?;
        } else {
            match fs::remove_file(FILE) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        File::open(DIRECTORY)?.sync_all()?;
        Ok(())
    })();
    if wrote.is_err() { let _ = fs::remove_file(TEMP); }
    let restored = skyward_vab::metadata_writable(false).context("restore wallpaper storage read-only");
    wrote?;
    restored?;
    Ok(image)
}
