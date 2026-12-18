//! Bounded reads of APK metadata entries; caller owns path validation.
use anyhow::{ensure, Context, Result};
use std::io::{Cursor, Read, Seek};
use zip::ZipArchive;
use crate::label::{application_label, MAX_MANIFEST, MAX_RESOURCES};
const MAX_APK_BYTES: u64 = 256 * 1024 * 1024;
/// Read only the manifest/resources entries and resolve the label, with hard output limits.
pub fn label_from_apk_bytes(bytes: &[u8]) -> Result<Option<String>> {
    ensure!(bytes.len() as u64 <= MAX_APK_BYTES, "APK exceeds size limit");
    label_from_archive(Cursor::new(bytes))
}
/// Read metadata directly from a regular file without loading the whole APK.
pub fn label_from_apk_file(file: std::fs::File) -> Result<Option<String>> {
    ensure!(file.metadata()?.len() <= MAX_APK_BYTES, "APK exceeds size limit");
    label_from_archive(file)
}
/// Read only the PNG explicitly referenced by the application manifest.
pub fn icon_from_apk_file(file: std::fs::File) -> Result<Option<Vec<u8>>> {
    use apk_info_axml::{ARSC, AXML};
    let meta = file.metadata()?;
    ensure!(meta.is_file() && meta.len() <= MAX_APK_BYTES, "Invalid APK file");
    let mut archive = ZipArchive::new(file)?;
    let manifest = read_entry(&mut archive, "AndroidManifest.xml", MAX_MANIFEST)?;
    let resources = read_entry(&mut archive, "resources.arsc", MAX_RESOURCES).ok();
    let arsc = resources.as_deref().map(|mut bytes| ARSC::new(&mut bytes)).transpose()?;
    let xml = AXML::new(&mut manifest.as_slice(), arsc.as_ref())?;
    let Some(path) = xml.get_attribute_value("application", "icon", arsc.as_ref()).filter(|p| {
        p.len() <= 256 && p.starts_with("res/") && p.ends_with(".png")
            && p.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
            && !p.contains('\\') && !p.chars().any(char::is_control)
    }) else { return Ok(None) };
    let png = read_entry(&mut archive, &path, 512 * 1024)?;
    if png.len() < 33 || &png[..8] != b"\x89PNG\r\n\x1a\n" || &png[8..16] != b"\0\0\0\x0dIHDR" {
        return Ok(None);
    }
    let width = u32::from_be_bytes(png[16..20].try_into()?);
    let height = u32::from_be_bytes(png[20..24].try_into()?);
    Ok(((1..=512).contains(&width) && (1..=512).contains(&height)).then_some(png))
}

fn label_from_archive<R: Read + Seek>(reader: R) -> Result<Option<String>> {
    let mut archive = ZipArchive::new(reader).context("open APK archive")?;
    let manifest = read_entry(&mut archive, "AndroidManifest.xml", MAX_MANIFEST)?;
    let resources = read_entry(&mut archive, "resources.arsc", MAX_RESOURCES).ok();
    application_label(&manifest, resources.as_deref())
}
fn read_entry<R: Read + std::io::Seek>(archive: &mut ZipArchive<R>, name: &str, limit: usize) -> Result<Vec<u8>> {
    let entry = archive.by_name(name).with_context(|| format!("read APK entry {name}"))?;
    ensure!(entry.is_file(), "APK entry {name} is not a file");
    ensure!(entry.size() <= limit as u64, "APK entry {name} exceeds limit");
    let mut out = Vec::with_capacity(entry.size() as usize);
    entry.take(limit as u64 + 1).read_to_end(&mut out)?;
    ensure!(out.len() <= limit, "APK entry {name} expanded past limit");
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arbitrary_bytes_do_not_panic_or_bypass_bounds() {
        assert!(label_from_apk_bytes(b"not an APK").is_err());
    }
}