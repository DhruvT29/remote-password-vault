//! The Devices page (F7): the linked devices, renaming this one, and linking by QR code (TECH-PLAN 8).
//! Linking waits up to 2 minutes for the other device, so it never runs inside `with()`: it uses a second
//! handle on the vault (`Vault::reopen`) and drops it when the call returns.
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use flutter_rust_bridge::DartFnFuture;
use rpv_core::{LinkInvite, Vault};

use super::vault::{open, with};

pub struct DeviceCard {
    pub id: String,
    pub name: String,
    pub this_device: bool,
    /// Unix seconds; None: never (FEATURES 29).
    pub last_synced: Option<i64>,
}

/// The code shown on this device, between "show the code" and "wait for the other device".
static PENDING: Mutex<Option<LinkInvite>> = Mutex::new(None);
/// The port of the code being waited on, so Cancel can end the wait at once.
static WAITING: Mutex<Option<u16>> = Mutex::new(None);

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Linked devices by name.
pub fn devices() -> anyhow::Result<Vec<DeviceCard>> {
    with(|v| {
        v.devices()?
            .into_iter()
            .map(|d| Ok(DeviceCard { last_synced: v.last_synced(&d.id)?, id: d.id, name: d.name, this_device: d.this_device }))
            .collect()
    })
}

/// Names are unique among the devices.
pub fn rename_this_device(name: String) -> anyhow::Result<()> {
    with(|v| Ok(v.rename_device(&name)?))
}

/// On a linked device: makes a code for the new device to scan, and returns its text for the QR.
pub fn link_show_code() -> anyhow::Result<String> {
    let inv = with(|v| Ok(v.link_invite()?))?;
    let qr = inv.qr.clone();
    *lock(&PENDING) = Some(inv);
    Ok(qr)
}

/// Waits for the new device to scan the code (up to 2 minutes), asks `confirm(name)` and sends the vault.
/// Returns the new device's name. Locking while waiting counts as a decline.
pub fn link_wait_and_send(confirm: impl Fn(String) -> DartFnFuture<bool> + Send + Sync + 'static) -> anyhow::Result<String> {
    let inv = lock(&PENDING).take().ok_or_else(|| anyhow::anyhow!("no linking code is showing"))?;
    let qr = inv.qr.clone();
    // Waiting from before the second handle opens, so a Cancel in between also ends the wait.
    waiting(&qr, || {
        let handle = with(|v| Ok(v.reopen()?))?;
        Ok(handle.link_send(inv, |name| ask(&confirm, name))?)
    })
}

/// On a linked phone: the new device (no camera) shows a code, this phone scans it.
pub fn link_scan_and_send(qr: String, confirm: impl Fn(String) -> DartFnFuture<bool> + Send + Sync + 'static) -> anyhow::Result<String> {
    let handle = with(|v| Ok(v.reopen()?))?;
    Ok(handle.link_scan(&qr, |name| ask(&confirm, name))?)
}

/// On a new device without a camera: makes a code for a linked phone to scan, and returns its text for the QR.
pub fn link_new_show_code() -> anyhow::Result<String> {
    let inv = rpv_core::link_invite_receiver()?;
    let qr = inv.qr.clone();
    *lock(&PENDING) = Some(inv);
    Ok(qr)
}

/// On a new device: waits for the linked phone to scan the code (up to 2 minutes), then opens the new vault in `dir`.
pub fn link_new_receive(dir: String, device_name: String, password: String) -> anyhow::Result<()> {
    let inv = lock(&PENDING).take().ok_or_else(|| anyhow::anyhow!("no linking code is showing"))?;
    let qr = inv.qr.clone();
    open(waiting(&qr, || receive_with(&dir, inv, &device_name, &password))?);
    Ok(())
}

/// On a new device that scanned a linked device's code: copies the vault into `dir` and opens it.
pub fn link_new_join(dir: String, qr: String, device_name: String, password: String) -> anyhow::Result<()> {
    open(rpv_core::link_join(Path::new(&dir), &qr, &device_name, &password)?);
    Ok(())
}

/// Drops the code being shown and ends a wait on it. Never blocks.
#[flutter_rust_bridge::frb(sync)]
pub fn link_cancel() {
    *lock(&PENDING) = None;
    if let Some(port) = lock(&WAITING).take() {
        // The waiting call is stuck in `accept`; a connection that hangs up at once makes it return.
        let _ = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_secs(1));
    }
}

/// Asks the user in Dart, from a worker thread. A locked vault never agrees: checked after the answer,
/// which may come minutes later.
fn ask(confirm: &(impl Fn(String) -> DartFnFuture<bool> + Send + Sync), name: &str) -> bool {
    futures::executor::block_on(confirm(name.to_string())) && super::vault::seconds_left() > 0
}

/// Runs a call that waits on the code `qr`, which `link_cancel` can end.
fn waiting<T>(qr: &str, run: impl FnOnce() -> T) -> T {
    *lock(&WAITING) = qr.split(' ').nth(2).and_then(|a| a.parse::<SocketAddr>().ok()).map(|a| a.port());
    let r = run();
    *lock(&WAITING) = None;
    r
}

fn receive_with(dir: &str, inv: LinkInvite, device_name: &str, password: &str) -> anyhow::Result<Vault> {
    Ok(rpv_core::link_receive(Path::new(dir), inv, device_name, password)?)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::api::vault::{create_vault, lock as lock_vault, TEST_SERIAL};
    use std::path::PathBuf;

    const PW: &str = "correct horse battery";

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rpv-link-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// The code names this machine's address; the test connects over loopback so it needs no network.
    pub(crate) fn loopback(qr: &str) -> String {
        let mut p: Vec<String> = qr.split(' ').map(String::from).collect();
        p[2] = format!("127.0.0.1:{}", p[2].rsplit(':').next().unwrap());
        p.join(" ")
    }

    pub(crate) fn answer(yes: bool) -> impl Fn(String) -> DartFnFuture<bool> + Send + Sync + 'static {
        move |_| Box::pin(async move { yes })
    }

    #[test]
    fn two_vaults_link_in_process() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (a, b, c) = (temp("a"), temp("b"), temp("c"));
        create_vault(a.to_string_lossy().into(), "PC".into(), PW.into()).unwrap();
        assert!(rename_this_device("Office PC".into()).is_ok());
        assert!(devices().unwrap().iter().all(|d| d.this_device && d.name == "Office PC"));

        // The PC shows the code; a phone with the wrong password fails and the code is spent.
        let qr = loopback(&link_show_code().unwrap());
        let sender = std::thread::spawn(|| link_wait_and_send(answer(true)));
        let phone = rpv_core::link_join(&b, &qr, "Phone", "wrong password!!").map(|_| ());
        assert!(phone.is_err() && sender.join().unwrap().is_err());
        assert!(!Vault::exists(&b), "a failed link leaves nothing behind");

        // Declined, then allowed. While waiting, the session lock is free (other calls work).
        for yes in [false, true] {
            let qr = loopback(&link_show_code().unwrap());
            let sender = std::thread::spawn(move || link_wait_and_send(answer(yes)));
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(devices().unwrap().len(), 1);
            let phone = rpv_core::link_join(&b, &qr, "Phone", PW).map(|v| v.devices().unwrap().len());
            let sent = sender.join().unwrap();
            if yes {
                assert_eq!((sent.unwrap().as_str(), phone.unwrap()), ("Phone", 2));
                assert_eq!(devices().unwrap().len(), 2);
            } else {
                assert!(sent.is_err() && phone.is_err());
            }
        }

        // Locking while the question is open: even a "yes" must send nothing.
        let qr = loopback(&link_show_code().unwrap());
        let sender = std::thread::spawn(|| link_wait_and_send(|_| Box::pin(async { lock_vault(); true })));
        let e = temp("e");
        assert!(rpv_core::link_join(&e, &qr, "Late", PW).is_err());
        assert!(sender.join().unwrap().is_err() && !Vault::exists(&e));
        crate::api::vault::unlock(a.to_string_lossy().into(), PW.into()).unwrap();
        assert_eq!(devices().unwrap().len(), 2, "nothing was added");

        // Cancel ends a wait at once and spends the code.
        link_show_code().unwrap();
        let sender = std::thread::spawn(|| link_wait_and_send(answer(true)));
        std::thread::sleep(Duration::from_millis(300));
        let started = std::time::Instant::now();
        link_cancel();
        assert!(sender.join().unwrap().is_err() && started.elapsed() < Duration::from_secs(5));
        assert!(link_wait_and_send(answer(true)).is_err(), "no code is showing");

        // A new PC without a camera shows the code; this (linked) device scans it.
        let inv = rpv_core::link_invite_receiver().unwrap();
        let qr = loopback(&inv.qr);
        let c2 = c.to_string_lossy().to_string();
        let guest = std::thread::spawn(move || receive_with(&c2, inv, "Desktop", PW).map(|v| v.devices().unwrap().len()));
        assert_eq!(link_scan_and_send(qr, answer(true)).unwrap(), "Desktop");
        assert_eq!(guest.join().unwrap().unwrap(), 3);

        // The bridge call that opens the received vault in the session.
        lock_vault();
        let d = temp("d");
        let sender = Vault::unlock(&a, PW).unwrap();
        let qr = loopback(&link_new_show_code().unwrap());
        let d2 = d.to_string_lossy().to_string();
        let guest = std::thread::spawn(move || link_new_receive(d2, "Tablet".into(), PW.into()));
        assert_eq!(sender.link_scan(&qr, |n| n == "Tablet").unwrap(), "Tablet");
        guest.join().unwrap().unwrap();
        assert_eq!(devices().unwrap().len(), 4);
        assert!(devices().unwrap().iter().any(|d| d.this_device && d.name == "Tablet"));

        lock_vault();
        drop(sender);
        for p in [a, b, c, d] {
            let _ = std::fs::remove_dir_all(p);
        }
    }
}
