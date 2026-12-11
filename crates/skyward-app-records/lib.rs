//! Read-only package records. No installation or removal operations.
mod abx;
pub mod loader;
pub mod apk_group;
pub mod quarantine;
use anyhow::{bail, ensure, Result};
use quick_xml::{events::Event, Reader};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Category { System, User, Unknown }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub label: Option<String>,
    pub version: String,
    pub code_path: String,
    pub category: Category,
}
const MAX_BYTES: usize = 16 * 1024 * 1024;
fn number(value: &str) -> Option<u64> {
    if let Some(hex) = value.strip_prefix("0x") { u64::from_str_radix(hex, 16).ok() } else { value.parse().ok() }
}
fn package(attrs: &BTreeMap<String,String>, protected: &BTreeSet<String>) -> Result<Package> {
    let name = attrs.get("name").cloned().unwrap_or_default();
    ensure!(!name.is_empty() && name.len() <= 255 && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'_'), "invalid package name");
    let code_path = attrs.get("codePath").cloned().unwrap_or_default();
    let flags = attrs.get("publicFlags").or_else(||attrs.get("flags")).and_then(|v|number(v));
    let safe = code_path.starts_with('/') && !code_path.split('/').any(|p|p == "..");
    let system_path = safe && ["/system/","/system_ext/","/product/","/vendor/","/odm/","/oem/","/apex/"].iter().any(|root|code_path.starts_with(root));
    let category = if protected.contains(&name) || system_path || flags.is_some_and(|v|v & 129 != 0) { Category::System }
        else if safe && code_path.starts_with("/data/app/") && flags.is_some() { Category::User } else { Category::Unknown };
    Ok(Package { name, label: None, version: attrs.get("version").cloned().unwrap_or_default(), code_path, category })
}
/// Parse package XML, decoding ABX when its header is present.
pub fn parse(data: &[u8]) -> Result<Vec<Package>> {
    ensure!(data.len() <= MAX_BYTES,"package records too large");
    let decoded;
    let data = if data.starts_with(b"ABX\0") { decoded = abx::decode(data)?; decoded.as_slice() } else { data };
    let mut reader = Reader::from_reader(data);
    let mut records = Vec::new(); let mut protected = BTreeSet::new(); let mut depth = 0usize; let mut root = false; let mut ended = false;
    loop {
        let event = reader.read_event()?;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::DocType(_) => bail!("document declarations not allowed"),
            Event::Start(ref event) | Event::Empty(ref event) => {
                let tag = String::from_utf8(event.name().as_ref().to_vec())?;
                if depth == 0 { ensure!(!root && tag == "packages","unexpected package root");root = true; }
                ensure!(!ended && depth < 128,"invalid nesting");
                let mut attrs = BTreeMap::new();
                for attr in event.attributes() { let attr = attr?; let key = String::from_utf8(attr.key.as_ref().to_vec())?;let value = attr.decode_and_unescape_value(reader.decoder())?.into_owned();ensure!(attrs.insert(key,value).is_none(),"duplicate attribute"); }
                if depth == 1 {
                    if tag == "package" { records.push(attrs); }
                    else if matches!(tag.as_str(),"updated-package"|"disabled-system-package") { if let Some(name)=attrs.get("name") {protected.insert(name.clone());} }
                }
                if !empty {depth+=1;} else if depth == 0 { ended=true; }
            }
            Event::End(_) => { ensure!(depth>0,"unbalanced tags");depth-=1;if depth==0 {ended=true;} }
            Event::Eof => break,
            _ => (),
        }
        ensure!(records.len() <= 100_000,"too many packages");
    }
    ensure!(root && ended && depth==0,"incomplete package records");
    let mut seen=BTreeSet::new();let mut result=Vec::new();
    for attrs in records {let row=package(&attrs,&protected)?;ensure!(seen.insert(row.name.clone()),"duplicate package");result.push(row);}
    result.sort_by(|a,b|a.name.cmp(&b.name));Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn categories_and_updated_system() {
        let xml=br#"<packages><package name="com.user" codePath="/data/app/a" publicFlags="0"/><package name="com.updated" codePath="/data/app/b" publicFlags="0"/><updated-package name="com.updated"/><package name="com.sys" codePath="/system/app/a"/></packages>"#;
        let rows=parse(xml).unwrap();assert_eq!(rows.len(),3);assert_eq!(rows[0].category,Category::System);assert_eq!(rows[1].category,Category::System);assert_eq!(rows[2].category,Category::User);
    }
    #[test] fn malformed_and_binary_are_rejected() {
        for bytes in [b"ABX\0".as_slice(),b"<packages>",b"<!DOCTYPE packages><packages/>",b"<wrong/>"] {assert!(parse(bytes).is_err());}
    }
    #[test] fn missing_flags_stays_unknown() {
        assert_eq!(parse(br#"<packages><package name="com.test" codePath="/data/app/test"/></packages>"#).unwrap()[0].category,Category::Unknown);
    }
}