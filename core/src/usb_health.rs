//! Session-scoped CDC diagnostics shared by the owner, observer and monitor.
//! Do not copy device identifiers, payloads, paths or arbitrary error messages.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Loss {
    ReadError,
    WriteError,
    ShortWrite,
    RequestError,
    ReplyTimeout,
    LeaseExpired,
    Heartbeat,
    NewChallenge,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub drops: u32,
    pub late_reads: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<Loss>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ack_age_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poll_gap_ms: Option<u32>,
}
impl Health {
    pub fn parse(value: &Value) -> Option<Self> {
        let h = Self::deserialize(value).ok()?;
        if h.drops == 0 && (h.reason.is_some() || h.ack_age_ms.is_some() || h.poll_gap_ms.is_some())
        {
            return None;
        }
        Some(h)
    }
    pub fn recovered(&mut self) {
        self.late_reads = self.late_reads.saturating_add(1);
    }
    pub fn lost(&mut self, reason: Loss, age: u64, gap: u64) {
        self.drops = self.drops.saturating_add(1);
        self.reason = Some(reason);
        self.ack_age_ms = age.try_into().ok();
        self.poll_gap_ms = gap.try_into().ok();
    }
}

// A trace covers exactly one verified BLE session. Keep local statistics
// even when the CDC path disappears and comes back between two snapshots.
pub struct Monitor {
    generation: u64,
    build: u64,
    name: String,
    wired: bool,
    keyboard: bool,
    voice: bool,
    first: Health,
    last: Health,
    started: u64,
    previous: u64,
    status_at: f64,
    status_changed: u64,
    samples: u64,
    max_gap: u64,
    outages: u64,
    fallbacks: u64,
    voice_changes: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum MonitorError {
    Unverified,
    NoUsb,
    Changed,
    Stalled,
    MissingHealth,
}

impl Monitor {
    // Accept only a sanitized observer snapshot. Never store its config or events.
    pub fn start(s: &Value, now: u64) -> Result<Self, MonitorError> {
        use MonitorError::*;
        let d = &s["desk"];
        if s["verified"] != true || s["phase"] != "online" || s["binding"] != "local" {
            return Err(Unverified);
        }
        if d["wired"] != true || d["keyboard"] != "USB" {
            return Err(NoUsb);
        }
        let first = Health::parse(&d["usbHealth"]).ok_or(MissingHealth)?;
        Ok(Self {
            generation: s["generation"].as_u64().ok_or(Unverified)?,
            name: s["name"].as_str().ok_or(Unverified)?.into(),
            build: s["firmwareBuild"]
                .as_u64()
                .filter(|v| *v != 0)
                .ok_or(Unverified)?,
            voice: s["voiceReady"].as_bool().ok_or(Unverified)?,
            status_at: s["statusAt"].as_f64().ok_or(Unverified)?,
            status_changed: now,
            wired: true,
            keyboard: true,
            first,
            last: first,
            started: now,
            previous: now,
            samples: 1,
            max_gap: 0,
            outages: 0,
            fallbacks: 0,
            voice_changes: 0,
        })
    }
    pub fn observe(&mut self, s: &Value, now: u64) -> Result<(), MonitorError> {
        use MonitorError::*;
        if s["verified"] != true || s["phase"] != "online" || s["binding"] != "local" {
            return Err(Unverified);
        }
        if s["generation"] != self.generation
            || s["firmwareBuild"] != self.build
            || s["name"] != self.name
        {
            return Err(Changed);
        }
        let d = &s["desk"];
        let h = Health::parse(&d["usbHealth"]).ok_or(MissingHealth)?;
        if h.drops < self.last.drops || h.late_reads < self.last.late_reads {
            return Err(Changed);
        }
        let gap = now.checked_sub(self.previous).ok_or(Stalled)?;
        // The legacy observer verifies STATUS every five seconds, Rust every 900 ms.
        if gap > 8000 || now - self.status_changed > 12000 {
            return Err(Stalled);
        }
        let status = s["statusAt"].as_f64().ok_or(Unverified)?;
        if status != self.status_at {
            self.status_at = status;
            self.status_changed = now;
        }
        let wired = d["wired"].as_bool().ok_or(Unverified)?;
        let keyboard = d["keyboard"] == "USB";
        let voice = s["voiceReady"].as_bool().ok_or(Unverified)?;
        self.max_gap = self.max_gap.max(gap);
        self.previous = now;
        self.samples += 1;
        self.outages += u64::from(self.wired && !wired);
        self.fallbacks += u64::from(self.keyboard && !keyboard);
        self.voice_changes += u64::from(voice != self.voice);
        self.wired = wired;
        self.keyboard = keyboard;
        self.voice = voice;
        self.last = h;
        Ok(())
    }
    pub fn elapsed(&self) -> u64 {
        self.previous - self.started
    }
    pub fn report(&self) -> Value {
        let drops = self.last.drops - self.first.drops;
        let stable = self.samples > 1
            && self.outages == 0
            && self.fallbacks == 0
            && self.voice_changes == 0
            && drops == 0;
        let mut report = json!({"stable":stable,"firmwareBuild":self.build,"samples":self.samples,
            "durationMs":self.elapsed(),"maxGapMs":self.max_gap,"wiredOutages":self.outages,
            "keyboardFallbacks":self.fallbacks,"voiceChanges":self.voice_changes,
            "voiceReady":self.voice,"drops":drops,"lateReads":self.last.late_reads-self.first.late_reads});
        if drops > 0 {
            report["lastReason"] = json!(self.last.reason);
            report["ackAgeMs"] = json!(self.last.ack_age_ms);
            report["pollGapMs"] = json!(self.last.poll_gap_ms);
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observer::snapshot;

    fn sample() -> Value {
        json!({"phase":"online","verified":true,"binding":"local","generation":1,"name":"DOT-ABCDEF",
               "statusAt":15.0,"voiceReady":true,"firmwareBuild":2026121606,
               "desk":{"keyboard":"USB","wired":true,"usbHealth":{"drops":2,"lateReads":3,
               "reason":"shortWrite","ackAgeMs":100,"pollGapMs":2,"private":"payload"}}})
    }

    #[test]
    fn sanitized_counters_require_a_verified_connection() {
        let mut s = sample();
        let clean = |s: &Value| snapshot(s).unwrap()["desk"]["usbHealth"].clone();
        assert_eq!(clean(&s)["drops"], 2);
        assert!(clean(&s)["private"].is_null());
        assert_eq!(clean(&snapshot(&s).unwrap()), clean(&s));
        for value in [json!(-1), json!(4294967296u64), json!("3"), json!(0)] {
            s["desk"]["usbHealth"]["drops"] = value;
            assert!(clean(&s).is_null());
        }
        s = sample();
        s["desk"]["usbHealth"]["reason"] = "device diagnostic text".into();
        assert!(clean(&s).is_null());
        s = sample();
        s["verified"] = false.into();
        assert!(clean(&s).is_null());
    }

    #[test]
    fn transient_and_between_snapshot_loss_are_both_visible() {
        let mut s = sample();
        let mut p = Monitor::start(&s, 0).unwrap();
        s["desk"]["usbHealth"]["lateReads"] = 4.into();
        p.observe(&s, 300).unwrap();
        assert_eq!(p.report()["stable"], true);
        assert_eq!(p.report()["lateReads"], 1);
        assert!(p.report()["lastReason"].is_null());
        s["desk"]["usbHealth"]["drops"] = 3.into();
        p.observe(&s, 600).unwrap();
        assert_eq!(p.report()["stable"], false);
        assert_eq!(p.report()["drops"], 1);
        assert_eq!(p.report()["wiredOutages"], 0);
        s["desk"]["keyboard"] = "BLE".into();
        s["desk"]["wired"] = false.into();
        s["voiceReady"] = false.into();
        p.observe(&s, 900).unwrap();
        p.observe(&s, 920).unwrap();
        s["desk"]["keyboard"] = "USB".into();
        s["desk"]["wired"] = true.into();
        s["voiceReady"] = true.into();
        p.observe(&s, 999).unwrap();
        let report = p.report();
        assert_eq!(report["wiredOutages"], 1);
        assert_eq!(report["keyboardFallbacks"], 1);
        assert_eq!(report["voiceChanges"], 2);
        assert_eq!(report["lastReason"], "shortWrite");
        assert!(!report.to_string().contains("DOT-"));
    }
    #[test]
    fn monitor_refuses_lost_or_stale_evidence() {
        use MonitorError::*;
        let mut p = Monitor::start(&sample(), 0).unwrap();
        for (pointer, value, err) in [
            ("/generation", json!(2), Changed),
            ("/name", json!("DOT-123456"), Changed),
            ("/firmwareBuild", json!(33), Changed),
            ("/verified", json!(false), Unverified),
            ("/desk/usbHealth", Value::Null, MissingHealth),
            ("/desk/usbHealth/drops", json!(1), Changed),
            ("/desk/usbHealth/lateReads", json!(0), Changed),
        ] {
            let mut s = sample();
            *s.pointer_mut(pointer).unwrap() = value;
            assert_eq!(p.observe(&s, 1), Err(err));
        }
        assert_eq!(p.observe(&sample(), 8001), Err(Stalled));
        p.observe(&sample(), 7000).unwrap();
        assert_eq!(p.observe(&sample(), 12001), Err(Stalled));
        let mut s = sample();
        s["desk"]["wired"] = false.into();
        assert_eq!(Monitor::start(&s, 0).err(), Some(NoUsb));
    }
}
