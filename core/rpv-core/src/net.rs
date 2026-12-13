//! Encrypted, authenticated device-to-device channel over TCP (Noise protocol), used by linking and Wi-Fi sync.

use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

use snow::{Builder, HandshakeState, TransportState};

use crate::{Error, Result};

/// Linking: both sides prove they know the one-time secret from the QR code.
pub(crate) const LINK: &str = "Noise_NNpsk0_25519_ChaChaPoly_SHA256";
/// Wi-Fi sync: both sides prove they hold a device key, then check it belongs to a linked device.
pub(crate) const SYNC: &str = "Noise_XX_25519_ChaChaPoly_SHA256";
const FRAME: usize = 65535;
const TAG: usize = 16;
pub(crate) const MAX_MESSAGE: usize = 1 << 30;

impl From<snow::Error> for Error {
    fn from(e: snow::Error) -> Self {
        Error::Network(format!("secure channel failed: {e}"))
    }
}

/// X25519 key pair: (private, public).
pub(crate) fn keypair() -> Result<(Vec<u8>, Vec<u8>)> {
    let kp = Builder::new(SYNC.parse()?).generate_keypair()?;
    Ok((kp.private, kp.public))
}

pub(crate) fn handshake_state(params: &str, initiator: bool, psk: Option<&[u8]>, private_key: Option<&[u8]>) -> Result<HandshakeState> {
    let mut b = Builder::new(params.parse()?);
    if let Some(k) = private_key {
        b = b.local_private_key(k)?;
    }
    if let Some(p) = psk {
        b = b.psk(0, p.try_into().map_err(|_| Error::Network("the linking secret must be 32 bytes".into()))?)?;
    }
    Ok(if initiator { b.build_initiator()? } else { b.build_responder()? })
}

pub(crate) struct Channel {
    stream: TcpStream,
    noise: TransportState,
}

/// A peer that goes quiet during the handshake is dropped after this; transfers afterwards get `TRANSFER_TIMEOUT`.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) fn handshake(stream: TcpStream, mut hs: HandshakeState) -> Result<Channel> {
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
    stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT))?;
    let mut buf = vec![0u8; FRAME];
    while !hs.is_handshake_finished() {
        if hs.is_my_turn() {
            let n = hs.write_message(&[], &mut buf)?;
            send_frame(&stream, &buf[..n])?;
        } else {
            hs.read_message(&recv_frame(&stream)?, &mut buf)?;
        }
    }
    stream.set_read_timeout(Some(TRANSFER_TIMEOUT))?;
    stream.set_write_timeout(Some(TRANSFER_TIMEOUT))?;
    Ok(Channel { stream, noise: hs.into_transport_mode()? })
}

impl Channel {
    /// Sends one message of any size: an encrypted length, then encrypted pieces.
    pub fn send(&mut self, data: &[u8]) -> Result<()> {
        let mut buf = vec![0u8; FRAME];
        let n = self.noise.write_message(&(data.len() as u64).to_be_bytes(), &mut buf)?;
        send_frame(&self.stream, &buf[..n])?;
        for part in data.chunks(FRAME - TAG) {
            let n = self.noise.write_message(part, &mut buf)?;
            send_frame(&self.stream, &buf[..n])?;
        }
        Ok(())
    }

    pub fn recv(&mut self, max: usize) -> Result<Vec<u8>> {
        let mut buf = vec![0u8; FRAME];
        let n = self.noise.read_message(&recv_frame(&self.stream)?, &mut buf)?;
        let len = u64::from_be_bytes(buf[..n].try_into().map_err(|_| Error::Network("bad message header".into()))?) as usize;
        if len > max {
            return Err(Error::Network("message too large".into()));
        }
        let mut out = Vec::with_capacity(len);
        while out.len() < len {
            let n = self.noise.read_message(&recv_frame(&self.stream)?, &mut buf)?;
            out.extend_from_slice(&buf[..n]);
        }
        Ok(out)
    }

    /// The other side's static key (Wi-Fi sync only).
    pub fn remote_static(&self) -> Option<Vec<u8>> {
        self.noise.get_remote_static().map(|k| k.to_vec())
    }
}

fn send_frame(mut s: &TcpStream, data: &[u8]) -> Result<()> {
    s.write_all(&(data.len() as u16).to_be_bytes())?;
    s.write_all(data)?;
    Ok(())
}

fn recv_frame(mut s: &TcpStream) -> Result<Vec<u8>> {
    let mut len = [0u8; 2];
    s.read_exact(&mut len)?;
    let mut b = vec![0u8; u16::from_be_bytes(len) as usize];
    s.read_exact(&mut b)?;
    Ok(b)
}

/// Waits up to `wait` for one connection.
pub(crate) fn accept(listener: &TcpListener, wait: Duration) -> Result<TcpStream> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + wait;
    loop {
        match listener.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false)?;
                return Ok(s);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => std::thread::sleep(Duration::from_millis(100)),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Err(Error::Network("no device connected in time".into())),
            Err(e) => return Err(e.into()),
        }
    }
}

pub(crate) fn connect(addr: SocketAddr) -> Result<TcpStream> {
    TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| Error::Network(format!("couldn't reach {addr}: {e}")))
}

/// This device's address on the local network. No packet is sent: connecting a UDP socket only picks the interface.
pub(crate) fn local_ip() -> Result<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0")?;
    s.connect("192.0.2.1:9")?;
    Ok(s.local_addr()?.ip())
}
