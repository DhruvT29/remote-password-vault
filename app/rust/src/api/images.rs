//! The Images tab (F5): images and PDFs with a name and an image category (FEATURES 24).
//! Bytes cross to Flutter only for the file being viewed or shown as a thumbnail.
use super::vault::with;

/// What an image card shows.
pub struct ImageCard {
    pub id: String,
    pub name: String,
    pub category: Option<String>,
    pub pdf: bool,
    pub size: u32,
    pub created: i64,
    pub modified: i64,
}

pub struct ImageCategoryCard {
    pub id: String,
    pub name: String,
    /// Images in it, outside the trash.
    pub count: u32,
}

/// Images and PDFs outside the trash, by name.
pub fn images() -> anyhow::Result<Vec<ImageCard>> {
    with(|v| {
        Ok(v.images()?
            .into_iter()
            .filter(|(_, m)| m.trashed.is_none())
            .map(|(id, m)| ImageCard {
                id,
                name: m.name,
                category: m.category,
                pdf: m.mime == "application/pdf",
                size: m.size as u32, // at most 10 MB
                created: m.created,
                modified: m.modified,
            })
            .collect())
    })
}

/// The decrypted file, for the viewer and the thumbnails.
pub fn image_bytes(id: String) -> anyhow::Result<Vec<u8>> {
    with(|v| Ok(v.file_bytes(&id)?.to_vec()))
}

/// Adds an image or PDF; core shrinks big images and refuses big PDFs. Returns its id.
pub fn add_image(name: String, bytes: Vec<u8>, category: Option<String>) -> anyhow::Result<String> {
    with(|v| Ok(v.add_file(&name, &bytes, category)?))
}

/// Renames an image or moves it to another category.
pub fn update_image(id: String, name: String, category: Option<String>) -> anyhow::Result<()> {
    with(|v| Ok(v.update_image(&id, &name, category)?))
}

/// Moves an image to the trash (FEATURES 16).
pub fn trash_image(id: String) -> anyhow::Result<()> {
    with(|v| Ok(v.trash(&id)?))
}

/// Image categories in their saved order, with how many images each holds.
pub fn image_categories() -> anyhow::Result<Vec<ImageCategoryCard>> {
    with(|v| {
        let live: Vec<_> = v.images()?.into_iter().filter(|(_, m)| m.trashed.is_none()).collect();
        Ok(v.image_categories()?
            .into_iter()
            .map(|(id, c)| ImageCategoryCard {
                count: live.iter().filter(|(_, m)| m.category.as_deref() == Some(id.as_str())).count() as u32,
                name: c.name,
                id,
            })
            .collect())
    })
}

pub fn add_image_category(name: String) -> anyhow::Result<String> {
    with(|v| Ok(v.add_image_category(&name)?))
}

pub fn rename_image_category(id: String, name: String) -> anyhow::Result<()> {
    with(|v| {
        let mut c = v.image_categories()?.into_iter().find(|(i, _)| *i == id).ok_or_else(|| anyhow::anyhow!("that category is gone"))?.1;
        c.name = name;
        Ok(v.update_image_category(&id, c)?)
    })
}

/// Its images read as uncategorised.
pub fn delete_image_category(id: String) -> anyhow::Result<()> {
    with(|v| Ok(v.delete_image_category(&id)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::vault::{create_vault, lock, TEST_SERIAL};

    // A 1x1 PNG.
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89, 0, 0, 0,
        0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xFF, 0xFF, 0x3F, 0, 5, 0xFE, 2, 0xFE, 0xDC, 0xCC, 0x59, 0xE7, 0, 0, 0, 0, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    #[test]
    fn cards_categories_and_trash() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("rpv-images-{}", std::process::id()));
        create_vault(dir.to_string_lossy().into(), "PC".into(), "correct horse battery".into()).unwrap();

        let docs = add_image_category("Documents".into()).unwrap();
        assert!(add_image_category("documents".into()).is_err(), "names are unique");
        let a = add_image("Passport".into(), PNG.to_vec(), Some(docs.clone())).unwrap();
        let b = add_image("Receipt".into(), PNG.to_vec(), None).unwrap();
        assert!(add_image("Notes".into(), b"just text".to_vec(), None).is_err(), "only images and PDFs");
        assert!(add_image(" ".into(), PNG.to_vec(), None).is_err(), "needs a name");
        let pdf = add_image("Contract".into(), b"%PDF-1.4 tiny".to_vec(), None).unwrap();

        let all = images().unwrap();
        assert_eq!(all.iter().map(|c| (c.name.as_str(), c.pdf)).collect::<Vec<_>>(), [("Contract", true), ("Passport", false), ("Receipt", false)]);
        assert_eq!(image_bytes(a.clone()).unwrap(), PNG);
        assert_eq!(image_categories().unwrap()[0].count, 1);

        update_image(b.clone(), "Receipt 2".into(), Some(docs.clone())).unwrap();
        rename_image_category(docs.clone(), "Papers".into()).unwrap();
        let cats = image_categories().unwrap();
        assert_eq!((cats[0].name.as_str(), cats[0].count), ("Papers", 2));

        trash_image(pdf).unwrap();
        assert_eq!(images().unwrap().len(), 2, "trashed images leave the list");
        delete_image_category(docs).unwrap();
        assert!(image_categories().unwrap().is_empty());
        assert!(images().unwrap().iter().all(|c| c.category.is_some()), "deleting a category keeps the ids; the page reads them as uncategorised");

        lock();
        assert!(images().is_err(), "locked");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
