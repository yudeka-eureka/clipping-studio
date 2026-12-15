//! Secrets (session JWT, Buffer tokens, Cloudinary/R2 keys) live in the OS keychain:
//! macOS Keychain, Windows Credential Manager, or the Secret Service (GNOME Keyring / KWallet).
//!
//! Some Linux setups have no Secret Service at all. Then secrets fall back to an encrypted file
//! in the app data dir (ChaCha20-Poly1305, key in a separate 0600 file). That only protects
//! against the secrets file leaking on its own (backups, sync folders); anyone who can read both
//! files as the user can decrypt them. Settings → System Doctor shows which backend is active.
//!
//! The backend is picked lazily on first use so launching the app never triggers a wallet
//! unlock prompt.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};

use crate::error::{AppError, AppResult};

const SERVICE: &str = "com.clippingstudio.desktop";
const PROBE_KEY: &str = "__probe__";

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretBackend {
    OsKeychain,
    EncryptedFile,
}

pub struct Secrets {
    file: EncryptedFileStore,
    backend: OnceLock<SecretBackend>,
    forced: Option<SecretBackend>,
}

impl Secrets {
    pub fn new(data_dir: &Path) -> Secrets {
        Secrets { file: EncryptedFileStore::new(data_dir), backend: OnceLock::new(), forced: None }
    }

    /// File-only store (tests, CI without a keychain).
    pub fn file_only(data_dir: &Path) -> Secrets {
        Secrets {
            file: EncryptedFileStore::new(data_dir),
            backend: OnceLock::new(),
            forced: Some(SecretBackend::EncryptedFile),
        }
    }

    pub fn backend(&self) -> SecretBackend {
        if let Some(forced) = self.forced {
            return forced;
        }
        *self.backend.get_or_init(|| {
            if keychain_works() {
                SecretBackend::OsKeychain
            } else {
                log::warn!("OS keychain unavailable; using encrypted file for secrets");
                SecretBackend::EncryptedFile
            }
        })
    }

    pub fn get(&self, key: &str) -> AppResult<Option<String>> {
        match self.backend() {
            SecretBackend::OsKeychain => match keyring::Entry::new(SERVICE, key)?.get_password() {
                Ok(value) => Ok(Some(value)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(err) => Err(err.into()),
            },
            SecretBackend::EncryptedFile => self.file.get(key),
        }
    }

    pub fn set(&self, key: &str, value: &str) -> AppResult<()> {
        match self.backend() {
            SecretBackend::OsKeychain => Ok(keyring::Entry::new(SERVICE, key)?.set_password(value)?),
            SecretBackend::EncryptedFile => self.file.set(key, Some(value)),
        }
    }

    pub fn delete(&self, key: &str) -> AppResult<()> {
        match self.backend() {
            SecretBackend::OsKeychain => match keyring::Entry::new(SERVICE, key)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(err) => Err(err.into()),
            },
            SecretBackend::EncryptedFile => self.file.set(key, None),
        }
    }

    pub fn has(&self, key: &str) -> bool {
        matches!(self.get(key), Ok(Some(_)))
    }
}

fn keychain_works() -> bool {
    let Ok(entry) = keyring::Entry::new(SERVICE, PROBE_KEY) else { return false };
    let ok = entry.set_password("ok").is_ok() && matches!(entry.get_password().as_deref(), Ok("ok"));
    let _ = entry.delete_credential();
    ok
}

struct EncryptedFileStore {
    data_path: PathBuf,
    key_path: PathBuf,
    lock: Mutex<()>,
}

impl EncryptedFileStore {
    fn new(dir: &Path) -> EncryptedFileStore {
        EncryptedFileStore {
            data_path: dir.join("secrets.enc.json"),
            key_path: dir.join("secrets.key"),
            lock: Mutex::new(()),
        }
    }

    fn cipher(&self) -> AppResult<ChaCha20Poly1305> {
        let key_bytes = match std::fs::read(&self.key_path) {
            Ok(bytes) if bytes.len() == 32 => bytes,
            _ => {
                let key = ChaCha20Poly1305::generate_key(&mut OsRng);
                write_private(&self.key_path, key.as_slice())?;
                key.to_vec()
            }
        };
        Ok(ChaCha20Poly1305::new(Key::from_slice(&key_bytes)))
    }

    fn read_map(&self) -> BTreeMap<String, String> {
        std::fs::read(&self.data_path)
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default()
    }

    fn get(&self, key: &str) -> AppResult<Option<String>> {
        let _guard = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let Some(encoded) = self.read_map().get(key).cloned() else { return Ok(None) };
        let raw = B64.decode(encoded).map_err(|e| AppError::Secret(e.to_string()))?;
        if raw.len() < 12 {
            return Err(AppError::Secret("data rahasia rusak".into()));
        }
        let (nonce, ciphertext) = raw.split_at(12);
        let plain = self
            .cipher()?
            .decrypt(Nonce::from_slice(nonce), ciphertext)
            .map_err(|_| AppError::Secret("gagal membuka data rahasia (kunci berubah?)".into()))?;
        String::from_utf8(plain).map(Some).map_err(|e| AppError::Secret(e.to_string()))
    }

    fn set(&self, key: &str, value: Option<&str>) -> AppResult<()> {
        let _guard = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let mut map = self.read_map();
        match value {
            Some(value) => {
                let cipher = self.cipher()?;
                let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);
                let ciphertext = cipher
                    .encrypt(&nonce, value.as_bytes())
                    .map_err(|_| AppError::Secret("gagal mengenkripsi".into()))?;
                let mut raw = nonce.to_vec();
                raw.extend_from_slice(&ciphertext);
                map.insert(key.to_string(), B64.encode(raw));
            }
            None => {
                map.remove(key);
            }
        }
        write_private(&self.data_path, &serde_json::to_vec_pretty(&map)?)
    }
}

/// Write a file readable only by the current user (atomic replace).
fn write_private(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_store_roundtrip_and_ciphertext_hides_value() {
        let tmp = tempfile::tempdir().unwrap();
        let secrets = Secrets::file_only(tmp.path());
        assert_eq!(secrets.backend(), SecretBackend::EncryptedFile);
        assert_eq!(secrets.get("auth:token").unwrap(), None);
        secrets.set("auth:token", "jwt-value-123").unwrap();
        secrets.set("buffer:abc", "buf").unwrap();
        assert_eq!(secrets.get("auth:token").unwrap().as_deref(), Some("jwt-value-123"));
        let on_disk = std::fs::read_to_string(tmp.path().join("secrets.enc.json")).unwrap();
        assert!(!on_disk.contains("jwt-value-123"));
        secrets.delete("auth:token").unwrap();
        assert_eq!(secrets.get("auth:token").unwrap(), None);
        assert!(secrets.has("buffer:abc"));
    }

    #[cfg(unix)]
    #[test]
    fn files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let secrets = Secrets::file_only(tmp.path());
        secrets.set("k", "v").unwrap();
        for name in ["secrets.enc.json", "secrets.key"] {
            let mode = std::fs::metadata(tmp.path().join(name)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{name}");
        }
    }
}
