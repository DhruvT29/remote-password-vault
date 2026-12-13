//! Backup, restore and the backup reminder (F9; FEATURES 14, 15, 23).
use std::path::Path;

use super::vault::with;

/// One thing a backup file would add to this vault.
pub struct BackupItem {
    pub id: String,
    /// "entry", "image", "category" or "image category".
    pub kind: String,
    pub name: String,
    /// Deleted for good here since the backup was made: shown unticked.
    pub deleted_since: bool,
}

// shortcut: this and the two calls below hold the session lock while they read or write the file;
// move to Vault::reopen() (Team B's F7 core helper) after the merge if big vaults lag.
/// Writes the whole vault to an encrypted `.rpvbak` file at `path`. It doesn't count as a backup until
/// `backup_saved`, so a cancelled save leaves the reminder alone.
pub fn make_backup(path: String) -> anyhow::Result<()> {
    with(|v| {
        v.write_backup(Path::new(&path))?;
        Ok(())
    })
}

/// Records that the backup reached the place the user chose.
pub fn backup_saved() -> anyhow::Result<()> {
    with(|v| Ok(v.mark_backed_up()?))
}

/// What restoring the backup at `path` would add. Fails if it isn't a backup, or belongs to another vault.
pub fn backup_preview(path: String) -> anyhow::Result<Vec<BackupItem>> {
    with(|v| {
        Ok(v.restore_preview(Path::new(&path))?
            .into_iter()
            .map(|i| BackupItem { id: i.id, kind: i.kind.into(), name: i.name, deleted_since: i.deleted_since })
            .collect())
    })
}

/// Adds the chosen items from the backup at `path`; nothing already in the vault is replaced. Returns how many were added.
pub fn restore_from_backup(path: String, ids: Vec<String>) -> anyhow::Result<u32> {
    with(|v| Ok(v.restore_backup(Path::new(&path), &ids)? as u32))
}

/// True when the backup reminder should show now (FEATURES 23).
pub fn backup_due() -> anyhow::Result<bool> {
    with(|v| Ok(v.backup_reminder_due()?))
}

/// Call after showing the reminder, so it shows at most once a day.
pub fn backup_reminded() -> anyhow::Result<()> {
    with(|v| Ok(v.backup_reminder_shown()?))
}

/// When the last backup was made (Unix seconds), or nothing if never.
pub fn last_backup_time() -> anyhow::Result<Option<i64>> {
    with(|v| Ok(v.last_backup()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::passwords::entries;
    use crate::api::vault::{create_vault, lock, TEST_SERIAL};

    fn entry(name: &str) -> rpv_core::Entry {
        let mut e = rpv_core::Entry::default();
        (e.name, e.password) = (name.into(), "x7#Lq9!vR2@mZ4$w".into());
        e
    }

    #[test]
    fn backup_preview_and_restore_add_without_replacing() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("rpv-backup-{}", std::process::id()));
        create_vault(dir.to_string_lossy().into(), "PC".into(), "correct horse battery".into()).unwrap();
        let file = dir.join("vault.rpvbak").to_string_lossy().to_string();

        let (keep, gone, bin) = with(|v| Ok((v.add_entry(entry("Keep"))?, v.add_entry(entry("Gone"))?, v.add_entry(entry("Bin"))?))).unwrap();
        assert_eq!(last_backup_time().unwrap(), None);
        make_backup(file.clone()).unwrap();
        assert_eq!(last_backup_time().unwrap(), None, "not a backup until it is saved");
        backup_saved().unwrap();
        assert!(last_backup_time().unwrap().is_some());
        assert!(backup_preview(file.clone()).unwrap().is_empty(), "everything is already here");

        // One deleted for good and one only in the trash.
        with(|v| {
            v.trash(&gone)?;
            v.purge(&gone)?;
            Ok(v.trash(&bin)?)
        })
        .unwrap();
        let items = backup_preview(file.clone()).unwrap();
        assert_eq!(items.iter().map(|i| (i.name.as_str(), i.kind.as_str(), i.deleted_since)).collect::<Vec<_>>(), [("Gone", "entry", true)]);

        // Restoring adds the chosen one back and leaves the rest (the trashed one stays in the trash).
        assert_eq!(restore_from_backup(file.clone(), vec![gone.clone(), keep.clone(), "nonsense".into()]).unwrap(), 1);
        let names: Vec<_> = entries(String::new()).unwrap().into_iter().map(|c| c.name).collect();
        assert!(names.contains(&"Gone".to_string()) && names.contains(&"Keep".to_string()) && !names.contains(&"Bin".to_string()));
        assert_eq!(restore_from_backup(file.clone(), vec![gone]).unwrap(), 0, "already restored");

        // Not a backup.
        let junk = dir.join("junk.rpvbak");
        std::fs::write(&junk, b"hello").unwrap();
        assert!(backup_preview(junk.to_string_lossy().into()).is_err());

        // The reminder isn't due for a vault made today, so the shown call just has to work.
        assert!(!backup_due().unwrap());
        backup_reminded().unwrap();

        lock();
        assert!(backup_due().is_err(), "locked");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
