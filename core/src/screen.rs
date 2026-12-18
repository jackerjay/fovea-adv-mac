//! Decoder for Mirror.hpp. Keep at most one incomplete frame, scoped to
//! the current observer lease and physical route. No cache on disk.
use crate::audio::Route;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
const PIXELS: usize = 240 * 135;
const MAX: usize = PIXELS + PIXELS.div_ceil(128);

#[derive(PartialEq, Clone, Copy)]
struct Header {
    seq: u16,
    total: usize,
    page: u8,
    pet: u8,
    sum: u32,
}

pub struct Screen {
    route: Route,
    token: u32,
    until: u64,
    latest: Option<u16>,
    part: Option<Header>,
    bytes: Vec<u8>,
}
impl Screen {
    pub fn new(route: Route, token: u32, until: u64) -> Option<Self> {
        (token != 0).then(|| Self {
            route,
            token,
            until,
            latest: None,
            part: None,
            bytes: Vec::new(),
        })
    }
    pub fn route(&self) -> Route {
        self.route
    }
    pub fn renew(&mut self, until: u64) -> [u8; 5] {
        self.until = until;
        let mut body = [4; 5];
        body[1..].copy_from_slice(&self.token.to_le_bytes());
        body
    }
    pub fn receive(&mut self, raw: &[u8], route: Route, now: u64) -> Option<Value> {
        if self.route != route
            || now >= self.until
            || raw.len() <= 18
            || raw.len() > if route == Route::Usb { 464 } else { 244 }
            || raw[..2] != [245, 1]
        {
            return None;
        }
        let word = |i: usize| u16::from_le_bytes([raw[i], raw[i + 1]]);
        let int = |i: usize| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
        let h = Header {
            seq: word(6),
            total: word(10) as usize,
            page: raw[12],
            pet: raw[13],
            sum: int(14),
        };
        if int(2) != self.token
            || !(1..=MAX).contains(&h.total)
            || !matches!(h.page, 0 | 3 | 4 | 7..=15)
            || h.pet > 12
        {
            return None;
        }
        let offset = word(8) as usize;
        if offset == 0 {
            if self
                .latest
                .is_some_and(|prev| !matches!(h.seq.wrapping_sub(prev), 1..=32767))
            {
                return None;
            }
            self.part = Some(h);
            self.bytes.clear()
        }
        if self.part != Some(h) || offset != self.bytes.len() || offset + raw.len() - 18 > h.total {
            return None;
        }
        self.bytes.extend_from_slice(&raw[18..]);
        if self.bytes.len() != h.total {
            return None;
        }
        self.part = None;
        let pixels = unpack(&self.bytes, h.sum);
        self.bytes.clear();
        let pixels = pixels?;
        self.latest = Some(h.seq);
        Some(
            json!({"route":if route==Route::Usb{"USB"}else{"BLE"},"page":h.page,"pet":h.pet,"sequence":h.seq,"pixels":pixels}),
        )
    }
}
fn unpack(data: &[u8], sum: u32) -> Option<String> {
    let mut rest = data;
    let mut pixels = Vec::with_capacity(PIXELS);
    while let Some((&tag, remaining)) = rest.split_first() {
        if tag & 128 != 0 {
            let (&color, next) = remaining.split_first()?;
            let count = pixels.len() + usize::from(tag) - 125;
            if count > PIXELS {
                return None;
            }
            pixels.resize(count, color);
            rest = next
        } else {
            let n = usize::from(tag) + 1;
            if pixels.len() + n > PIXELS || n > remaining.len() {
                return None;
            }
            pixels.extend_from_slice(&remaining[..n]);
            rest = &remaining[n..]
        }
    }
    if pixels.len() != PIXELS {
        return None;
    }
    let hash = pixels.iter().fold(2166136261u32, |v, p| {
        (v ^ u32::from(*p)).wrapping_mul(16777619)
    });
    (sum == hash).then(|| STANDARD.encode(pixels))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_or_sensitive_frames() {
        for data in [vec![128], vec![3, 4], vec![255; 1000]] {
            assert!(unpack(&data, 0).is_none())
        }
        let mut frame = [
            245, 1, 4, 0, 0, 0, 1, 0, 0, 0, 4, 0, 1, 1, 0, 0, 0, 0, 255, 1,
        ];
        let mut s = Screen::new(Route::Ble, 4, 100).unwrap();
        for page in [1, 2, 5, 6, 16] {
            frame[12] = page;
            s.receive(&frame, Route::Ble, 0);
            assert!(s.part.is_none())
        }
        frame[12] = 10;
        s.receive(&frame, Route::Usb, 0);
        s.receive(&frame, Route::Ble, 100);
        assert!(s.part.is_none());
        s.receive(&frame, Route::Ble, 1);
        assert!(s.part.is_some());
    }
}
