//! Config v1. The peer gets one complete, validated draft. Neither the UI nor
//! a local socket may choose transport, transaction ID or a firmware opcode.
use crate::{
    audio::Route,
    config::{Config, CONFIG_SIZE},
};
use serde_json::Value;
pub const PROTOCOL: &str = "F4/1";
pub const MAX_LINE: usize = 1280;
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum Outcome {
    Saved,
    Ready,
    Conflict,
    Busy,
    Invalid,
    Storage,
    Mismatch,
    Unknown,
    Unavailable,
    Mtu,
}
impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Saved => "saved",
            Self::Ready => "ready",
            Self::Conflict => "conflict",
            Self::Busy => "busy",
            Self::Invalid => "invalid",
            Self::Storage => "storage",
            Self::Mismatch => "mismatch",
            Self::Unknown => "unknown",
            Self::Unavailable => "unavailable",
            Self::Mtu => "mtu",
        }
    }
}
pub struct Request {
    generation: u64,
    base: String,
    draft: String,
}
impl Request {
    /// A native menu click can select one stored profile. It cannot supply a
    /// replacement shortcut, keyboard map or any bytes from the window draft.
    pub fn voice_mode(
        state: &Value,
        generation: u64,
        revision: u32,
        mode: u8,
    ) -> Result<Self, Outcome> {
        use base64::{engine::general_purpose::STANDARD, Engine};
        if state["stale"] == true {
            return Err(Outcome::Unavailable);
        }
        let desk = &state["desk"];
        let base = desk["config"].as_str().ok_or(Outcome::Unavailable)?;
        let prior = Config::decode(base).ok_or(Outcome::Invalid)?;
        if prior.revision() != revision || desk["mode"] != prior.mode() {
            return Err(Outcome::Conflict);
        }
        let mut bytes = *prior.bytes();
        bytes[1] = mode;
        let request = Self::save(generation, base, &STANDARD.encode(bytes))?;
        request.check(state)?;
        Ok(request)
    }

    pub fn reload(generation: u64) -> Self {
        Self {
            generation,
            base: String::new(),
            draft: String::new(),
        }
    }
    pub fn save(generation: u64, base: &str, draft: &str) -> Result<Self, Outcome> {
        let prior = Config::decode(base).ok_or(Outcome::Invalid)?;
        let next = Config::decode(draft).ok_or(Outcome::Invalid)?;
        if prior.revision() != next.revision() || prior.revision() == u32::MAX {
            return Err(Outcome::Conflict);
        }
        if prior.bytes() == next.bytes() {
            return Err(Outcome::Invalid);
        }
        Ok(Self {
            generation,
            base: base.into(),
            draft: draft.into(),
        })
    }
    pub fn line(&self) -> String {
        if self.draft.is_empty() {
            format!("cfg1:{}:read\n", self.generation)
        } else {
            format!("cfg1:{}:{}:{}\n", self.generation, self.base, self.draft)
        }
    }
    pub fn parse(line: &str) -> Result<Self, Outcome> {
        if line.len() > MAX_LINE {
            return Err(Outcome::Invalid);
        }
        let mut parts = line.split(':');
        if parts.next() != Some("cfg1") {
            return Err(Outcome::Invalid);
        }
        let gen = parts
            .next()
            .and_then(|g| g.parse().ok())
            .ok_or(Outcome::Invalid)?;
        match (parts.next(), parts.next(), parts.next()) {
            (Some("read"), None, None) => Ok(Self::reload(gen)),
            (Some(base), Some(draft), None) => Self::save(gen, base, draft),
            _ => Err(Outcome::Invalid),
        }
    }
    pub fn check(&self, s: &Value) -> Result<(), Outcome> {
        if crate::install::active(s) {
            return Err(Outcome::Busy);
        }
        let d = &s["desk"];
        if s["phase"] != "online"
            || s["binding"] != "local"
            || s["verified"] != true
            || d["configProtocol"] != PROTOCOL
        {
            return Err(Outcome::Unavailable);
        }
        if self.generation == 0 || s["generation"] != self.generation {
            return Err(Outcome::Conflict);
        }
        if d["recording"] != 0
            || d["wifiBusy"] == true
            || d["privateScreen"] == true
            || d["sync"] == "saving"
            || !matches!(
                s["voice"]["stage"].as_str(),
                Some("ready" | "idle" | "paused")
            )
        {
            return Err(Outcome::Busy);
        }
        if !self.draft.is_empty() {
            if d["config"] != self.base
                || Config::decode(&self.base).is_none_or(|c| d["revision"] != c.revision())
            {
                return Err(Outcome::Conflict);
            }
            if !matches!(
                d["sync"].as_str(),
                Some("ready" | "saved" | "busy" | "storage" | "mtu" | "invalid")
            ) {
                return Err(Outcome::Unavailable);
            }
        }
        Ok(())
    }
    pub fn draft(&self) -> Option<Config> {
        Config::decode(&self.draft)
    }
}

#[derive(PartialEq, Debug)]
pub enum Action {
    Send(Vec<u8>),
    Receipt,
    Readback,
}
#[derive(PartialEq, Debug)]
enum Phase {
    Send(usize),
    ReceiptAt(u64),
    WaitReceipt,
    Readback,
    WaitReadback,
}
pub struct Transfer {
    tx: u32,
    draft: Config,
    chunk: usize,
    phase: Phase,
    route: Route,
    expires: u64,
}
impl Transfer {
    pub fn new(
        draft: Config,
        tx: u32,
        route: Route,
        max_write: usize,
        now: u64,
    ) -> Result<Self, Outcome> {
        // F4 + sequence + HMAC = 22 bytes, fragment header = 7 bytes.
        let chunk = match route {
            Route::Usb => 150,
            Route::Ble => max_write.saturating_sub(29).min(150),
        };
        if chunk < 12 {
            return Err(Outcome::Mtu);
        }
        if tx == 0 || draft.revision() == u32::MAX {
            return Err(Outcome::Invalid);
        }
        Ok(Self {
            tx,
            draft,
            chunk,
            phase: Phase::Send(0),
            route,
            expires: now + 8000,
        })
    }
    pub fn route(&self) -> Route {
        self.route
    }
    pub fn revision(&self) -> u32 {
        self.draft.revision()
    }
    pub fn committed(&self) -> bool {
        !matches!(self.phase, Phase::Send(_))
    }
    /// Caller waits for each GATT write response. A lost response never
    /// results in a retry of the commit or a continuation on the other link.
    pub fn next(&mut self, now: u64, can_send: bool) -> Result<Option<Action>, Outcome> {
        if now >= self.expires {
            return Err(Outcome::Unknown);
        }
        if !can_send {
            return Ok(None);
        }
        Ok(match self.phase {
            Phase::Send(offset) => {
                let mut body = vec![1];
                body.extend_from_slice(&self.tx.to_le_bytes());
                if offset < CONFIG_SIZE {
                    let end = (offset + self.chunk).min(CONFIG_SIZE);
                    body.extend_from_slice(&(offset as u16).to_le_bytes());
                    body.extend_from_slice(&self.draft.bytes()[offset..end]);
                    self.phase = Phase::Send(end);
                } else {
                    body[0] = 2;
                    self.phase = Phase::ReceiptAt(now + 60);
                    self.expires = self.expires.min(now + 2200);
                }
                Some(Action::Send(body))
            }
            Phase::ReceiptAt(at) if now >= at => {
                self.phase = Phase::WaitReceipt;
                Some(Action::Receipt)
            }
            Phase::Readback => {
                self.phase = Phase::WaitReadback;
                Some(Action::Readback)
            }
            _ => None,
        })
    }
    pub fn receipt(&mut self, route: Route, raw: &[u8], now: u64) -> Result<(), Outcome> {
        if route != self.route || self.phase != Phase::WaitReceipt {
            return Ok(());
        }
        if now >= self.expires || raw.len() != 9 {
            return Err(Outcome::Unknown);
        }
        if raw[..4] != self.tx.to_le_bytes() {
            self.phase = Phase::ReceiptAt(now + 60);
            return Ok(());
        }
        match raw[4] {
            1 if raw[5..] == (self.revision() + 1).to_le_bytes() => {
                self.phase = Phase::Readback;
                Ok(())
            }
            1 => Err(Outcome::Mismatch),
            2 => Err(Outcome::Invalid),
            3 => Err(Outcome::Conflict),
            4 => Err(Outcome::Busy),
            5 => Err(Outcome::Storage),
            _ => Err(Outcome::Unknown),
        }
    }
    pub fn readback(&self, route: Route, raw: &[u8], now: u64) -> Option<Outcome> {
        if route != self.route || self.phase != Phase::WaitReadback {
            return None;
        }
        if now >= self.expires {
            return Some(Outcome::Unknown);
        }
        let mut expected = *self.draft.bytes();
        expected[4..8].copy_from_slice(&(self.revision() + 1).to_le_bytes());
        Some(if raw == expected {
            Outcome::Saved
        } else {
            Outcome::Mismatch
        })
    }
}

/// Exchange one request over an already authenticated local stream.
/// The caller sets finite transport timeouts and verifies the owner UID.
pub fn exchange(
    stream: &mut (impl std::io::Read + std::io::Write),
    request: &Request,
) -> Result<String, Outcome> {
    use crate::observer::{snapshot, Lines};
    use std::{
        io::ErrorKind,
        time::{Duration, Instant},
    };
    let mut lines = Lines::default();
    let mut buf = [0; 4096];
    let mut sent = false;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(if sent { 10 } else { 2 }) {
        let n = match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::Interrupted | ErrorKind::TimedOut | ErrorKind::WouldBlock
                ) =>
            {
                continue
            }
            Err(_) => break,
        };
        let mut result = None;
        let mut current = None;
        if lines
            .feed(&buf[..n], |msg| {
                if sent {
                    if let Some(label) = msg["configResult"].as_str().filter(|v| {
                        matches!(
                            *v,
                            "saved"
                                | "ready"
                                | "conflict"
                                | "busy"
                                | "invalid"
                                | "storage"
                                | "mismatch"
                                | "unknown"
                                | "unavailable"
                                | "mtu"
                        )
                    }) {
                        result = Some(label.to_owned())
                    }
                } else if let Some(view) = snapshot(&msg) {
                    current = Some(view)
                }
            })
            .is_err()
        {
            break;
        }
        if let Some(label) = result {
            return Ok(label);
        }
        if let Some(state) = current {
            request.check(&state)?;
            stream
                .write_all(request.line().as_bytes())
                .map_err(|_| Outcome::Unknown)?;
            sent = true;
        }
    }
    Err(if sent {
        Outcome::Unknown
    } else {
        Outcome::Unavailable
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::sample;
    use base64::{engine::general_purpose::STANDARD, Engine};
    use serde_json::json;

    #[test]
    fn tray_mode_preserves_both_shortcuts_and_every_other_byte() {
        let mut raw = sample();
        raw[8..11].copy_from_slice(&[110, 0, 2]);
        raw[16..18].copy_from_slice(&[42, 0]);
        for target in [0, 1] {
            let mut state = json!({"phase":"online","binding":"local","verified":true,
                "generation":42,"voice":{"stage":"ready"},"voiceReady":true,
                "desk":{"configProtocol":PROTOCOL,"revision":26,"config":STANDARD.encode(raw),
                        "mode":raw[1],"sync":"ready","recording":0}});
            let make = |s: &Value| Request::voice_mode(s, 42, 26, target);
            let req = make(&state).unwrap();
            let parsed = Request::parse(req.line().trim()).unwrap();
            parsed.check(&state).unwrap();
            assert!(Request::voice_mode(&state, 42, 26, raw[1]).is_err());
            assert!(Request::voice_mode(&state, 42, 26, 2).is_err());
            assert!(Request::voice_mode(&state, 41, 26, target).is_err());
            assert!(Request::voice_mode(&state, 42, 25, target).is_err());
            for (key, value) in [
                ("recording", json!(1)),
                ("privateScreen", json!(true)),
                ("wifiBusy", json!(true)),
                ("sync", json!("saving")),
                ("mode", json!(target)),
            ] {
                let mut busy = state.clone();
                busy["desk"][key] = value;
                assert!(make(&busy).is_err(), "{key}");
            }
            for (key, value) in [
                ("verified", json!(false)),
                ("stale", json!(true)),
                ("voice", json!({"stage":"draining"})),
                ("update", json!({"stage":"write"})),
            ] {
                let mut busy = state.clone();
                busy[key] = value;
                assert!(make(&busy).is_err(), "{key}");
            }
            raw[1] = target;
            assert_eq!(parsed.draft().unwrap().bytes(), &raw);
            state["desk"]["config"] = STANDARD.encode(raw).into();
            assert_eq!(parsed.check(&state), Err(Outcome::Conflict));
        }
    }

    #[test]
    fn draft_must_own_the_exact_device_base_and_revision() {
        let mut raw = sample();
        let base = STANDARD.encode(raw);
        raw[2] = 2;
        let draft = STANDARD.encode(raw);
        let req = Request::save(42, &base, &draft).unwrap();
        let mut state = json!({"phase":"online","verified":true,"binding":"local","generation":42,"voice":{"stage":"idle"},
            "desk":{"configProtocol":PROTOCOL,"sync":"ready","recording":0,"config":base,"revision":26}});
        let line = req.line();
        assert!(line.len() <= MAX_LINE);
        assert_eq!(Request::parse(line.trim()).unwrap().check(&state), Ok(()));
        assert!(Request::parse(&(line.trim().to_owned() + ":extra")).is_err());
        assert!(Request::save(42, &base, &base).is_err());
        raw[16 + 2 * 28] = 12;
        assert!(Request::save(42, &base, &STANDARD.encode(raw)).is_err());
        state["generation"] = 43.into();
        assert_eq!(req.check(&state), Err(Outcome::Conflict));
        state["generation"] = 42.into();
        state["desk"]["config"] = draft.into();
        assert_eq!(req.check(&state), Err(Outcome::Conflict));
        state["desk"]["config"] = base.into();
        state["voice"]["stage"] = "draining".into();
        assert_eq!(req.check(&state), Err(Outcome::Busy));
        state["voice"]["stage"] = "idle".into();
        state["desk"]["configProtocol"] = Value::Null;
        assert_eq!(req.check(&state), Err(Outcome::Unavailable));
        state["desk"]["configProtocol"] = PROTOCOL.into();
        state["verified"] = false.into();
        assert_eq!(req.check(&state), Err(Outcome::Unavailable));
    }
    #[test]
    fn result_must_match_id_origin_counter_and_deadline() {
        let cfg = || Config::from_bytes(sample()).unwrap();
        assert!(matches!(
            Transfer::new(cfg(), 2, Route::Ble, 40, 0),
            Err(Outcome::Mtu)
        ));
        let mut tx = Transfer::new(cfg(), 3, Route::Usb, 0, 0).unwrap();
        for _ in 0..5 {
            assert!(matches!(tx.next(1, true), Ok(Some(Action::Send(_)))))
        }
        assert_eq!(tx.next(60, true), Ok(None));
        assert_eq!(tx.next(61, true), Ok(Some(Action::Receipt)));
        let good = [3, 0, 0, 0, 1, 27, 0, 0, 0];
        tx.receipt(Route::Ble, &good, 62).unwrap();
        assert_eq!(tx.next(64, true), Ok(None));
        tx.receipt(Route::Usb, &[0; 9], 65).unwrap();
        assert_eq!(tx.next(125, true), Ok(Some(Action::Receipt)));
        let mut wrong = good;
        wrong[5] = 28;
        assert_eq!(tx.receipt(Route::Usb, &wrong, 126), Err(Outcome::Mismatch));
        assert_eq!(tx.next(2201, true), Err(Outcome::Unknown));
    }
}
