//! The Sync page (F8): GitHub setup, Sync now, the conflict picker, and the upload when the vault locks (TECH-PLAN 7).
//! Syncing talks to GitHub, so it never runs inside `with()`: it uses a second handle on the vault (`Vault::reopen`)
//! and drops it when the call returns. The token goes in and never comes back out.
use std::sync::Mutex;

use rpv_core::{Conflict, Entry, SyncReport, Vault};

use super::vault::with;

pub struct SyncResult {
    pub sent: u32,
    pub received: u32,
    pub conflicts: u32,
}

/// One version of a conflicted entry. No password: that is asked for separately, when revealed.
pub struct ConflictSide {
    pub name: String,
    pub username: String,
    pub url: String,
    pub notes: String,
    pub modified: i64,
}

pub struct ConflictCard {
    pub id: String,
    pub mine: ConflictSide,
    pub theirs: ConflictSide,
}

/// One sync at a time, so a sync at unlock and the upload of the lock before it never write the same file number.
pub(crate) static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// Tests sync through a folder instead of GitHub: the folder, and a pause before syncing (to prove the vault isn't held).
#[cfg(test)]
static TEST_STORE: Mutex<Option<(std::path::PathBuf, u64)>> = Mutex::new(None);

/// Saves the private repository ("owner/name") and its access token. Both are synced, encrypted, to every device.
pub fn set_github_sync(repo: String, token: String) -> anyhow::Result<()> {
    with(|v| Ok(v.set_github(&repo, &token)?))
}

/// The repository name only (the token is never returned).
pub fn github_repo_name() -> anyhow::Result<Option<String>> {
    with(|v| Ok(v.github_repo()?))
}

/// Downloads the other devices' changes, then uploads this device's.
pub fn sync_now() -> anyhow::Result<SyncResult> {
    let handle = with(|v| Ok(v.reopen()?))?;
    let report = run(&handle)?;
    drop(handle);
    Ok(SyncResult { sent: report.sent as u32, received: report.received as u32, conflicts: report.conflicts as u32 })
}

/// When this device last synced (Unix seconds).
pub fn last_sync_time() -> anyhow::Result<Option<i64>> {
    with(|v| match v.devices()?.into_iter().find(|d| d.this_device) {
        Some(me) => Ok(v.last_synced(&me.id)?),
        None => Ok(None),
    })
}

pub fn sync_conflicts() -> anyhow::Result<Vec<ConflictCard>> {
    with(|v| {
        Ok(v.conflicts()?
            .into_iter()
            .map(|Conflict { id, mine, theirs }| ConflictCard { id, mine: side(&mine), theirs: side(&theirs) })
            .collect())
    })
}

/// The password of one side of a conflict, for the eye button.
pub fn conflict_password(id: String, theirs: bool) -> anyhow::Result<String> {
    with(|v| {
        let c = v.conflicts()?.into_iter().find(|c| c.id == id).ok_or_else(|| anyhow::anyhow!("that conflict is already settled"))?;
        Ok(if theirs { c.theirs.password.clone() } else { c.mine.password.clone() })
    })
}

pub fn resolve_sync_conflict(id: String, keep_theirs: bool) -> anyhow::Result<()> {
    with(|v| Ok(v.resolve_conflict(&id, keep_theirs)?))
}

fn side(e: &Entry) -> ConflictSide {
    ConflictSide { name: e.name.clone(), username: e.username.clone(), url: e.url.clone(), notes: e.notes.clone(), modified: e.modified }
}

/// Runs a sync on a handle that is not the session's, so nothing else waits for it.
fn run(handle: &Vault) -> anyhow::Result<SyncReport> {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(test)]
    {
        if handle.github_repo()?.is_none() {
            anyhow::bail!("set up the GitHub repository first"); // like sync_github
        }
        let store = TEST_STORE.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let (dir, pause_ms) = store.ok_or_else(|| anyhow::anyhow!("tests never call GitHub"))?;
        std::thread::sleep(std::time::Duration::from_millis(pause_ms));
        return Ok(handle.sync_folder(&dir)?);
    }
    #[cfg(not(test))]
    Ok(handle.sync_github()?)
}

/// Called when a session ends (see `Drop for Session`): uploads this device's changes if a repository is set.
/// The uploading handle keeps its own copy of the keys until the upload ends, so they live a little past the lock
/// (seconds, or up to the network timeouts if GitHub is slow); then the handle is dropped and they are wiped.
/// A failed upload is silent: the next unlock or Sync now sends the same changes.
pub(crate) fn upload_on_lock(vault: &Vault) {
    if !matches!(vault.github_repo(), Ok(Some(_))) {
        return;
    }
    let Ok(handle) = vault.reopen() else { return };
    std::thread::spawn(move || {
        let _ = run(&handle);
        drop(handle);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::devices::tests::{answer, loopback};
    use crate::api::devices::{link_show_code, link_wait_and_send};
    use crate::api::passwords::{add_entry, entries, reveal_password, update_entry, EntryInput};
    use crate::api::vault::{create_vault, lock, unlock, TEST_SERIAL};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    const PW: &str = "correct horse battery";

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rpv-sync-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn input(name: &str, username: &str, password: &str) -> EntryInput {
        EntryInput { name: name.into(), username: username.into(), url: String::new(), notes: String::new(), category: None, password: Some(password.into()) }
    }

    fn edit(v: &Vault, id: &str, f: impl FnOnce(&mut Entry)) {
        let mut e = v.entry(id).unwrap();
        f(&mut e);
        v.update_entry(id, e).unwrap();
    }

    fn set_store(dir: &Path, pause_ms: u64) {
        *TEST_STORE.lock().unwrap() = Some((dir.to_path_buf(), pause_ms));
    }

    fn wait_for(what: &str, ok: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while !ok() {
            assert!(Instant::now() < end, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn sync_conflicts_and_upload_on_lock() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (a, b, store) = (temp("a"), temp("b"), temp("store"));
        create_vault(a.to_string_lossy().into(), "PC".into(), PW.into()).unwrap();
        set_store(&store, 0);

        // Nothing is uploaded on lock while no repository is set; Sync now asks for one first.
        assert!(sync_now().is_err() && github_repo_name().unwrap().is_none() && last_sync_time().unwrap().is_none());
        let id = add_entry(input("Bank", "me", "start-Pa55")).unwrap();
        lock();
        std::thread::sleep(Duration::from_millis(200));
        assert!(!store.join("devices").exists(), "no repository: nothing uploaded");
        unlock(a.to_string_lossy().into(), PW.into()).unwrap();

        // Link a phone (a second vault in this process), then set the repository.
        let qr = loopback(&link_show_code().unwrap());
        let sender = std::thread::spawn(|| link_wait_and_send(answer(true)));
        let phone = rpv_core::link_join(&b, &qr, "Phone", PW).unwrap();
        sender.join().unwrap().unwrap();
        assert!(set_github_sync("owner".into(), "tok".into()).is_err(), "owner/name needed");
        set_github_sync("https://github.com/me/vault.git".into(), "ghp_fake".into()).unwrap();
        assert_eq!(github_repo_name().unwrap().as_deref(), Some("me/vault"));

        // A change travels both ways.
        let r = sync_now().unwrap();
        assert!(r.sent > 0 && r.conflicts == 0);
        assert!(last_sync_time().unwrap().is_some());
        assert_eq!(phone.sync_folder(&store).unwrap().conflicts, 0);
        assert_eq!(phone.entry(&id).unwrap().password, "start-Pa55");
        edit(&phone, &id, |e| e.notes = "from the phone".into());
        phone.sync_folder(&store).unwrap();
        assert_eq!(sync_now().unwrap().received, 1);
        assert_eq!(entries(String::new()).unwrap()[0].id, id);
        assert!(sync_conflicts().unwrap().is_empty());

        // The same entry edited on both: a conflict, listed without passwords, and the chosen side wins.
        for keep_theirs in [false, true] {
            update_entry(id.clone(), input("Bank", "pc-user", "pc-Pa55")).unwrap();
            edit(&phone, &id, |e| (e.username, e.password) = ("phone-user".into(), "phone-Pa55".into()));
            phone.sync_folder(&store).unwrap();
            assert_eq!(sync_now().unwrap().conflicts, 1);
            let cards = sync_conflicts().unwrap();
            assert_eq!(cards.len(), 1);
            assert_eq!((cards[0].mine.username.as_str(), cards[0].theirs.username.as_str()), ("pc-user", "phone-user"));
            assert_eq!(conflict_password(id.clone(), false).unwrap(), "pc-Pa55");
            assert_eq!(conflict_password(id.clone(), true).unwrap(), "phone-Pa55");
            assert_eq!(reveal_password(id.clone()).unwrap(), "pc-Pa55", "until you pick, this device's version shows");
            resolve_sync_conflict(id.clone(), keep_theirs).unwrap();
            assert!(sync_conflicts().unwrap().is_empty() && conflict_password(id.clone(), true).is_err());
            let kept = if keep_theirs { "phone-Pa55" } else { "pc-Pa55" };
            assert_eq!(reveal_password(id.clone()).unwrap(), kept);
            sync_now().unwrap();
            phone.sync_folder(&store).unwrap();
            assert_eq!(phone.entry(&id).unwrap().password, kept, "the pick reaches the other device");
        }

        // The session lock is free while a sync runs.
        set_store(&store, 600);
        let slow = std::thread::spawn(sync_now);
        std::thread::sleep(Duration::from_millis(200));
        let started = Instant::now();
        assert_eq!(entries(String::new()).unwrap().len(), 1);
        assert!(started.elapsed() < Duration::from_millis(150), "a sync held the vault");
        slow.join().unwrap().unwrap();

        // Locking uploads what changed since, from a handle that outlives the session briefly.
        set_store(&store, 0);
        update_entry(id.clone(), input("Bank", "after-lock", "late-Pa55")).unwrap();
        lock();
        assert!(entries(String::new()).is_err(), "the session is gone at once");
        wait_for("the upload after lock", || phone.sync_folder(&store).is_ok_and(|r| r.received == 1));
        assert_eq!(phone.entry(&id).unwrap().password, "late-Pa55");

        drop(phone);
        for p in [a, b, store] {
            let _ = std::fs::remove_dir_all(p);
        }
    }
}
