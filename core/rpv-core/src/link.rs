//! Linking a device by QR code. The QR code carries the address and a one-time secret; the secret authenticates
//! an encrypted channel (Noise NNpsk0), so nobody else on the Wi-Fi can join or listen in. The linked device asks
//! before sending anything, then sends its vault exactly as stored (still encrypted). The new device needs the
//! master password to open it.
//!
//! Either side can show the code: normally the linked device shows it and the new one scans it; a new device
//! without a camera shows it and a linked phone scans it.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::crypto::{self, hex, unhex};
use crate::net::{self, Channel, LINK, MAX_MESSAGE};
use crate::vault::{check_device_name, check_new_vault, MAX_DEVICE_NAME, read_key_file, unwrap_vault_key, write_atomic, Device, DEVICE, KEY_FILE};
use crate::wire::Bundle;
use crate::{Error, Result, Vault};

const INVITE_TIME: Duration = Duration::from_secs(120);

/// A QR code waiting to be scanned. Valid for one connection within 2 minutes.
pub struct LinkInvite {
    /// The text to show as a QR code.
    pub qr: String,
    listener: TcpListener,
    psk: Zeroizing<Vec<u8>>,
}

#[derive(Serialize, Deserialize)]
struct Hello {
    device_id: String,
    name: String,
    public_key: String,
}

#[derive(Serialize, Deserialize)]
struct Status {
    ok: bool,
    #[serde(default)]
    error: String,
}

impl Vault {
    /// On a linked device: a QR code for the new device to scan. Then call `link_send`.
    pub fn link_invite(&self) -> Result<LinkInvite> {
        invite(true, None)
    }

    /// Waits for the new device, asks `confirm(name)` before sending anything, then sends the vault.
    /// Returns the new device's name.
    pub fn link_send(&self, inv: LinkInvite, confirm: impl FnOnce(&str) -> bool) -> Result<String> {
        let stream = net::accept(&inv.listener, INVITE_TIME)?;
        let ch = net::handshake(stream, net::handshake_state(LINK, false, Some(&inv.psk), None)?)?;
        self.send_vault(ch, confirm)
    }

    /// On a linked phone: scan the QR code shown by a new device that has no camera.
    pub fn link_scan(&self, qr: &str, confirm: impl FnOnce(&str) -> bool) -> Result<String> {
        let (sends, addr, psk) = parse_qr(qr)?;
        if sends {
            return Err(Error::Invalid("this code comes from a linked device: scan it with the new device".into()));
        }
        let ch = net::handshake(net::connect(addr)?, net::handshake_state(LINK, true, Some(&psk), None)?)?;
        self.send_vault(ch, confirm)
    }

    fn send_vault(&self, mut ch: Channel, confirm: impl FnOnce(&str) -> bool) -> Result<String> {
        let hello: Hello = serde_json::from_slice(&ch.recv(64 * 1024)?)?;
        let name = hello.name.trim().to_string();
        let refusal = if name.is_empty() {
            Some("the new device needs a name")
        } else if name.chars().count() > MAX_DEVICE_NAME {
            Some("that device's name is too long")
        } else if self.devices()?.iter().any(|d| d.name.eq_ignore_ascii_case(&name)) {
            Some("another device already has that name")
        } else if !confirm(&name) {
            Some("linking was declined on the other device")
        } else {
            None
        };
        if let Some(why) = refusal {
            ch.send(&serde_json::to_vec(&Status { ok: false, error: why.into() })?)?;
            return Err(Error::Invalid(why.into()));
        }
        ch.send(&serde_json::to_vec(&Status { ok: true, error: String::new() })?)?;
        let mut b = self.export_all()?;
        b.keyfile = std::fs::read(self.dir.join(KEY_FILE))?;
        ch.send(&b.encode())?;

        let st: Status = serde_json::from_slice(&ch.recv(64 * 1024)?)?;
        if !st.ok {
            return Err(Error::Invalid(format!("the new device stopped: {}", st.error)));
        }
        // Only now, with the new device able to open the vault, does it join the device list.
        self.put(&hello.device_id, DEVICE, Some(&Device { name: name.clone(), public_key: hello.public_key }))?;
        ch.send(&self.export_ids(&[hello.device_id])?.encode())?;
        Ok(name)
    }
}

/// On a new device: scan a linked device's QR code. Creates the vault in `dir`.
pub fn link_join(dir: &Path, qr: &str, device_name: &str, password: &str) -> Result<Vault> {
    check_new_vault(dir)?;
    check_device_name(device_name, "this device")?;
    let (sends, addr, psk) = parse_qr(qr)?;
    if !sends {
        return Err(Error::Invalid("this code comes from a new device: scan it with a linked device".into()));
    }
    let ch = net::handshake(net::connect(addr)?, net::handshake_state(LINK, true, Some(&psk), None)?)?;
    receive_vault(dir, ch, device_name, password)
}

/// On a new device without a camera: a QR code for a linked phone to scan. Then call `link_receive`.
pub fn link_invite_receiver() -> Result<LinkInvite> {
    invite(false, None)
}

pub fn link_receive(dir: &Path, inv: LinkInvite, device_name: &str, password: &str) -> Result<Vault> {
    check_new_vault(dir)?;
    check_device_name(device_name, "this device")?;
    let stream = net::accept(&inv.listener, INVITE_TIME)?;
    let ch = net::handshake(stream, net::handshake_state(LINK, false, Some(&inv.psk), None)?)?;
    receive_vault(dir, ch, device_name, password)
}

fn receive_vault(dir: &Path, mut ch: Channel, device_name: &str, password: &str) -> Result<Vault> {
    let device_id = hex(&crypto::random::<16>());
    let (private, public) = net::keypair()?;
    let private = Zeroizing::new(private);
    ch.send(&serde_json::to_vec(&Hello { device_id: device_id.clone(), name: device_name.trim().into(), public_key: hex(&public) })?)?;
    let st: Status = serde_json::from_slice(&ch.recv(64 * 1024)?)?;
    if !st.ok {
        return Err(Error::Invalid(st.error));
    }
    let mut b = Bundle::decode(&ch.recv(MAX_MESSAGE)?)?;

    // Check the password before writing anything.
    if let Err(e) = unwrap_vault_key(&read_key_file(&b.keyfile)?, password) {
        let _ = ch.send(&serde_json::to_vec(&Status { ok: false, error: "wrong master password".into() })?);
        return Err(e);
    }
    ch.send(&serde_json::to_vec(&Status { ok: true, error: String::new() })?)?;
    b.rows.extend(Bundle::decode(&ch.recv(64 * 1024 * 1024)?)?.rows); // this device's own record
    install(dir, &b, password, device_id, &private)
}

/// Writes a received copy of the vault into `dir`. The key file goes last, so a failure leaves no half vault.
pub(crate) fn install(dir: &Path, b: &Bundle, password: &str, device_id: String, private_key: &[u8]) -> Result<Vault> {
    let kf = read_key_file(&b.keyfile)?;
    let vk = unwrap_vault_key(&kf, password)?;
    let v = Vault::open_db(dir, kf.vault_id, vk, Some(device_id))?;
    v.set_meta("created", &crate::vault::now_secs().to_string())?;
    v.store_device_key(private_key)?;
    v.apply(b)?;
    write_atomic(&dir.join(KEY_FILE), &b.keyfile)?;
    Ok(v)
}

/// Listens for one connection. `bind` is only set by tests (loopback); devices listen on the Wi-Fi.
fn invite(sends: bool, bind: Option<IpAddr>) -> Result<LinkInvite> {
    let listener = TcpListener::bind((bind.unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED)), 0))?;
    let ip = match bind {
        Some(ip) => ip,
        None => net::local_ip().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST)),
    };
    let psk = Zeroizing::new(crypto::random::<32>().to_vec());
    let qr = format!("rpv1 {} {} {}", if sends { 's' } else { 'r' }, SocketAddr::new(ip, listener.local_addr()?.port()), hex(&psk));
    Ok(LinkInvite { qr, listener, psk })
}

/// "rpv1 <s|r> <address> <secret>" -> (does the code's device send the vault, address, secret)
fn parse_qr(qr: &str) -> Result<(bool, SocketAddr, Zeroizing<Vec<u8>>)> {
    let bad = || Error::Invalid("that isn't a vault linking code".into());
    let parts: Vec<&str> = qr.split_whitespace().collect();
    let [tag, role, addr, secret] = parts[..] else { return Err(bad()) };
    if tag != "rpv1" || !(role == "s" || role == "r") {
        return Err(bad());
    }
    let psk = Zeroizing::new(unhex(secret).map_err(|_| bad())?);
    if psk.len() != 32 {
        return Err(bad());
    }
    Ok((role == "s", addr.parse().map_err(|_| bad())?, psk))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testutil::{temp, FAST, PW};

    /// Links a second vault in `dir` without the network, the way `link_send` + `receive_vault` do.
    pub(crate) fn link_local(a: &Vault, dir: &Path, name: &str) -> Vault {
        let (private, public) = net::keypair().unwrap();
        let id = hex(&crypto::random::<16>());
        a.put(&id, DEVICE, Some(&Device { name: name.into(), public_key: hex(&public) })).unwrap();
        let mut b = a.export_all().unwrap();
        b.keyfile = std::fs::read(a.dir.join(KEY_FILE)).unwrap();
        install(dir, &b, PW, id, &private).unwrap()
    }

    fn loopback(sends: bool) -> LinkInvite {
        invite(sends, Some(IpAddr::V4(Ipv4Addr::LOCALHOST))).unwrap()
    }

    #[test]
    fn link_over_the_network_both_ways() {
        let (ta, tb, tc) = (temp(), temp(), temp());
        let a = Vault::create_with(&ta.0, PW, "PC", FAST).unwrap();
        let id = a.add_entry({
            let mut e = crate::Entry::default();
            e.name = "Mail".into();
            e
        })
        .unwrap();

        // The PC shows the code, the phone scans it.
        let inv = loopback(true);
        let qr = inv.qr.clone();
        let host = std::thread::spawn(move || {
            let r = a.link_send(inv, |n| n == "Phone");
            (a, r)
        });
        assert!(matches!(link_join(&tb.0, &qr, "Phone", "wrong password!"), Err(Error::WrongPassword)));
        let (a, r) = host.join().unwrap();
        assert!(r.is_err());
        assert!(!Vault::exists(&tb.0), "a wrong password must leave nothing behind");
        assert_eq!(a.devices().unwrap().len(), 1, "a failed link adds no device");

        let inv = loopback(true);
        let qr = inv.qr.clone();
        let host = std::thread::spawn(move || {
            let name = a.link_send(inv, |_| true).unwrap();
            (a, name)
        });
        let b = link_join(&tb.0, &qr, "Phone", PW).unwrap();
        let (a, name) = host.join().unwrap();
        assert_eq!(name, "Phone");
        assert_eq!(b.entry(&id).unwrap().name, "Mail");
        assert_eq!(b.device_name().unwrap(), "Phone");
        assert_eq!(a.devices().unwrap().len(), 2);
        assert_eq!(b.devices().unwrap().len(), 2);
        assert_eq!(b.device_private_key().unwrap().len(), 32);
        drop(b);
        assert!(Vault::unlock(&tb.0, PW).is_ok());

        // Reverse: a new PC without a camera shows the code, the linked phone (here: A) scans it. Declined first.
        let inv = loopback(false);
        let qr = inv.qr.clone();
        let tc_path = tc.0.clone();
        let guest = std::thread::spawn(move || link_receive(&tc_path, inv, "Desktop", PW));
        assert!(a.link_scan(&qr, |_| false).is_err());
        assert!(guest.join().unwrap().is_err());

        let inv = loopback(false);
        let qr = inv.qr.clone();
        let tc_path = tc.0.clone();
        let guest = std::thread::spawn(move || link_receive(&tc_path, inv, "Desktop", PW).map(|v| v.devices().unwrap().len()));
        assert_eq!(a.link_scan(&qr, |_| true).unwrap(), "Desktop");
        assert_eq!(guest.join().unwrap().unwrap(), 3);

        // Codes are checked: wrong direction and junk are refused.
        assert!(matches!(a.link_scan(&loopback(true).qr, |_| true), Err(Error::Invalid(_))));
        assert!(matches!(link_join(&temp().0, "hello", "X", PW), Err(Error::Invalid(_))));
    }
}
