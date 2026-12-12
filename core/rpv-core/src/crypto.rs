//! Key derivation, subkeys and authenticated encryption. Every blob is: format (1) | nonce (12) | ciphertext + tag (16).

use aes_gcm::aead::{rand_core::RngCore, Aead, OsRng, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::{Error, Result};

pub type Key = Zeroizing<[u8; 32]>;

const FORMAT: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl KdfParams {
    /// RFC 9106's second recommended option: 64 MiB, 3 passes, 4 lanes.
    pub const DEFAULT: Self = Self { m_kib: 64 * 1024, t: 3, p: 4 };
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    OsRng.fill_bytes(&mut b);
    b
}

pub fn random_key() -> Key {
    let mut k = Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(&mut *k);
    k
}

pub fn derive_kek(password: &str, salt: &[u8], k: KdfParams) -> Result<Key> {
    let params = Params::new(k.m_kib, k.t, k.p, Some(32)).map_err(|e| Error::Invalid(format!("bad KDF settings: {e}")))?;
    let mut out = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut *out)
        .map_err(|e| Error::Invalid(format!("key derivation failed: {e}")))?;
    Ok(out)
}

/// HKDF-SHA256 subkey for one job (domain separation by label).
pub fn subkey(vk: &Key, salt: &[u8], label: &str) -> Key {
    let mut out = Zeroizing::new([0u8; 32]);
    Hkdf::<Sha256>::new(Some(salt), &vk[..])
        .expand(label.as_bytes(), &mut *out)
        .expect("32 bytes is a valid HKDF output length");
    out
}

pub fn seal(key: &Key, plaintext: &[u8], aad: &[u8]) -> Vec<u8> {
    let nonce = random::<12>();
    let ct = Aes256Gcm::new_from_slice(&key[..])
        .expect("key is 32 bytes")
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: plaintext, aad })
        .expect("AES-GCM encryption of an in-memory buffer cannot fail");
    let mut out = Vec::with_capacity(13 + ct.len());
    out.push(FORMAT);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    out
}

pub fn open(key: &Key, blob: &[u8], aad: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if blob.len() < 1 + 12 + 16 || blob[0] != FORMAT {
        return Err(Error::Corrupt("unknown format or truncated blob".into()));
    }
    Aes256Gcm::new_from_slice(&key[..])
        .expect("key is 32 bytes")
        .decrypt(Nonce::from_slice(&blob[1..13]), Payload { msg: &blob[13..], aad })
        .map(Zeroizing::new)
        .map_err(|_| Error::Tampered)
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Result<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return Err(Error::Corrupt("odd-length hex".into()));
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| Error::Corrupt("bad hex".into())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_open_round_trip_and_rejects_tampering_and_wrong_aad() {
        let key = random_key();
        let blob = seal(&key, b"secret", b"slot-1");
        assert_eq!(&open(&key, &blob, b"slot-1").unwrap()[..], b"secret");

        let mut bad = blob.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(matches!(open(&key, &bad, b"slot-1"), Err(Error::Tampered)));
        assert!(matches!(open(&key, &blob, b"slot-2"), Err(Error::Tampered)));
        assert!(matches!(open(&random_key(), &blob, b"slot-1"), Err(Error::Tampered)));
    }

    #[test]
    fn subkeys_differ_by_label() {
        let vk = random_key();
        assert_ne!(subkey(&vk, b"v", "a")[..], subkey(&vk, b"v", "b")[..]);
        assert_eq!(subkey(&vk, b"v", "a")[..], subkey(&vk, b"v", "a")[..]);
    }

    #[test]
    fn hex_round_trip() {
        assert_eq!(unhex(&hex(&[0, 15, 255])).unwrap(), vec![0, 15, 255]);
    }
}
