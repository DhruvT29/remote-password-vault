//! Direct sync over the same Wi-Fi, while both devices are unlocked. Devices find each other with mDNS and
//! prove who they are with the device keys exchanged at linking (Noise XX); anything else is refused.

use std::collections::HashMap;
use std::net::{SocketAddr, TcpListener};
use std::time::{Duration, Instant};

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};

use crate::crypto::{self, hex};
use crate::net::{self, Channel, MAX_MESSAGE, SYNC};
use crate::sync::SyncReport;
use crate::wire::Bundle;
use crate::{Error, Result, Vault};

const SERVICE: &str = "_rpvault._tcp.local.";

impl From<mdns_sd::Error> for Error {
    fn from(e: mdns_sd::Error) -> Self {
        Error::Network(format!("device discovery failed: {e}"))
    }
}

/// Listening socket for incoming Wi-Fi syncs (on every network interface).
pub fn wifi_listener() -> Result<TcpListener> {
    Ok(TcpListener::bind("0.0.0.0:0")?)
}

/// Keeps this device discoverable until dropped.
pub struct WifiAdvert {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Drop for WifiAdvert {
    fn drop(&mut self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

impl Vault {
    /// Waits up to `wait` for one linked device to connect, then syncs with it.
    pub fn wifi_serve_one(&self, listener: &TcpListener, wait: Duration) -> Result<SyncReport> {
        let stream = net::accept(listener, wait)?;
        let ch = net::handshake(stream, net::handshake_state(SYNC, false, None, Some(&self.device_private_key()?))?)?;
        self.check_peer(&ch)?;
        self.exchange(ch, false)
    }

    /// Connects to a linked device at `addr` and syncs with it.
    pub fn wifi_sync(&self, addr: SocketAddr) -> Result<SyncReport> {
        let ch = net::handshake(net::connect(addr)?, net::handshake_state(SYNC, true, None, Some(&self.device_private_key()?))?)?;
        self.check_peer(&ch)?;
        self.exchange(ch, true)
    }

    /// The other side must hold the key of one of this vault's other devices.
    fn check_peer(&self, ch: &Channel) -> Result<()> {
        let theirs = ch.remote_static().map(|k| hex(&k)).unwrap_or_default();
        let known = self.device_keys()?.into_iter().any(|(id, key)| id != self.device_id && !key.is_empty() && key == theirs);
        if known { Ok(()) } else { Err(Error::Invalid("that device isn't linked to this vault".into())) }
    }

    /// Both sides say what they have, then each sends what the other lacks. The connecting side always goes
    /// first, so two large transfers never wait on each other.
    fn exchange(&self, mut ch: Channel, initiator: bool) -> Result<SyncReport> {
        let mine = serde_json::to_vec(&self.summary()?)?;
        let theirs: HashMap<String, String> = if initiator {
            ch.send(&mine)?;
            serde_json::from_slice(&ch.recv(64 * 1024 * 1024)?)?
        } else {
            let t = serde_json::from_slice(&ch.recv(64 * 1024 * 1024)?)?;
            ch.send(&mine)?;
            t
        };
        let out = self.export_for(&theirs)?;
        let incoming = if initiator {
            ch.send(&out.encode())?;
            Bundle::decode(&ch.recv(MAX_MESSAGE)?)?
        } else {
            let i = Bundle::decode(&ch.recv(MAX_MESSAGE)?)?;
            ch.send(&out.encode())?;
            i
        };
        let (received, conflicts) = self.apply(&incoming)?;
        self.set_meta("last_sync", &crate::vault::now_secs().to_string())?;
        Ok(SyncReport { sent: out.rows.len(), received, conflicts })
    }

    /// Announces this device on the local network. The tag lets this vault's devices recognise each other
    /// without revealing anything about the vault.
    /// shortcut: discovery isn't covered by automated tests (it needs a real network); linking and sync are.
    pub fn wifi_advertise(&self, port: u16) -> Result<WifiAdvert> {
        let daemon = ServiceDaemon::new()?;
        let instance = hex(&crypto::random::<8>());
        let ip = net::local_ip()?;
        let props = [("v", self.discovery_tag())];
        let info = ServiceInfo::new(SERVICE, &instance, &format!("{instance}.local."), ip, port, &props[..])?;
        let fullname = info.get_fullname().to_string();
        daemon.register(info)?;
        Ok(WifiAdvert { daemon, fullname })
    }

    /// Looks for this vault's other devices on the local network for up to `wait`.
    pub fn wifi_discover(&self, wait: Duration) -> Result<Vec<SocketAddr>> {
        let daemon = ServiceDaemon::new()?;
        let events = daemon.browse(SERVICE)?;
        let tag = self.discovery_tag();
        let deadline = Instant::now() + wait;
        let mut found = Vec::new();
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match events.recv_timeout(left) {
                Ok(ServiceEvent::ServiceResolved(info)) => {
                    if info.get_property_val_str("v") == Some(tag.as_str()) {
                        for ip in info.get_addresses() {
                            let addr = SocketAddr::new(ip.to_ip_addr(), info.get_port());
                            if !found.contains(&addr) {
                                found.push(addr);
                            }
                        }
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        let _ = daemon.shutdown();
        Ok(found)
    }

    fn discovery_tag(&self) -> String {
        hex(&self.subkey("rpv discovery v1")[..8])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::tests::pair;
    use crate::testutil::{temp, FAST, PW};

    #[test]
    fn wifi_sync_between_linked_devices_only() {
        let (_ta, _tb, a, b) = pair();
        let mut e = crate::Entry::default();
        e.name = "Wi-Fi".into();
        let id = a.add_entry(e).unwrap();
        let img = a.add_file("Note", b"%PDF-1.4 sample", None).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let r = a.wifi_serve_one(&listener, Duration::from_secs(20)).unwrap();
            (a, r)
        });
        let report = b.wifi_sync(addr).unwrap();
        let (a, served) = server.join().unwrap();
        assert!(report.received >= 2 && served.sent >= 2);
        assert_eq!(b.entry(&id).unwrap().name, "Wi-Fi");
        assert_eq!(&b.file_bytes(&img).unwrap()[..], b"%PDF-1.4 sample");

        // A vault that isn't linked can't sync, even with a valid device key of its own.
        let tc = temp();
        let stranger = Vault::create_with(&tc.0, PW, "Stranger", FAST).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || a.wifi_serve_one(&listener, Duration::from_secs(20)).is_err());
        assert!(stranger.wifi_sync(addr).is_err());
        assert!(server.join().unwrap());
    }
}
