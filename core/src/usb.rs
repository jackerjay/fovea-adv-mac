//! Authenticated CDC packets shared by the next service and transport tests.
//! Wire contract: UsbLink.hpp. The platform owns ports, deadlines and backpressure.
//! A link is scoped to ONE verified BLE session and discarded on port loss.
use hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::Zeroizing;

type Secret = Zeroizing<[u8; 32]>;
const HEADER: usize = 9;
const TAG: usize = 16;
const MAX_IN: usize = 464;
const MAX_OUT: usize = 199;
const BEAT: u64 = 360;
const TIMEOUT: u64 = 1350;
const LEASE: u64 = 1450;
// Bounded extra turns only to finish a busy read, never to renew a lease.
const DRAIN_WINDOW: u64 = LEASE - TIMEOUT;

fn mac(key: &[u8; 32], message: &[u8]) -> Hmac<Sha256> {
    let mut h = Hmac::<Sha256>::new_from_slice(key).expect("32 byte HMAC key");
    h.update(message);
    h
}

fn encode(key: &[u8; 32], magic: &[u8; 2], kind: u8, seq: u32, data: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(HEADER + data.len() + TAG);
    raw.extend_from_slice(magic);
    raw.extend_from_slice(&(data.len() as u16).to_le_bytes());
    raw.push(kind);
    raw.extend_from_slice(&seq.to_le_bytes());
    raw.extend_from_slice(data);
    let proof = mac(key, &raw).finalize().into_bytes();
    raw.extend_from_slice(&proof[..TAG]);
    raw
}

#[derive(Debug, PartialEq)]
pub enum Error {
    NotReady,
    TooLarge,
    InvalidKind,
    Exhausted,
    Expired,
}
pub struct Link {
    session: Secret,
    key: Option<Secret>,
    buffer: Vec<u8>,
    issued: u32,
    received: u32,
    started: u64,
    beat: Option<u64>,
    ack: Option<u64>,
    draining_since: Option<u64>,
    peer_challenge: bool,
    closed: bool,
}

impl Link {
    pub fn new(session: [u8; 32], now_ms: u64) -> Self {
        Self {
            session: Zeroizing::new(session),
            key: None,
            buffer: Vec::with_capacity(MAX_IN + HEADER + TAG),
            started: now_ms,
            beat: None,
            ack: None,
            draining_since: None,
            peer_challenge: false,
            issued: 0,
            received: 0,
            closed: false,
        }
    }
    pub fn online(&self) -> bool {
        self.ack.is_some() && !self.closed
    }
    pub fn ack_age(&self, now: u64) -> Option<u64> {
        self.ack.map(|ack| now.saturating_sub(ack))
    }
    pub fn overdue(&self, now: u64) -> bool {
        self.ack_age(now).is_some_and(|age| age > TIMEOUT)
    }
    pub fn lease_expired(&self, now: u64) -> bool {
        self.ack.is_some() && self.beat.is_some_and(|t| now.saturating_sub(t) >= LEASE)
    }
    pub fn peer_challenge(&self) -> bool {
        self.peer_challenge
    }
    /// A fragmented status or audio control packet can change what the host
    /// may do. This only defers decisions. Only a verified tag delivers data.
    pub fn partial_control(&self) -> bool {
        if self.key.is_none() || self.buffer.is_empty() {
            return false;
        }
        let prefix = &self.buffer[..self.buffer.len().min(5)];
        b"U4\x21\x00\x01".starts_with(prefix) || b"U4\x0c\x00\x02".starts_with(prefix)
    }
    pub fn command(&mut self, kind: u8, data: &[u8]) -> Result<Vec<u8>, Error> {
        if !self.online() {
            return Err(Error::NotReady);
        }
        if data.len() > MAX_OUT {
            return Err(Error::TooLarge);
        }
        match (kind, data.len()) {
            (2, 12) if data[0] == 1 => {}
            (3 | 5, 0) | (4 | 7 | 9, 1..=MAX_OUT) | (8, 9..=197) => {}
            _ => return Err(Error::InvalidKind),
        }
        self.issue(kind, data)
    }
    fn issue(&mut self, kind: u8, data: &[u8]) -> Result<Vec<u8>, Error> {
        self.issued = self.issued.checked_add(1).ok_or(Error::Exhausted)?;
        Ok(encode(
            self.key.as_ref().ok_or(Error::NotReady)?,
            b"H4",
            kind,
            self.issued,
            data,
        ))
    }
    fn accept(&mut self, raw: &[u8], now: u64, deliver: &mut impl FnMut(u8, &[u8])) {
        let (body, tag) = raw.split_at(raw.len() - TAG);
        let data = &body[HEADER..];
        let kind = body[4];
        let seq = u32::from_le_bytes(body[5..9].try_into().unwrap());
        if kind == 0 {
            if data.len() != 16 || seq == 0 {
                return;
            }
            let fresh = Zeroizing::new(mac(&self.session, data).finalize().into_bytes().into());
            if mac(&fresh, body).verify_truncated_left(tag).is_ok()
                && Some(&fresh) != self.key.as_ref()
            {
                // Diagnostic only. A new authenticated hello cannot replace
                // keys or counters of a live session.
                if self.online() {
                    self.peer_challenge = true;
                    return;
                }
                self.received = seq;
                self.key = Some(fresh);
                self.issued = 0;
                self.beat = None;
            }
            return;
        }
        let Some(key) = &self.key else { return };
        if seq <= self.received || mac(key, body).verify_truncated_left(tag).is_err() {
            return;
        }
        self.received = seq;
        if kind == 1 {
            if self.beat.is_none() || data.len() != 33 {
                return;
            }
            self.ack = Some(now);
            self.peer_challenge = false;
            self.draining_since = None;
        }
        if self.online() && (1..=9).contains(&kind) {
            deliver(kind, data)
        }
    }
    /// Supply monotonic milliseconds, including sleep. Drain buffered replies
    /// before a soft timeout, but never revive an expired device lease.
    /// A caller must drop the link on any error, partial write or reconnection.
    pub fn poll(
        &mut self,
        now: u64,
        bytes: &[u8],
        deliver: impl FnMut(u8, &[u8]),
    ) -> Result<Option<Vec<u8>>, Error> {
        self.poll_batch(now, bytes, true, deliver)
    }
    /// drained indicates that the nonblocking port returned WouldBlock.
    /// A read budget cut is not proof that the receive queue is empty.
    pub fn poll_batch(
        &mut self,
        now: u64,
        bytes: &[u8],
        drained: bool,
        mut deliver: impl FnMut(u8, &[u8]),
    ) -> Result<Option<Vec<u8>>, Error> {
        if self.closed
            || now < self.started
            || self.lease_expired(now)
            || self
                .draining_since
                .is_some_and(|t| now.saturating_sub(t) >= DRAIN_WINDOW)
        {
            self.closed = true;
            return Err(Error::Expired);
        }
        let mut buffer = std::mem::take(&mut self.buffer);
        for &byte in bytes {
            buffer.push(byte);
            while !buffer.is_empty() {
                if buffer[0] != b'U' || (buffer.len() >= 2 && buffer[1] != b'4') {
                    buffer.remove(0);
                    continue;
                }
                if buffer.len() < 4 {
                    break;
                }
                let len = u16::from_le_bytes([buffer[2], buffer[3]]) as usize;
                if len > MAX_IN {
                    buffer.remove(0);
                    continue;
                }
                let end = HEADER + len + TAG;
                if buffer.len() < end {
                    break;
                }
                self.accept(&buffer[..end], now, &mut deliver);
                buffer.drain(..end);
            }
        }
        self.buffer = buffer;
        if self.overdue(now) && (!drained || self.partial_control()) {
            self.draining_since.get_or_insert(now);
            return Ok(None);
        }
        if self.overdue(now) || (self.ack.is_none() && now - self.started > 3000) {
            self.closed = true;
            return Err(Error::Expired);
        }
        if self.key.is_some()
            && self
                .beat
                .is_none_or(|beat| now.saturating_sub(beat) >= BEAT)
        {
            let beat = self.issue(1, &[])?;
            self.beat = Some(now);
            return Ok(Some(beat));
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|x| format!("{x:02x}")).collect()
    }
    fn handshake() -> (Link, [u8; 32]) {
        let mut session = [0; 32];
        session[0] = 43;
        let mut link = Link::new(session, 0);
        let nonce = [1; 16];
        let key = mac(&session, &nonce).finalize().into_bytes().into();
        let hello = encode(&key, b"U4", 0, 1, &nonce);
        // Shared C++ and Python wire fixtures, independent of Rust encoding.
        assert_eq!(hex(&hello[25..]), "4445974912ce75a7df3e84296c8fa2d7");
        let mut invalid = hello.clone();
        invalid[29] ^= 128;
        assert_eq!(link.poll(0, &invalid, |_, _| panic!()), Ok(None));
        for part in [b"otherUU4\xff\xffU".as_slice(), &hello[..9], &hello[9..26]] {
            assert_eq!(link.poll(1, part, |_, _| panic!()), Ok(None));
        }
        let answer = link
            .poll(2, &hello[26..], |_, _| panic!())
            .unwrap()
            .unwrap();
        assert_eq!(
            hex(&answer),
            "4834000001010000008c1fc4cac2049fc39ab9a90466431427"
        );
        assert_eq!(link.command(3, &[]), Err(Error::NotReady));
        let ack = encode(&key, b"U4", 1, 2, &[0; 33]);
        let mut count = 0;
        link.poll(3, &ack.repeat(2), |k, body| {
            assert_eq!((k, body.len()), (1, 33));
            count += 1
        })
        .unwrap();
        assert!(link.online() && count == 1);
        (link, key)
    }
    #[test]
    fn every_control_split_waits_for_authentication_but_bulk_data_does_not() {
        for (kind, size, control) in [
            (1, 33, true),
            (2, 12, true),
            (2, 176, false),
            (6, 224, false),
        ] {
            let (mut link, key) = handshake();
            let packet = encode(&key, b"U4", kind, 3, &vec![0; size]);
            assert!(!link.partial_control());
            for (i, b) in packet[..packet.len() - 1].iter().enumerate() {
                link.poll(4, &[*b], |_, _| panic!("early delivery"))
                    .unwrap();
                assert_eq!(link.partial_control(), i < 2 || control);
            }
            let mut delivered = false;
            link.poll(5, &packet[packet.len() - 1..], |_, _| delivered = true)
                .unwrap();
            assert!(delivered && !link.partial_control());
        }
    }
    #[test]
    fn limits_and_sequences() {
        let (mut link, key) = handshake();
        let frame = encode(&key, b"U4", 6, 3, &[0x55; 464]);
        let mut corrupted = frame.clone();
        corrupted[70] ^= 1;
        let mut frames = 0;
        for b in corrupted.iter().chain(frame.iter()).chain(frame.iter()) {
            link.poll(10, &[*b], |k, data| {
                assert_eq!(k, 6);
                assert_eq!(data.len(), 464);
                frames += 1
            })
            .unwrap();
        }
        assert_eq!(frames, 1);
        assert_eq!(link.command(7, &[6; 200]), Err(Error::TooLarge));
        assert_eq!(link.command(0, &[]), Err(Error::InvalidKind));
        assert_eq!(link.command(7, &[1; 199]).unwrap().len(), 224);
        link.issued = u32::MAX;
        assert_eq!(link.command(3, &[]), Err(Error::Exhausted));
    }
    #[test]
    fn no_rekey_during_transfer() {
        let (mut link, key) = handshake();
        let nonce = [2; 16];
        let other = mac(&link.session, &nonce).finalize().into_bytes().into();
        link.poll(4, &encode(&[3; 32], b"U4", 0, 1, &nonce), |_, _| panic!())
            .unwrap();
        assert!(!link.peer_challenge());
        link.poll(5, &encode(&other, b"U4", 0, 1, &nonce), |_, _| panic!())
            .unwrap();
        assert!(link.peer_challenge());
        assert_eq!(
            link.command(3, &[]).unwrap(),
            encode(&key, b"H4", 3, 2, &[])
        );
        link.poll(6, &encode(&key, b"U4", 1, 3, &[0; 33]), |_, _| {})
            .unwrap();
        assert!(!link.peer_challenge());
    }
    #[test]
    fn split_heartbeat_after_slow_read_never_extends_lease() {
        for cut in 1..58 {
            let (mut link, key) = handshake();
            let ack = encode(&key, b"U4", 1, 3, &[5; 33]);
            assert_eq!(link.poll(1360, &ack[..cut], |_, _| panic!()), Ok(None));
            assert!(link.overdue(1360));
            let mut seen = 0;
            let beat = link
                .poll(1451, &ack[cut..], |kind, _| {
                    assert_eq!(kind, 1);
                    seen += 1
                })
                .unwrap();
            assert!(beat.is_some() && seen == 1 && !link.overdue(1451));
        }
        let (mut link, key) = handshake();
        let ack = encode(&key, b"U4", 1, 3, &[5; 33]);
        assert_eq!(link.poll_batch(1360, &[], false, |_, _| panic!()), Ok(None));
        assert_eq!(
            link.poll_batch(1452, &ack, false, |_, _| panic!()),
            Err(Error::Expired)
        );
        assert!(link.lease_expired(1452));
    }
    #[test]
    fn noisy_or_partial_usb_has_a_bounded_drain_window() {
        for partial in [true, false] {
            let (mut link, key) = handshake();
            assert!(link.poll(500, &[], |_, _| panic!()).unwrap().is_some());
            for t in 1360..1460 {
                assert_eq!(
                    link.poll_batch(
                        t,
                        if t == 1360 && partial { b"U4" } else { b"" },
                        partial,
                        |_, _| panic!()
                    ),
                    Ok(None)
                );
            }
            let ack = encode(&key, b"U4", 1, 3, &[0; 33]);
            assert_eq!(link.poll(1460, &ack, |_, _| panic!()), Err(Error::Expired));
            assert!(!link.online());
        }
    }
    #[test]
    fn drain_in_lease_but_reject_ack_after_sleep() {
        let (mut link, key) = handshake();
        let ack = encode(&key, b"U4", 1, 3, &[1; 33]);
        assert!(link.poll(1380, &ack, |_, _| {}).unwrap().is_some());
        assert_eq!(
            link.poll(2830, &encode(&key, b"U4", 1, 4, &[1; 33]), |_, _| panic!()),
            Err(Error::Expired)
        );
        assert!(!link.online());
        assert_eq!(link.command(3, &[]), Err(Error::NotReady));
        let (mut missing, _) = handshake();
        assert!(missing.poll(362, &[], |_, _| panic!()).unwrap().is_some());
        assert_eq!(
            missing.poll(1354, &[], |_, _| panic!()),
            Err(Error::Expired)
        );
    }
}
