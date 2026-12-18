//! IMA ADPCM and output clock for a single ADV utterance. No file, mic or keyboard access.
use std::collections::VecDeque;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};
const STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
const INDEX: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];
pub const BEAT: [u8; 12] = [1, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Ble,
    Usb,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Reply {
    pub route: Route,
    pub bytes: [u8; 12],
}

pub fn decode(data: &[u8], pcm: &mut [i16]) -> bool {
    if !matches!(pcm.len(), 160 | 320)
        || data.len() != pcm.len() / 2 + 4
        || data[2] > 88
        || data[3] != 0
    {
        return false;
    }
    let mut predictor = i16::from_le_bytes([data[0], data[1]]) as i32;
    let mut index = data[2] as i32;
    for (i, out) in pcm.iter_mut().enumerate() {
        let nibble = (data[4 + i / 2] >> (i % 2 * 4)) & 15;
        let step = STEPS[index as usize];
        let mut diff = step >> 3;
        for bit in 0..3 {
            if nibble & (4 >> bit) != 0 {
                diff += step >> bit;
            }
        }
        predictor = (predictor + if nibble & 8 != 0 { -diff } else { diff }).clamp(-32768, 32767);
        index = (index + INDEX[(nibble & 7) as usize]).clamp(0, 88);
        *out = predictor as i16;
    }
    true
}

#[derive(Default, Debug)]
pub struct Stats {
    pub completed: u64,
    pub aborted: u64,
    pub failed: u64,
    pub lost: u64,
    pub discarded: u64,
    pub underflow: u64,
}

pub fn device_status(rate: i32) -> &'static str {
    match rate {
        -2 => "missingDriver",
        -3 => "missingChannel",
        -4 => "conflict",
        n if n > 0 && supported_rate(n as u32) => "ready",
        _ => "unavailable",
    }
}
fn supported_rate(rate: u32) -> bool {
    matches!(rate, 16000 | 24000 | 32000 | 44100 | 48000 | 88200 | 96000)
}

/// One output stream. Only its render callback advances the presentation
/// fence. The independent elapsed clock includes time asleep.
pub struct Playback {
    pub player: Mutex<Player>,
    last_ms: AtomicU64,
    observed_ns: AtomicU64,
}

impl Playback {
    const STALL_MS: u64 = 500;
    const INTERRUPTED: u64 = u64::MAX;

    pub fn new(rate: u32) -> Option<Self> {
        Some(Self {
            player: Mutex::new(Player::new(rate)?),
            last_ms: AtomicU64::new(0),
            observed_ns: AtomicU64::new(0),
        })
    }

    /// A single serial callback owns the clock. A resumed callback can run
    /// before the owner notices sleep. Never drain the old queue in that case.
    pub fn render(&self, stereo: &mut [f32], elapsed_ms: u64, host_ns: u64, first_ns: u64) {
        let previous = self.observed_ns.load(Ordering::Relaxed);
        let last = self.last_ms.load(Ordering::Relaxed);
        if last == Self::INTERRUPTED
            || host_ns == 0
            || host_ns < previous
            || (previous != 0 && elapsed_ms.wrapping_sub(last) >= Self::STALL_MS)
        {
            self.last_ms.store(Self::INTERRUPTED, Ordering::Release);
            stereo.fill(0.);
            return;
        }
        self.last_ms.store(elapsed_ms, Ordering::Release);
        self.observed_ns.store(host_ns, Ordering::Release);
        if let Ok(mut player) = self.player.try_lock() {
            player.render(stereo, first_ns.max(host_ns));
        } else {
            stereo.fill(0.);
        }
    }

    /// Sample elapsed time after loading the callback's stamp. A tick sampled
    /// earlier on the owner thread could predate a concurrent callback.
    pub fn progress(&self, elapsed_ms: impl FnOnce() -> u64) -> Option<u64> {
        let observed = self.observed_ns.load(Ordering::Acquire);
        let last = self.last_ms.load(Ordering::Acquire);
        (observed != 0
            && last != Self::INTERRUPTED
            && elapsed_ms().wrapping_sub(last) < Self::STALL_MS)
            .then_some(observed)
    }
}

pub struct Player {
    recorder: crate::recording::Recorder,
    pub rate: u32,
    pub stats: Stats,
    queue: VecDeque<f32>,
    route: Route,
    sid: u32,
    samples: usize,
    seq: u32,
    last_rx: u64,
    end: Option<(u16, u64)>,
    playing: bool,
    sealed: bool,
    previous: i16,
    presented_ns: Option<u64>,
}
impl Player {
    pub fn new(rate: u32) -> Option<Self> {
        if !supported_rate(rate) {
            return None;
        }
        Some(Self {
            rate,
            recorder: Default::default(),
            stats: Stats::default(),
            queue: VecDeque::with_capacity((rate * 64 / 100) as usize),
            route: Route::Ble,
            sid: 0,
            samples: 0,
            seq: 0,
            last_rx: 0,
            end: None,
            playing: false,
            sealed: false,
            previous: 0,
            presented_ns: None,
        })
    }
    pub fn recording(&mut self, permission: Option<(u64, u8)>) {
        self.recorder.authorize(permission)
    }
    // Changing SD consent never discards the local utterance. The recorder
    // samples the grant only on Begin, and the owner rechecks at completion.
    pub fn card_permission(&mut self, grant: Option<u64>) {
        self.recorder.card_grant = grant;
    }
    pub fn take_utterance(&mut self) -> Option<crate::recording::Utterance> {
        self.recorder.take()
    }
    pub fn stage(&self) -> &'static str {
        if self.sid == 0 {
            "ready"
        } else if self.end.is_some() {
            "draining"
        } else {
            "speaking"
        }
    }
    pub fn active(&self) -> Option<Route> {
        (self.sid != 0).then_some(self.route)
    }
    pub fn disconnect(&mut self, route: Route) {
        if self.active() == Some(route) {
            self.stats.aborted += 1;
            self.clear()
        }
    }
    fn clear(&mut self) {
        self.recorder.discard();
        self.queue.clear();
        self.sid = 0;
        self.seq = 0;
        self.end = None;
        self.presented_ns = None;
        self.previous = 0;
        self.playing = false;
        self.sealed = false;
    }
    fn finish(&mut self, kind: u8, seq: u16) -> Option<Reply> {
        let mut bytes = [0; 12];
        bytes[0] = 1;
        bytes[1] = kind;
        bytes[2..6].copy_from_slice(&self.sid.to_le_bytes());
        bytes[6..8].copy_from_slice(&seq.to_le_bytes());
        if kind == 7 {
            self.recorder.drained(self.sid, self.route)
        }
        self.clear();
        Some(Reply {
            route: self.route,
            bytes,
        })
    }
    /// Count a completion only after the signed reply has been written.
    pub fn acknowledged(&mut self, reply: &Reply, written: bool) {
        self.recorder.receipt(reply, written);
        if written && reply.bytes[1] == 7 {
            self.stats.completed += 1
        } else {
            self.stats.failed += 1
        }
    }
    fn append(&mut self, pcm: &[i16]) {
        self.recorder.append(pcm);
        let n = pcm.len() * self.rate as usize / 16000;
        // Interpolate across packet boundaries. All supported rates give an
        // exact integer number of samples per 10 or 20 ms packet.
        for j in 1..=n {
            let pos = j * 16000;
            let i = pos / self.rate as usize;
            let x = if i == 0 { self.previous } else { pcm[i - 1] };
            let y = pcm.get(i).copied().unwrap_or(x);
            let frac = (pos % self.rate as usize) as f64 / self.rate as f64;
            self.queue
                .push_back(((x as f64 + (y as f64 - x as f64) * frac) / 32768.) as f32);
        }
        self.previous = pcm[pcm.len() - 1];
        while self.queue.len() > self.rate as usize * 600 / 1000 {
            self.queue.drain(..n);
            self.stats.discarded += 1;
        }
        self.playing |= self.queue.len() >= self.rate as usize * 60 / 1000;
    }
    fn conceal(&mut self, missing: u32) -> bool {
        if missing > 12 {
            return false;
        }
        for _ in 0..missing {
            self.append(&[0; 320][..self.samples]);
            self.stats.lost += 1
        }
        true
    }
    pub fn receive(&mut self, route: Route, raw: &[u8], now: u64) -> Option<Reply> {
        if raw.len() < 12 || raw[0] != 1 || raw[10..12] != [0, 0] {
            return None;
        }
        let sid = u32::from_le_bytes(raw[2..6].try_into().unwrap());
        let seq = u16::from_le_bytes([raw[6], raw[7]]);
        let count = u16::from_le_bytes([raw[8], raw[9]]) as usize;
        if sid == 0 {
            return None;
        }
        if raw[1] == 1 && self.sid == 0 && seq == 0 && raw.len() == 12 && matches!(count, 160 | 320)
        {
            self.recorder.begin(sid);
            self.sid = sid;
            self.route = route;
            self.samples = count;
            self.last_rx = now;
        }
        if self.sid != sid || self.route != route {
            return None;
        }
        match raw[1] {
            4 => self.disconnect(route),
            2 if !self.sealed
                && u32::from(seq) >= self.seq
                && self.end.is_none_or(|e| seq <= e.0) =>
            {
                let mut pcm = [0; 320];
                if count != self.samples
                    || !decode(&raw[12..], &mut pcm[..count])
                    || !self.conceal(u32::from(seq) - self.seq)
                {
                    return self.finish(9, 0);
                }
                self.append(&pcm[..count]);
                self.seq = u32::from(seq) + 1;
                self.last_rx = now;
            }
            3 if raw.len() == 12 && self.end.is_none() => {
                if u32::from(seq) + 1 < self.seq {
                    return self.finish(9, 0);
                }
                self.end = Some((seq, now));
            }
            _ => {}
        }
        None
    }
    pub fn poll(&mut self, now_ms: u64, output_ns: u64) -> Option<Reply> {
        if self.sid == 0 {
            return None;
        }
        if now_ms.saturating_sub(self.last_rx) > 1100 {
            return self.finish(9, 0);
        }
        let (last, end_at) = self.end?;
        if !self.sealed {
            let missing = u32::from(last) + 1 - self.seq;
            if missing != 0 && now_ms.saturating_sub(end_at) < 45 {
                return None;
            }
            if !self.conceal(missing) {
                return self.finish(9, 0);
            }
            self.playing = true;
            self.sealed = true;
        }
        if self.queue.is_empty() && self.presented_ns.is_some_and(|when| output_ns >= when) {
            return self.finish(7, last);
        }
        None
    }
    /// Interleaved L/R output. The realtime callback uses try_lock and
    /// provides the first sample's DAC timestamp in host-clock nanoseconds.
    pub fn render(&mut self, stereo: &mut [f32], first_sample_ns: u64) {
        stereo.fill(0.);
        if !self.playing {
            return;
        }
        let count = (stereo.len() / 2).min(self.queue.len());
        for frame in stereo.as_chunks_mut::<2>().0.iter_mut().take(count) {
            frame.fill(self.queue.pop_front().unwrap())
        }
        if count > 0 {
            let end = first_sample_ns
                .saturating_add((count as u64 * 1_000_000_000).div_ceil(self.rate as u64));
            self.presented_ns = Some(self.presented_ns.unwrap_or(0).max(end));
        }
        if count < stereo.len() / 2 && !self.sealed {
            self.stats.underflow += 1
        }
    }
}
