//! Backups: the whole vault in one encrypted file, which opens only on this vault's linked devices
//! (it's locked with a key derived from the vault key, which only linked devices hold).

use std::path::Path;

use chrono::Local;
use rusqlite::OptionalExtension;

use crate::crypto;
use crate::files::Image;
use crate::vault::{now_secs, write_atomic, Category, CATEGORY, ENTRY, IMAGE, IMAGE_CATEGORY};
use crate::wire::{Bundle, Row};
use crate::{Entry, Error, Result, Vault};

const MAGIC: &[u8] = b"RPVBAK01";
const REMIND_AFTER_DAYS: u64 = 5;

/// Something in a backup that this vault doesn't have.
pub struct RestoreItem {
    pub id: String,
    /// "entry", "image", "category" or "image category".
    pub kind: &'static str,
    pub name: String,
    /// Deleted for good here after the backup was made: left unticked by default.
    pub deleted_since: bool,
}

impl Vault {
    /// Writes the whole vault (records, deleted markers and files) to `path`, and records the backup as made.
    /// Returns how many records. Callers that still have to deliver the file somewhere use `write_backup`
    /// and then `mark_backed_up`.
    pub fn backup_to(&self, path: &Path) -> Result<usize> {
        let n = self.write_backup(path)?;
        self.mark_backed_up()?;
        Ok(n)
    }

    /// Like `backup_to`, but doesn't count as a backup yet (a cancelled save must not silence the reminder).
    /// shortcut: built in memory, fine for a personal vault up to a few hundred MB of images.
    pub fn write_backup(&self, path: &Path) -> Result<usize> {
        let b = self.export_all()?;
        let blob = crypto::seal(&self.subkey("rpv backup v1"), &b.encode(), &self.backup_aad());
        write_atomic(path, &[MAGIC, self.vault_id.as_bytes(), &blob].concat())?;
        Ok(b.rows.len())
    }

    /// Records that a backup was made just now.
    pub fn mark_backed_up(&self) -> Result<()> {
        self.set_meta("last_backup", &now_secs().to_string())
    }

    /// Lists what restoring `path` would add. Nothing already in the vault is ever replaced.
    pub fn restore_preview(&self, path: &Path) -> Result<Vec<RestoreItem>> {
        let b = self.read_backup(path)?;
        let mut items = Vec::new();
        for r in b.rows.iter().filter(|r| !r.deleted) {
            let local_deleted: Option<bool> = self.db.query_row("SELECT deleted FROM records WHERE id=?1", [&r.id], |x| x.get(0)).optional()?;
            if local_deleted == Some(false) {
                continue; // already here
            }
            let (kind, name) = match self.backup_name(r)? {
                Some(x) => x,
                None => continue, // devices, settings and key file aren't restored
            };
            items.push(RestoreItem { id: r.id.clone(), kind, name, deleted_since: local_deleted == Some(true) });
        }
        items.sort_by(|a, b| (a.kind, a.name.to_lowercase()).cmp(&(b.kind, b.name.to_lowercase())));
        Ok(items)
    }

    /// Restores the chosen ids from `path` as new versions, so they reach the other devices too. Returns how many.
    pub fn restore_backup(&self, path: &Path, ids: &[String]) -> Result<usize> {
        let b = self.read_backup(path)?;
        let mut n = 0;
        for r in b.rows.iter().filter(|r| !r.deleted && ids.contains(&r.id)) {
            let here: Option<bool> = self.db.query_row("SELECT deleted FROM records WHERE id=?1", [&r.id], |x| x.get(0)).optional()?;
            if here == Some(false) {
                continue;
            }
            let blob = r.blob.as_deref().unwrap_or_default();
            match r.kind {
                ENTRY => {
                    let mut e: Entry = self.decode(&r.id, ENTRY, &r.rev, blob)?;
                    e.trashed = None;
                    self.put(&r.id, ENTRY, Some(&e))?;
                }
                IMAGE => {
                    let mut m: Image = self.decode(&r.id, IMAGE, &r.rev, blob)?;
                    for c in b.chunks.iter().filter(|c| c.file_id == m.file_id) {
                        self.db.execute("INSERT OR IGNORE INTO chunks(file_id, idx, blob) VALUES(?1, ?2, ?3)", rusqlite::params![c.file_id, c.idx, c.blob])?;
                    }
                    m.trashed = None;
                    self.put(&r.id, IMAGE, Some(&m))?;
                }
                CATEGORY | IMAGE_CATEGORY => {
                    let c: Category = self.decode(&r.id, r.kind, &r.rev, blob)?;
                    self.put(&r.id, r.kind, Some(&c))?;
                }
                _ => continue,
            }
            n += 1;
        }
        Ok(n)
    }

    /// True when the reminder should show today: over 5 days since the last backup (or since this device got
    /// the vault, if there's none), the vault changed since, and it hasn't been shown today.
    pub fn backup_reminder_due(&self) -> Result<bool> {
        let num = |k: &str| -> Result<Option<i64>> { Ok(self.meta(k)?.and_then(|s| s.parse().ok())) };
        let last_backup = num("last_backup")?.or(num("created")?).unwrap_or_else(now_secs);
        let last_change = num("last_change")?.unwrap_or(0);
        let today = Local::now().date_naive().to_string();
        let old = last_backup < now_secs() - (REMIND_AFTER_DAYS * 86_400) as i64;
        Ok(old && last_change > last_backup && self.meta("reminded")?.as_deref() != Some(today.as_str()))
    }

    /// Call after showing the reminder, so it shows at most once a day.
    pub fn backup_reminder_shown(&self) -> Result<()> {
        self.set_meta("reminded", &Local::now().date_naive().to_string())
    }

    /// When the last backup was made (unix seconds), if ever.
    pub fn last_backup(&self) -> Result<Option<i64>> {
        Ok(self.meta("last_backup")?.and_then(|s| s.parse().ok()))
    }

    fn read_backup(&self, path: &Path) -> Result<Bundle> {
        let raw = std::fs::read(path)?;
        let id_end = MAGIC.len() + self.vault_id.len();
        if raw.len() < id_end || &raw[..MAGIC.len()] != MAGIC {
            return Err(Error::Invalid("that isn't a vault backup".into()));
        }
        if &raw[MAGIC.len()..id_end] != self.vault_id.as_bytes() {
            return Err(Error::Invalid("this backup belongs to a different vault".into()));
        }
        let plain = crypto::open(&self.subkey("rpv backup v1"), &raw[id_end..], &self.backup_aad())?;
        Bundle::decode(&plain)
    }

    fn backup_aad(&self) -> Vec<u8> {
        [MAGIC, self.vault_id.as_bytes()].concat()
    }

    fn backup_name(&self, r: &Row) -> Result<Option<(&'static str, String)>> {
        let blob = r.blob.as_deref().unwrap_or_default();
        Ok(match r.kind {
            ENTRY => Some(("entry", self.decode::<Entry>(&r.id, ENTRY, &r.rev, blob)?.name.clone())),
            IMAGE => Some(("image", self.decode::<Image>(&r.id, IMAGE, &r.rev, blob)?.name)),
            CATEGORY => Some(("category", self.decode::<Category>(&r.id, CATEGORY, &r.rev, blob)?.name)),
            IMAGE_CATEGORY => Some(("image category", self.decode::<Category>(&r.id, IMAGE_CATEGORY, &r.rev, blob)?.name)),
            _ => None,
        })
    }
}

/// Today minus `days`, for tests that age a backup.
#[cfg(test)]
fn days_ago(days: u64) -> i64 {
    Local::now().checked_sub_days(chrono::Days::new(days)).expect("valid date").timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::tests::pair;
    use crate::testutil::{temp, FAST, PW};

    fn entry(name: &str) -> Entry {
        let mut e = Entry::default();
        e.name = name.into();
        e.password = "pw".into();
        e
    }

    #[test]
    fn backup_restore_lists_and_restores_on_linked_devices_only() {
        let (_ta, _tb, a, b) = pair();
        let keep = a.add_entry(entry("Keep")).unwrap();
        let gone = a.add_entry(entry("Gone")).unwrap();
        let pic = a.add_file("Scan", b"%PDF-1.4 scan", None).unwrap();
        let dir = temp();
        std::fs::create_dir_all(&dir.0).unwrap();
        let file = dir.0.join("vault.rpvbak");
        a.backup_to(&file).unwrap();

        a.trash(&gone).unwrap();
        a.purge(&gone).unwrap();
        a.trash(&pic).unwrap();
        a.purge(&pic).unwrap();
        let items = a.restore_preview(&file).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|i| i.deleted_since));
        assert!(!items.iter().any(|i| i.id == keep));

        assert_eq!(a.restore_backup(&file, &[gone.clone(), pic.clone()]).unwrap(), 2);
        assert_eq!(a.entry(&gone).unwrap().name, "Gone");
        assert_eq!(&a.file_bytes(&pic).unwrap()[..], b"%PDF-1.4 scan");
        assert!(a.restore_preview(&file).unwrap().is_empty());

        // The other linked device can open it; a different vault can't.
        assert_eq!(b.restore_preview(&file).unwrap().len(), 3);
        let tc = temp();
        let other = Vault::create_with(&tc.0, PW, "Other", FAST).unwrap();
        assert!(matches!(other.restore_preview(&file), Err(Error::Invalid(_))));
        let mut raw = std::fs::read(&file).unwrap();
        let n = raw.len();
        raw[n - 1] ^= 1;
        std::fs::write(&file, raw).unwrap();
        assert!(matches!(a.restore_preview(&file), Err(Error::Tampered)));
    }

    #[test]
    fn reminder_shows_once_a_day_after_five_days_with_changes() {
        let t = temp();
        let v = Vault::create_with(&t.0, PW, "PC", FAST).unwrap();
        v.add_entry(entry("A")).unwrap();
        assert!(!v.backup_reminder_due().unwrap(), "a vault made today needs no reminder yet");
        v.set_meta("created", &days_ago(6).to_string()).unwrap();
        assert!(v.backup_reminder_due().unwrap(), "never backed up, made 6 days ago, changed since");
        v.write_backup(&t.0.join("w.rpvbak")).unwrap();
        assert_eq!(v.last_backup().unwrap(), None);
        assert!(v.backup_reminder_due().unwrap(), "a file that was never delivered isn't a backup");
        v.mark_backed_up().unwrap();
        assert!(!v.backup_reminder_due().unwrap());
        v.backup_to(&t.0.join("b.rpvbak")).unwrap();
        assert!(!v.backup_reminder_due().unwrap());

        v.set_meta("last_backup", &days_ago(6).to_string()).unwrap();
        v.set_meta("last_change", &days_ago(6).to_string()).unwrap();
        assert!(!v.backup_reminder_due().unwrap(), "no change since that backup");
        v.add_entry(entry("B")).unwrap();
        assert!(v.backup_reminder_due().unwrap());
        v.backup_reminder_shown().unwrap();
        assert!(!v.backup_reminder_due().unwrap(), "already shown today");
    }
}
