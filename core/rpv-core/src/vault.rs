//! The vault: key file, encrypted SQLite records, entries, categories, devices, versions and trash.
//! Images, sync, linking and backups extend `Vault` in their own modules.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::crypto::{self, hex, unhex, KdfParams, Key};
use crate::files::Image;
use crate::{net, Error, Result};

pub const MIN_PASSWORD_CHARS: usize = 12;
const KEEP_VERSIONS: usize = 5;
/// How many recently used passwords the Passwords tab shows at the top.
const RECENT: usize = 5;
/// How many earlier revisions each record remembers, so sync can tell "older" from "edited at the same time".
const LINEAGE: usize = 10;
pub(crate) const KEY_FILE: &str = "vault.key";
const DB_FILE: &str = "vault.db";

pub(crate) const ENTRY: i64 = 1;
pub(crate) const CATEGORY: i64 = 2;
pub(crate) const DEVICE: i64 = 3;
pub(crate) const IMAGE: i64 = 4;
pub(crate) const IMAGE_CATEGORY: i64 = 5;
pub(crate) const SETTINGS: i64 = 6;
pub(crate) const KEYFILE: i64 = 7;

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

/// A password category (with colour) or an image category (colour unused).
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Category {
    pub name: String,
    pub colour: String,
    pub position: i64,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Device {
    pub name: String,
    /// X25519 public key that identifies the device during Wi-Fi sync.
    #[serde(default)]
    pub public_key: String,
}

#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub this_device: bool,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct KeyFile {
    pub format: u8,
    pub vault_id: String,
    pub kdf: KdfParams,
    pub salt: String,
    pub wrapped: String,
}

/// The synced copy of the key file, so a master password change reaches every device.
#[derive(Serialize, Deserialize)]
pub(crate) struct KeyFileRecord {
    pub kdf: KdfParams,
    pub salt: String,
    pub wrapped: String,
}

/// An unlocked vault. Dropping it locks: the keys are wiped.
pub struct Vault {
    pub(crate) db: Connection,
    pub(crate) dir: PathBuf,
    pub(crate) vault_id: String,
    pub(crate) device_id: String,
    pub(crate) vk: Key,
    pub(crate) records_key: Key,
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
        check_new_vault(dir)?;
        check_master_password(password)?;
        let device_name = device_name.trim();
        check_device_name(device_name, "the device")?;

        let vault_id = hex(&crypto::random::<16>());
        let salt = crypto::random::<16>();
        let vk = crypto::random_key();
        let kek = crypto::derive_kek(password, &salt, kdf)?;
        let wrapped = crypto::seal(&kek, &vk[..], wrap_aad(&vault_id).as_bytes());

        let vault = Self::open_db(dir, vault_id.clone(), vk, None)?;
        vault.set_meta("created", &now_secs().to_string())?;
        let public_key = vault.new_device_key()?;
        vault.put(&vault.device_id.clone(), DEVICE, Some(&Device { name: device_name.into(), public_key }))?;

        // Key file last: the vault only exists once everything it needs is on disk.
        let kf = KeyFile { format: 1, vault_id, kdf, salt: hex(&salt), wrapped: hex(&wrapped) };
        write_atomic(&dir.join(KEY_FILE), &serde_json::to_vec_pretty(&kf)?)?;
        Ok(vault)
    }

    /// A wrong password fails the key's integrity check and gives `Error::WrongPassword`.
    pub fn unlock(dir: &Path, password: &str) -> Result<Vault> {
        let kf = read_key_file(&fs::read(dir.join(KEY_FILE))?)?;
        let vk = unwrap_vault_key(&kf, password)?;
        Self::open_db(dir, kf.vault_id, vk, None)
    }

    /// Opens (creating if needed) the database. `device_id` is set on a fresh database (linking picks its own).
    pub(crate) fn open_db(dir: &Path, vault_id: String, vk: Key, device_id: Option<String>) -> Result<Vault> {
        fs::create_dir_all(dir)?;
        let db = Connection::open(dir.join(DB_FILE))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS records(id TEXT PRIMARY KEY, kind INTEGER NOT NULL, rev TEXT NOT NULL,
                 base_rev TEXT, deleted INTEGER NOT NULL DEFAULT 0, blob BLOB, seq INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS chunks(file_id TEXT NOT NULL, idx INTEGER NOT NULL, blob BLOB NOT NULL,
                 PRIMARY KEY(file_id, idx));
             CREATE TABLE IF NOT EXISTS conflicts(id TEXT PRIMARY KEY, kind INTEGER NOT NULL, rev TEXT NOT NULL,
                 base_rev TEXT, blob BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT NOT NULL);",
        )?;
        let device_id = match db.query_row("SELECT v FROM meta WHERE k='device_id'", [], |r| r.get::<_, String>(0)).optional()? {
            Some(d) => d,
            None => {
                let d = device_id.unwrap_or_else(|| hex(&crypto::random::<16>()));
                db.execute("INSERT INTO meta(k, v) VALUES('device_id', ?1)", [&d])?;
                d
            }
        };
        let records_key = crypto::subkey(&vk, vault_id.as_bytes(), "rpv records v1");
        Ok(Vault { db, dir: dir.to_path_buf(), vault_id, device_id, vk, records_key })
    }

    /// A second handle on this open vault (same keys and device, its own database connection), for long work such as
    /// linking or sync that must not hold the app's session lock. Drop it as soon as the work ends: it holds the keys.
    pub fn reopen(&self) -> Result<Vault> {
        Self::open_db(&self.dir, self.vault_id.clone(), self.vk.clone(), Some(self.device_id.clone()))
    }

    /// Changes the master password: the same vault key is re-wrapped, nothing else is re-encrypted.
    /// Other devices get the new key file through sync and ask for the new password at their next unlock.
    pub fn change_master_password(&self, current: &str, new: &str) -> Result<()> {
        check_master_password(new)?;
        let kf = read_key_file(&fs::read(self.dir.join(KEY_FILE))?)?;
        unwrap_vault_key(&kf, current)?;
        let salt = crypto::random::<16>();
        let kek = crypto::derive_kek(new, &salt, kf.kdf)?;
        let rec = KeyFileRecord { kdf: kf.kdf, salt: hex(&salt), wrapped: hex(&crypto::seal(&kek, &self.vk[..], wrap_aad(&self.vault_id).as_bytes())) };
        self.write_key_file(&rec)?;
        self.put("keyfile", KEYFILE, Some(&rec))
    }

    pub(crate) fn write_key_file(&self, rec: &KeyFileRecord) -> Result<()> {
        let kf = KeyFile { format: 1, vault_id: self.vault_id.clone(), kdf: rec.kdf, salt: rec.salt.clone(), wrapped: rec.wrapped.clone() };
        write_atomic(&self.dir.join(KEY_FILE), &serde_json::to_vec_pretty(&kf)?)
    }

    // ---- devices ----

    /// Makes this device's X25519 key pair, stores the private half encrypted, returns the public half (hex).
    pub(crate) fn new_device_key(&self) -> Result<String> {
        let (private, public) = net::keypair()?;
        self.store_device_key(&private)?;
        Ok(hex(&public))
    }

    pub(crate) fn store_device_key(&self, private: &[u8]) -> Result<()> {
        let sealed = crypto::seal(&self.subkey("rpv local v1"), private, self.device_key_aad().as_bytes());
        self.set_meta("device_key", &hex(&sealed))
    }

    pub(crate) fn device_private_key(&self) -> Result<Zeroizing<Vec<u8>>> {
        let sealed = self.meta("device_key")?.ok_or_else(|| Error::Corrupt("this device has no key".into()))?;
        crypto::open(&self.subkey("rpv local v1"), &unhex(&sealed)?, self.device_key_aad().as_bytes())
    }

    fn device_key_aad(&self) -> String {
        format!("rpv/device-key/v1|{}|{}", self.vault_id, self.device_id)
    }

    pub fn devices(&self) -> Result<Vec<DeviceInfo>> {
        let mut v: Vec<DeviceInfo> = self
            .all::<Device>(DEVICE)?
            .into_iter()
            .map(|(id, d)| DeviceInfo { this_device: id == self.device_id, id, name: d.name })
            .collect();
        v.sort_by_key(|d| d.name.to_lowercase());
        Ok(v)
    }

    pub(crate) fn device_keys(&self) -> Result<Vec<(String, String)>> {
        Ok(self.all::<Device>(DEVICE)?.into_iter().map(|(id, d)| (id, d.public_key)).collect())
    }

    pub fn device_name(&self) -> Result<String> {
        Ok(self.get::<Device>(&self.device_id, DEVICE)?.name)
    }

    /// Renames this device; names are unique among your devices.
    pub fn rename_device(&self, name: &str) -> Result<()> {
        let name = name.trim();
        check_device_name(name, "the device")?;
        if self.devices()?.iter().any(|d| !d.this_device && d.name.eq_ignore_ascii_case(name)) {
            return Err(Error::Invalid(format!("another device is already called '{name}'")));
        }
        let mut d = self.get::<Device>(&self.device_id, DEVICE)?;
        d.name = name.into();
        self.put(&self.device_id.clone(), DEVICE, Some(&d))
    }

    // ---- entries ----

    /// Dates left at 0 become now (imports pass their original dates).
    pub fn add_entry(&self, mut e: Entry) -> Result<String> {
        check_name(&e.name, "an entry")?;
        if e.created == 0 {
            e.created = now_secs();
        }
        e.modified = e.modified.max(e.created);
        e.trashed = None;
        e.history.clear();
        let id = hex(&crypto::random::<16>());
        self.put(&id, ENTRY, Some(&e))?;
        Ok(id)
    }

    pub fn entry(&self, id: &str) -> Result<Entry> {
        self.get(id, ENTRY)
    }

    /// Every entry, trashed ones included, sorted by name.
    pub fn entries(&self) -> Result<Vec<(String, Entry)>> {
        let mut v = self.all::<Entry>(ENTRY)?;
        v.sort_by_key(|(_, e)| e.name.to_lowercase());
        Ok(v)
    }

    /// Notes that an entry was just used (its password copied). Kept on this device only, never synced,
    /// so using a password doesn't create a change for other devices.
    pub fn mark_used(&self, id: &str) -> Result<()> {
        let mut ids: Vec<String> = self.recent()?.into_iter().filter(|r| r != id).collect();
        ids.insert(0, id.into());
        ids.truncate(RECENT);
        self.set_meta("recent", &ids.join(","))
    }

    /// Recently used entry ids, newest first. May name entries trashed or deleted since; match them against the list.
    pub fn recent(&self) -> Result<Vec<String>> {
        Ok(self.meta("recent")?.unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(String::from).collect())
    }

    /// Keeps an unsaved form (FEATURES 25), encrypted, on this device only, until `take_draft`. Replaces any earlier one.
    pub fn save_draft(&self, data: &[u8]) -> Result<()> {
        let sealed = crypto::seal(&self.subkey("rpv local v1"), data, self.draft_aad().as_bytes());
        self.set_meta("draft", &hex(&sealed))
    }

    /// The saved draft, if any; it's removed as it's read.
    pub fn take_draft(&self) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let Some(sealed) = self.meta("draft")? else { return Ok(None) };
        self.db.execute("DELETE FROM meta WHERE k='draft'", [])?;
        Ok(Some(crypto::open(&self.subkey("rpv local v1"), &unhex(&sealed)?, self.draft_aad().as_bytes())?))
    }

    fn draft_aad(&self) -> String {
        format!("rpv/draft/v1|{}|{}", self.vault_id, self.device_id)
    }

    /// Saves edits. If anything other than the favourite flag changed, the previous content
    /// becomes one of the last five versions. Trash state and history are managed here, not by the caller.
    pub fn update_entry(&self, id: &str, mut e: Entry) -> Result<()> {
        check_name(&e.name, "an entry")?;
        let old = self.get::<Entry>(id, ENTRY)?;
        (e.created, e.trashed, e.history) = (old.created, old.trashed, old.history.clone());
        if old.same_content(&e) {
            e.modified = old.modified;
        } else {
            e.history.insert(0, old.snapshot());
            e.history.truncate(KEEP_VERSIONS);
            e.modified = now_secs();
        }
        self.put(id, ENTRY, Some(&e))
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

    // ---- trash (entries and images) ----

    pub fn trash(&self, id: &str) -> Result<()> {
        self.set_trashed(id, Some(now_secs()))
    }

    pub fn restore(&self, id: &str) -> Result<()> {
        self.set_trashed(id, None)
    }

    fn set_trashed(&self, id: &str, when: Option<i64>) -> Result<()> {
        match self.kind_of(id)? {
            ENTRY => {
                let mut e = self.get::<Entry>(id, ENTRY)?;
                e.trashed = when;
                self.put(id, ENTRY, Some(&e))
            }
            IMAGE => {
                let mut m = self.get::<Image>(id, IMAGE)?;
                m.trashed = when;
                self.put(id, IMAGE, Some(&m))
            }
            _ => Err(Error::Invalid("only entries and images go in the trash".into())),
        }
    }

    /// Deletes a trashed entry or image for good. Only a tombstone (id and revision) remains, so sync can't bring it back.
    pub fn purge(&self, id: &str) -> Result<()> {
        let kind = self.kind_of(id)?;
        let trashed = match kind {
            ENTRY => self.get::<Entry>(id, ENTRY)?.trashed,
            IMAGE => {
                let m = self.get::<Image>(id, IMAGE)?;
                if m.trashed.is_some() {
                    self.db.execute("DELETE FROM chunks WHERE file_id=?1", [&m.file_id])?;
                }
                m.trashed
            }
            _ => return Err(Error::Invalid("only entries and images go in the trash".into())),
        };
        if trashed.is_none() {
            return Err(Error::Invalid("move it to the trash first".into()));
        }
        self.put::<()>(id, kind, None)
    }

    /// Deletes every trashed entry and image for good. Returns how many.
    pub fn empty_trash(&self) -> Result<usize> {
        let mut ids: Vec<String> = self.entries()?.into_iter().filter(|(_, e)| e.trashed.is_some()).map(|(id, _)| id).collect();
        ids.extend(self.images()?.into_iter().filter(|(_, m)| m.trashed.is_some()).map(|(id, _)| id));
        for id in &ids {
            self.purge(id)?;
        }
        Ok(ids.len())
    }

    // ---- categories ----

    pub fn add_category(&self, name: &str, colour: &str) -> Result<String> {
        self.cat_add(CATEGORY, name, colour)
    }
    /// Sorted by position.
    pub fn categories(&self) -> Result<Vec<(String, Category)>> {
        self.cat_list(CATEGORY)
    }
    pub fn update_category(&self, id: &str, c: Category) -> Result<()> {
        self.cat_update(CATEGORY, id, c)
    }
    /// Entries in a deleted category read as uncategorised; they aren't rewritten.
    pub fn delete_category(&self, id: &str) -> Result<()> {
        self.cat_delete(CATEGORY, id)
    }

    pub fn add_image_category(&self, name: &str) -> Result<String> {
        self.cat_add(IMAGE_CATEGORY, name, "")
    }
    pub fn image_categories(&self) -> Result<Vec<(String, Category)>> {
        self.cat_list(IMAGE_CATEGORY)
    }
    pub fn update_image_category(&self, id: &str, c: Category) -> Result<()> {
        self.cat_update(IMAGE_CATEGORY, id, c)
    }
    pub fn delete_image_category(&self, id: &str) -> Result<()> {
        self.cat_delete(IMAGE_CATEGORY, id)
    }

    fn cat_add(&self, kind: i64, name: &str, colour: &str) -> Result<String> {
        let existing = self.cat_list(kind)?;
        check_category_name(name, None, &existing)?;
        let id = hex(&crypto::random::<16>());
        let c = Category { name: name.trim().into(), colour: colour.into(), position: existing.last().map_or(0, |(_, c)| c.position + 1) };
        self.put(&id, kind, Some(&c))?;
        Ok(id)
    }

    fn cat_list(&self, kind: i64) -> Result<Vec<(String, Category)>> {
        let mut v = self.all::<Category>(kind)?;
        v.sort_by(|a, b| (a.1.position, &a.0).cmp(&(b.1.position, &b.0))); // ties (two devices adding at once) sort the same everywhere
        Ok(v)
    }

    fn cat_update(&self, kind: i64, id: &str, mut c: Category) -> Result<()> {
        self.get::<Category>(id, kind)?;
        check_category_name(&c.name, Some(id), &self.cat_list(kind)?)?;
        c.name = c.name.trim().into();
        self.put(id, kind, Some(&c))
    }

    fn cat_delete(&self, kind: i64, id: &str) -> Result<()> {
        self.get::<Category>(id, kind)?;
        self.put::<()>(id, kind, None)
    }

    // ---- records ----

    /// Writes a record with a new revision, remembering the revisions it replaces. `None` leaves a tombstone.
    pub(crate) fn put<T: Serialize>(&self, id: &str, kind: i64, payload: Option<&T>) -> Result<()> {
        let prev: Option<(String, Option<String>)> =
            self.db.query_row("SELECT rev, base_rev FROM records WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        let base = prev.map(|(rev, base)| lineage(&[rev.as_str()], base.as_deref()));
        self.write_record(id, kind, base.as_deref(), payload)
    }

    /// `put` with an explicit lineage (conflict resolution merges two).
    pub(crate) fn write_record<T: Serialize>(&self, id: &str, kind: i64, base: Option<&str>, payload: Option<&T>) -> Result<()> {
        let rev = self.next_rev()?;
        let blob = match payload {
            Some(p) => Some(crypto::seal(&self.records_key, &Zeroizing::new(serde_json::to_vec(p)?), self.aad(id, kind, &rev).as_bytes())),
            None => None,
        };
        self.db.execute(
            "INSERT INTO records(id, kind, rev, base_rev, deleted, blob, seq) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET kind=excluded.kind, rev=excluded.rev, base_rev=excluded.base_rev,
                 deleted=excluded.deleted, blob=excluded.blob, seq=excluded.seq",
            params![id, kind, rev, base, blob.is_none(), blob, self.next_seq()?],
        )?;
        self.set_meta("last_change", &now_secs().to_string())
    }

    pub(crate) fn get<T: DeserializeOwned>(&self, id: &str, kind: i64) -> Result<T> {
        let (rev, blob): (String, Vec<u8>) = self
            .db
            .query_row("SELECT rev, blob FROM records WHERE id=?1 AND kind=?2 AND deleted=0", params![id, kind], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or(Error::NotFound)?;
        self.decode(id, kind, &rev, &blob)
    }

    pub(crate) fn all<T: DeserializeOwned>(&self, kind: i64) -> Result<Vec<(String, T)>> {
        let mut st = self.db.prepare("SELECT id, rev, blob FROM records WHERE kind=?1 AND deleted=0")?;
        let rows = st.query_map([kind], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Vec<u8>>(2)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (id, rev, blob) = row?;
            out.push((id.clone(), self.decode(&id, kind, &rev, &blob)?));
        }
        Ok(out)
    }

    pub(crate) fn decode<T: DeserializeOwned>(&self, id: &str, kind: i64, rev: &str, blob: &[u8]) -> Result<T> {
        let plain = crypto::open(&self.records_key, blob, self.aad(id, kind, rev).as_bytes())?;
        Ok(serde_json::from_slice(&plain)?)
    }

    fn kind_of(&self, id: &str) -> Result<i64> {
        self.db.query_row("SELECT kind FROM records WHERE id=?1 AND deleted=0", [id], |r| r.get(0)).optional()?.ok_or(Error::NotFound)
    }

    /// Binds a payload to its vault, record, kind and revision, so it can't be moved or replayed.
    pub(crate) fn aad(&self, id: &str, kind: i64, rev: &str) -> String {
        format!("{}|{id}|{kind}|{rev}", self.vault_id)
    }

    pub(crate) fn subkey(&self, label: &str) -> Key {
        crypto::subkey(&self.vk, self.vault_id.as_bytes(), label)
    }

    /// Hybrid logical clock: wall-clock milliseconds, a counter for ties or a clock that went back, and the device id.
    fn next_rev(&self) -> Result<String> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let (ms, n) = match self.meta("last_rev")?.as_deref().and_then(parse_rev) {
            Some((lms, ln)) if lms >= now => (lms, ln + 1),
            _ => (now, 0),
        };
        let rev = format!("{ms:013}-{n:06}-{}", self.device_id);
        self.set_meta("last_rev", &rev)?;
        Ok(rev)
    }

    /// Moves this device's clock past a revision seen from another device, so later edits sort after it.
    pub(crate) fn observe_rev(&self, rev: &str) -> Result<()> {
        let theirs = parse_rev(rev);
        if theirs > self.meta("last_rev")?.as_deref().and_then(parse_rev) {
            let (ms, n) = theirs.expect("compared greater than None, so it is Some");
            self.set_meta("last_rev", &format!("{ms:013}-{n:06}-{}", self.device_id))?;
        }
        Ok(())
    }

    /// Local change counter: every written or received record gets the next number.
    pub(crate) fn next_seq(&self) -> Result<i64> {
        let n = self.meta("seq")?.and_then(|s| s.parse::<i64>().ok()).unwrap_or(0) + 1;
        self.set_meta("seq", &n.to_string())?;
        Ok(n)
    }

    pub(crate) fn meta(&self, k: &str) -> Result<Option<String>> {
        Ok(self.db.query_row("SELECT v FROM meta WHERE k=?1", [k], |r| r.get(0)).optional()?)
    }

    pub(crate) fn set_meta(&self, k: &str, v: &str) -> Result<()> {
        self.db.execute("INSERT INTO meta(k, v) VALUES(?1, ?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v", [k, v])?;
        Ok(())
    }
}

pub(crate) fn read_key_file(bytes: &[u8]) -> Result<KeyFile> {
    let kf: KeyFile = serde_json::from_slice(bytes)?;
    if kf.format != 1 {
        return Err(Error::Corrupt(format!("unknown key file format {}", kf.format)));
    }
    Ok(kf)
}

pub(crate) fn unwrap_vault_key(kf: &KeyFile, password: &str) -> Result<Key> {
    let kek = crypto::derive_kek(password, &unhex(&kf.salt)?, kf.kdf)?;
    let raw = crypto::open(&kek, &unhex(&kf.wrapped)?, wrap_aad(&kf.vault_id).as_bytes()).map_err(|e| match e {
        Error::Tampered => Error::WrongPassword,
        e => e,
    })?;
    Ok(Zeroizing::new(raw[..].try_into().map_err(|_| Error::Corrupt("vault key has the wrong length".into()))?))
}

/// Refuses a folder that already holds a vault, and clears what an interrupted setup left behind.
pub(crate) fn check_new_vault(dir: &Path) -> Result<()> {
    if Vault::exists(dir) {
        return Err(Error::Exists);
    }
    for leftover in [DB_FILE, "vault.db-wal", "vault.db-shm"] {
        // Without its key file this database can never be opened.
        let _ = fs::remove_file(dir.join(leftover));
    }
    Ok(())
}

fn check_master_password(pw: &str) -> Result<()> {
    if pw.chars().count() < MIN_PASSWORD_CHARS {
        return Err(Error::Invalid(format!("the master password needs at least {MIN_PASSWORD_CHARS} characters")));
    }
    Ok(())
}

fn check_category_name(name: &str, skip: Option<&str>, existing: &[(String, Category)]) -> Result<()> {
    check_name(name, "a category")?;
    let taken = existing.iter().any(|(id, c)| Some(id.as_str()) != skip && c.name.eq_ignore_ascii_case(name.trim()));
    if taken { Err(Error::Invalid(format!("a category called '{}' already exists", name.trim()))) } else { Ok(()) }
}

/// Newest first, at most LINEAGE revisions, comma separated.
pub(crate) fn lineage(newest: &[&str], older: Option<&str>) -> String {
    let mut out: Vec<&str> = newest.to_vec();
    for r in older.unwrap_or("").split(',').filter(|r| !r.is_empty()) {
        if !out.contains(&r) {
            out.push(r);
        }
    }
    out.truncate(LINEAGE);
    out.join(",")
}

fn parse_rev(r: &str) -> Option<(u64, u32)> {
    let mut it = r.splitn(3, '-');
    Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
}

fn wrap_aad(vault_id: &str) -> String {
    format!("rpv/vault-key/v1|{vault_id}")
}

pub(crate) fn check_name(name: &str, what: &str) -> Result<()> {
    if name.trim().is_empty() { Err(Error::Invalid(format!("{what} needs a name"))) } else { Ok(()) }
}

/// Device names are shown on other devices, so they are kept short (entry and category names are not limited).
pub(crate) const MAX_DEVICE_NAME: usize = 64;

pub(crate) fn check_device_name(name: &str, what: &str) -> Result<()> {
    check_name(name, what)?;
    if name.trim().chars().count() > MAX_DEVICE_NAME {
        return Err(Error::Invalid(format!("{what}'s name is too long, {MAX_DEVICE_NAME} characters at most")));
    }
    Ok(())
}

pub(crate) fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Write to a temporary file, then rename over the target, so a crash never leaves half a file.
pub(crate) fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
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
    use crate::testutil::{temp, FAST, PW};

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
        assert_eq!(v.device_private_key().unwrap().len(), 32);
        assert!(matches!(Vault::create_with(&t.0, PW, "again", FAST), Err(Error::Exists)));
    }

    #[test]
    fn a_reopened_handle_sees_the_same_vault() {
        let t = temp();
        let a = Vault::create_with(&t.0, PW, "PC", FAST).unwrap();
        let b = a.reopen().unwrap();
        let id = a.add_entry(sample("Mail")).unwrap();
        assert_eq!(b.entry(&id).unwrap().name, "Mail");
        b.rename_device("Office PC").unwrap();
        assert_eq!(a.device_name().unwrap(), "Office PC");
        let (da, db) = (a.devices().unwrap(), b.devices().unwrap());
        assert_eq!((da.len(), da[0].id.as_str(), da[0].this_device), (1, db[0].id.as_str(), db[0].this_device));
        assert!(db[0].this_device);
    }

    #[test]
    fn device_names_are_short_but_entry_names_are_not() {
        let t = temp();
        let long = "n".repeat(65);
        assert!(matches!(Vault::create_with(&t.0, PW, &long, FAST), Err(Error::Invalid(_))));
        let v = Vault::create_with(&t.0, PW, &"d".repeat(64), FAST).unwrap();
        assert!(matches!(v.rename_device(&long), Err(Error::Invalid(_))));
        v.rename_device(&"e".repeat(64)).unwrap();
        assert!(v.add_entry(sample(&long)).is_ok(), "other names keep working");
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
    fn recently_used_is_newest_first_without_repeats_and_capped() {
        let t = temp();
        let v = Vault::create_with(&t.0, PW, "PC", FAST).unwrap();
        assert!(v.recent().unwrap().is_empty());
        let ids: Vec<String> = (0..7).map(|i| v.add_entry(sample(&format!("Site {i}"))).unwrap()).collect();
        let seq = v.meta("seq").unwrap();
        for id in &ids {
            v.mark_used(id).unwrap();
        }
        v.mark_used(&ids[3]).unwrap();
        assert_eq!(v.recent().unwrap(), [3, 6, 5, 4, 2].map(|i| ids[i].clone()));
        assert_eq!(v.meta("seq").unwrap(), seq, "using a password must not create a synced change");
    }

    #[test]
    fn draft_is_encrypted_kept_locally_and_read_once() {
        let t = temp();
        let v = Vault::create_with(&t.0, PW, "PC", FAST).unwrap();
        assert!(v.take_draft().unwrap().is_none());
        let seq = v.meta("seq").unwrap();
        v.save_draft(br#"{"name":"half-typed secret"}"#).unwrap();
        assert!(!v.meta("draft").unwrap().unwrap().contains(&hex(b"half-typed")), "stored encrypted");
        assert_eq!(v.meta("seq").unwrap(), seq, "a draft is not a synced change");
        drop(v);
        let v = Vault::unlock(&t.0, PW).unwrap();
        assert_eq!(&v.take_draft().unwrap().unwrap()[..], br#"{"name":"half-typed secret"}"#);
        assert!(v.take_draft().unwrap().is_none());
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
    fn categories_devices_and_revisions() {
        let t = temp();
        let v = Vault::create_with(&t.0, PW, "PC", FAST).unwrap();
        let work = v.add_category("Work", "#00ff88").unwrap();
        assert!(matches!(v.add_category("work", ""), Err(Error::Invalid(_))));
        let home = v.add_category("Home", "").unwrap();
        v.add_image_category("Work").unwrap(); // image categories are a separate list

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

        v.rename_device("Laptop").unwrap();
        assert_eq!(v.devices().unwrap()[0].name, "Laptop");

        let r1 = v.next_rev().unwrap();
        let r2 = v.next_rev().unwrap();
        assert!(r2 > r1);
        let base: Option<String> = v.db.query_row("SELECT base_rev FROM records WHERE id=?1", [&work], |r| r.get(0)).unwrap();
        assert!(base.is_some());
        assert_eq!(lineage(&["c"], Some("b,a,c")), "c,b,a");
    }

    #[test]
    fn new_categories_go_last_and_ties_sort_by_id() {
        let t = temp();
        let v = Vault::create_with(&t.0, PW, "PC", FAST).unwrap();
        let names = |v: &Vault| v.categories().unwrap().into_iter().map(|(_, c)| c.name).collect::<Vec<_>>();
        let a = v.add_category("A", "").unwrap();
        v.add_category("B", "").unwrap();
        let c = v.add_category("C", "").unwrap();
        v.delete_category(&a).unwrap();
        v.add_category("D", "").unwrap();
        assert_eq!(names(&v), ["B", "C", "D"]);

        let mut cat = v.categories().unwrap()[1].1.clone();
        cat.name = "Cee".into();
        v.update_category(&c, cat).unwrap();
        assert_eq!(names(&v), ["B", "Cee", "D"]);

        for (id, name) in [("zz", "Z"), ("aa", "Y")] {
            v.put(id, CATEGORY, Some(&Category { name: name.into(), colour: String::new(), position: 9 })).unwrap();
        }
        assert_eq!(names(&v)[3..], ["Y", "Z"]);
    }

    #[test]
    fn change_master_password_rewraps_only_the_key() {
        let t = temp();
        let v = Vault::create_with(&t.0, PW, "PC", FAST).unwrap();
        let id = v.add_entry(sample("Mail")).unwrap();
        let blob_before: Vec<u8> = v.db.query_row("SELECT blob FROM records WHERE id=?1", [&id], |r| r.get(0)).unwrap();
        assert!(matches!(v.change_master_password("wrong current pw", "a brand new password"), Err(Error::WrongPassword)));
        assert!(matches!(v.change_master_password(PW, "too short"), Err(Error::Invalid(_))));
        v.change_master_password(PW, "a brand new password").unwrap();
        drop(v);

        assert!(matches!(Vault::unlock(&t.0, PW), Err(Error::WrongPassword)));
        let v = Vault::unlock(&t.0, "a brand new password").unwrap();
        let blob_after: Vec<u8> = v.db.query_row("SELECT blob FROM records WHERE id=?1", [&id], |r| r.get(0)).unwrap();
        assert_eq!(blob_before, blob_after);
        assert_eq!(v.entry(&id).unwrap().name, "Mail");
    }
}
