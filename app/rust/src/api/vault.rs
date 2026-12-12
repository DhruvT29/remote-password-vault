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
    with(|v| Ok(v.device_name()?))
}

/// What a password card shows. The password itself stays in Rust (TECH-PLAN 6).
pub struct EntryCard {
    pub id: String,
    pub name: String,
    pub username: String,
    pub url: String,
    pub category: Option<String>,
    pub favourite: bool,
    pub weak: bool,
}

pub struct CategoryCard {
    pub id: String,
    pub name: String,
    pub colour: String,
    /// Entries in it, outside the trash.
    pub count: u32,
}

/// Entries outside the trash, by name; only those matching `query` (name, username, website, notes) when it isn't empty.
// shortcut: strength is recomputed on every call; cache it per (id, modified) if search lags past a few hundred entries.
pub fn entries(query: String) -> anyhow::Result<Vec<EntryCard>> {
    with(|v| {
        let found = match query.trim() {
            "" => v.entries()?.into_iter().filter(|(_, e)| e.trashed.is_none()).collect(),
            q => v.search(q)?,
        };
        Ok(found
            .into_iter()
            .map(|(id, e)| EntryCard {
                id,
                name: e.name.clone(),
                username: e.username.clone(),
                url: e.url.clone(),
                category: e.category.clone(),
                favourite: e.favourite,
                weak: !rpv_core::is_strong(&e.password),
            })
            .collect())
    })
}

/// Password categories in their saved order, with how many entries each holds.
pub fn categories() -> anyhow::Result<Vec<CategoryCard>> {
    with(|v| {
        let live: Vec<_> = v.entries()?.into_iter().filter(|(_, e)| e.trashed.is_none()).collect();
        Ok(v.categories()?
            .into_iter()
            .map(|(id, c)| CategoryCard {
                count: live.iter().filter(|(_, e)| e.category.as_deref() == Some(id.as_str())).count() as u32,
                name: c.name.clone(),
                colour: c.colour.clone(),
                id,
            })
            .collect())
    })
}

/// Recently used entry ids, newest first (this device only).
pub fn recent() -> anyhow::Result<Vec<String>> {
    with(|v| Ok(v.recent()?))
}

pub fn set_favourite(id: String, favourite: bool) -> anyhow::Result<()> {
    with(|v| {
        let mut e = v.entry(&id)?;
        e.favourite = favourite;
        Ok(v.update_entry(&id, e)?)
    })
}

/// Copies an entry's password and notes the use. On Windows it's written here, kept out of clipboard
/// history and the cloud clipboard, and None comes back. Elsewhere the password comes back for Flutter to copy.
pub fn copy_password(id: String) -> anyhow::Result<Option<String>> {
    with(|v| {
        let e = v.entry(&id)?;
        v.mark_used(&id)?;
        #[cfg(windows)]
        {
            crate::clipboard::copy_private(&e.password)?;
            Ok(None)
        }
        #[cfg(not(windows))]
        Ok(Some(e.password.clone()))
    })
}

/// Empties the clipboard if it still holds the password copied here last. Windows only; Flutter does it elsewhere.
#[flutter_rust_bridge::frb(sync)]
pub fn clear_clipboard() {
    #[cfg(windows)]
    crate::clipboard::clear_if_ours();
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

fn with<T>(f: impl FnOnce(&Vault) -> anyhow::Result<T>) -> anyhow::Result<T> {
    let s = session();
    let s = s.as_ref().ok_or_else(|| anyhow::anyhow!("the vault is locked"))?;
    f(&s.vault)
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
        // Cards: weak flag, category counts, search, favourites, recently used.
        let (work, gh, bank) = with(|v| {
            let work = v.add_category("Work", "#00ff88")?;
            let mut e = rpv_core::Entry::default();
            (e.name, e.username, e.password, e.category) = ("GitHub".into(), "me@work".into(), "x7#Lq9!vR2@mZ4$w".into(), Some(work.clone()));
            let gh = v.add_entry(e)?;
            let mut e = rpv_core::Entry::default();
            (e.name, e.password) = ("Bank".into(), "password1".into());
            Ok((work, gh, v.add_entry(e)?))
        })
        .unwrap();
        let all = entries(String::new()).unwrap();
        assert_eq!(all.iter().map(|c| (c.name.as_str(), c.weak)).collect::<Vec<_>>(), [("Bank", true), ("GitHub", false)]);
        assert_eq!(entries("WORK".into()).unwrap().iter().map(|c| c.id.clone()).collect::<Vec<_>>(), [gh.clone()]);
        let cats = categories().unwrap();
        assert_eq!((cats[0].id.as_str(), cats[0].count), (work.as_str(), 1));
        set_favourite(bank.clone(), true).unwrap();
        assert!(entries(String::new()).unwrap().iter().any(|c| c.id == bank && c.favourite));
        with(|v| Ok(v.mark_used(&gh)?)).unwrap();
        assert_eq!(recent().unwrap(), [gh]);

        SESSION.lock().unwrap().as_mut().unwrap().deadline = SystemTime::now(); // time's up
        assert!(device_name().is_err());
        assert!(SESSION.lock().unwrap().is_none(), "expired session must be dropped, wiping the keys");

        std::fs::remove_dir_all(dir).unwrap();
    }
}
