//! Bounded label parsing primitives. APK/ZIP I/O is deliberately outside this module.
use anyhow::{ensure, Result};
use apk_info_axml::{ARSC, AXML};
pub const MAX_MANIFEST: usize = 2 * 1024 * 1024;
pub const MAX_RESOURCES: usize = 32 * 1024 * 1024;
/// Parse an Android binary manifest and resolve application.label through a bounded resource table.
pub fn application_label(manifest: &[u8], resources: Option<&[u8]>) -> Result<Option<String>> {
    ensure!(manifest.len() <= MAX_MANIFEST, "manifest exceeds the bounded label parser limit");
    if let Some(bytes) = resources { ensure!(bytes.len() <= MAX_RESOURCES, "resources exceed the bounded label parser limit"); }
    let arsc = resources.map(|bytes| ARSC::new(&mut &bytes[..])).transpose()?;
    let axml = AXML::new(&mut &manifest[..], arsc.as_ref())?;
    let label = axml.get_attribute_value("application", "label", arsc.as_ref());
    Ok(label.filter(|value| !value.trim().is_empty() && value.len() <= 512 && !value.chars().any(char::is_control) && !value.starts_with('@')))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oversized_inputs_are_rejected_before_parse() {
        assert!(application_label(&vec![0; MAX_MANIFEST+1],None).is_err());
        assert!(application_label(&[0; 8],Some(&vec![0; MAX_RESOURCES+1])).is_err());
    }
}