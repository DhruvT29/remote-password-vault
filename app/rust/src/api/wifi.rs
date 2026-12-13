//! Direct sync over the same Wi-Fi while this device is unlocked (F8b, FEATURES 11, TECH-PLAN 7.2).
//! One background thread per unlock owns a second handle on the vault (`Vault::reopen`), so `with()` is never held
//! while it listens, discovers or syncs. It ends with the session, or when `wifi_stop` is called.
use std::net::TcpListener;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rpv_core::{wifi_accept, wifi_listener, Vault, WifiPeer};

use super::sync::{SyncResult, ONE_AT_A_TIME};
use super::vault::{generation, is_live, with};
use crate::frb_generated::StreamSink;

/// Names the running service. Starting or stopping bumps it, and a service whose number is old ends.
static RUN: AtomicU64 = AtomicU64::new(0);

/// How long one wait for an incoming device lasts, which is also how soon the thread notices the lock.
const WAIT: Duration = Duration::from_secs(2);
/// How often this device looks for the others and syncs with them (they sync with it the same way).
const EVERY: Duration = Duration::from_secs(30);
const LOOK: Duration = Duration::from_secs(3);

/// Starts listening and announcing this device, and syncs with this vault's other devices on the same network.
/// Each finished sync is pushed to Dart. Failing to start (no network) is the only error; after that, problems
/// (an unknown device, a dropped connection) are skipped and the service goes on.
pub fn wifi_start(sink: StreamSink<SyncResult>) -> anyhow::Result<()> {
    let (handle, session) = with(|v| Ok((v.reopen()?, generation())))?;
    start(handle, session, true, move |r| sink.add(r).is_ok())?;
    Ok(())
}

/// Ends the service at once (the thread leaves within `WAIT`). Never blocks.
#[flutter_rust_bridge::frb(sync)]
pub fn wifi_stop() {
    RUN.fetch_add(1, Ordering::SeqCst);
}

/// Binds, announces (unless `announce` is false, as in tests) and spawns the thread. Returns the listening port.
/// `emit` gets every finished sync and returns false once nobody is listening for them.
fn start(vault: Vault, session: u64, announce: bool, emit: impl Fn(SyncResult) -> bool + Send + 'static) -> anyhow::Result<u16> {
    let listener = wifi_listener()?;
    let port = listener.local_addr()?.port();
    let advert = if announce { Some(vault.wifi_advertise(port)?) } else { None };
    let me = RUN.fetch_add(1, Ordering::SeqCst) + 1; // also ends a service left over from an earlier unlock
    std::thread::spawn(move || {
        let _advert = advert; // dropped on exit: the device stops being announced
        serve(&vault, &listener, port, session, me, announce, &emit);
    });
    Ok(port)
}

fn serve(vault: &Vault, listener: &TcpListener, port: u16, session: u64, me: u64, discover: bool, emit: &impl Fn(SyncResult) -> bool) {
    let live = || RUN.load(Ordering::SeqCst) == me && is_live(session);
    let mut next_look = Instant::now();
    // shortcut: the advert and the 30 s discovery are set at unlock; after a network change Wi-Fi sync is off or
    // stale until the next unlock (the 0.0.0.0 listener keeps working); upgrade by re-advertising on network change.
    // shortcut: two devices discovering in the same second each dial the other from their single thread, and
    // neither accepts; both fail after the 10 s handshake timeout and the next round works.
    while live() {
        // Waiting, connecting and the handshake never hold the sync lock; only the exchange with a device that has
        // proved it is linked does, so a stranger that stalls blocks nothing but itself, and a GitHub sync and a
        // Wi-Fi sync never overlap.
        let started = Instant::now();
        match wifi_accept(listener, WAIT) {
            Ok(stream) => {
                if let Ok(peer) = vault.wifi_meet(stream) {
                    if let Ok(r) = exchange(vault, peer) {
                        if !emit(result(r)) {
                            return;
                        }
                    }
                }
            }
            // A hard error (too many open files, a reset) comes back at once: don't spin on it.
            Err(_) if started.elapsed() < WAIT / 2 => std::thread::sleep(Duration::from_millis(200)),
            Err(_) => {}
        }
        if discover && live() && Instant::now() >= next_look {
            next_look = Instant::now() + EVERY;
            for addr in vault.wifi_discover(LOOK).unwrap_or_default() {
                // Its own announcement is among what it finds; syncing with itself would wait on itself.
                if addr.port() == port || !live() {
                    continue;
                }
                if let Ok(r) = vault.wifi_reach(addr).and_then(|peer| exchange(vault, peer)) {
                    if !emit(result(r)) {
                        return;
                    }
                }
            }
        }
    }
}

fn exchange(vault: &Vault, peer: WifiPeer) -> rpv_core::Result<rpv_core::SyncReport> {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    vault.wifi_exchange(peer)
}

fn result(r: rpv_core::SyncReport) -> SyncResult {
    SyncResult { sent: r.sent as u32, received: r.received as u32, conflicts: r.conflicts as u32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::devices::tests::{answer, loopback};
    use crate::api::devices::{link_show_code, link_wait_and_send};
    use crate::api::passwords::{add_entry, entries, EntryInput};
    use crate::api::vault::{create_vault, lock, unlock, TEST_SERIAL};
    use std::net::TcpStream;
    use std::path::PathBuf;
    use std::sync::mpsc;

    const PW: &str = "correct horse battery";

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rpv-wifi-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn input(name: &str) -> EntryInput {
        EntryInput { name: name.into(), username: String::new(), url: String::new(), notes: String::new(), category: None, password: Some("Pa55-word-x7".into()) }
    }

    /// Starts the service on the open session without mDNS, which needs a real network.
    fn start_test() -> (u16, mpsc::Receiver<SyncResult>) {
        let (handle, session) = with(|v| Ok((v.reopen()?, generation()))).unwrap();
        let (tx, rx) = mpsc::channel();
        let port = start(handle, session, false, move |r| tx.send(r).is_ok()).unwrap();
        (port, rx)
    }

    fn closed(port: u16) -> bool {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_millis(300)).is_err() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    #[test]
    fn service_syncs_linked_devices_and_ends_with_the_session() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (a, b, c) = (temp("a"), temp("b"), temp("c"));
        create_vault(a.to_string_lossy().into(), "PC".into(), PW.into()).unwrap();
        let qr = loopback(&link_show_code().unwrap());
        let sender = std::thread::spawn(|| link_wait_and_send(answer(true)));
        let phone = rpv_core::link_join(&b, &qr, "Phone", PW).unwrap();
        sender.join().unwrap().unwrap();
        let stranger = Vault::create(&c, PW, "Stranger").unwrap();

        let (port, rx) = start_test();
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));

        // While the service waits for a device, the session lock is free.
        std::thread::sleep(Duration::from_millis(300));
        let started = Instant::now();
        assert!(entries(String::new()).unwrap().is_empty());
        assert!(started.elapsed() < Duration::from_millis(150), "the service held the vault");

        // A stranger that connects and says nothing blocks nothing: the sync lock and the session lock stay free.
        let silent = TcpStream::connect(addr).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let started = Instant::now();
        drop(ONE_AT_A_TIME.lock().unwrap());
        assert!(entries(String::new()).unwrap().is_empty());
        assert!(started.elapsed() < Duration::from_millis(200), "a silent stranger held a lock");
        drop(silent);

        // A device that isn't linked is refused, and the service carries on.
        assert!(stranger.wifi_sync(addr).is_err());
        assert!(rx.try_recv().is_err());

        // A linked device syncs in; the change arrives both ways and Dart hears about it.
        let on_pc = add_entry(input("On the PC")).unwrap();
        let mut e = rpv_core::Entry::default();
        (e.name, e.password) = ("On the phone".into(), "x".into());
        phone.add_entry(e).unwrap();
        let report = phone.wifi_sync(addr).unwrap();
        assert_eq!(report.received, 1);
        assert!(phone.entry(&on_pc).is_ok());
        assert_eq!(entries(String::new()).unwrap().len(), 2);
        let heard = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((heard.received, heard.conflicts), (1, 0));

        // Locking ends the service: its listener closes within a few seconds.
        lock();
        assert!(closed(port), "the listener outlived the session");

        // So does wifi_stop, and a second unlock gets a fresh service.
        unlock(a.to_string_lossy().into(), PW.into()).unwrap();
        let (port, _rx) = start_test();
        assert!(TcpStream::connect(("127.0.0.1", port)).is_ok());
        wifi_stop();
        assert!(closed(port), "wifi_stop did not end the service");

        lock();
        drop((phone, stranger));
        for p in [a, b, c] {
            let _ = std::fs::remove_dir_all(p);
        }
    }
}
