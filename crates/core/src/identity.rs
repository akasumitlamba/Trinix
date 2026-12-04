//! Device identity (self-signed certificate) and the trusted-device store.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::proto::DeviceKind;

/// This device's long-lived identity. The device ID is the SHA-256
/// fingerprint (hex) of its certificate.
#[derive(Clone)]
pub struct Identity {
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
    pub id: String,
}

pub fn fingerprint(cert_der: &[u8]) -> String {
    hex::encode(Sha256::digest(cert_der))
}

/// Short, human readable form of a device ID.
pub fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

impl Identity {
    pub fn load_or_create(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        let cert_path = dir.join("identity.cert.der");
        let key_path = dir.join("identity.key.der");
        if let (Ok(cert_der), Ok(key_der)) = (fs::read(&cert_path), fs::read(&key_path)) {
            if !cert_der.is_empty() && !key_der.is_empty() {
                let id = fingerprint(&cert_der);
                return Ok(Self { cert_der, key_der, id });
            }
        }
        let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?;
        let mut params = rcgen::CertificateParams::new(vec!["trinix-ultra.local".to_string()])?;
        params.distinguished_name = rcgen::DistinguishedName::new();
        params.distinguished_name.push(rcgen::DnType::CommonName, "Trinix Ultra device");
        params.not_before = rcgen::date_time_ymd(2024, 1, 1);
        params.not_after = rcgen::date_time_ymd(2099, 1, 1);
        let cert = params.self_signed(&key)?;
        let cert_der = cert.der().to_vec();
        let key_der = key.serialize_der();
        write_private(&key_path, &key_der)?;
        fs::write(&cert_path, &cert_der)?;
        let id = fingerprint(&cert_der);
        Ok(Self { cert_der, key_der, id })
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::write(path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// When a peer may control or view this device.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Consent {
    Always,
    #[default]
    Ask,
    Never,
}

/// What a trusted device is allowed to do on this device.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Permissions {
    #[serde(default = "always")]
    pub control: Consent,
    #[serde(default = "always")]
    pub view: Consent,
    #[serde(default = "yes")]
    pub clipboard: bool,
    #[serde(default = "yes")]
    pub files: bool,
    #[serde(default = "yes")]
    pub audio: bool,
    /// May show (cast) its screen on this device's screen.
    #[serde(default = "yes")]
    pub project: bool,
}
fn always() -> Consent {
    Consent::Always
}
fn yes() -> bool {
    true
}
impl Default for Permissions {
    fn default() -> Self {
        Self { control: Consent::Always, view: Consent::Always, clipboard: true, files: true, audio: true, project: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrustedPeer {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    /// Last known socket address ("ip:port").
    #[serde(default)]
    pub addr: String,
    #[serde(default)]
    pub perms: Permissions,
    /// Connection switched off by the user (no dialing, incoming refused).
    #[serde(default)]
    pub paused: bool,
    /// Settings format version (1: viewing no longer asks by default).
    #[serde(default)]
    pub v: u8,
}

/// Persistent list of paired devices.
pub struct TrustStore {
    path: PathBuf,
    pub peers: BTreeMap<String, TrustedPeer>,
}

impl TrustStore {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("trusted.json");
        let peers = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<TrustedPeer>>(&b).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|mut p: TrustedPeer| {
                if p.v < 1 {
                    // Pairing is the one-time confirmation; afterwards paired devices connect and view without prompts.
                    if p.perms.view == Consent::Ask {
                        p.perms.view = Consent::Always;
                    }
                    p.v = 1;
                }
                (p.id.clone(), p)
            })
            .collect();
        Self { path, peers }
    }
    pub fn save(&self) {
        let list: Vec<_> = self.peers.values().cloned().collect();
        if let Ok(bytes) = serde_json::to_vec_pretty(&list) {
            let tmp = self.path.with_extension("json.tmp");
            if fs::write(&tmp, bytes).is_ok() {
                let _ = fs::rename(&tmp, &self.path);
            }
        }
    }
}
