//! The Trash page (F6): password entries and images moved to the trash (FEATURES 16, 26).
use super::vault::with;

/// One trashed password entry or image.
pub struct TrashItem {
    pub id: String,
    /// An image or PDF, otherwise a password entry.
    pub image: bool,
    pub name: String,
    /// Username (or website) for a password; type and size for an image.
    pub detail: String,
    /// When it went to the trash, Unix seconds.
    pub trashed: i64,
}

/// Everything in the trash, newest first. Nothing in it expires (FEATURES 16).
pub fn trash_items() -> anyhow::Result<Vec<TrashItem>> {
    with(|v| {
        let mut items = Vec::new();
        for (id, e) in v.entries()? {
            if let Some(trashed) = e.trashed {
                let detail = if e.username.is_empty() { e.url.clone() } else { e.username.clone() };
                items.push(TrashItem { id, image: false, name: e.name.clone(), detail, trashed });
            }
        }
        for (id, m) in v.images()? {
            if let Some(trashed) = m.trashed {
                let kind = match m.mime.as_str() {
                    "application/pdf" => "PDF",
                    "image/png" => "PNG",
                    "image/webp" => "WebP",
                    _ => "JPEG",
                };
                items.push(TrashItem { id, image: true, name: m.name.clone(), detail: format!("{kind} · {}", size(m.size)), trashed });
            }
        }
        // Both lists came sorted by name, and the sort is stable, so ties stay by name.
        items.sort_by_key(|i| std::cmp::Reverse(i.trashed));
        Ok(items)
    })
}

fn size(bytes: u64) -> String {
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1024 * 1024 => format!("{} KB", b / 1024),
        b => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
    }
}

/// Puts an entry or image back in its list.
pub fn restore_item(id: String) -> anyhow::Result<()> {
    with(|v| Ok(v.restore(&id)?))
}

/// Deletes one trashed entry or image for good (an image's file goes too). Refuses an item that isn't in the trash.
pub fn delete_forever(id: String) -> anyhow::Result<()> {
    with(|v| Ok(v.purge(&id)?))
}

/// Deletes everything in the trash for good; returns how many items.
pub fn empty_trash() -> anyhow::Result<u32> {
    with(|v| Ok(v.empty_trash()? as u32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::passwords::{entries, trash_entry};
    use crate::api::vault::{create_vault, lock, TEST_SERIAL};

    #[test]
    fn trash_lists_newest_first_and_deletes_for_good() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("rpv-trash-{}", std::process::id()));
        create_vault(dir.to_string_lossy().into(), "PC".into(), "correct horse battery".into()).unwrap();

        let (mail, bank, scan) = with(|v| {
            let mut e = rpv_core::Entry::default();
            (e.name, e.username, e.password) = ("Mail".into(), "me@home".into(), "x7#Lq9!vR2@mZ4$w".into());
            let mail = v.add_entry(e)?;
            let mut e = rpv_core::Entry::default();
            (e.name, e.url, e.password) = ("Bank".into(), "bank.example".into(), "x7#Lq9!vR2@mZ4$w".into());
            Ok((mail, v.add_entry(e)?, v.add_file("Scan", b"%PDF-1.4 scan", None)?))
        })
        .unwrap();
        assert!(trash_items().unwrap().is_empty());

        trash_entry(mail.clone()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100)); // trashed-at has one-second resolution
        with(|v| Ok(v.trash(&scan)?)).unwrap();
        let items = trash_items().unwrap();
        assert_eq!(items.iter().map(|i| (i.name.as_str(), i.image)).collect::<Vec<_>>(), [("Scan", true), ("Mail", false)]);
        assert_eq!((items[0].detail.as_str(), items[1].detail.as_str()), ("PDF · 13 B", "me@home"));

        // Restore puts an entry back in the Passwords list.
        restore_item(mail.clone()).unwrap();
        assert!(entries(String::new()).unwrap().iter().any(|c| c.id == mail));
        assert_eq!(trash_items().unwrap().len(), 1);

        // Only trashed items can be deleted for good.
        assert!(delete_forever(bank.clone()).is_err(), "Bank isn't in the trash");
        assert!(entries(String::new()).unwrap().iter().any(|c| c.id == bank));
        delete_forever(scan.clone()).unwrap();
        assert!(trash_items().unwrap().is_empty());
        assert!(with(|v| Ok(v.file_bytes(&scan).is_err())).unwrap());

        // Empty trash counts entries and images together.
        let pic = with(|v| Ok(v.add_file("Pic", b"%PDF-1.4 pic", None)?)).unwrap();
        trash_entry(mail).unwrap();
        trash_entry(bank).unwrap();
        with(|v| Ok(v.trash(&pic)?)).unwrap();
        assert_eq!(trash_items().unwrap().len(), 3);
        assert_eq!(empty_trash().unwrap(), 3);
        assert_eq!(empty_trash().unwrap(), 0);
        assert!(trash_items().unwrap().is_empty() && entries(String::new()).unwrap().is_empty());

        lock();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
