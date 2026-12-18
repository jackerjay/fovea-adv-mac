//! C1. One explicit grant for one authenticated USB connection. No old rows,
//! renderer-provided text, arbitrary paths or unbounded retries.
use std::collections::VecDeque;
use zeroize::Zeroizing;

pub const PROTOCOL: &str = "C1";
pub const LIMIT: usize = 65536;
pub const STATUSES: &[&str] = &[
    "unsupported",
    "cable",
    "off",
    "checking",
    "ready",
    "sending",
    "saved",
    "missing",
    "readOnly",
    "changed",
    "full",
    "failed",
    "busy",
    "interrupted",
];

pub struct Text {
    pub grant: u64,
    id: [u8; 16],
    body: Zeroizing<String>,
}

impl Text {
    pub fn new(grant: u64, key: &str, body: &str) -> Option<Self> {
        if grant == 0
            || key.len() != 32
            || !key.is_ascii()
            || body.trim().is_empty()
            || body.len() > LIMIT
            || body.contains('\0')
        {
            return None;
        }
        let mut id = [0; 16];
        for (i, b) in id.iter_mut().enumerate() {
            *b = u8::from_str_radix(&key[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Self {
            grant,
            id,
            body: Zeroizing::new(body.to_owned()),
        })
    }
}

struct Pending {
    op: u8,
    next: usize,
    deadline: u64,
}

#[derive(Default)]
pub struct Card {
    supported: bool,
    link: Option<u64>,
    nonce: Option<u64>,
    closing: Option<u64>,
    status: Option<&'static str>,
    queue: VecDeque<Text>,
    wait: Option<Pending>,
    offset: Option<usize>,
    hold: Option<u64>,
}

impl Card {
    pub fn status(&self) -> &'static str {
        if !self.supported {
            "unsupported"
        } else if self.link.is_none() {
            "cable"
        } else {
            self.status.unwrap_or("off")
        }
    }
    pub fn grant(&self) -> Option<u64> {
        self.nonce.filter(|_| self.status() != "checking")
    }
    pub fn busy(&self) -> bool {
        self.wait.is_some() || !self.queue.is_empty() || self.status() == "checking"
    }
    pub fn observe(&mut self, supported: bool, link: Option<u64>) {
        let id = link.filter(|&n| supported && n != 0);
        if self.link != id || self.supported != supported {
            self.disable();
            self.closing = None;
            self.link = id;
            self.supported = supported;
        }
    }
    pub fn enable(&mut self, nonce: u64) -> bool {
        if self.link.is_none() || self.nonce.is_some() || nonce == 0 {
            return false;
        }
        self.nonce = Some(nonce);
        self.status = Some("checking");
        true
    }
    pub fn disable(&mut self) {
        if let Some(ticket) = self.nonce.take() {
            self.closing = Some(ticket)
        }
        self.wait = None;
        self.status = None;
        self.queue.clear();
        self.offset = None;
        self.hold = None;
    }
    fn fail(&mut self, reason: &'static str) {
        self.disable();
        self.status = Some(reason);
    }
    pub fn enqueue(&mut self, body: Text) {
        if self.grant() != Some(body.grant) {
            return;
        }
        if self.queue.len() >= 2 {
            self.fail("busy");
            return;
        }
        self.queue.push_back(body);
        self.status = Some("sending");
    }
    fn accept(&mut self, reply: &[u8], now: u64) {
        let Some(ticket) = self.nonce else { return };
        if reply.len() == 14 && reply[2..10] != ticket.to_le_bytes() {
            return;
        }
        let Some(sent) = self.wait.take() else { return };
        if now >= sent.deadline || reply.len() != 14 || reply[0] != sent.op {
            self.fail("interrupted");
            return;
        }
        if reply[1] != 0 {
            self.fail(match reply[1] {
                1 => "missing",
                2 => "readOnly",
                3 => "changed",
                4 => "full",
                6 => "busy",
                8 => "interrupted",
                _ => "failed",
            });
            return;
        }
        if reply[10..14] != (sent.next as u32).to_le_bytes() {
            self.fail("failed");
            return;
        }
        match sent.op {
            1 => self.status = Some("ready"),
            2 | 3 => self.offset = Some(sent.next),
            4 => {
                self.offset = None;
                self.queue.pop_front();
                if self.queue.is_empty() {
                    self.status = Some("saved")
                }
            }
            _ => self.fail("failed"),
        }
    }

    // One bounded request at a time. The audio path always gets first use of
    // the port. A stall, reset, or change of session loses pending copies.
    pub fn next(
        &mut self,
        now: u64,
        live: Option<u64>,
        idle: bool,
        reply: Option<&[u8]>,
    ) -> Option<Zeroizing<Vec<u8>>> {
        if self.link.is_none() || live != self.link {
            self.observe(self.supported, None);
            return None;
        }
        if let Some(raw) = reply {
            self.accept(raw, now)
        }
        if self.wait.as_ref().is_some_and(|w| now >= w.deadline) {
            self.fail("interrupted")
        }
        if let Some(nonce) = self.closing.take() {
            let mut bytes = Zeroizing::new(vec![5]);
            bytes.extend_from_slice(&nonce.to_le_bytes());
            return Some(bytes);
        }
        if self.wait.is_some() || !self.busy() {
            return None;
        }
        if !idle {
            if now.saturating_sub(*self.hold.get_or_insert(now)) > 4500 {
                self.fail("busy");
            }
            return None;
        }
        self.hold = None;
        let mut bytes = Zeroizing::new(vec![1]);
        bytes.extend_from_slice(&self.nonce?.to_le_bytes());
        let mut next = 0;
        if self.status() != "checking" {
            let item = self.queue.front()?;
            match self.offset {
                None => {
                    bytes[0] = 2;
                    bytes.extend_from_slice(&item.id);
                    bytes.extend_from_slice(&(item.body.len() as u32).to_le_bytes());
                }
                Some(pos) if pos < item.body.len() => {
                    bytes[0] = 3;
                    next = (pos + 184).min(item.body.len());
                    bytes.extend_from_slice(&(pos as u32).to_le_bytes());
                    bytes.extend_from_slice(&item.body.as_bytes()[pos..next]);
                }
                Some(_) => bytes[0] = 4,
            }
        }
        self.wait = Some(Pending {
            op: bytes[0],
            next,
            deadline: now + 5000,
        });
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: &str = "00112233445566778899aabbccddeeff";
    const LINK: Option<u64> = Some(11);
    fn ack(op: u8, nonce: u64, offset: u32) -> [u8; 14] {
        let mut out = [0; 14];
        out[0] = op;
        out[2..10].copy_from_slice(&nonce.to_le_bytes());
        out[10..].copy_from_slice(&offset.to_le_bytes());
        out
    }
    fn connected() -> Card {
        let mut card = Card::default();
        assert!(!card.enable(42));
        card.observe(true, LINK);
        assert!(card.enable(42));
        assert_eq!(card.grant(), None);
        assert_eq!(card.next(1, LINK, true, None).unwrap()[0], 1);
        assert!(card.next(2, LINK, true, Some(&ack(1, 41, 0))).is_none());
        assert_eq!(card.grant(), None);
        assert!(card.next(3, LINK, true, Some(&ack(1, 42, 0))).is_none());
        assert_eq!(card.grant(), Some(42));
        card
    }
    #[test]
    fn only_current_grant_commits_and_full_size_roundtrips() {
        let mut card = connected();
        card.enqueue(Text::new(41, KEY, "stale").unwrap());
        assert!(!card.busy());
        assert!(Text::new(42, KEY, "").is_none());
        assert!(Text::new(42, KEY, "x\0y").is_none());
        assert!(Text::new(42, KEY, &"x".repeat(LIMIT + 1)).is_none());
        assert!(Text::new(42, &"../x".repeat(8), "x").is_none());
        let original = "🍎".repeat(LIMIT / 4);
        card.enqueue(Text::new(42, KEY, &original).unwrap());
        let start = card.next(5, LINK, true, None).unwrap();
        assert_eq!(start[0], 2);
        assert_eq!(start[25..], (LIMIT as u32).to_le_bytes());
        let mut raw = vec![];
        let mut last = ack(2, 42, 0);
        let mut t = 10;
        loop {
            let msg = card.next(t, LINK, true, Some(&last)).unwrap();
            t += 5;
            if msg[0] == 4 {
                break;
            }
            assert_eq!(msg[0], 3);
            assert!(msg.len() <= 197);
            assert_eq!(msg[9..13], (raw.len() as u32).to_le_bytes());
            raw.extend_from_slice(&msg[13..]);
            last = ack(3, 42, raw.len() as u32);
        }
        assert_eq!(raw, original.as_bytes());
        assert_eq!(card.status(), "sending");
        assert!(card.next(t, LINK, true, Some(&ack(4, 42, 0))).is_none());
        assert_eq!(card.status(), "saved");
    }
    #[test]
    fn failed_or_missing_receipt_never_reports_saved() {
        for malformed in [true, false] {
            let mut card = connected();
            card.enqueue(Text::new(42, KEY, "hello").unwrap());
            assert_eq!(card.next(4, LINK, true, None).unwrap()[0], 2);
            let reply = ack(2, 42, 5);
            let close = card
                .next(
                    if malformed { 5 } else { 5010 },
                    LINK,
                    true,
                    malformed.then_some(&reply[..]),
                )
                .unwrap();
            assert_eq!(close[0], 5);
            assert_eq!(
                card.status(),
                if malformed { "failed" } else { "interrupted" }
            );
            assert_eq!(card.grant(), None);
            assert!(!card.busy());
        }
    }
    #[test]
    fn unplug_or_revoke_between_fragments_drops_all_work() {
        for online in [false, true] {
            let mut card = connected();
            for _ in 0..2 {
                card.enqueue(Text::new(42, KEY, "transcript").unwrap());
            }
            assert_eq!(card.next(10, LINK, true, None).unwrap()[0], 2);
            assert_eq!(
                card.next(20, LINK, true, Some(&ack(2, 42, 0))).unwrap()[0],
                3
            );
            if online {
                card.disable();
            }
            let next = card.next(
                30,
                if online { LINK } else { Some(12) },
                true,
                Some(&ack(3, 42, 10)),
            );
            assert_eq!(next.map(|n| n[0]), online.then_some(5));
            assert_eq!(card.grant(), None);
            assert!(!card.busy());
            card.observe(true, Some(12));
            assert_eq!(card.status(), "off");
            assert!(card.next(31, Some(12), true, None).is_none());
        }
    }
    #[test]
    fn audio_wins_and_queue_overflow_is_visible() {
        let mut card = connected();
        card.enqueue(Text::new(42, KEY, "a").unwrap());
        assert!(card.next(4, LINK, false, None).is_none());
        assert!(card.next(4510, LINK, false, None).is_none());
        assert_eq!(card.status(), "busy");
        let mut card = connected();
        for _ in 0..3 {
            card.enqueue(Text::new(42, KEY, "b").unwrap());
        }
        assert_eq!(card.status(), "busy");
        assert_eq!(card.grant(), None);
    }
}
