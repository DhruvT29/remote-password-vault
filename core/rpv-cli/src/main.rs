//! Command-line preview of the vault core. A developer tool for checking each backend step, not the real app.
//! shortcut: typed passwords here aren't wiped from memory; the real app will hand them straight to the core.

use std::collections::HashMap;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

use chrono::{Local, TimeZone};
use rpv_core::{generate, import_vault_py, strength, Category, Entry, Error, Vault};

const HELP: &str = "\
Entries (use the first characters of an id, as shown by list):
  list                  entries outside the trash (favourites first)
  list trash            entries in the trash
  list <category>       entries in one category
  search <text>         search names, usernames, websites and notes
  add                   add an entry (leave the password empty to generate one)
  show <id>             details, password hidden
  reveal <id>           show the password
  edit <id>             edit an entry (Enter keeps a value, '-' clears category)
  fav <id>              mark or unmark as favourite
  history <id> [reveal] older versions (last 5)
  trash <id> | restore <id>
  purge <id>            delete a trashed entry for good
  empty-trash           delete everything in the trash for good
Categories:
  cats                  list categories
  cat-add <name> [#colour]
  cat-rename <id> <new name>
  cat-del <id>
Other:
  gen [length] [nosymbols]   generate a password (default 20 with symbols)
  stats                 dashboard numbers
  import [file]         import from vault.py (default: .secure_vault.enc in your home folder)
  passwd                change the master password
Images and PDFs:
  imgs                  list images
  img-add <file> [name] add an image or PDF (images over 10 MB are shrunk)
  img-save <id> <file>  write a decrypted copy (for checking only)
  img-cats | img-cat-add <name>
Devices:
  devices               linked devices
  rename-device <name>
  link                  show a code for a new device to join with
  link-scan <code>      link a new device that shows a code (one without a camera)
Sync and backup:
  sync-setup <owner/repo>   save the private sync repository and a token
  sync                  sync through GitHub
  sync-folder <folder>  sync through a folder instead
  wifi-serve            wait for a linked device on this Wi-Fi (2 minutes)
  wifi-sync [ip:port]   find a waiting device (or use the address) and sync
  conflicts | resolve <id> mine|theirs
  backup <file> | restore-backup <file>
  lock                lock and go back to the password prompt
  quit";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = args.first().map(PathBuf::from).unwrap_or_else(|| PathBuf::from("rpv-dev-vault"));
    println!("Remote Password Vault, core preview. Vault folder: {}", dir.display());
    // Joining from a new device: `rpv-cli <folder> join "<code>"`, or `rpv-cli <folder> receive` to show a code.
    match args.get(1).map(String::as_str) {
        Some("join") => {
            let (Some(name), Some(pw)) = (ask("Name for this device: "), secret("Master password: ")) else { return };
            match rpv_core::link_join(&dir, args.get(2).map(String::as_str).unwrap_or(""), &name, &pw) {
                Ok(_) => println!("Linked. Start again without 'join' to unlock."),
                Err(e) => println!("Linking failed: {e}"),
            }
            return;
        }
        Some("receive") => {
            let (Some(name), Some(pw)) = (ask("Name for this device: "), secret("Master password: ")) else { return };
            let result = rpv_core::link_invite_receiver().and_then(|inv| {
                println!("Scan this code from a linked device (link-scan), within 2 minutes:\n{}", inv.qr);
                rpv_core::link_receive(&dir, inv, &name, &pw)
            });
            match result {
                Ok(_) => println!("Linked. Start again without 'receive' to unlock."),
                Err(e) => println!("Linking failed: {e}"),
            }
            return;
        }
        _ => {}
    }
    while let Some(vault) = login(&dir) {
        match vault.device_name() {
            Ok(name) => println!("Unlocked on '{name}'. Type 'help' for commands."),
            Err(e) => println!("Unlocked, but the device record failed to load: {e}"),
        }
        if vault.backup_reminder_due().unwrap_or(false) {
            println!("Reminder: no backup for over 5 days, and the vault has changed since. Use 'backup <file>'.");
            let _ = vault.backup_reminder_shown();
        }
        if let Ok(c) = vault.conflicts()
            && !c.is_empty()
        {
            println!("{} entr{} changed on two devices at once. Type 'conflicts'.", c.len(), if c.len() == 1 { "y was" } else { "ies were" });
        }
        if !session(&vault) {
            return;
        }
        drop(vault); // dropping the vault wipes its keys
        println!("Locked.");
    }
}

fn login(dir: &Path) -> Option<Vault> {
    if !Vault::exists(dir) {
        println!("No vault here yet. Let's set one up.");
        loop {
            let name = ask("Device name: ")?;
            let pw = secret("Master password (at least 12 characters): ")?;
            if secret("Master password again: ")? != pw {
                println!("The passwords don't match.");
                continue;
            }
            println!("Creating the vault...");
            match Vault::create(dir, &pw, &name) {
                Ok(v) => return Some(v),
                Err(e) => println!("{e}"),
            }
        }
    }
    loop {
        let pw = secret("Master password: ")?;
        let started = std::time::Instant::now();
        match Vault::unlock(dir, &pw) {
            Ok(v) => {
                println!("(unlocking took {} ms)", started.elapsed().as_millis());
                return Some(v);
            }
            Err(Error::WrongPassword) => println!("Wrong password."),
            Err(e) => {
                println!("{e}");
                return None;
            }
        }
    }
}

/// Returns true to lock and log in again, false to quit.
fn session(v: &Vault) -> bool {
    loop {
        let Some(line) = ask("rpv> ") else { return false };
        let line = line.trim();
        let (cmd, arg) = line.split_once(' ').map(|(c, a)| (c, a.trim())).unwrap_or((line, ""));
        let result = match cmd {
            "" => Ok(()),
            "help" => {
                println!("{HELP}");
                Ok(())
            }
            "list" => list(v, arg),
            "search" => print_entries(v, v.search(arg)),
            "add" => add(v),
            "show" => find(v, arg).and_then(|id| show(v, &id)),
            "reveal" => find(v, arg).and_then(|id| v.entry(&id)).map(|e| println!("{}", e.password)),
            "edit" => find(v, arg).and_then(|id| edit(v, &id)),
            "fav" => find(v, arg).and_then(|id| {
                let mut e = v.entry(&id)?;
                e.favourite = !e.favourite;
                println!("{}", if e.favourite { "Marked as favourite." } else { "No longer a favourite." });
                v.update_entry(&id, e)
            }),
            "history" => history(v, arg),
            "trash" => find(v, arg).and_then(|id| v.trash(&id)).map(|_| println!("Moved to the trash.")),
            "restore" => find(v, arg).and_then(|id| v.restore(&id)).map(|_| println!("Restored.")),
            "purge" => find(v, arg).and_then(|id| v.purge(&id)).map(|_| println!("Deleted for good.")),
            "empty-trash" => v.empty_trash().map(|n| println!("Deleted {n} entr{} for good.", if n == 1 { "y" } else { "ies" })),
            "cats" => cats(v),
            "cat-add" => {
                let (name, colour) = match arg.rsplit_once(' ') {
                    Some((n, c)) if c.starts_with('#') => (n, c),
                    _ => (arg, ""),
                };
                v.add_category(name, colour).map(|_| println!("Category added."))
            }
            "cat-rename" => {
                let (id, name) = arg.split_once(' ').unwrap_or((arg, ""));
                find_cat(v, id).and_then(|(id, mut c)| {
                    c.name = name.trim().into();
                    v.update_category(&id, c)
                })
            }
            "cat-del" => find_cat(v, arg).and_then(|(id, _)| v.delete_category(&id)).map(|_| println!("Category deleted; its entries are now uncategorised.")),
            "gen" => gen_password(arg),
            "stats" => stats(v),
            "import" => import(v, arg),
            "passwd" => {
                let cur = secret("Current master password: ").unwrap_or_default();
                let new = secret("New master password: ").unwrap_or_default();
                if secret("New master password again: ").unwrap_or_default() != new {
                    Err(Error::Invalid("the new passwords don't match".into()))
                } else {
                    v.change_master_password(&cur, &new).map(|_| println!("Changed. Other devices ask for it after their next sync."))
                }
            }
            "imgs" => imgs(v),
            "img-add" => {
                let (file, name) = arg.split_once(' ').unwrap_or((arg, ""));
                let name = if name.is_empty() { Path::new(file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { name.into() };
                std::fs::read(file)
                    .map_err(Error::Io)
                    .and_then(|bytes| v.add_file(&name, &bytes, None))
                    .and_then(|id| v.image(&id).map(|m| println!("Added {} ({}, {} KB).", &id[..6], m.mime, m.size / 1024)))
            }
            "img-save" => {
                let (id, file) = arg.split_once(' ').unwrap_or((arg, ""));
                find_image(v, id).and_then(|id| v.file_bytes(&id)).and_then(|b| std::fs::write(file.trim(), &b[..]).map_err(Error::Io)).map(|_| println!("Written (unencrypted: delete it when done)."))
            }
            "img-cats" => v.image_categories().map(|cs| cs.iter().for_each(|(id, c)| println!("{}  {}", &id[..6], c.name))),
            "img-cat-add" => v.add_image_category(arg).map(|_| println!("Image category added.")),
            "devices" => v.devices().map(|ds| ds.iter().for_each(|d| println!("{}{}", d.name, if d.this_device { "  (this device)" } else { "" }))),
            "rename-device" => v.rename_device(arg).map(|_| println!("Renamed.")),
            "link" => v.link_invite().and_then(|inv| {
                println!("On the new device run:  rpv-cli <folder> join \"{}\"   (within 2 minutes)", inv.qr);
                v.link_send(inv, |name| ask(&format!("Link the device '{name}'? (y/n) ")).is_some_and(|a| a.trim().eq_ignore_ascii_case("y")))
            })
            .map(|name| println!("Linked '{name}'.")),
            "link-scan" => v
                .link_scan(arg.trim_matches('"'), |name| ask(&format!("Link the device '{name}'? (y/n) ")).is_some_and(|a| a.trim().eq_ignore_ascii_case("y")))
                .map(|name| println!("Linked '{name}'.")),
            "sync-setup" => {
                let token = secret("GitHub access token (only for this repository): ").unwrap_or_default();
                v.set_github(arg, &token).map(|_| println!("Saved. Type 'sync'."))
            }
            "sync" => v.sync_github().map(report),
            "sync-folder" => v.sync_folder(Path::new(arg)).map(report),
            "wifi-serve" => rpv_core::wifi_listener().and_then(|l| {
                let port = l.local_addr().map_err(Error::Io)?.port();
                let _advert = v.wifi_advertise(port)?;
                println!("Waiting on port {port} for 2 minutes. On the other device: wifi-sync");
                v.wifi_serve_one(&l, std::time::Duration::from_secs(120))
            })
            .map(report),
            "wifi-sync" => {
                let addr = if arg.is_empty() {
                    println!("Looking for your devices on this network...");
                    v.wifi_discover(std::time::Duration::from_secs(5)).and_then(|found| found.into_iter().next().ok_or_else(|| Error::Invalid("no device found; run wifi-serve on it first".into())))
                } else {
                    arg.parse().map_err(|_| Error::Invalid("give an address like 192.168.1.5:50123".into()))
                };
                addr.and_then(|a| v.wifi_sync(a)).map(report)
            }
            "conflicts" => v.conflicts().map(|cs| {
                if cs.is_empty() {
                    println!("No conflicts.");
                }
                for c in cs {
                    println!("{}  {}\n    mine:   {} / {} / modified {}\n    theirs: {} / {} / modified {}", &c.id[..6], c.mine.name, c.mine.username, c.mine.url, when(c.mine.modified), c.theirs.username, c.theirs.url, when(c.theirs.modified));
                }
            }),
            "resolve" => {
                let (id, which) = arg.split_once(' ').unwrap_or((arg, ""));
                match which.trim() {
                    "mine" | "theirs" => find(v, id).and_then(|id| v.resolve_conflict(&id, which.trim() == "theirs")).map(|_| println!("Resolved; it reaches the other devices at the next sync.")),
                    _ => Err(Error::Invalid("say 'mine' or 'theirs'".into())),
                }
            }
            "backup" => v.backup_to(Path::new(arg)).map(|n| println!("Backed up {n} records. Upload the file to your Google Drive.")),
            "restore-backup" => restore_backup(v, arg),
            "lock" => return true,
            "quit" | "exit" => return false,
            _ => {
                println!("Unknown command. Type 'help'.");
                Ok(())
            }
        };
        if let Err(e) = result {
            println!("Error: {e}");
        }
    }
}

fn list(v: &Vault, arg: &str) -> rpv_core::Result<()> {
    let all = v.entries()?;
    let shown = match arg {
        "" => all.into_iter().filter(|(_, e)| e.trashed.is_none()).collect(),
        "trash" => all.into_iter().filter(|(_, e)| e.trashed.is_some()).collect(),
        name => {
            let (cat_id, _) = v
                .categories()?
                .into_iter()
                .find(|(_, c)| c.name.eq_ignore_ascii_case(name))
                .ok_or_else(|| Error::Invalid(format!("no category called '{name}'")))?;
            all.into_iter().filter(|(_, e)| e.trashed.is_none() && e.category.as_deref() == Some(cat_id.as_str())).collect()
        }
    };
    print_entries(v, Ok(shown))
}

fn print_entries(v: &Vault, entries: rpv_core::Result<Vec<(String, Entry)>>) -> rpv_core::Result<()> {
    let mut entries = entries?;
    entries.sort_by_key(|(_, e)| !e.favourite); // stable sort keeps name order within each group
    let names = category_names(v)?;
    if entries.is_empty() {
        println!("(nothing)");
    }
    for (id, e) in &entries {
        let cat = e.category.as_ref().and_then(|c| names.get(c)).map(String::as_str).unwrap_or("-");
        let weak = if strength(&e.password) < 3 { "weak" } else { "" };
        println!("{}  {}{:<24} {:<28} {:<14} {weak}", &id[..6], if e.favourite { '*' } else { ' ' }, e.name, e.username, cat);
    }
    Ok(())
}

fn add(v: &Vault) -> rpv_core::Result<()> {
    let mut e = Entry::default();
    e.name = ask("Name: ").unwrap_or_default();
    e.username = ask("Username: ").unwrap_or_default();
    e.password = secret("Password (Enter to generate one): ").unwrap_or_default();
    if e.password.is_empty() {
        e.password = generate(20, true)?;
        println!("Generated a 20-character password.");
    }
    e.url = ask("Website: ").unwrap_or_default();
    e.notes = ask("Notes: ").unwrap_or_default();
    e.category = pick_category(v, &ask("Category (Enter for none): ").unwrap_or_default(), None)?;
    let score = strength(&e.password);
    let id = v.add_entry(e)?;
    println!("Saved as {}. Strength: {score}/4 ({}).", &id[..6], label(score));
    Ok(())
}

fn edit(v: &Vault, id: &str) -> rpv_core::Result<()> {
    let mut e = v.entry(id)?;
    let keep = |label: &str, cur: &str| ask(&format!("{label} [{cur}]: ")).filter(|s| !s.is_empty()).unwrap_or_else(|| cur.to_string());
    e.name = keep("Name", &e.name);
    e.username = keep("Username", &e.username);
    match secret("New password (Enter keeps it, 'g' generates): ").unwrap_or_default().as_str() {
        "" => {}
        "g" => {
            e.password = generate(20, true)?;
            println!("Generated a 20-character password.");
        }
        p => e.password = p.to_string(),
    }
    e.url = keep("Website", &e.url);
    e.notes = keep("Notes", &e.notes);
    let names = category_names(v)?;
    let current = e.category.as_ref().and_then(|c| names.get(c)).cloned().unwrap_or_default();
    e.category = pick_category(v, &ask(&format!("Category [{current}] ('-' for none): ")).unwrap_or_default(), e.category.clone())?;
    v.update_entry(id, e)?;
    println!("Saved.");
    Ok(())
}

fn show(v: &Vault, id: &str) -> rpv_core::Result<()> {
    let e = v.entry(id)?;
    let names = category_names(v)?;
    let score = strength(&e.password);
    println!("Name:      {}", e.name);
    println!("Username:  {}", e.username);
    println!("Password:  ************  (strength {score}/4, {}; 'reveal {}' shows it)", label(score), &id[..6]);
    println!("Website:   {}", e.url);
    println!("Notes:     {}", e.notes);
    println!("Category:  {}", e.category.as_ref().and_then(|c| names.get(c)).map(String::as_str).unwrap_or("-"));
    println!("Favourite: {}", if e.favourite { "yes" } else { "no" });
    println!("Created:   {}", when(e.created));
    println!("Modified:  {}", when(e.modified));
    if let Some(t) = e.trashed {
        println!("In trash since {}", when(t));
    }
    println!("Versions:  {} older", e.history.len());
    Ok(())
}

fn history(v: &Vault, arg: &str) -> rpv_core::Result<()> {
    let (prefix, reveal) = match arg.split_once(' ') {
        Some((p, "reveal")) => (p, true),
        _ => (arg, false),
    };
    let e = v.entry(&find(v, prefix)?)?;
    if e.history.is_empty() {
        println!("No older versions.");
    }
    for (i, s) in e.history.iter().enumerate() {
        let pw = if reveal { s.password.as_str() } else { "************" };
        println!("{}. until {}: {} / {} / {} / {}", i + 1, when(s.modified), s.name, s.username, pw, s.url);
    }
    Ok(())
}

fn cats(v: &Vault) -> rpv_core::Result<()> {
    let entries = v.entries()?;
    let cats = v.categories()?;
    if cats.is_empty() {
        println!("(no categories)");
    }
    for (id, c) in cats {
        let n = entries.iter().filter(|(_, e)| e.trashed.is_none() && e.category.as_deref() == Some(id.as_str())).count();
        println!("{}  {:<20} {:<9} {n} entr{}", &id[..6], c.name, c.colour, if n == 1 { "y" } else { "ies" });
    }
    Ok(())
}

fn gen_password(arg: &str) -> rpv_core::Result<()> {
    let mut len = 20;
    let mut symbols = true;
    for a in arg.split_whitespace() {
        match a {
            "nosymbols" => symbols = false,
            n => len = n.parse().map_err(|_| Error::Invalid(format!("'{n}' isn't a length")))?,
        }
    }
    let p = generate(len, symbols)?;
    let score = strength(&p);
    println!("{p}  (strength {score}/4, {})", label(score));
    Ok(())
}

fn stats(v: &Vault) -> rpv_core::Result<()> {
    let all = v.entries()?;
    let active: Vec<_> = all.iter().filter(|(_, e)| e.trashed.is_none()).collect();
    let strong = active.iter().filter(|(_, e)| strength(&e.password) >= 3).count();
    let pct = if active.is_empty() { 100 } else { strong * 100 / active.len() };
    println!("Total passwords:    {}", active.len());
    println!("Categories:         {}", v.categories()?.len());
    println!("Strong passwords:   {pct}% ({} weak)", active.len() - strong);
    println!("Favourites:         {}", active.iter().filter(|(_, e)| e.favourite).count());
    println!("In the trash:       {}", all.len() - active.len());
    Ok(())
}

fn import(v: &Vault, arg: &str) -> rpv_core::Result<()> {
    let file = if arg.is_empty() {
        let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).unwrap_or_default();
        PathBuf::from(home).join(".secure_vault.enc")
    } else {
        PathBuf::from(arg)
    };
    if !file.exists() {
        return Err(Error::Invalid(format!("no file at {}", file.display())));
    }
    let pw = secret("vault.py master password: ").unwrap_or_default();
    println!("Reading {} (PBKDF2, 600,000 rounds)...", file.display());
    match import_vault_py(v, &file, &pw) {
        Ok((n, skipped)) => {
            println!("Imported {n} entr{}; {skipped} already here, skipped.", if n == 1 { "y" } else { "ies" });
            Ok(())
        }
        Err(Error::WrongPassword) => Err(Error::Invalid("wrong password for that vault.py file".into())),
        Err(e) => Err(e),
    }
}

fn imgs(v: &Vault) -> rpv_core::Result<()> {
    let list = v.images()?;
    if list.is_empty() {
        println!("(no images)");
    }
    for (id, m) in list {
        let dims = if m.width > 0 { format!("{}x{}", m.width, m.height) } else { "-".into() };
        println!("{}  {:<24} {:<16} {:>9} {:>6} KB{}", &id[..6], m.name, m.mime, dims, m.size / 1024, if m.trashed.is_some() { "  (trash)" } else { "" });
    }
    Ok(())
}

fn restore_backup(v: &Vault, file: &str) -> rpv_core::Result<()> {
    let path = Path::new(file);
    let items = v.restore_preview(path)?;
    if items.is_empty() {
        println!("Everything in this backup is already here.");
        return Ok(());
    }
    for (i, it) in items.iter().enumerate() {
        println!("{:>3}. [{}] {} {}", i + 1, if it.deleted_since { ' ' } else { 'x' }, it.kind, it.name);
        if it.deleted_since {
            println!("        (deleted for good after this backup; unticked)");
        }
    }
    let pick = ask("Enter restores the ticked ones; or type numbers (e.g. 1,3), 'all' or 'none': ").unwrap_or_default();
    let chosen: Vec<String> = match pick.trim() {
        "" => items.iter().filter(|i| !i.deleted_since).map(|i| i.id.clone()).collect(),
        "all" => items.iter().map(|i| i.id.clone()).collect(),
        "none" => Vec::new(),
        list => list.split(',').filter_map(|n| n.trim().parse::<usize>().ok()).filter_map(|n| items.get(n.wrapping_sub(1))).map(|i| i.id.clone()).collect(),
    };
    let n = v.restore_backup(path, &chosen)?;
    println!("Restored {n}.");
    Ok(())
}

fn report(r: rpv_core::SyncReport) {
    println!("Sent {}, received {}.{}", r.sent, r.received, if r.conflicts > 0 { format!(" {} new conflict(s): type 'conflicts'.", r.conflicts) } else { String::new() });
}

fn find_image(v: &Vault, prefix: &str) -> rpv_core::Result<String> {
    let hits: Vec<String> = v.images()?.into_iter().map(|(id, _)| id).filter(|id| !prefix.is_empty() && id.starts_with(prefix)).collect();
    match hits.len() {
        1 => Ok(hits.into_iter().next().unwrap()),
        0 => Err(Error::Invalid(format!("no image id starts with '{prefix}' (see 'imgs')"))),
        _ => Err(Error::Invalid("several images match; type more characters".into())),
    }
}

// ---- helpers ----

fn find(v: &Vault, prefix: &str) -> rpv_core::Result<String> {
    if prefix.is_empty() {
        return Err(Error::Invalid("give the first characters of an entry id (see 'list')".into()));
    }
    let hits: Vec<String> = v.entries()?.into_iter().map(|(id, _)| id).filter(|id| id.starts_with(prefix)).collect();
    match hits.len() {
        1 => Ok(hits.into_iter().next().unwrap()),
        0 => Err(Error::Invalid(format!("no entry id starts with '{prefix}'"))),
        _ => Err(Error::Invalid("several entries match; type more characters".into())),
    }
}

fn find_cat(v: &Vault, prefix: &str) -> rpv_core::Result<(String, Category)> {
    let mut hits: Vec<_> = v.categories()?.into_iter().filter(|(id, _)| !prefix.is_empty() && id.starts_with(prefix)).collect();
    match hits.len() {
        1 => Ok(hits.remove(0)),
        0 => Err(Error::Invalid(format!("no category id starts with '{prefix}' (see 'cats')"))),
        _ => Err(Error::Invalid("several categories match; type more characters".into())),
    }
}

/// Category name typed by the user -> id. Empty keeps `current`, '-' clears it.
fn pick_category(v: &Vault, name: &str, current: Option<String>) -> rpv_core::Result<Option<String>> {
    match name.trim() {
        "" => Ok(current),
        "-" => Ok(None),
        n => v
            .categories()?
            .into_iter()
            .find(|(_, c)| c.name.eq_ignore_ascii_case(n))
            .map(|(id, _)| Some(id))
            .ok_or_else(|| Error::Invalid(format!("no category called '{n}'; create it first with cat-add"))),
    }
}

fn category_names(v: &Vault) -> rpv_core::Result<HashMap<String, String>> {
    Ok(v.categories()?.into_iter().map(|(id, c)| (id, c.name)).collect())
}

fn label(score: u8) -> &'static str {
    ["very weak", "weak", "fair", "strong", "very strong"][score.min(4) as usize]
}

fn when(ts: i64) -> String {
    Local.timestamp_opt(ts, 0).single().map(|d| d.format("%d %b %Y %H:%M").to_string()).unwrap_or_default()
}

/// One line of input; None at end of input.
fn ask(prompt: &str) -> Option<String> {
    print!("{prompt}");
    io::stdout().flush().ok();
    let mut s = String::new();
    match io::stdin().lock().read_line(&mut s) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(s.trim_end_matches(['\r', '\n']).to_string()),
    }
}

/// Hidden input in a terminal; plain line when input is piped (for scripted checks).
fn secret(prompt: &str) -> Option<String> {
    if io::stdin().is_terminal() { rpassword::prompt_password(prompt).ok() } else { ask(prompt) }
}
