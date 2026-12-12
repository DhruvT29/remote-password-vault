//! Import from vault.py's encrypted file (normally ~/.secure_vault.enc). The old file is only read, never changed.

use std::collections::BTreeMap;
use std::path::Path;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use chrono::{Local, NaiveDateTime, TimeZone};
use serde::Deserialize;
use sha2::Sha256;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::{Entry, Error, Result, Vault};

// vault.py layout: salt (32) | nonce (12) | AES-256-GCM ciphertext + tag, no associated data,
// key = PBKDF2-HMAC-SHA256(password, salt, 600,000 rounds), plaintext = JSON {name: entry}.
const SALT: usize = 32;
const NONCE: usize = 12;
const ROUNDS: u32 = 600_000;

#[derive(Deserialize, Zeroize, ZeroizeOnDrop)]
struct OldEntry {
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    created: String,
    #[serde(default)]
    modified: String,
}

/// Adds every vault.py entry as an uncategorised entry, keeping its dates. Entries already in the vault
/// with the same name, username and password are skipped, so running it twice is safe. Returns (imported, skipped).
pub fn import_vault_py(vault: &Vault, file: &Path, password: &str) -> Result<(usize, usize)> {
    let raw = std::fs::read(file)?;
    if raw.len() < SALT + NONCE + 16 {
        return Err(Error::Corrupt("too short to be a vault.py file".into()));
    }
    let mut key = Zeroizing::new([0u8; 32]);
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), &raw[..SALT], ROUNDS, &mut *key);
    let plain = Zeroizing::new(
        Aes256Gcm::new_from_slice(&key[..])
            .expect("key is 32 bytes")
            .decrypt(Nonce::from_slice(&raw[SALT..SALT + NONCE]), Payload { msg: &raw[SALT + NONCE..], aad: b"" })
            .map_err(|_| Error::WrongPassword)?,
    );
    let old: BTreeMap<String, OldEntry> = serde_json::from_slice(&plain)?;

    let existing = vault.entries()?;
    let (mut imported, mut skipped) = (0, 0);
    for (name, o) in &old {
        if existing.iter().any(|(_, e)| (&e.name, &e.username, &e.password) == (name, &o.username, &o.password)) {
            skipped += 1;
            continue;
        }
        let mut e = Entry::default();
        e.name = name.clone();
        e.username = o.username.clone();
        e.password = o.password.clone();
        e.url = o.url.clone();
        e.notes = o.notes.clone();
        e.created = local_time(&o.created);
        e.modified = local_time(&o.modified);
        vault.add_entry(e)?;
        imported += 1;
    }
    Ok((imported, skipped))
}

/// vault.py wrote local times as "YYYY-MM-DD HH:MM". 0 (meaning "use now") when missing or unreadable.
fn local_time(s: &str) -> i64 {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M")
        .ok()
        .and_then(|t| Local.from_local_datetime(&t).earliest())
        .map(|t| t.timestamp())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::random;
    use crate::testutil::{temp, FAST, PW};

    /// Writes a file exactly the way vault.py's save_vault does.
    fn write_vault_py(path: &Path, password: &str, json: &str) {
        let salt = random::<SALT>();
        let nonce = random::<NONCE>();
        let mut key = [0u8; 32];
        pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, ROUNDS, &mut key);
        let ct = Aes256Gcm::new_from_slice(&key).unwrap().encrypt(Nonce::from_slice(&nonce), json.as_bytes()).unwrap();
        std::fs::write(path, [&salt[..], &nonce[..], &ct[..]].concat()).unwrap();
    }

    #[test]
    fn imports_keeps_dates_skips_duplicates_and_rejects_wrong_password() {
        let t = temp();
        let v = Vault::create_with(&t.0, PW, "PC", FAST).unwrap();
        let file = t.0.join("old.enc");
        write_vault_py(
            &file,
            "old vault password",
            r#"{"GitHub": {"username": "you@example.com", "password": "pw-1", "url": "https://github.com",
                           "notes": "sample", "created": "2025-08-01 10:30", "modified": "2025-10-31 09:15"},
                "Forum": {"username": "me", "password": "pw-2"}}"#,
        );

        assert!(matches!(import_vault_py(&v, &file, "wrong"), Err(Error::WrongPassword)));
        assert_eq!(import_vault_py(&v, &file, "old vault password").unwrap(), (2, 0));

        let entries = v.entries().unwrap();
        let gh = &entries.iter().find(|(_, e)| e.name == "GitHub").unwrap().1;
        assert_eq!((gh.url.as_str(), gh.notes.as_str(), gh.category.is_none()), ("https://github.com", "sample", true));
        assert_eq!(gh.created, local_time("2025-08-01 10:30"));
        assert!(gh.modified > gh.created);
        let forum = &entries.iter().find(|(_, e)| e.name == "Forum").unwrap().1;
        assert!(forum.created > 0); // no dates in the old file: import time

        assert_eq!(import_vault_py(&v, &file, "old vault password").unwrap(), (0, 2));
    }
}
