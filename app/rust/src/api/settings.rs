//! Settings (F10): change the master password (FEATURES 7) and import from vault.py (FEATURES 4).
use std::path::Path;

use super::vault::with;

/// How many entries an import added and how many it left alone because the vault already had them.
pub struct ImportResult {
    pub imported: u32,
    pub skipped: u32,
}

/// Re-wraps the vault key under a new master password. The current one must be right; other devices
/// ask for the new one at their next unlock.
// Both calls here derive a key (about a second of CPU, no I/O), so holding the vault in `with` for that long is fine.
pub fn change_master_password(current: String, new_password: String) -> anyhow::Result<()> {
    with(|v| Ok(v.change_master_password(&current, &new_password)?))
}

/// Adds the entries of a vault.py file (`.secure_vault.enc`) as uncategorised entries; duplicates are skipped.
pub fn import_vault_py(path: String, password: String) -> anyhow::Result<ImportResult> {
    with(|v| {
        let (imported, skipped) = rpv_core::import_vault_py(v, Path::new(&path), &password)?;
        Ok(ImportResult { imported: imported as u32, skipped: skipped as u32 })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::passwords::entries;
    use crate::api::vault::{create_vault, lock, unlock, TEST_SERIAL};
    use aes_gcm::aead::Aead;
    use aes_gcm::{Aes256Gcm, KeyInit, Nonce};

    /// A file laid out like vault.py's: salt (32), nonce (12), AES-256-GCM of the JSON, key from PBKDF2-SHA256 600,000.
    fn write_vault_py(path: &Path, password: &str, json: &str) {
        let (salt, nonce) = ([7u8; 32], [9u8; 12]);
        let mut key = [0u8; 32];
        pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password.as_bytes(), &salt, 600_000, &mut key);
        let ct = Aes256Gcm::new_from_slice(&key).unwrap().encrypt(Nonce::from_slice(&nonce), json.as_bytes()).unwrap();
        std::fs::write(path, [&salt[..], &nonce[..], &ct[..]].concat()).unwrap();
    }

    #[test]
    fn password_change_and_import() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("rpv-settings-{}", std::process::id()));
        let dir_text = dir.to_string_lossy().to_string();
        create_vault(dir_text.clone(), "PC".into(), "correct horse battery".into()).unwrap();

        // Password change: a wrong current one and a short new one fail and change nothing.
        assert!(change_master_password("not the password".into(), "a brand new password".into()).is_err());
        assert!(change_master_password("correct horse battery".into(), "short".into()).is_err());
        change_master_password("correct horse battery".into(), "a brand new password".into()).unwrap();
        lock();
        assert!(unlock(dir_text.clone(), "correct horse battery".into()).is_err());
        unlock(dir_text.clone(), "a brand new password".into()).unwrap();

        // Import: a synthetic vault.py file; the second run skips what the first added.
        let file = dir.join("old.enc");
        write_vault_py(
            &file,
            "old vault password",
            r#"{"GitHub": {"username": "you@example.com", "password": "pw-1"}, "Forum": {"username": "me", "password": "pw-2"}}"#,
        );
        let path = file.to_string_lossy().to_string();
        assert!(import_vault_py(path.clone(), "wrong".into()).is_err());
        let first = import_vault_py(path.clone(), "old vault password".into()).unwrap();
        assert_eq!((first.imported, first.skipped), (2, 0));
        let again = import_vault_py(path, "old vault password".into()).unwrap();
        assert_eq!((again.imported, again.skipped), (0, 2));
        let all = entries(String::new()).unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|e| e.category.is_none()));

        lock();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
