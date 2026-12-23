//! Exporting and merging records between devices, conflicts, and sync through a shared store of sync files.
//!
//! Merge rule for an incoming record, per id:
//! - unknown here: take it;
//! - it descends from our version (our revision is in its lineage): take it;
//! - ours descends from it: keep ours;
//! - otherwise both changed it: a tombstone wins; for password entries with different content the
//!   incoming version is kept aside as a conflict for you to pick; for everything else the newer revision wins.

use std::collections::HashMap;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::crypto;
use crate::files::Image;
use crate::remote::Remote;
use crate::vault::{lineage, now_secs, KeyFileRecord, ENTRY, IMAGE, KEYFILE, SETTINGS};
use crate::wire::{Bundle, ChunkRow, Row};
use crate::{Entry, Error, Result, Vault};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SyncReport {
    /// Records sent to the other side (or uploaded).
    pub sent: usize,
    /// Records received that changed something here.
    pub received: usize,
    /// New conflicts waiting for you to pick a version.
    pub conflicts: usize,
}

/// Two versions of one password entry, changed on different devices at the same time.
pub struct Conflict {
    pub id: String,
    pub mine: Entry,
    pub theirs: Entry,
}

#[derive(Default, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub(crate) struct Settings {
    #[serde(default)]
    pub github_repo: String,
    #[serde(default)]
    pub github_token: String,
}

enum Outcome {
    Same,
    Changed,
    Conflict,
}

type LocalRow = (String, Option<String>, bool, Option<Vec<u8>>);

impl Vault {
    // ---- export ----

    pub(crate) fn export_all(&self) -> Result<Bundle> {
        Ok(Bundle { keyfile: Vec::new(), rows: self.rows_where("1=1", params![])?, chunks: self.chunks_where("1=1", params![])? })
    }

    pub(crate) fn export_ids(&self, ids: &[String]) -> Result<Bundle> {
        let mut rows = Vec::new();
        for id in ids {
            rows.extend(self.rows_where("id=?1", params![id])?);
        }
        Ok(Bundle { rows, ..Default::default() })
    }

    /// This device's own changes after local change number `since`, with the files of images it added.
    fn export_own_since(&self, since: i64) -> Result<Bundle> {
        let rows = self.rows_where("seq>?1 AND rev LIKE ?2", params![since, format!("%-{}", self.device_id)])?;
        let mut chunks = Vec::new();
        for r in rows.iter().filter(|r| r.kind == IMAGE && !r.deleted && r.base_rev.is_none()) {
            chunks.extend(self.image_chunks(r)?);
        }
        Ok(Bundle { rows, chunks, ..Default::default() })
    }

    /// Records the other side lacks or has in another version, plus files for images it has never seen.
    pub(crate) fn export_for(&self, theirs: &HashMap<String, String>) -> Result<Bundle> {
        let rows: Vec<Row> = self.rows_where("1=1", params![])?.into_iter().filter(|r| theirs.get(&r.id) != Some(&r.rev)).collect();
        let mut chunks = Vec::new();
        for r in rows.iter().filter(|r| r.kind == IMAGE && !r.deleted && !theirs.contains_key(&r.id)) {
            chunks.extend(self.image_chunks(r)?);
        }
        Ok(Bundle { rows, chunks, ..Default::default() })
    }

    /// Every record id and its revision, tombstones included.
    pub(crate) fn summary(&self) -> Result<HashMap<String, String>> {
        let mut st = self.db.prepare("SELECT id, rev FROM records")?;
        let m = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(m)
    }

    fn image_chunks(&self, r: &Row) -> Result<Vec<ChunkRow>> {
        let m: Image = self.decode(&r.id, IMAGE, &r.rev, r.blob.as_deref().unwrap_or_default())?;
        self.chunks_where("file_id=?1", params![m.file_id])
    }

    fn rows_where(&self, cond: &str, p: impl rusqlite::Params) -> Result<Vec<Row>> {
        let mut st = self.db.prepare(&format!("SELECT id, kind, rev, base_rev, deleted, blob FROM records WHERE {cond} ORDER BY seq"))?;
        let rows = st
            .query_map(p, |r| Ok(Row { id: r.get(0)?, kind: r.get(1)?, rev: r.get(2)?, base_rev: r.get(3)?, deleted: r.get(4)?, blob: r.get(5)? }))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    fn chunks_where(&self, cond: &str, p: impl rusqlite::Params) -> Result<Vec<ChunkRow>> {
        let mut st = self.db.prepare(&format!("SELECT file_id, idx, blob FROM chunks WHERE {cond}"))?;
        let rows = st.query_map(p, |r| Ok(ChunkRow { file_id: r.get(0)?, idx: r.get(1)?, blob: r.get(2)? }))?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    // ---- merge ----

    /// Merges records from another device. Returns (records that changed something, new conflicts).
    pub(crate) fn apply(&self, b: &Bundle) -> Result<(usize, usize)> {
        let tx = self.db.unchecked_transaction()?;
        for c in &b.chunks {
            self.db.execute("INSERT OR IGNORE INTO chunks(file_id, idx, blob) VALUES(?1, ?2, ?3)", params![c.file_id, c.idx, c.blob])?;
        }
        let (mut changed, mut conflicts) = (0, 0);
        for r in &b.rows {
            match self.apply_row(r)? {
                Outcome::Same => {}
                Outcome::Changed => changed += 1,
                Outcome::Conflict => conflicts += 1,
            }
            self.observe_rev(&r.rev)?;
        }
        tx.commit()?;
        Ok((changed, conflicts))
    }

    fn apply_row(&self, r: &Row) -> Result<Outcome> {
        let local: Option<LocalRow> = self
            .db
            .query_row("SELECT rev, base_rev, deleted, blob FROM records WHERE id=?1", [&r.id], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)))
            .optional()?;
        let Some((rev, base, deleted, blob)) = local else {
            self.store_row(r, None)?;
            return Ok(Outcome::Changed);
        };
        let has = |line: Option<&str>, rev: &str| line.unwrap_or("").split(',').any(|x| x == rev);
        if rev == r.rev || has(base.as_deref(), &r.rev) {
            return Ok(Outcome::Same); // already have it, or ours is newer
        }
        if has(r.base_rev.as_deref(), &rev) {
            self.store_row(r, Some((deleted, blob.as_deref())))?;
            return Ok(Outcome::Changed);
        }
        // Changed on both sides.
        if deleted || r.deleted {
            if r.deleted && !deleted {
                self.store_row(r, Some((deleted, blob.as_deref())))?;
                return Ok(Outcome::Changed);
            }
            return Ok(Outcome::Same);
        }
        if r.kind == ENTRY {
            let mine = crypto::open(&self.records_key, blob.as_deref().unwrap_or_default(), self.aad(&r.id, ENTRY, &rev).as_bytes())?;
            let theirs = crypto::open(&self.records_key, r.blob.as_deref().unwrap_or_default(), self.aad(&r.id, ENTRY, &r.rev).as_bytes())?;
            if mine[..] != theirs[..] {
                self.db.execute(
                    "INSERT OR REPLACE INTO conflicts(id, kind, rev, base_rev, blob) VALUES(?1, ?2, ?3, ?4, ?5)",
                    params![r.id, r.kind, r.rev, r.base_rev, r.blob],
                )?;
                return Ok(Outcome::Conflict);
            }
        }
        if r.rev > rev {
            self.store_row(r, Some((deleted, blob.as_deref())))?;
            return Ok(Outcome::Changed);
        }
        Ok(Outcome::Same)
    }

    /// Writes an incoming row as is, and does what the change means locally.
    fn store_row(&self, r: &Row, old: Option<(bool, Option<&[u8]>)>) -> Result<()> {
        // An image deleted for good elsewhere: drop its file here too.
        if let (true, IMAGE, Some((false, Some(blob)))) = (r.deleted, r.kind, old) {
            let rev: String = self.db.query_row("SELECT rev FROM records WHERE id=?1", [&r.id], |x| x.get(0))?;
            let m: Image = self.decode(&r.id, IMAGE, &rev, blob)?;
            self.db.execute("DELETE FROM chunks WHERE file_id=?1", [&m.file_id])?;
        }
        self.db.execute(
            "INSERT INTO records(id, kind, rev, base_rev, deleted, blob, seq) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET kind=excluded.kind, rev=excluded.rev, base_rev=excluded.base_rev,
                 deleted=excluded.deleted, blob=excluded.blob, seq=excluded.seq",
            params![r.id, r.kind, r.rev, r.base_rev, r.deleted, r.blob, self.next_seq()?],
        )?;
        self.set_meta("last_change", &now_secs().to_string())?;
        // A pending conflict is settled once a version that already accounts for it arrives.
        let pending: Option<String> = self.db.query_row("SELECT rev FROM conflicts WHERE id=?1", [&r.id], |x| x.get(0)).optional()?;
        if pending.is_some_and(|c| r.deleted || r.base_rev.as_deref().unwrap_or("").split(',').any(|x| x == c)) {
            self.db.execute("DELETE FROM conflicts WHERE id=?1", [&r.id])?;
        }
        if r.kind == KEYFILE && !r.deleted {
            // A master password change made on another device: this device now opens with the new password.
            let rec: KeyFileRecord = self.decode(&r.id, KEYFILE, &r.rev, r.blob.as_deref().unwrap_or_default())?;
            self.write_key_file(&rec)?;
        }
        Ok(())
    }

    // ---- conflicts ----

    pub fn conflicts(&self) -> Result<Vec<Conflict>> {
        let mut st = self.db.prepare("SELECT id, rev, blob FROM conflicts")?;
        let rows: Vec<(String, String, Vec<u8>)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
        let mut out = Vec::new();
        for (id, rev, blob) in rows {
            match self.entry(&id) {
                Ok(mine) => out.push(Conflict { theirs: self.decode(&id, ENTRY, &rev, &blob)?, mine, id }),
                Err(Error::NotFound) => {
                    self.db.execute("DELETE FROM conflicts WHERE id=?1", [&id])?; // deleted meanwhile: nothing to pick
                }
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    /// Keeps one version. The result replaces both on every device once synced.
    pub fn resolve_conflict(&self, id: &str, keep_theirs: bool) -> Result<()> {
        let (their_rev, their_base, their_blob): (String, Option<String>, Vec<u8>) = self
            .db
            .query_row("SELECT rev, base_rev, blob FROM conflicts WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?
            .ok_or(Error::NotFound)?;
        let (my_rev, my_base): (String, Option<String>) = self.db.query_row("SELECT rev, base_rev FROM records WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let keep: Entry = if keep_theirs { self.decode(id, ENTRY, &their_rev, &their_blob)? } else { self.entry(id)? };
        let merged_base = format!("{},{}", my_base.unwrap_or_default(), their_base.unwrap_or_default());
        self.write_record(id, ENTRY, Some(&lineage(&[&my_rev, &their_rev], Some(&merged_base))), Some(&keep))?;
        self.db.execute("DELETE FROM conflicts WHERE id=?1", [id])?;
        Ok(())
    }

    // ---- sync through a shared store ----

    /// Saves the private GitHub repository ("owner/name") and an access token limited to it. Synced to every device.
    pub fn set_github(&self, repo: &str, token: &str) -> Result<()> {
        let repo = repo.trim().trim_start_matches("https://github.com/").trim_end_matches(".git").trim_matches('/');
        if repo.split('/').count() != 2 || token.trim().is_empty() {
            return Err(Error::Invalid("give the repository as owner/name, and a token".into()));
        }
        let s = Settings { github_repo: repo.into(), github_token: token.trim().into() };
        self.put("settings", SETTINGS, Some(&s))
    }

    pub fn github_repo(&self) -> Result<Option<String>> {
        Ok(self.settings()?.map(|s| s.github_repo.clone()).filter(|r| !r.is_empty()))
    }

    fn settings(&self) -> Result<Option<Settings>> {
        match self.get::<Settings>("settings", SETTINGS) {
            Ok(s) => Ok(Some(s)),
            Err(Error::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// When a device last synced, in Unix seconds, as far as this device knows: this device's own last sync, or the
    /// last time it picked up files that device had uploaded. None: never.
    pub fn last_synced(&self, device_id: &str) -> Result<Option<i64>> {
        let key = if device_id == self.device_id { "last_sync".to_string() } else { format!("synced:{device_id}") };
        Ok(self.meta(&key)?.and_then(|s| s.parse().ok()))
    }

    /// Downloads other devices' changes from the GitHub repository, then uploads this device's.
    pub fn sync_github(&self) -> Result<SyncReport> {
        let s = self.settings()?.filter(|s| !s.github_repo.is_empty()).ok_or_else(|| Error::Invalid("set up the GitHub repository first".into()))?;
        self.sync_with(&crate::remote::GitHub::new(&s.github_repo, &s.github_token))
    }

    /// The same, through a folder (any folder all devices can reach; also used by the tests).
    pub fn sync_folder(&self, dir: &std::path::Path) -> Result<SyncReport> {
        self.sync_with(&crate::remote::Folder(dir.to_path_buf()))
    }

    pub(crate) fn sync_with(&self, remote: &dyn Remote) -> Result<SyncReport> {
        let mut report = SyncReport::default();
        let key = self.subkey("rpv sync v1");

        // Download: every other device's files we haven't read yet, in order.
        let mut files: Vec<(String, u64, String)> = remote.list()?.into_iter().filter_map(|(path, handle)| parse_path(&path).map(|(d, n)| (d, n, handle))).collect();
        files.sort();
        // A number already on the remote is never reused: an upload that arrived but went unrecorded here (a timeout
        // after GitHub saved it, or the app closing mid-upload) would otherwise make every later upload fail.
        let uploaded = files.iter().filter(|(d, ..)| *d == self.device_id).map(|(_, n, _)| *n).max().unwrap_or(0);
        for (dev, n, handle) in files.into_iter().filter(|(d, ..)| *d != self.device_id) {
            let seen: u64 = self.meta(&format!("seen:{dev}"))?.and_then(|s| s.parse().ok()).unwrap_or(0);
            if n <= seen {
                continue;
            }
            let plain = crypto::open(&key, &remote.get(&handle)?, sync_aad(&self.vault_id, &dev, n).as_bytes())?;
            let (changed, conflicts) = self.apply(&Bundle::decode(&plain)?)?;
            report.received += changed;
            report.conflicts += conflicts;
            self.set_meta(&format!("seen:{dev}"), &n.to_string())?;
            self.set_meta(&format!("synced:{dev}"), &now_secs().to_string())?; // per device, never synced (FEATURES 29)
        }

        // Upload: this device's changes since the last upload, as the next numbered file.
        let since: i64 = self.meta("upload_seq")?.and_then(|s| s.parse().ok()).unwrap_or(0);
        let top: i64 = self.db.query_row("SELECT coalesce(max(seq), 0) FROM records", [], |r| r.get(0))?;
        let b = self.export_own_since(since)?;
        if !b.rows.is_empty() {
            let n: u64 = self.meta("upload_n")?.and_then(|s| s.parse().ok()).unwrap_or(0).max(uploaded) + 1;
            let blob = crypto::seal(&key, &b.encode(), sync_aad(&self.vault_id, &self.device_id, n).as_bytes());
            remote.put(&format!("devices/{}/{n:08}.rpvsync", self.device_id), &blob)?;
            self.set_meta("upload_n", &n.to_string())?;
            report.sent = b.rows.len();
        }
        self.set_meta("upload_seq", &top.to_string())?;
        self.set_meta("last_sync", &now_secs().to_string())?;
        Ok(report)
    }
}

fn sync_aad(vault_id: &str, device: &str, n: u64) -> String {
    format!("rpv/sync/v1|{vault_id}|{device}|{n}")
}

/// "devices/<device id>/<number>.rpvsync" -> (device id, number)
fn parse_path(p: &str) -> Option<(String, u64)> {
    let rest = p.strip_prefix("devices/")?;
    let (dev, file) = rest.split_once('/')?;
    Some((dev.to_string(), file.strip_suffix(".rpvsync")?.parse().ok()?))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testutil::{temp, Temp, FAST, PW};

    /// Two linked devices, A ("PC") and B ("Phone"), linked without the network.
    pub(crate) fn pair() -> (Temp, Temp, Vault, Vault) {
        let (ta, tb) = (temp(), temp());
        let a = Vault::create_with(&ta.0, PW, "PC", FAST).unwrap();
        let b = crate::link::tests::link_local(&a, &tb.0, "Phone");
        (ta, tb, a, b)
    }

    fn entry(name: &str, pw: &str) -> Entry {
        let mut e = Entry::default();
        e.name = name.into();
        e.password = pw.into();
        e
    }

    #[test]
    fn changes_travel_both_ways_through_a_folder() {
        let (_ta, _tb, a, b) = pair();
        let store = temp();
        let id = a.add_entry(entry("Mail", "one")).unwrap();
        // A's own records so far: its device, the phone's device record it made while linking, and the entry.
        assert_eq!(a.sync_folder(&store.0).unwrap().sent, 3);
        assert_eq!(b.sync_folder(&store.0).unwrap().received, 1);
        assert_eq!(b.entry(&id).unwrap().password, "one");

        let mut e = b.entry(&id).unwrap();
        e.password = "two".into();
        b.update_entry(&id, e).unwrap();
        b.sync_folder(&store.0).unwrap();
        a.sync_folder(&store.0).unwrap();
        assert_eq!(a.entry(&id).unwrap().password, "two");
        assert_eq!(a.entry(&id).unwrap().history[0].password, "one");

        // Nothing new: nothing sent, nothing received.
        assert_eq!(a.sync_folder(&store.0).unwrap(), SyncReport::default());
    }

    #[test]
    fn last_synced_per_device() {
        let (_ta, _tb, a, b) = pair();
        let store = temp();
        let phone = b.device_id.clone();
        assert_eq!((a.last_synced(&a.device_id).unwrap(), a.last_synced(&phone).unwrap()), (None, None));
        a.add_entry(entry("Mail", "one")).unwrap();
        a.sync_folder(&store.0).unwrap(); // the phone hasn't uploaded anything yet
        assert!(a.last_synced(&a.device_id).unwrap().is_some());
        assert_eq!(a.last_synced(&phone).unwrap(), None);
        b.add_entry(entry("Bank", "two")).unwrap();
        b.sync_folder(&store.0).unwrap();
        a.sync_folder(&store.0).unwrap();
        assert!(a.last_synced(&phone).unwrap().is_some() && b.last_synced(&b.device_id).unwrap().is_some());
        assert!(b.last_synced(&a.device_id).unwrap().is_some(), "the phone read the PC's file");
    }

    #[test]
    fn simultaneous_edits_become_a_conflict_and_resolve_everywhere() {
        let (_ta, _tb, a, b) = pair();
        let store = temp();
        let id = a.add_entry(entry("Bank", "start")).unwrap();
        a.sync_folder(&store.0).unwrap();
        b.sync_folder(&store.0).unwrap();

        for (v, pw) in [(&a, "from-pc"), (&b, "from-phone")] {
            let mut e = v.entry(&id).unwrap();
            e.password = pw.into();
            v.update_entry(&id, e).unwrap();
        }
        a.sync_folder(&store.0).unwrap();
        assert_eq!(b.sync_folder(&store.0).unwrap().conflicts, 1);
        assert_eq!(a.sync_folder(&store.0).unwrap().conflicts, 1);

        let c = &b.conflicts().unwrap()[0];
        assert_eq!((c.mine.password.as_str(), c.theirs.password.as_str()), ("from-phone", "from-pc"));
        b.resolve_conflict(&id, true).unwrap();
        b.sync_folder(&store.0).unwrap();
        a.sync_folder(&store.0).unwrap();
        // The resolution names both versions in its lineage, so A takes it and A's own conflict is settled too.
        assert_eq!(a.entry(&id).unwrap().password, "from-pc");
        assert_eq!(b.entry(&id).unwrap().password, "from-pc");
        assert!(a.conflicts().unwrap().is_empty() && b.conflicts().unwrap().is_empty());
    }

    #[test]
    fn delete_for_good_beats_an_edit_and_password_change_spreads() {
        let (_ta, tb, a, b) = pair();
        let store = temp();
        let id = a.add_entry(entry("Old", "x")).unwrap();
        a.sync_folder(&store.0).unwrap();
        b.sync_folder(&store.0).unwrap();

        a.trash(&id).unwrap();
        a.purge(&id).unwrap();
        let mut e = b.entry(&id).unwrap();
        e.notes = "edited on the phone".into();
        b.update_entry(&id, e).unwrap();
        a.sync_folder(&store.0).unwrap();
        b.sync_folder(&store.0).unwrap();
        a.sync_folder(&store.0).unwrap();
        assert!(matches!(a.entry(&id), Err(Error::NotFound)));
        assert!(matches!(b.entry(&id), Err(Error::NotFound)));

        a.change_master_password(PW, "the new master password").unwrap();
        a.sync_folder(&store.0).unwrap();
        b.sync_folder(&store.0).unwrap();
        drop(b);
        assert!(matches!(Vault::unlock(&tb.0, PW), Err(Error::WrongPassword)));
        assert!(Vault::unlock(&tb.0, "the new master password").is_ok());
    }

    #[test]
    fn sync_files_are_bound_to_their_name() {
        let (_ta, _tb, a, b) = pair();
        let store = temp();
        a.add_entry(entry("One", "1")).unwrap();
        a.sync_folder(&store.0).unwrap();
        let dir = store.0.join("devices").join(&a.device_id);
        std::fs::rename(dir.join("00000001.rpvsync"), dir.join("00000002.rpvsync")).unwrap();
        assert!(matches!(b.sync_folder(&store.0), Err(Error::Tampered)));
    }

    #[test]
    fn an_upload_that_went_unrecorded_is_not_overwritten() {
        let (_ta, _tb, a, b) = pair();
        let store = temp();
        let one = a.add_entry(entry("One", "1")).unwrap();
        a.sync_folder(&store.0).unwrap();
        a.set_meta("upload_n", "0").unwrap(); // the file reached the remote, but this device never recorded it
        let two = a.add_entry(entry("Two", "2")).unwrap();
        a.sync_folder(&store.0).unwrap();
        assert!(store.0.join("devices").join(&a.device_id).join("00000002.rpvsync").exists(), "the next number, not 1 again");
        b.sync_folder(&store.0).unwrap();
        assert!(b.entry(&one).is_ok() && b.entry(&two).is_ok());
    }
}
