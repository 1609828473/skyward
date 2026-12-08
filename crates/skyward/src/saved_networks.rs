//! Validated saved WLAN records. Passwords are deliberately absent from Debug output.
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};

const MAX_NETWORKS: usize = 32;
const MAX_BYTES: usize = 32 * 1024;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Record {
    pub ssid: Vec<u8>,
    pub security: String,
    pub password: String,
    pub auto_connect: bool,
}

impl std::fmt::Debug for Record {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Record").field("ssid", &self.ssid)
            .field("security", &self.security).field("auto_connect", &self.auto_connect)
            .field("password", &"[redacted]").finish()
    }
}

impl Record {
    fn validate(&self) -> Result<()> {
        ensure!(!self.ssid.is_empty() && self.ssid.len() <= 32, "invalid SSID length");
        ensure!(matches!(self.security.as_str(), "open" | "owe" | "wpa2" | "sae" | "transition"), "unsupported network security");
        ensure!(self.password.len() <= 256 && !self.password.contains('\0'), "invalid password length or encoding");
        ensure!(self.security != "open" || self.password.is_empty(), "open network has a password");
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedNetworks {
    pub networks: Vec<Record>,
}

impl SavedNetworks {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= MAX_BYTES, "network store too large");
        // Do not include serde errors: malformed input may contain credentials.
        let records: Self = serde_json::from_slice(bytes).map_err(|_| anyhow::anyhow!("invalid network store"))?;
        records.validate()?;
        Ok(records)
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let bytes = serde_json::to_vec(self)?;
        ensure!(bytes.len() <= MAX_BYTES, "network store too large");
        Ok(bytes)
    }

    fn validate(&self) -> Result<()> {
        ensure!(self.networks.len() <= MAX_NETWORKS, "too many saved networks");
        for (i, record) in self.networks.iter().enumerate() {
            record.validate()?;
            ensure!(!self.networks[..i].iter().any(|old| old.ssid == record.ssid && old.security == record.security), "duplicate saved network");
        }
        Ok(())
    }

    pub fn save(&mut self, record: Record) -> Result<()> {
        record.validate()?;
        let mut next = self.clone();
        if let Some(old) = next.networks.iter_mut().find(|old| old.ssid == record.ssid && old.security == record.security) {
            *old = record;
        } else {
            next.networks.push(record);
        }
        next.validate()?;
        *self = next;
        Ok(())
    }

    #[cfg(test)]
    pub fn forget(&mut self, ssid: &[u8], security: &str) {
        self.networks.retain(|record| record.ssid != ssid || record.security != security);
    }
}


const STORE: &str = "/data/skyward-private/networks.json";
pub fn read() -> Result<SavedNetworks> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let file = match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(STORE) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(SavedNetworks::default()),
        Err(e) => return Err(e.into()),
    };
    let mut bytes = Vec::new(); file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    SavedNetworks::decode(&bytes)
}
pub fn write(saved: &SavedNetworks) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let folder = std::path::Path::new("/data/skyward-private");
    std::fs::create_dir_all(folder)?;
    ensure!(!std::fs::symlink_metadata(folder)?.file_type().is_symlink(), "invalid network directory");
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW).open(folder.join("networks.json.new"))?;
    file.write_all(&saved.encode()?)?; file.sync_all()?;
    std::fs::rename(folder.join("networks.json.new"), STORE)?;
    std::fs::File::open(folder)?.sync_all()?;
    Ok(())
}
pub fn security_name(security: skyward_net::supplicant::Security) -> Option<&'static str> {
    use skyward_net::supplicant::Security as S;
    match security { S::Open => Some("open"), S::Owe => Some("owe"), S::Psk => Some("wpa2"), S::Sae => Some("sae"), S::PskSae => Some("transition"), _ => None }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn record() -> Record { Record { ssid: vec![255, 0, 65], security: "wpa2".into(), password: "private-test-password".into(), auto_connect: true } }
    #[test]
    fn binary_ssid_round_trip_and_redacted_debug() {
        let mut saved = SavedNetworks::default(); saved.save(record()).unwrap();
        assert_eq!(SavedNetworks::decode(&saved.encode().unwrap()).unwrap(), saved);
        assert!(!format!("{saved:?}").contains("private-test-password"));
    }
    #[test]
    fn updates_and_forgets_exact_network() {
        let mut saved = SavedNetworks::default(); let mut entry = record(); saved.save(entry.clone()).unwrap();
        entry.auto_connect = false; saved.save(entry).unwrap(); assert_eq!(saved.networks.len(), 1);
        assert!(!saved.networks[0].auto_connect); saved.forget(&[255, 0, 65], "sae"); assert_eq!(saved.networks.len(), 1);
        saved.forget(&[255, 0, 65], "wpa2"); assert!(saved.networks.is_empty());
    }
    #[test]
    fn invalid_records_leave_existing_store_unchanged() {
        let mut saved = SavedNetworks::default(); saved.save(record()).unwrap(); let before = saved.clone();
        let mut bad = record(); bad.ssid = vec![0; 33]; assert!(saved.save(bad).is_err()); assert_eq!(saved, before);
        assert!(SavedNetworks::decode(&vec![0; MAX_BYTES + 1]).is_err());
    }
}
