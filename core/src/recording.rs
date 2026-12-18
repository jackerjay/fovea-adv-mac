//! Optional, in-memory copy of decoded mono frames for one authenticated
//! player. Never used by the HAL callback. Permission changes discard all PCM.
use crate::audio::{Reply, Route};
use std::collections::VecDeque;
use zeroize::Zeroizing;
const MAX_BYTES: usize = 16_000 * 2 * 300;

pub struct Utterance {
    pub epoch: u64,
    pub mode: u8,
    pub card_grant: Option<u64>,
    pub pcm: Zeroizing<Vec<u8>>,
}
#[derive(Default)]
pub(crate) struct Recorder {
    permission: Option<(u64, u8)>,
    pub card_grant: Option<u64>,
    current: Option<Utterance>,
    waiting: Option<(u32, Route, Utterance)>,
    completed: Option<Utterance>,
    seen: VecDeque<u32>,
}
impl Recorder {
    pub fn authorize(&mut self, next: Option<(u64, u8)>) {
        if self.permission != next {
            self.permission = next;
            self.current = None;
            self.waiting = None;
            self.completed = None;
        }
    }
    pub fn begin(&mut self, sid: u32) {
        self.current = None;
        if self.seen.contains(&sid) {
            return;
        }
        if self.seen.len() == 256 {
            self.seen.pop_front();
        }
        self.seen.push_back(sid);
        if let Some((epoch, mode)) = self.permission {
            self.current = Some(Utterance {
                epoch,
                mode,
                card_grant: self.card_grant,
                pcm: Zeroizing::new(Vec::new()),
            });
        }
    }
    pub fn append(&mut self, pcm: &[i16]) {
        let Some(item) = self.current.as_mut() else {
            return;
        };
        let n = std::mem::size_of_val(pcm);
        if item.pcm.len() + n > MAX_BYTES || item.pcm.try_reserve(n).is_err() {
            self.current = None;
            return;
        }
        for v in pcm {
            item.pcm.extend_from_slice(&v.to_le_bytes())
        }
    }
    pub fn discard(&mut self) {
        self.current = None;
    }
    pub fn drained(&mut self, sid: u32, route: Route) {
        self.waiting = self
            .current
            .take()
            .filter(|c| !c.pcm.is_empty())
            .map(|c| (sid, route, c));
    }
    pub fn receipt(&mut self, r: &Reply, ok: bool) {
        if self
            .waiting
            .as_ref()
            .is_some_and(|(sid, route, _)| *route == r.route && r.bytes[2..6] == sid.to_le_bytes())
        {
            let (_, _, item) = self.waiting.take().unwrap();
            if ok && r.bytes[1] == 7 {
                self.completed = Some(item)
            }
        }
    }
    pub fn take(&mut self) -> Option<Utterance> {
        self.completed.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Player;
    fn packet(kind: u8) -> Vec<u8> {
        let mut v = vec![1, kind, 17, 0, 0, 0, 0, 0, 160, 0, 0, 0];
        if kind == 2 {
            v.extend_from_slice(&[0x34, 0x12, 0, 0]);
            v.extend_from_slice(&[0; 80]);
        }
        v
    }
    #[test]
    fn requires_continuous_consent_and_one_written_ack() {
        for scenario in ["off", "late", "change", "disabled", "failed", "valid"] {
            let mut p = Player::new(48000).unwrap();
            let auth = Some((7, 1));
            if !matches!(scenario, "off" | "late") {
                p.recording(auth)
            }
            p.receive(Route::Usb, &packet(1), 0);
            if scenario == "late" {
                p.recording(auth)
            }
            p.receive(Route::Usb, &packet(2), 10);
            if scenario == "change" {
                p.recording(Some((8, 0)))
            }
            p.receive(Route::Usb, &packet(3), 20);
            p.poll(21, 0);
            p.render(&mut [0.; 960], 1);
            let reply = p.poll(32, 20_000_000).unwrap();
            assert!(p.take_utterance().is_none());
            if scenario == "disabled" {
                p.recording(None);
                p.recording(auth)
            }
            p.acknowledged(&reply, scenario != "failed");
            if scenario == "valid" {
                let result = p.take_utterance().unwrap();
                assert_eq!((result.epoch, result.mode), (7, 1));
                assert_eq!(result.pcm.as_slice(), [0x34, 0x12].repeat(160));
            }
            assert!(p.take_utterance().is_none());
            p.acknowledged(&reply, true);
            assert!(p.take_utterance().is_none());
        }
    }
    #[test]
    fn card_consent_is_frozen_at_begin_without_interrupting_local_history() {
        for (at_begin, later) in [(None, Some(1)), (Some(1), None), (Some(1), Some(2))] {
            let mut p = Player::new(48000).unwrap();
            p.recording(Some((1, 1)));
            p.card_permission(at_begin);
            p.receive(Route::Usb, &packet(1), 0);
            p.card_permission(later);
            p.receive(Route::Usb, &packet(2), 10);
            p.receive(Route::Usb, &packet(3), 20);
            p.poll(21, 0);
            p.render(&mut [0.; 960], 1);
            let reply = p.poll(32, 20_000_000).unwrap();
            p.acknowledged(&reply, true);
            let item = p.take_utterance().unwrap();
            assert_eq!(item.card_grant, at_begin);
            assert_eq!(item.pcm.len(), 320);
        }
    }
    #[test]
    fn abort_oversize_or_replayed_begin_erases_samples() {
        let mut r = Recorder::default();
        r.authorize(Some((1, 0)));
        r.begin(8);
        r.append(&[1; 320]);
        r.discard();
        r.begin(8);
        assert!(r.current.is_none());
        r.begin(9);
        for _ in 0..15001 {
            r.append(&[1; 320])
        }
        assert!(r.current.is_none());
    }
}
