//! FAD1. Session-bound encrypted storage and network control. USB carries
//! fragments in authenticated type 9 messages. TCP carries whole records.
use aes_gcm::{aead::AeadInPlace, Aes256Gcm, KeyInit, Nonce};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::Zeroizing;

pub const BLOCK: usize = 4096;
pub const SEALED: usize = BLOCK + 32;
pub const PORT: u16 = 38419;
pub type Result<T> = std::result::Result<T, &'static str>;
pub type Bytes = Zeroizing<Vec<u8>>;

pub trait Transport {
    fn hello(&mut self, host: [u8; 16]) -> Result<([u8; 16], bool)>;
    fn exchange(&mut self, packet: &[u8]) -> Result<Vec<u8>>;
}

pub fn fragments(packet: &[u8], mut send: impl FnMut(&[u8]) -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    if !(17..=SEALED).contains(&packet.len()) {
        return Err("invalid");
    }
    let mut reply = Vec::new();
    let mut chunks = packet.chunks(198).peekable();
    while let Some(piece) = chunks.next() {
        let mut part = vec![if chunks.peek().is_some() { 1 } else { 2 }];
        part.extend_from_slice(piece);
        reply = send(&part)?;
        if chunks.peek().is_some() && reply != [1] {
            return Err("interrupted");
        }
    }
    let mut data = Vec::new();
    loop {
        if reply.len() < 2 || reply.len() > 464 || data.len() + reply.len() - 1 > SEALED {
            return Err("interrupted");
        }
        data.extend_from_slice(&reply[1..]);
        match reply[0] {
            2 => return Ok(data),
            1 if reply.len() == 464 => reply = send(&[3])?,
            _ => return Err("interrupted"),
        }
    }
}

pub struct Channel<T> {
    io: T,
    cipher: Aes256Gcm,
    seq: u32,
}
fn cipher(key: &[u8; 32], host: [u8; 16], device: [u8; 16], tcp: bool) -> Aes256Gcm {
    let mut h = <Hmac<Sha256> as Mac>::new_from_slice(key).unwrap();
    h.update(&[tcp as u8]);
    h.update(&host);
    h.update(&device);
    let sub = Zeroizing::new(<[u8; 32]>::from(h.finalize().into_bytes()));
    Aes256Gcm::new_from_slice(&*sub).unwrap()
}
impl<T: Transport> Channel<T> {
    pub fn open(mut io: T, key: &[u8; 32], host: [u8; 16]) -> Result<Self> {
        let (device, tcp) = io.hello(host)?;
        Ok(Self {
            io,
            cipher: cipher(key, host, device, tcp),
            seq: 0,
        })
    }
    pub fn request(&mut self, op: u8, body: &[u8]) -> Result<Bytes> {
        if body.len() >= SEALED - 16 {
            return Err("invalid");
        }
        self.seq = self.seq.checked_add(1).ok_or("stale")?;
        let mut nonce = [0; 12];
        nonce[8..].copy_from_slice(&self.seq.to_le_bytes());
        let mut data = Zeroizing::new(Vec::with_capacity(body.len() + 17));
        data.push(op);
        data.extend_from_slice(body);
        self.cipher
            .encrypt_in_place(&Nonce::from(nonce), &[], &mut *data)
            .map_err(|_| "invalid")?;
        let mut reply = Zeroizing::new(self.io.exchange(&data)?);
        if !(17..=SEALED).contains(&reply.len()) {
            return Err("interrupted");
        }
        nonce[0] = 1;
        self.cipher
            .decrypt_in_place(&Nonce::from(nonce), &[], &mut *reply)
            .map_err(|_| "auth")?;
        match reply[0] {
            0 => Ok(reply),
            1 => Err("missing"),
            2 => Err("locked"),
            3 => Err("changed"),
            4 => Err("full"),
            5 => Err("io"),
            6 => Err("busy"),
            7 => Err("invalid"),
            8 => Err("stale"),
            9 => Err("exists"),
            10 => Err("notEmpty"),
            11 => Err("offline"),
            _ => Err("failed"),
        }
    }
    pub fn file(&mut self, op: u8, token: u32, body: &[u8]) -> Result<Bytes> {
        if token == 0 {
            return Err("stale");
        }
        let mut p = Zeroizing::new(Vec::with_capacity(body.len() + 4));
        p.extend_from_slice(&token.to_le_bytes());
        p.extend_from_slice(body);
        self.request(op, &p)
    }
}

pub fn path(value: &str, root: bool) -> Result<&str> {
    if value.is_empty() && root {
        return Ok(value);
    }
    if value.len() > 768
        || value.split('/').any(|s| {
            s.is_empty()
                || s.len() > 255
                || s.ends_with([' ', '.'])
                || s.chars()
                    .any(|c| c.is_control() || "\\:*?\"<>|".contains(c))
        })
    {
        return Err("invalid");
    }
    Ok(value)
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Fake {
        seq: u32,
        last: Vec<u8>,
    }
    impl Transport for Fake {
        fn hello(&mut self, h: [u8; 16]) -> Result<([u8; 16], bool)> {
            assert_eq!(h, [2; 16]);
            Ok(([3; 16], true))
        }
        fn exchange(&mut self, packet: &[u8]) -> Result<Vec<u8>> {
            self.seq += 1;
            let mut iv = [0; 12];
            iv[8..].copy_from_slice(&self.seq.to_le_bytes());
            let mut b = packet.to_vec();
            let a = cipher(&[1; 32], [2; 16], [3; 16], true);
            a.decrypt_in_place(&Nonce::from(iv), &[], &mut b)
                .map_err(|_| "auth")?;
            assert_eq!(b[0], 18);
            assert_eq!(&b[5..], &[7; BLOCK]);
            b[0] = 0;
            if self.seq == 2 {
                return Ok(self.last.clone());
            }
            if self.seq != 3 {
                iv[0] = 1
            }
            a.encrypt_in_place(&Nonce::from(iv), &[], &mut b).unwrap();
            if self.seq == 4 {
                b[7] ^= 1
            }
            self.last = b.clone();
            Ok(b)
        }
    }
    #[test]
    fn rejects_replays_reflections_and_corrupt_records() {
        let mut c = Channel::open(
            Fake {
                seq: 0,
                last: vec![],
            },
            &[1; 32],
            [2; 16],
        )
        .unwrap();
        assert_eq!(c.file(18, 1, &[7; BLOCK]).unwrap().len(), BLOCK + 5);
        for _ in 0..3 {
            assert_eq!(c.file(18, 1, &[7; BLOCK]), Err("auth"));
        }
    }
    #[test]
    fn bounded_usb_and_fat_paths() {
        let mut buf = vec![];
        let value = fragments(&[4; SEALED], |v| {
            assert!(v.len() <= 199);
            if v[0] == 3 {
                return Ok(vec![2, 123]);
            }
            buf.extend_from_slice(&v[1..]);
            Ok(if v[0] == 1 { vec![1] } else { vec![1; 464] })
        })
        .unwrap();
        assert_eq!(buf, vec![4; SEALED]);
        assert_eq!(value.len(), 464);
        assert_eq!(value[463], 123);
        for bad in [
            "", "../a", "a/..", "a./b", "x /b", "x\u{0}y", "C:\\a", "/etc", "a//b",
        ] {
            assert!(path(bad, false).is_err())
        }
        assert!(path("我的目录/会议记录.txt", false).is_ok());
        assert!(fragments(&[1; 19], |_| Ok(vec![1; 464])).is_err());
    }
}
