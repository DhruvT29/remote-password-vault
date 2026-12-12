//! What Flutter calls. Holds the one open vault and its auto-lock deadline (TECH-PLAN 6).
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use rpv_core::Vault;

/// FEATURES 8: the vault locks 15 minutes after unlocking, used or not.
const AUTO_LOCK: Duration = Duration::from_secs(15 * 60);

struct Session {
    vault: Vault,
    // Wall clock, not Instant: Android's monotonic clock stops in deep sleep, which would stretch the 15 minutes.
    deadline: SystemTime,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

#[flutter_rust_bridge::frb(init)]
pub fn init_app() {
    flutter_rust_bridge::setup_default_user_utils();
}

#[flutter_rust_bridge::frb(sync)]
pub fn vault_exists(dir: String) -> bool {
    Vault::exists(Path::new(&dir))
}

#[flutter_rust_bridge::frb(sync)]
pub fn min_password_chars() -> u32 {
    rpv_core::MIN_PASSWORD_CHARS as u32
}

/// First setup: makes the vault and opens it.
pub fn create_vault(dir: String, device_name: String, password: String) -> anyhow::Result<()> {
    open(Vault::create(Path::new(&dir), &password, &device_name)?);
    Ok(())
}

pub fn unlock(dir: String, password: String) -> anyhow::Result<()> {
    open(Vault::unlock(Path::new(&dir), &password)?);
    Ok(())
}

/// Drops the vault, which wipes its keys.
#[flutter_rust_bridge::frb(sync)]
pub fn lock() {
    *session() = None;
}

/// Seconds until auto-lock, rounded up. 0 means locked: the keys are already gone.
#[flutter_rust_bridge::frb(sync)]
pub fn seconds_left() -> u32 {
    session()
        .as_ref()
        .and_then(|s| s.deadline.duration_since(SystemTime::now()).ok())
        .map_or(0, |d| d.as_millis().div_ceil(1000) as u32)
}

#[flutter_rust_bridge::frb(sync)]
pub fn device_name() -> anyhow::Result<String> {
    with(|v| v.device_name())
}

fn open(vault: Vault) {
    *session() = Some(Session { vault, deadline: SystemTime::now() + auto_lock() });
}

fn auto_lock() -> Duration {
    // Preview aid: debug builds can shorten it, e.g. RPV_AUTO_LOCK_SECS=90. Release builds ignore this.
    #[cfg(debug_assertions)]
    if let Some(secs) = std::env::var("RPV_AUTO_LOCK_SECS").ok().and_then(|s| s.parse().ok()) {
        return Duration::from_secs(secs);
    }
    AUTO_LOCK
}

/// The open session, wiped first if its time is up, so no call can outlive the deadline.
fn session() -> MutexGuard<'static, Option<Session>> {
    let mut s = SESSION.lock().unwrap_or_else(|e| e.into_inner());
    if s.as_ref().is_some_and(|s| s.deadline <= SystemTime::now()) {
        *s = None;
    }
    s
}

fn with<T>(f: impl FnOnce(&Vault) -> rpv_core::Result<T>) -> anyhow::Result<T> {
    let s = session();
    let s = s.as_ref().ok_or_else(|| anyhow::anyhow!("the vault is locked"))?;
    Ok(f(&s.vault)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_locks_on_request_and_at_the_deadline() {
        let dir = std::env::temp_dir().join(format!("rpv-bridge-{}", std::process::id()));
        let d = dir.to_string_lossy().to_string();
        let pw = "correct horse battery".to_string();

        assert!(!vault_exists(d.clone()));
        create_vault(d.clone(), "PC".into(), pw.clone()).unwrap();
        assert!(vault_exists(d.clone()));
        assert_eq!(device_name().unwrap(), "PC");
        assert!(seconds_left() > 14 * 60);

        lock();
        assert_eq!(seconds_left(), 0);
        assert!(device_name().is_err());
        assert_eq!(unlock(d.clone(), "wrong password!!".into()).unwrap_err().to_string(), "wrong password");

        unlock(d.clone(), pw).unwrap();
        SESSION.lock().unwrap().as_mut().unwrap().deadline = SystemTime::now(); // time's up
        assert!(device_name().is_err());
        assert!(SESSION.lock().unwrap().is_none(), "expired session must be dropped, wiping the keys");

        std::fs::remove_dir_all(dir).unwrap();
    }
}
