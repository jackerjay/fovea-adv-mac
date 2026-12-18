//! DOT2 voice enrollment and reconnect. Secret material stays in the service.
use hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::Zeroizing;

type Key = Zeroizing<[u8; 32]>;
const BOUND: u8 = 1;
const WINDOW: u8 = 2;
const PENDING: u8 = 4;
const VERIFIED: u8 = 8;
const READY: u8 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    Invalid,
    Busy,
    Mismatch,
    NotBound,
    Receipt,
    Exhausted,
}
#[derive(Clone)]
pub struct Status {
    flags: u8,
    pub device: [u8; 16],
    challenge: [u8; 16],
    host: [u8; 3],
    receipt: [u8; 32],
}
impl Status {
    pub fn parse(data: &[u8]) -> Result<Self, Reject> {
        if data.len() != 72 || &data[..4] != b"DOT2" {
            return Err(Reject::Invalid);
        }
        Ok(Self {
            flags: data[4],
            device: data[5..21].try_into().unwrap(),
            challenge: data[21..37].try_into().unwrap(),
            host: data[37..40].try_into().unwrap(),
            receipt: data[40..72].try_into().unwrap(),
        })
    }
    pub fn name(&self) -> String {
        format!(
            "DOT-{:02X}{:02X}{:02X}",
            self.device[0], self.device[1], self.device[2]
        )
    }
    pub fn tag(&self) -> String {
        format!(
            "M-{:02X}{:02X}{:02X}",
            self.host[0], self.host[1], self.host[2]
        )
    }
    pub fn ready(&self) -> bool {
        self.flags & READY != 0
    }
    pub fn bound(&self) -> bool {
        self.flags & BOUND != 0
    }
    pub fn window(&self) -> bool {
        self.flags & WINDOW != 0
    }
    pub fn waiting(&self) -> bool {
        self.flags & PENDING != 0
    }
    pub fn same_window(&self, other: &Self) -> bool {
        self.window()
            && other.window()
            && self.device == other.device
            && self.challenge == other.challenge
    }
    pub fn matches(&self, key: &[u8; 32]) -> bool {
        mac(key, &[b"DOT2/id", &self.device])
            .verify_truncated_left(&self.host)
            .is_ok()
    }
    /// The local ID is computed independently of the device's three-byte field.
    /// Only the later full authenticated receipt proves a match.
    pub fn proposal(&self, secret: &[u8; 32]) -> Result<(String, Zeroizing<[u8; 49]>), Reject> {
        if self.flags & !BOUND != WINDOW || self.matches(secret) {
            return Err(Reject::Busy);
        }
        let bytes = mac(secret, &[b"DOT2/id", &self.device])
            .finalize()
            .into_bytes();
        let mut payload = Zeroizing::new([0; 49]);
        payload[0] = b'B';
        payload[1..17].copy_from_slice(&self.challenge);
        payload[17..].copy_from_slice(secret);
        Ok((
            format!("M-{:02X}{:02X}{:02X}", bytes[0], bytes[1], bytes[2]),
            payload,
        ))
    }
}
fn mac(key: &[u8; 32], parts: &[&[u8]]) -> Hmac<Sha256> {
    let mut h = Hmac::<Sha256>::new_from_slice(key).unwrap();
    for p in parts {
        h.update(p)
    }
    h
}

pub struct Challenge {
    pub request: [u8; 49],
    device: [u8; 16],
    host: [u8; 3],
    receipt: Hmac<Sha256>,
    session: Key,
}
impl Challenge {
    /// The adapter supplies a fresh CSPRNG nonce for each attempt.
    pub fn new(
        key: &[u8; 32],
        status: &Status,
        expected: &[u8; 16],
        nonce: [u8; 16],
    ) -> Result<Self, Reject> {
        if &status.device != expected {
            return Err(Reject::Mismatch);
        }
        if status.flags & (WINDOW | PENDING | READY) != 0 {
            return Err(Reject::Busy);
        }
        if status.flags & BOUND == 0 {
            return Err(Reject::NotBound);
        }
        mac(key, &[b"DOT2/id", &status.device])
            .verify_truncated_left(&status.host)
            .map_err(|_| Reject::Mismatch)?;
        let derive = |role: &[u8]| {
            mac(
                key,
                &[b"DOT2", role, &status.device, &status.challenge, &nonce],
            )
        };
        let mut request = [0; 49];
        request[0] = b'A';
        request[1..17].copy_from_slice(&nonce);
        request[17..].copy_from_slice(&derive(b"A").finalize().into_bytes());
        Ok(Self {
            request,
            device: status.device,
            host: status.host,
            receipt: derive(b"D"),
            session: Key::new(derive(b"S").finalize().into_bytes().into()),
        })
    }
    pub fn complete(self, reply: &Status) -> Result<Session, Reject> {
        if reply.ready() {
            return Err(Reject::Busy);
        }
        let s = Session {
            device: self.device,
            host: self.host,
            receipt: self.receipt,
            key: self.session,
            controls: 0,
            commands: 0,
        };
        s.check(reply, false)?;
        Ok(s)
    }
}
pub struct Session {
    device: [u8; 16],
    host: [u8; 3],
    receipt: Hmac<Sha256>,
    key: Key,
    controls: u32,
    commands: u32,
}
impl Session {
    pub fn check(&self, status: &Status, need_ready: bool) -> Result<(), Reject> {
        if status.device != self.device || status.host != self.host {
            return Err(Reject::Mismatch);
        }
        if status.flags & (BOUND | VERIFIED | WINDOW | PENDING) != (BOUND | VERIFIED)
            || (need_ready && !status.ready())
        {
            return Err(Reject::Receipt);
        }
        self.receipt
            .clone()
            .verify_slice(&status.receipt)
            .map_err(|_| Reject::Receipt)
    }
    /// The app receives only a scoped, per-BLE-session key. No pairing key or
    /// management credentials are disclosed by the file transport.
    pub fn drive_key(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(
            mac(&self.key, &[b"Fovea/Drive/1"])
                .finalize()
                .into_bytes()
                .into(),
        )
    }
    pub fn usb(&self, now: u64) -> crate::usb::Link {
        crate::usb::Link::new(*self.key, now)
    }
    pub fn control(&mut self, data: [u8; 12]) -> Result<[u8; 32], Reject> {
        if data[0] != 1 || !matches!(data[1], 6 | 7 | 9) {
            return Err(Reject::Invalid);
        }
        self.controls = self.controls.checked_add(1).ok_or(Reject::Exhausted)?;
        let mut wire = [0; 32];
        wire[..12].copy_from_slice(&data);
        wire[12..16].copy_from_slice(&self.controls.to_le_bytes());
        let sig = mac(&self.key, &[&wire[..16]]).finalize().into_bytes();
        wire[16..].copy_from_slice(&sig[..16]);
        Ok(wire)
    }
    pub fn management(&mut self, body: &[u8]) -> Result<Vec<u8>, Reject> {
        if body.is_empty() || body.len() > 170 {
            return Err(Reject::Invalid);
        }
        self.commands = self.commands.checked_add(1).ok_or(Reject::Exhausted)?;
        let mut wire = b"F4".to_vec();
        wire.extend_from_slice(&self.commands.to_le_bytes());
        wire.extend_from_slice(body);
        let sig = mac(&self.key, &[&wire]).finalize().into_bytes();
        wire.extend_from_slice(&sig[..16]);
        Ok(wire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_challenge_and_replay() {
        assert!(Status::parse(&[0; 72]).is_err());
        let key = [17; 32];
        let device = [3; 16];
        let nonce = [9; 16];
        let challenge = [7; 16];
        let mut st = Status {
            flags: BOUND,
            device,
            challenge,
            host: mac(&key, &[b"DOT2/id", &device]).finalize().into_bytes()[..3]
                .try_into()
                .unwrap(),
            receipt: [0; 32],
        };
        assert!(Challenge::new(&key, &st, &[4; 16], nonce).is_err());
        assert!(Challenge::new(&[0; 32], &st, &device, nonce).is_err());
        for flags in [0, BOUND | WINDOW, BOUND | PENDING, BOUND | READY] {
            st.flags = flags;
            assert!(Challenge::new(&key, &st, &device, nonce).is_err());
        }
        st.flags = BOUND;
        let auth = Challenge::new(&key, &st, &device, nonce).unwrap();
        st.flags |= VERIFIED;
        assert!(Challenge::new(&key, &st, &device, nonce)
            .unwrap()
            .complete(&st)
            .is_err());
        st.receipt = mac(&key, &[b"DOT2D", &device, &challenge, &nonce])
            .finalize()
            .into_bytes()
            .into();
        let mut session = auth.complete(&st).unwrap();
        assert!(session.check(&st, true).is_err());
        st.flags |= READY;
        assert_eq!(session.check(&st, true), Ok(()));
        st.receipt[0] ^= 1;
        assert_eq!(session.check(&st, true), Err(Reject::Receipt));
        let beat = [1, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_ne!(
            session.control(beat).unwrap(),
            session.control(beat).unwrap()
        );
        session.controls = u32::MAX;
        assert_eq!(session.control(beat), Err(Reject::Exhausted));
    }
}
