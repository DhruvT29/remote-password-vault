//! The Passwords tab (F2) and the entry editor (F3). Passwords cross to Flutter only when
//! revealed, copied (outside Windows) or typed into the editor (TECH-PLAN 6).
use super::vault::with;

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

/// Adds a category after the last one. `colour` is `#rrggbb`.
pub fn add_category(name: String, colour: String) -> anyhow::Result<String> {
    let colour = check_colour(&colour)?;
    with(|v| Ok(v.add_category(&name, &colour)?))
}

/// Renames and/or recolours a category; its place in the list stays.
pub fn update_category(id: String, name: String, colour: String) -> anyhow::Result<()> {
    let colour = check_colour(&colour)?;
    with(|v| {
        let position = v.categories()?.into_iter().find(|(c, _)| *c == id).ok_or_else(|| anyhow::anyhow!("that category is gone"))?.1.position;
        Ok(v.update_category(&id, rpv_core::Category { name, colour, position })?)
    })
}

/// Deletes a category. Its entries stay and read as uncategorised.
pub fn delete_category(id: String) -> anyhow::Result<()> {
    with(|v| Ok(v.delete_category(&id)?))
}

/// Puts the categories in the order of `ids`; any not listed (added meanwhile) go last, in their old order.
/// Positions become 0, 1, 2... and only the categories whose position changes are written.
pub fn reorder_categories(ids: Vec<String>) -> anyhow::Result<()> {
    with(|v| {
        let mut all = v.categories()?;
        let old: Vec<String> = all.iter().map(|(id, _)| id.clone()).collect();
        let mut order: Vec<String> = Vec::new();
        for id in ids.into_iter().filter(|id| old.contains(id)) {
            if !order.contains(&id) {
                order.push(id);
            }
        }
        let rest: Vec<String> = old.into_iter().filter(|id| !order.contains(id)).collect();
        order.extend(rest);
        for (position, id) in order.iter().enumerate() {
            if let Some((_, c)) = all.iter_mut().find(|(i, _)| i == id).filter(|(_, c)| c.position != position as i64) {
                c.position = position as i64;
                v.update_category(id, c.clone())?;
            }
        }
        Ok(())
    })
}

/// Colours are stored as `#rrggbb`, lower case.
fn check_colour(colour: &str) -> anyhow::Result<String> {
    let c = colour.trim().to_ascii_lowercase();
    match c.strip_prefix('#') {
        Some(h) if h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()) => Ok(c),
        _ => anyhow::bail!("a colour looks like #00ff66"),
    }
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

/// The editor's view of an entry, without its password (see `reveal_password`).
pub struct EntryDetails {
    pub id: String,
    pub name: String,
    pub username: String,
    pub url: String,
    pub notes: String,
    pub category: Option<String>,
    pub favourite: bool,
    /// zxcvbn score of the current password, 0 to 4.
    pub strength: u8,
    pub created: i64,
    pub modified: i64,
    /// Up to the last five earlier versions, newest first, without passwords (FEATURES 16).
    pub versions: Vec<Version>,
}

pub struct Version {
    pub name: String,
    pub username: String,
    pub url: String,
    pub notes: String,
    pub category: Option<String>,
    pub modified: i64,
}

/// What the editor saves. A `password` of None keeps the current one.
pub struct EntryInput {
    pub name: String,
    pub username: String,
    pub url: String,
    pub notes: String,
    pub category: Option<String>,
    pub password: Option<String>,
}

pub fn entry_details(id: String) -> anyhow::Result<EntryDetails> {
    with(|v| {
        let e = v.entry(&id)?;
        Ok(EntryDetails {
            id,
            name: e.name.clone(),
            username: e.username.clone(),
            url: e.url.clone(),
            notes: e.notes.clone(),
            category: e.category.clone(),
            favourite: e.favourite,
            strength: rpv_core::strength(&e.password),
            created: e.created,
            modified: e.modified,
            versions: e
                .history
                .iter()
                .map(|h| Version {
                    name: h.name.clone(),
                    username: h.username.clone(),
                    url: h.url.clone(),
                    notes: h.notes.clone(),
                    category: h.category.clone(),
                    modified: h.modified,
                })
                .collect(),
        })
    })
}

/// The password, for the eye button or to edit it.
pub fn reveal_password(id: String) -> anyhow::Result<String> {
    with(|v| Ok(v.entry(&id)?.password.clone()))
}

/// An older version's password (0 is the newest), to restore that version.
pub fn version_password(id: String, index: u32) -> anyhow::Result<String> {
    with(|v| {
        let e = v.entry(&id)?;
        let h = e.history.get(index as usize).ok_or_else(|| anyhow::anyhow!("that version is gone"))?;
        Ok(h.password.clone())
    })
}

pub fn add_entry(input: EntryInput) -> anyhow::Result<String> {
    let password = input.password.clone().filter(|p| !p.is_empty()).ok_or_else(|| anyhow::anyhow!("the password can't be empty"))?;
    with(|v| {
        let mut e = rpv_core::Entry::default();
        fill(&mut e, input, Some(password))?;
        Ok(v.add_entry(e)?)
    })
}

pub fn update_entry(id: String, input: EntryInput) -> anyhow::Result<()> {
    with(|v| {
        let mut e = v.entry(&id)?;
        let password = input.password.clone();
        fill(&mut e, input, password)?;
        Ok(v.update_entry(&id, e)?)
    })
}

/// Moves an entry to the trash (FEATURES 16); it stays there until the trash is emptied.
pub fn trash_entry(id: String) -> anyhow::Result<()> {
    with(|v| Ok(v.trash(&id)?))
}

fn fill(e: &mut rpv_core::Entry, input: EntryInput, password: Option<String>) -> anyhow::Result<()> {
    if password.as_deref() == Some("") {
        anyhow::bail!("the password can't be empty");
    }
    e.name = input.name.trim().into();
    e.username = input.username.trim().into();
    e.url = input.url.trim().into();
    e.notes = input.notes;
    e.category = input.category;
    if let Some(p) = password {
        e.password = p;
    }
    Ok(())
}

/// FEATURES 28: length 8 to 128, with or without symbols.
#[flutter_rust_bridge::frb(sync)]
pub fn generate_password(length: u32, symbols: bool) -> anyhow::Result<String> {
    Ok(rpv_core::generate(length as usize, symbols)?)
}

/// zxcvbn score 0 to 4; 3 and up counts as strong.
#[flutter_rust_bridge::frb(sync)]
pub fn password_strength(password: String) -> u8 {
    rpv_core::strength(&password)
}

/// Keeps the open editor's unsaved fields, encrypted on this device, for the next unlock (FEATURES 25).
pub fn save_draft(data: String) -> anyhow::Result<()> {
    with(|v| Ok(v.save_draft(data.as_bytes())?))
}

/// The draft saved at the last lock, if any; reading it removes it.
pub fn take_draft() -> anyhow::Result<Option<String>> {
    with(|v| Ok(v.take_draft()?.map(|d| String::from_utf8_lossy(&d).into_owned())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::vault::{create_vault, lock, TEST_SERIAL};

    fn names() -> Vec<String> {
        categories().unwrap().into_iter().map(|c| c.name).collect()
    }

    #[test]
    fn categories_keep_their_order_through_edits_and_deletes() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("rpv-categories-{}", std::process::id()));
        create_vault(dir.to_string_lossy().into(), "PC".into(), "correct horse battery".into()).unwrap();

        let ids: Vec<String> = ["A", "B", "C", "D"].iter().map(|n| add_category(n.to_string(), "#00ff66".into()).unwrap()).collect();
        assert_eq!(names(), ["A", "B", "C", "D"]);

        reorder_categories(vec![ids[3].clone(), ids[1].clone(), ids[3].clone(), "unknown".into(), ids[0].clone()]).unwrap();
        assert_eq!(names(), ["D", "B", "A", "C"], "listed ones first, once each; the rest keep their order after");

        // A rename and a recolour leave the place alone; the colour is stored lower case.
        update_category(ids[1].clone(), "Bee".into(), "#3D8BFF".into()).unwrap();
        let bee = categories().unwrap().remove(1);
        assert_eq!((bee.name.as_str(), bee.colour.as_str()), ("Bee", "#3d8bff"));
        assert!(update_category(ids[1].clone(), "a".into(), "#3d8bff".into()).is_err(), "names are unique, ignoring case");
        assert!(update_category(ids[1].clone(), "Bee".into(), "blue".into()).is_err());
        assert!(add_category("E".into(), "#12345".into()).is_err());

        // After a delete the next new category still goes last.
        delete_category(ids[3].clone()).unwrap();
        add_category("E".into(), "#ff8a00".into()).unwrap();
        assert_eq!(names(), ["Bee", "A", "C", "E"]);

        // Entries in a deleted category read as uncategorised, and the counts follow.
        let entry = add_entry(EntryInput {
            name: "X".into(),
            username: String::new(),
            url: String::new(),
            notes: String::new(),
            category: Some(ids[0].clone()),
            password: Some("x7#Lq9!vR2@mZ4$w".into()),
        })
        .unwrap();
        assert_eq!(categories().unwrap().iter().find(|c| c.id == ids[0]).unwrap().count, 1);
        delete_category(ids[0].clone()).unwrap();
        assert_eq!(names(), ["Bee", "C", "E"]);
        assert_eq!(entries(String::new()).unwrap().iter().find(|e| e.id == entry).unwrap().category.as_deref(), Some(ids[0].as_str()));

        lock();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
