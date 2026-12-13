//! Remote Password Vault core: encryption, storage and the vault API shared by every app.

mod backup;
mod crypto;
mod files;
mod generator;
mod import;
mod link;
mod net;
mod remote;
mod sync;
mod vault;
mod wifi;
mod wire;

pub use backup::RestoreItem;
pub use crypto::KdfParams;
pub use files::{Image, MAX_FILE_BYTES};
pub use generator::{generate, is_strong, strength};
pub use import::import_vault_py;
pub use link::{link_invite_receiver, link_join, link_receive, LinkInvite};
pub use sync::{Conflict, SyncReport};
pub use vault::{Category, DeviceInfo, Entry, Snapshot, Vault, MIN_PASSWORD_CHARS};
pub use wifi::{wifi_accept, wifi_listener, WifiAdvert, WifiPeer};

#[cfg(test)]
mod testutil {
    use std::path::PathBuf;

    pub const FAST: crate::KdfParams = crate::KdfParams { m_kib: 64, t: 1, p: 1 };
    pub const PW: &str = "correct horse battery";

    /// A temporary folder, removed when dropped.
    pub struct Temp(pub PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    pub fn temp() -> Temp {
        Temp(std::env::temp_dir().join(format!("rpv-test-{}", crate::crypto::hex(&crate::crypto::random::<8>()))))
    }
}

#[derive(Debug)]
pub enum Error {
    WrongPassword,
    /// Authentication failed: the data was changed, damaged or moved.
    Tampered,
    Corrupt(String),
    Invalid(String),
    NotFound,
    Exists,
    /// Another device or GitHub couldn't be reached, or refused.
    Network(String),
    Io(std::io::Error),
    Db(rusqlite::Error),
    Json(serde_json::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::WrongPassword => write!(f, "wrong password"),
            Error::Tampered => write!(f, "data failed its integrity check (changed or damaged)"),
            Error::Corrupt(m) => write!(f, "corrupt vault data: {m}"),
            Error::Invalid(m) => write!(f, "{m}"),
            Error::NotFound => write!(f, "not found"),
            Error::Exists => write!(f, "a vault already exists here"),
            Error::Network(m) => write!(f, "{m}"),
            Error::Io(e) => write!(f, "file error: {e}"),
            Error::Db(e) => write!(f, "database error: {e}"),
            Error::Json(e) => write!(f, "data error: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self { Error::Io(e) }
}
impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self { Error::Db(e) }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self { Error::Json(e) }
}

pub type Result<T> = std::result::Result<T, Error>;
