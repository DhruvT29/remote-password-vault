//! The vault: key file, encrypted SQLite records, entries, categories, versions and trash.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::crypto::{self, hex, unhex, KdfParams, Key};
use crate::{Error, Result};

pub const MIN_PASSWORD_CHARS: usize = 12;
const KEEP_VERSIONS: usize = 5;
const KEY_FILE: &str = "vault.key";
const DB_FILE: &str = "vault.db";

const ENTRY: i64 = 1;
const CATEGORY: i64 = 2;
const DEVICE: i64 = 3;

/// A password entry. Wiped from memory when dropped.
#[derive(Clone, Default, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Entry {
    pub name: String,
    pub username: String,
    pub password: String,
    pub url: String,
    pub notes: String,
    /// Category id; one that no longer exists reads as uncategorised.
    pub category: Option<String>,
    pub favourite: bool,
    pub created: i64,
    pub modified: i64,
    pub trashed: Option<i64>,
    /// Up to the last five earlier versions, newest first.
    pub history: Vec<Snapshot>,
}

#[derive(Clone, Default, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Snapshot {
    pub name: String,
    pub username: String,
    pub password: String,
    pub url: String,
    pub notes: String,
    pub category: Option<String>,
    pub modified: i64,
}

impl Entry {
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            name: self.name.clone(),
            username: self.username.clone(),
            password: self.password.clone(),
            url: self.url.clone(),
            notes: self.notes.clone(),
            category: self.category.clone(),
            modified: self.modified,
        }
    }

    fn same_content(&self, o: &Entry) -> bool {
        (&self.name, &self.username, &self.password, &self.url, &self.notes, &self.category)
            == (&o.name, &o.username, &o.password, &o.url, &o.notes, &o.category)
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Category {
    pub name: String,
    pub colour: String,
    pub position: i64,
}

#[derive(Serialize, Deserialize)]
struct Device {
    name: String,
}

#[derive(Serialize, Deserialize)]
struct KeyFile {
    format: u8,
    vault_id: String,
    kdf: KdfParams,
    salt: String,
    wrapped: String,
}

/// An unlocked vault. Dropping it locks: the keys are wiped.
pub struct Vault {
    db: Connection,
    vault_id: String,
    device_id: String,
    #[allow(dead_code)] // kept for later steps: master password change, sync and backup subkeys
    vk: Key,
    records_key: Key,
}

impl Vault {
    pub fn exists(dir: &Path) -> bool {
        dir.join(KEY_FILE).exists()
    }

    pub fn create(dir: &Path, password: &str, device_name: &str) -> Result<Vault> {
        Self::create_with(dir, password, device_name, KdfParams::DEFAULT)
    }

    /// `create` with chosen Argon2 settings (tests use light ones).
    pub fn create_with(dir: &Path, password: &str, device_name: &str, kdf: KdfParams) -> Result<Vault> {
        if Self::exists(dir) {
            return Err(Error::Exists);
        }
        if password.chars().count() < MIN_PASSWORD_CHARS {
            return Err(Error::Invalid(format!("the master password needs at least {MIN_PASSWORD_CHARS} characters")));
        }
        let device_name = device_name.trim();
        if device_name.is_empty() {
            return Err(Error::Invalid("the device needs a name".into()));
        }
        fs::create_dir_all(dir)?;
        let db_path = dir.join(DB_FILE);
        for leftover in [DB_FILE, "vault.db-wal", "vault.db-shm"] {
            // An earlier setup that never wrote its key file left an unopenable database behind.
            let _ = fs::remove_file(dir.join(leftover));
        }

        let vault_id = hex(&crypto::random::<16>());
        let salt = crypto::random::<16>();
        let vk = crypto::random_key();
        let kek = crypto::derive_kek(password, &salt, kdf)?;
        let wrapped = crypto::seal(&kek, &vk[..], wrap_aad(&vault_id).as_bytes());

        let vault = Self::open_db(&db_path, vault_id.clone(), vk)?;
        vault.put(&vault.device_id.clone(), DEVICE, None, Some(&Device { name: device_name.into() }))?;

        // Key file last: the vault only exists once everything it needs is on disk.
        let kf = KeyFile { format: 1, vault_id: vault_id.clone(), kdf, salt: hex(&salt), wrapped: hex(&wrapped) };
        write_atomic(&dir.join(KEY_FILE), &serde_json::to_vec_pretty(&kf)?)?;
        Ok(vault)
    }

    /// A wrong password fails the key's integrity check and gives `Error::WrongPassword`.
    pub fn unlock(dir: &Path, password: &str) -> Result<Vault> {
        let kf: KeyFile = serde_json::from_slice(&fs::read(dir.join(KEY_FILE))?)?;
        if kf.format != 1 {
            return Err(Error::Corrupt(format!("unknown key file format {}", kf.format)));
        }
        let kek = crypto::derive_kek(password, &unhex(&kf.salt)?, kf.kdf)?;
        let raw = crypto::open(&kek, &unhex(&kf.wrapped)?, wrap_aad(&kf.vault_id).as_bytes()).map_err(|e| match e {
            Error::Tampered => Error::WrongPassword,
            e => e,
        })?;
        let vk: Key = Zeroizing::new(raw[..].try_into().map_err(|_| Error::Corrupt("vault key has the wrong length".into()))?);
        Self::open_db(&dir.join(DB_FILE), kf.vault_id, vk)
    }

    fn open_db(path: &Path, vault_id: String, vk: Key) -> Result<Vault> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS records(id TEXT PRIMARY KEY, kind INTEGER NOT NULL, rev TEXT NOT NULL,
                 base_rev TEXT, deleted INTEGER NOT NULL DEFAULT 0, blob BLOB);
             CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT NOT NULL);",
        )?;
        let device_id = match db.query_row("SELECT v FROM meta WHERE k='device_id'", [], |r| r.get::<_, String>(0)).optional()? {
            Some(d) => d,
            None => {
                let d = hex(&crypto::random::<16>());
                db.execute("INSERT INTO meta(k, v) VALUES('device_id', ?1)", [&d])?;
                d
            }
        };
        let records_key = crypto::subkey(&vk, vault_id.as_bytes(), "rpv records v1");
        Ok(Vault { db, vault_id, device_id, vk, records_key })
    }

    pub fn device_name(&self) -> Result<String> {
        Ok(self.get::<Device>(&self.device_id, DEVICE)?.0.name)
    }

    // ---- entries ----

    pub fn add_entry(&self, mut e: Entry) -> Result<String> {
        check_name(&e.name, "an entry")?;
        let now = now_secs();
        (e.created, e.modified, e.trashed) = (now, now, None);
        e.history.clear();
        let id = hex(&crypto::random::<16>());
        self.put(&id, ENTRY, None, Some(&e))?;
        Ok(id)
    }

    pub fn entry(&self, id: &str) -> Result<Entry> {
        Ok(self.get(id, ENTRY)?.0)
    }

    /// Every entry, trashed ones included, sorted by name.
    pub fn entries(&self) -> Result<Vec<(String, Entry)>> {
        let mut v = self.all::<Entry>(ENTRY)?;
        v.sort_by_key(|(_, e)| e.name.to_lowercase());
        Ok(v)
    }

    /// Saves edits. If anything other than the favourite flag changed, the previous content
    /// becomes one of the last five versions. Trash state and history are managed here, not by the caller.
    pub fn update_entry(&self, id: &str, mut e: Entry) -> Result<()> {
        check_name(&e.name, "an entry")?;
        let (old, rev) = self.get::<Entry>(id, ENTRY)?;
        (e.created, e.trashed, e.history) = (old.created, old.trashed, old.history.clone());
        if old.same_content(&e) {
            e.modified = old.modified;
        } else {
            e.history.insert(0, old.snapshot());
            e.history.truncate(KEEP_VERSIONS);
            e.modified = now_secs();
        }
        self.put(id, ENTRY, Some(&rev), Some(&e))
    }

    pub fn trash(&self, id: &str) -> Result<()> {
        self.set_trashed(id, Some(now_secs()))
    }

    pub fn restore(&self, id: &str) -> Result<()> {
        self.set_trashed(id, None)
    }

    fn set_trashed(&self, id: &str, when: Option<i64>) -> Result<()> {
        let (mut e, rev) = self.get::<Entry>(id, ENTRY)?;
        e.trashed = when;
        self.put(id, ENTRY, Some(&rev), Some(&e))
    }

    /// Deletes a trashed entry for good. Only a tombstone (id and revision) remains, so sync can't bring it back.
    pub fn purge(&self, id: &str) -> Result<()> {
        let (e, rev) = self.get::<Entry>(id, ENTRY)?;
        if e.trashed.is_none() {
            return Err(Error::Invalid("move it to the trash first".into()));
        }
        self.put::<()>(id, ENTRY, Some(&rev), None)
    }

    pub fn empty_trash(&self) -> Result<usize> {
        let ids: Vec<String> = self.entries()?.into_iter().filter(|(_, e)| e.trashed.is_some()).map(|(id, _)| id).collect();
        for id in &ids {
            self.purge(id)?;
        }
        Ok(ids.len())
    }

    /// Entries outside the trash whose name, username, website or notes contain `q`, ignoring case.
    pub fn search(&self, q: &str) -> Result<Vec<(String, Entry)>> {
        let q = q.to_lowercase();
        Ok(self
            .entries()?
            .into_iter()
            .filter(|(_, e)| e.trashed.is_none() && [&e.name, &e.username, &e.url, &e.notes].iter().any(|f| Zeroizing::new(f.to_lowercase()).contains(&q)))
            .collect())
    }

    // ---- categories ----

    pub fn add_category(&self, name: &str, colour: &str) -> Result<String> {
        let existing = self.categories()?;
        self.check_category_name(name, None, &existing)?;
        let id = hex(&crypto::random::<16>());
        let c = Category { name: name.trim().into(), colour: colour.into(), position: existing.len() as i64 };
        self.put(&id, CATEGORY, None, Some(&c))?;
        Ok(id)
    }

    /// Sorted by position.
    pub fn categories(&self) -> Result<Vec<(String, Category)>> {
        let mut v = self.all::<Category>(CATEGORY)?;
        v.sort_by_key(|(_, c)| c.position);
        Ok(v)
    }

    pub fn update_category(&self, id: &str, mut c: Category) -> Result<()> {
        let (_, rev) = self.get::<Category>(id, CATEGORY)?;
        self.check_category_name(&c.name, Some(id), &self.categories()?)?;
        c.name = c.name.trim().into();
        self.put(id, CATEGORY, Some(&rev), Some(&c))
    }

    /// Entries in a deleted category read as uncategorised; they aren't rewritten.
    pub fn delete_category(&self, id: &str) -> Result<()> {
        let (_, rev) = self.get::<Category>(id, CATEGORY)?;
        self.put::<()>(id, CATEGORY, Some(&rev), None)
    }

    fn check_category_name(&self, name: &str, skip: Option<&str>, existing: &[(String, Category)]) -> Result<()> {
        check_name(name, "a category")?;
        let taken = existing.iter().any(|(id, c)| Some(id.as_str()) != skip && c.name.eq_ignore_ascii_case(name.trim()));
        if taken { Err(Error::Invalid(format!("a category called '{}' already exists", name.trim()))) } else { Ok(()) }
    }

    // ---- records ----

    /// Writes a record with a new revision; `None` payload leaves a tombstone.
    fn put<T: Serialize>(&self, id: &str, kind: i64, base_rev: Option<&str>, payload: Option<&T>) -> Result<()> {
        let rev = self.next_rev()?;
        let blob = match payload {
            Some(p) => Some(crypto::seal(&self.records_key, &Zeroizing::new(serde_json::to_vec(p)?), self.aad(id, kind, &rev).as_bytes())),
            None => None,
        };
        self.db.execute(
            "INSERT INTO records(id, kind, rev, base_rev, deleted, blob) VALUES(?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET rev=excluded.rev, base_rev=excluded.base_rev, deleted=excluded.deleted, blob=excluded.blob",
            params![id, kind, rev, base_rev, blob.is_none(), blob],
        )?;
        Ok(())
    }

    fn get<T: DeserializeOwned>(&self, id: &str, kind: i64) -> Result<(T, String)> {
        let (rev, blob): (String, Vec<u8>) = self
            .db
            .query_row("SELECT rev, blob FROM records WHERE id=?1 AND kind=?2 AND deleted=0", params![id, kind], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or(Error::NotFound)?;
        let plain = crypto::open(&self.records_key, &blob, self.aad(id, kind, &rev).as_bytes())?;
        Ok((serde_json::from_slice(&plain)?, rev))
    }

    fn all<T: DeserializeOwned>(&self, kind: i64) -> Result<Vec<(String, T)>> {
        let mut st = self.db.prepare("SELECT id, rev, blob FROM records WHERE kind=?1 AND deleted=0")?;
        let rows = st.query_map([kind], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Vec<u8>>(2)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (id, rev, blob) = row?;
            let plain = crypto::open(&self.records_key, &blob, self.aad(&id, kind, &rev).as_bytes())?;
            out.push((id, serde_json::from_slice(&plain)?));
        }
        Ok(out)
    }

    /// Binds a payload to its vault, record, kind and revision, so it can't be moved or replayed.
    fn aad(&self, id: &str, kind: i64, rev: &str) -> String {
        format!("{}|{id}|{kind}|{rev}", self.vault_id)
    }

    /// Hybrid logical clock: wall-clock milliseconds, a counter for ties or a clock that went back, and the device id.
    /// shortcut: doesn't merge clocks from other devices yet; B5 (sync) adds that.
    fn next_rev(&self) -> Result<String> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let last: Option<String> = self.db.query_row("SELECT v FROM meta WHERE k='last_rev'", [], |r| r.get(0)).optional()?;
        let parsed = last.as_deref().and_then(|r| {
            let mut it = r.splitn(3, '-');
            Some((it.next()?.parse::<u64>().ok()?, it.next()?.parse::<u32>().ok()?))
        });
        let (ms, n) = match parsed {
            Some((lms, ln)) if lms >= now => (lms, ln + 1),
            _ => (now, 0),
        };
        let rev = format!("{ms:013}-{n:06}-{}", self.device_id);
        self.db.execute("INSERT INTO meta(k, v) VALUES('last_rev', ?1) ON CONFLICT(k) DO UPDATE SET v=excluded.v", [&rev])?;
        Ok(rev)
    }
}

fn wrap_aad(vault_id: &str) -> String {
    format!("rpv/vault-key/v1|{vault_id}")
}

fn check_name(name: &str, what: &str) -> Result<()> {
    if name.trim().is_empty() { Err(Error::Invalid(format!("{what} needs a name"))) } else { Ok(()) }
}

fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Write to a temporary file, then rename over the target, so a crash never leaves half a file.
fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = fs::File::create(&tmp)?;
    std::io::Write::write_all(&mut f, data)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const FAST: KdfParams = KdfParams { m_kib: 64, t: 1, p: 1 };
    const PW: &str = "correct horse battery";

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn temp() -> Temp {
        Temp(std::env::temp_dir().join(format!("rpv-test-{}", hex(&crypto::random::<8>()))))
    }
    fn sample(name: &str) -> Entry {
        let mut e = Entry::default();
        e.name = name.into();
        e.username = "you@example.com".into();
        e.password = "first-password".into();
        e
    }

    #[test]
    fn create_unlock_and_wrong_password() {
        let t = temp();
        let v = Vault::create_with(&t.0, PW, "My PC", FAST).unwrap();
        let id = v.add_entry(sample("GitHub")).unwrap();
        drop(v);

        assert!(matches!(Vault::unlock(&t.0, "not the password"), Err(Error::WrongPassword)));
        let v = Vault::unlock(&t.0, PW).unwrap();
        let e = v.entry(&id).unwrap();
        assert_eq!((e.name.as_str(), e.password.as_str()), ("GitHub", "first-password"));
        assert_eq!(v.device_name().unwrap(), "My PC");
        assert!(matches!(Vault::create_with(&t.0, PW, "again", FAST), Err(Error::Exists)));
    }

    #[test]
    fn setup_validation() {
        let t = temp();
        assert!(matches!(Vault::create_with(&t.0, "elevenchars", "PC", FAST), Err(Error::Invalid(_))));
        assert!(matches!(Vault::create_with(&t.0, PW, "  ", FAST), Err(Error::Invalid(_))));
        assert!(!Vault::exists(&t.0));
    }

    #[test]
    fn edits_keep_last_five_versions_and_favourite_is_not_a_version() {
        let t = temp();
        let v = Vault::create_with(&t.0, PW, "PC", FAST).unwrap();
        let id = v.add_entry(sample("Bank")).unwrap();
        for i in 1..=7 {
            let mut e = v.entry(&id).unwrap();
            e.password = format!("password-{i}");
            v.update_entry(&id, e).unwrap();
        }
        let mut e = v.entry(&id).unwrap();
        assert_eq!(e.history.len(), 5);
        assert_eq!(e.history[0].password, "password-6");
        assert_eq!(e.history[4].password, "password-2");

        e.favourite = true;
        v.update_entry(&id, e).unwrap();
        let e = v.entry(&id).unwrap();
        assert!(e.favourite);
        assert_eq!(e.history[0].password, "password-6");
    }

    #[test]
    fn trash_restore_purge_leaves_tombstone() {
        let t = temp();
        let v = Vault::create_with(&t.0, PW, "PC", FAST).unwrap();
        let a = v.add_entry(sample("Alpha")).unwrap();
        let b = v.add_entry(sample("Beta")).unwrap();

        assert!(matches!(v.purge(&a), Err(Error::Invalid(_))));
        v.trash(&a).unwrap();
        assert_eq!(v.search("alpha").unwrap().len(), 0);
        v.restore(&a).unwrap();
        assert_eq!(v.search("ALPHA").unwrap().len(), 1);

        v.trash(&a).unwrap();
        v.purge(&a).unwrap();
        assert!(matches!(v.entry(&a), Err(Error::NotFound)));
        let (deleted, blob): (bool, Option<Vec<u8>>) =
            v.db.query_row("SELECT deleted, blob FROM records WHERE id=?1", [&a], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert!(deleted && blob.is_none());

        v.trash(&b).unwrap();
        assert_eq!(v.empty_trash().unwrap(), 1);
        assert_eq!(v.entries().unwrap().len(), 0);
    }

    #[test]
    fn tampered_or_moved_records_are_rejected() {
        let t = temp();
        let v = Vault::create_with(&t.0, PW, "PC", FAST).unwrap();
        let a = v.add_entry(sample("Alpha")).unwrap();
        let b = v.add_entry(sample("Beta")).unwrap();

        // Move Alpha's ciphertext into Beta's row: the associated data no longer matches.
        v.db.execute("UPDATE records SET blob=(SELECT blob FROM records WHERE id=?1) WHERE id=?2", [&a, &b]).unwrap();
        assert!(matches!(v.entry(&b), Err(Error::Tampered)));

        let mut blob: Vec<u8> = v.db.query_row("SELECT blob FROM records WHERE id=?1", [&a], |r| r.get(0)).unwrap();
        blob[20] ^= 1;
        v.db.execute("UPDATE records SET blob=?1 WHERE id=?2", params![blob, a]).unwrap();
        assert!(matches!(v.entry(&a), Err(Error::Tampered)));
    }

    #[test]
    fn categories_and_revisions() {
        let t = temp();
        let v = Vault::create_with(&t.0, PW, "PC", FAST).unwrap();
        let work = v.add_category("Work", "#00ff88").unwrap();
        assert!(matches!(v.add_category("work", ""), Err(Error::Invalid(_))));
        let home = v.add_category("Home", "").unwrap();

        let mut c = v.categories().unwrap()[0].1.clone();
        c.name = "Office".into();
        v.update_category(&work, c).unwrap();
        assert_eq!(v.categories().unwrap()[0].1.name, "Office");

        let mut e = sample("Mail");
        e.category = Some(home.clone());
        let id = v.add_entry(e).unwrap();
        v.delete_category(&home).unwrap();
        assert_eq!(v.categories().unwrap().len(), 1);
        assert_eq!(v.entry(&id).unwrap().category, Some(home)); // dangling id reads as uncategorised in the UI

        let r1 = v.next_rev().unwrap();
        let r2 = v.next_rev().unwrap();
        assert!(r2 > r1);
        let base: Option<String> = v.db.query_row("SELECT base_rev FROM records WHERE id=?1", [&work], |r| r.get(0)).unwrap();
        assert!(base.is_some());
    }
}
