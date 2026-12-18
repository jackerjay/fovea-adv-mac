//! Packed v1, little-endian. See Desk.hpp, Keys.hpp. No OS or device I/O.
use base64::{engine::general_purpose::STANDARD, Engine};
pub const CONFIG_SIZE: usize = 16 + 4 * 56 * 2;

pub struct Config([u8; CONFIG_SIZE]);

impl Config {
    pub fn decode(b64: &str) -> Option<Self> {
        if b64.len() != CONFIG_SIZE.div_ceil(3) * 4 {
            return None;
        }
        let bytes = STANDARD.decode(b64).ok()?.try_into().ok()?;
        Self::from_bytes(bytes)
    }

    pub fn from_bytes(bytes: [u8; CONFIG_SIZE]) -> Option<Self> {
        let cfg = Self(bytes);
        if bytes[0] != 1
            || bytes[1] > 1
            || bytes[2] >= 13
            || bytes[3] > 2
            || cfg.revision() == 0
            || !mic(&bytes[8..12], false)
            || !mic(&bytes[12..16], true)
        {
            return None;
        }
        for (i, pair) in bytes[16..].as_chunks::<2>().0.iter().enumerate() {
            let (layer, key) = (i / 56, i % 56);
            let (code, arg) = (pair[0], pair[1]);
            if (code, arg) == (255, 255) {
                continue;
            }
            if key == 28 || (layer == 1 && matches!(key, 19 | 21 | 22 | 24 | 34 | 41 | 55)) {
                return None;
            }
            if !matches!((code, arg), (0 | 4..=115, _) | (241, 1..=3) | (242, 1..=6)) {
                return None;
            }
        }
        Some(cfg)
    }

    pub fn bytes(&self) -> &[u8; CONFIG_SIZE] {
        &self.0
    }
    pub fn revision(&self) -> u32 {
        u32::from_le_bytes(self.0[4..8].try_into().unwrap())
    }
    pub fn companion(&self) -> u8 {
        self.0[2]
    }
    pub fn mode(&self) -> u8 {
        self.0[1]
    }
    pub fn microphone(&self) -> (u8, bool) {
        let i = 8 + 4 * usize::from(self.mode());
        (self.0[i + 2], self.0[i] != 0 || self.0[i + 1] != 0)
    }
}

fn mic(profile: &[u8], toggle: bool) -> bool {
    match profile {
        [code, mods, 0..=2, 0xd2] => match (code, mods) {
            (0, 0) => !toggle,
            (0, 16 | 64) | (104..=115, 0) => true,
            (4..=39 | 44, 1..=15) => mods & 13 != 0,
            _ => false,
        },
        _ => false,
    }
}

#[cfg(test)]
pub(crate) fn sample() -> [u8; CONFIG_SIZE] {
    let mut bytes = [255; CONFIG_SIZE];
    bytes[..16].copy_from_slice(&[1, 1, 12, 0, 26, 0, 0, 0, 0, 0, 0, 0xd2, 25, 5, 0, 0xd2]);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profiles_and_revision() {
        let cfg = Config::decode(&STANDARD.encode(sample())).unwrap();
        assert_eq!((cfg.companion(), cfg.mode(), cfg.revision()), (12, 1, 26));
        for (idx, wrong) in [
            (0, 0),
            (1, 2),
            (2, 13),
            (3, 3),
            (4, 0),
            (10, 3),
            (11, 0),
            (13, 2),
            (14, 3),
            (15, 0),
        ] {
            let mut bytes = sample();
            bytes[idx] = wrong;
            assert!(Config::from_bytes(bytes).is_none(), "field {idx}");
        }
        let mut bytes = sample();
        bytes[12..14].fill(0);
        assert!(Config::from_bytes(bytes).is_none());
        assert!(Config::decode(&STANDARD.encode(&bytes[..463])).is_none());
    }
    #[test]
    fn each_position_and_layer() {
        for l in 0..4 {
            for k in 0..56 {
                let i = 16 + (l * 56 + k) * 2;
                let mut bytes = sample();
                for (v, ok) in [
                    (0xffffu16, true),
                    (0x03f1, true),
                    (0x04f1, false),
                    (0x06f2, true),
                    (0x07f2, false),
                    (1, false),
                    (0x0519, true),
                ] {
                    bytes[i..i + 2].copy_from_slice(&v.to_le_bytes());
                    let reserved = k == 28 || (l == 1 && [19, 21, 22, 24, 34, 41, 55].contains(&k));
                    assert_eq!(
                        Config::from_bytes(bytes).is_some(),
                        v == 65535 || (ok && !reserved)
                    );
                }
            }
        }
    }
}
