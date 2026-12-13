//! Direct sync over the same Wi-Fi, while both devices are unlocked. Devices find each other with mDNS and
//! prove who they are with the device keys exchanged at linking (Noise XX); anything else is refused.

use std::collections::HashMap;
use std::net::{SocketAddr, TcpListener, TcpStream};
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

/// Waits up to `wait` for one device to connect. Kept apart from `Vault::wifi_serve` so a caller can wait without
/// holding anything, and take its locks only once somebody is there.
pub fn wifi_accept(listener: &TcpListener, wait: Duration) -> Result<TcpStream> {
    net::accept(listener, wait)
}

/// A linked device that has connected and proved its key, ready for `Vault::wifi_exchange`. Meeting (connecting and
/// the handshake) is kept apart from the exchange so a caller can hold a lock only for the exchange: a stranger
/// that stalls the handshake then blocks nothing but its own attempt.
pub struct WifiPeer {
    ch: Channel,
    id: String,
    initiated: bool,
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
        self.wifi_serve(wifi_accept(listener, wait)?)
    }

    /// Syncs with a device that has connected to this device's listener.
    pub fn wifi_serve(&self, stream: TcpStream) -> Result<SyncReport> {
        self.wifi_exchange(self.wifi_meet(stream)?)
    }

    /// Connects to a linked device at `addr` and syncs with it.
    pub fn wifi_sync(&self, addr: SocketAddr) -> Result<SyncReport> {
        self.wifi_exchange(self.wifi_reach(addr)?)
    }

    /// Handshake with a device that connected to this device's listener; it must be a linked device.
    pub fn wifi_meet(&self, stream: TcpStream) -> Result<WifiPeer> {
        let ch = net::handshake(stream, net::handshake_state(SYNC, false, None, Some(&self.device_private_key()?))?)?;
        Ok(WifiPeer { id: self.check_peer(&ch)?, ch, initiated: false })
    }

    /// Connects to `addr` and does the handshake; it must be a linked device.
    pub fn wifi_reach(&self, addr: SocketAddr) -> Result<WifiPeer> {
        let ch = net::handshake(net::connect(addr)?, net::handshake_state(SYNC, true, None, Some(&self.device_private_key()?))?)?;
        Ok(WifiPeer { id: self.check_peer(&ch)?, ch, initiated: true })
    }

    /// Swaps changes with a device met by `wifi_meet` or `wifi_reach`.
    pub fn wifi_exchange(&self, p: WifiPeer) -> Result<SyncReport> {
        self.exchange(p.ch, p.initiated, &p.id)
    }

    /// The other side must hold the key of one of this vault's other devices; returns that device's id.
    fn check_peer(&self, ch: &Channel) -> Result<String> {
        let theirs = ch.remote_static().map(|k| hex(&k)).unwrap_or_default();
        self.device_keys()?
            .into_iter()
            .find(|(id, key)| *id != self.device_id && !key.is_empty() && *key == theirs)
            .map(|(id, _)| id)
            .ok_or_else(|| Error::Invalid("that device isn't linked to this vault".into()))
    }

    /// Both sides say what they have, then each sends what the other lacks. The connecting side always goes
    /// first, so two large transfers never wait on each other.
    fn exchange(&self, mut ch: Channel, initiator: bool, peer: &str) -> Result<SyncReport> {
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
        let now = crate::vault::now_secs().to_string();
        self.set_meta("last_sync", &now)?;
        self.set_meta(&format!("synced:{peer}"), &now)?; // the Devices page shows Wi-Fi syncs too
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
        let (a_id, b_id) = (a.device_id.clone(), b.device_id.clone());
        assert!(a.last_synced(&b_id).unwrap().is_some() && b.last_synced(&a_id).unwrap().is_some(), "both record the other");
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
