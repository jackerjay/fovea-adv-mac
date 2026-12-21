//! Compatibility contract for the single-owner service. The window never supplies
//! a wire command, filesystem path, socket address or script.
use crate::config::Config;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::io::{self, ErrorKind};

const LIMIT: usize = 65536;
#[derive(Default)]
pub struct Lines(Vec<u8>);

impl Lines {
    pub fn feed(&mut self, data: &[u8], mut accept: impl FnMut(Value)) -> io::Result<()> {
        for part in data.split_inclusive(|&c| c == b'\n') {
            if self.0.len() + part.len() > LIMIT {
                return Err(ErrorKind::InvalidData.into());
            }
            self.0.extend_from_slice(part);
            if part.ends_with(b"\n") {
                let msg = serde_json::from_slice(&self.0)?;
                self.0.clear();
                accept(msg);
            }
        }
        Ok(())
    }
}

fn select(src: &Value, fields: &str) -> Value {
    let mut dst = json!({});
    for key in fields.split_whitespace() {
        if let Some(v) = src.get(key).filter(|v| !v.is_array() && !v.is_object()) {
            dst[key] = v.clone()
        }
    }
    dst
}
fn valid_id(s: &str) -> bool {
    s.len() == 10 && s.starts_with("DOT-") && s.as_bytes()[4..].iter().all(u8::is_ascii_hexdigit)
}

// App.hpp routes hotkeys over the active keyboard, not the audio transport.
// Derive this from authenticated reports and the confirmed config only.
fn shortcut_route(d: &Value, cfg: &Config, bridge: bool) -> &'static str {
    let (trigger, shortcut) = cfg.microphone();
    if d["mode"] != cfg.mode()
        || d["trigger"] != trigger
        || !matches!(d["sync"].as_str(), Some("ready" | "saved"))
    {
        return "checking";
    }
    if !shortcut {
        return "audioOnly";
    }
    let key = &d["keyboard"];
    if key == "offline"
        || (key == "USB" && d["wired"] == false)
        || (bridge && d["routes"][1] == "offline")
    {
        return "unavailable";
    }
    if d["routes"][0] != *key || (bridge && !matches!(d["routes"][1].as_str(), Some("USB" | "BLE")))
    {
        return "checking";
    }
    match key.as_str() {
        Some("USB") if d["wired"] == true => "USB",
        Some("BLE") => "BLE",
        _ => "checking",
    }
}

pub fn snapshot(src: &Value) -> Option<Value> {
    let phase = src["phase"].as_str()?;
    let mut out = select(src, "phase generation");
    if let Some(service) = crate::lifecycle::Service::parse(&src["service"]) {
        out["service"] = service.snapshot();
    }
    if !matches!(
        phase,
        "online"
            | "searching"
            | "connecting"
            | "offline"
            | "stopped"
            | "denied"
            | "authorizing"
            | "poweredOff"
            | "select"
            | "unavailable"
            | "incompatible"
            | "changed"
    ) {
        return None;
    }
    out["choices"] = json!([]);
    if matches!(
        src["update"]["stage"].as_str(),
        Some("confirm" | "write" | "verify" | "restart" | "complete" | "error")
    ) {
        out["update"] = select(
            &src["update"],
            "stage bytes total percent reason version build",
        );
    }
    if src["history"].is_object() {
        // Never place transcript pages, search queries or audio on the observer bus.
        let h = &src["history"];
        out["history"] = select(h, "enabled count locale pending revision error");
        if h["protocol"] == "H1" {
            out["history"]["protocol"] = "H1".into();
            if let Some(card) = h["card"]
                .as_str()
                .filter(|s| crate::card::STATUSES.contains(s))
            {
                out["history"]["card"] = card.into();
            }
        }
        out["history"]["locales"] = json!(h["locales"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .take(32)
            .collect::<Vec<_>>());
    }
    let a = &src["agents"];
    if a.is_object() {
        out["agents"] = select(a, "installed error excerpts");
        if a["protocol"] == crate::agent::PROTOCOL {
            out["agents"]["protocol"] = crate::agent::PROTOCOL.into();
            if matches!(
                a["adapter"].as_str(),
                Some("native" | "legacy" | "off" | "invalid")
            ) && a["context"]
                .as_str()
                .is_some_and(|key| key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                out["agents"]["adapter"] = a["adapter"].clone();
                out["agents"]["context"] = a["context"].clone();
                if a["scope"]
                    .as_str()
                    .is_some_and(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    && a["revision"].is_u64()
                {
                    out["agents"]["scope"] = a["scope"].clone();
                    out["agents"]["revision"] = a["revision"].clone();
                }
            }
        }
        out["agents"]["feed"] = json!(a["feed"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| crate::agent::Event::from_message(e).is_some() && e["at"].is_number())
            .take(12)
            .map(|e| {
                let mut row = select(e, "source state at tool");
                if let Some(key) = e["task"]
                    .as_u64()
                    .filter(|k| (1..=u32::MAX as u64).contains(k))
                {
                    row["task"] = key.into();
                }
                row
            })
            .collect::<Vec<_>>());
    }
    if phase != "online" {
        return Some(out);
    }
    if !valid_id(src["name"].as_str()?)
        || !src["statusAt"].is_number()
        || !src["generation"].is_u64()
    {
        return None;
    }
    let base = select(
        src,
        "name statusAt batterySource binding tag protocol mtu subscribed keyboard voiceReady",
    );
    out.as_object_mut()?.extend(base.as_object()?.clone());
    if matches!(src["battery"].as_u64(), Some(0..=100)) && src["batteryAt"].is_number() {
        for k in ["battery", "batteryAt", "stale"] {
            out[k] = src[k].clone()
        }
    }
    out["voice"] = select(&src["voice"], "stage audio enabled error remaining");
    if src["voice"]["protocol"] == crate::bridge::PROTOCOL {
        out["voice"]["protocol"] = crate::bridge::PROTOCOL.into();
        out["voice"]["capacity"] = (src["voice"]["capacity"] == true).into();
    }
    out["voice"]["stats"] = select(
        &src["voice"]["stats"],
        "rate completed aborted failed lost discarded",
    );
    let verified = src["verified"] == true && src["binding"] == "local";
    out["verified"] = json!(verified);
    if !verified {
        let v = &src["voice"];
        if v["pairProtocol"] == crate::pairing::PROTOCOL
            && src["verified"] == false
            && src["voiceReady"] == false
            && matches!(
                src["binding"].as_str(),
                Some("unbound" | "noKey" | "other" | "pending" | "window")
            )
        {
            out["voice"]["pairProtocol"] = crate::pairing::PROTOCOL.into();
            if matches!(v["pairTicket"].as_u64(), Some(1..=4294967295)) {
                out["voice"]["pairTicket"] = v["pairTicket"].clone();
            }
            if v["stage"] == "pairing"
                && v["pairTag"].as_str().is_some_and(|tag| {
                    tag.len() == 8
                        && tag.starts_with("M-")
                        && tag.as_bytes()[2..].iter().all(u8::is_ascii_hexdigit)
                })
            {
                out["voice"]["pairTag"] = v["pairTag"].clone();
            }
        }
        return Some(out);
    }
    out["firmware"] = src["firmware"].as_str().into();
    out["firmwareBuild"] = src["firmwareBuild"].as_u64().into();
    let d = &src["desk"];
    if !d.is_object() {
        return Some(out);
    }
    let mut desk=select(d,"sync reason routeRevision bleMask usbMask screen english direct slot recording keyboard mode trigger revision wired");
    if let Some(health) = crate::usb_health::Health::parse(&d["usbHealth"]) {
        desk["usbHealth"] = json!(health);
    }
    if let Some(count) = d["emptyBleBatteryReads"].as_u64() {
        desk["emptyBleBatteryReads"] = count.into();
    }
    if matches!(d["layer"].as_u64(), Some(0..=3)) {
        desk["layer"] = d["layer"].clone()
    }
    if matches!(d["pet"].as_u64(), Some(0..=12)) {
        desk["pet"] = d["pet"].clone()
    }
    if let Some(routes) = d["routes"].as_array() {
        if routes.len() == 4
            && routes
                .iter()
                .all(|v| matches!(v.as_str(), Some("USB" | "BLE" | "offline" | "unknown")))
        {
            desk["routes"] = d["routes"].clone();
        }
    }
    for field in [
        "drive",
        "wifiUpdate",
        "privateScreen",
        "wifiBusy",
        "agentTasks",
    ] {
        if d[field] == true {
            desk[field] = true.into();
        }
    }
    if d["clockUTC"] == true {
        desk["clockUTC"] = true.into();
        if let Some(valid) = d["clockValid"].as_bool() {
            desk["clockValid"] = valid.into();
        }
    }
    if d["cardProtocol"] == crate::card::PROTOCOL {
        desk["cardProtocol"] = crate::card::PROTOCOL.into();
        desk["cardUsb"] = (d["cardUsb"] == true && d["wired"] == true).into();
    }
    if d["configProtocol"] == crate::edit::PROTOCOL {
        desk["configProtocol"] = crate::edit::PROTOCOL.into();
    }
    if d["wired"] == true
        && d["updateProtocol"] == crate::install::PROTOCOL
        && matches!(
            d["usbSession"].as_u64(),
            Some(1..=crate::install::MAX_SESSION)
        )
    {
        desk["updateProtocol"] = crate::install::PROTOCOL.into();
        desk["usbSession"] = d["usbSession"].clone();
    }
    if let Some(encoded) = d["config"].as_str() {
        if let Some(cfg) = Config::decode(encoded).filter(|cfg| d["revision"] == cfg.revision()) {
            desk["config"] = encoded.into();
            desk["shortcutRoute"] = shortcut_route(&desk, &cfg, out["voiceReady"] == true).into();
        } else {
            desk["sync"] = "error".into()
        }
    }
    out["desk"] = desk;
    Some(out)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Subscription {
    pub generation: u64,
    pub ticket: u32,
}
impl Subscription {
    pub fn request(s: &Value, generation: u64, ticket: u32) -> Option<Self> {
        (!crate::install::active(s)
            && s["phase"] == "online"
            && s["verified"] == true
            && s["binding"] == "local"
            && s["generation"] == generation
            && ticket != 0
            && s["desk"]["screen"] == true
            && s["desk"]["privateScreen"] != true
            && s["desk"]["recording"] == 0
            && !matches!(
                s["voice"]["stage"].as_str(),
                Some("speaking" | "draining" | "pausing" | "pairing")
            ))
        .then_some(Self { generation, ticket })
    }
    pub fn command(self) -> String {
        format!("screen:{}:{}\n", self.generation, self.ticket)
    }
    pub fn frame(self, msg: Value) -> Option<Value> {
        let screen = &msg["screen"];
        if msg["generation"] != self.generation
            || msg["ticket"] != self.ticket
            || !matches!(screen["page"].as_u64(), Some(0 | 3 | 4 | 7..=15))
            || !matches!(screen["route"].as_str(), Some("USB" | "BLE"))
        {
            return None;
        }
        let pixels = screen["pixels"].as_str()?;
        if pixels.len() != 43200 || STANDARD.decode(pixels).ok()?.len() != 240 * 135 {
            return None;
        }
        Some(
            json!({"generation":self.generation,"ticket":self.ticket,"screen":select(screen,"page route pixels")}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Value {
        json!({"generation":2,"phase":"online","name":"DOT-1234AF","statusAt":1.5,"verified":true,"binding":"local",
        "voice":{"stage":"ready"},"history":{"enabled":false,"rows":["private"]},
        "agents":{"feed":[{"source":1,"state":1,"at":1,"tool":"Shell","text":"private"},{"source":2,"state":5,"at":1,"tool":"Web"}]},
        "desk":{"recording":0,"wired":true,"screen":true,"layer":2,"revision":26,"config":STANDARD.encode(crate::config::sample())}})
    }
    #[test]
    fn bounded_stream() {
        let mut lines = Lines::default();
        let mut got = vec![];
        for part in "{\"v\":\"你好\"}\n{}\n".as_bytes().chunks(2) {
            lines.feed(part, |v| got.push(v)).unwrap()
        }
        assert_eq!(got, vec![json!({"v":"你好"}), json!({})]);
        assert!(lines.feed(&vec![b'x'; LIMIT + 1], |_| panic!()).is_err());
        assert!(Lines::default().feed(b"bad\n", |_| panic!()).is_err());
    }
    #[test]
    fn clock_readback_requires_capability_and_a_boolean() {
        let mut m = sample();
        m["desk"]["clockValid"] = false.into();
        assert!(snapshot(&m).unwrap()["desk"]["clockValid"].is_null());
        m["desk"]["clockUTC"] = true.into();
        for ready in [true, false] {
            m["desk"]["clockValid"] = ready.into();
            assert_eq!(snapshot(&m).unwrap()["desk"]["clockValid"], ready);
        }
        m["desk"]["clockValid"] = "unknown".into();
        assert!(snapshot(&m).unwrap()["desk"]["clockValid"].is_null());
    }
    #[test]
    fn identity_privacy_config_and_stale_revisions() {
        let mut m = sample();
        m["battery"] = json!(101);
        m["history"]["protocol"] = "H1".into();
        m["history"]["query"] = "private".into();
        let s = snapshot(&m).unwrap();
        assert_eq!(s["history"]["protocol"], "H1");
        assert!(s["desk"]["config"].is_string() && s["battery"].is_null());
        assert!(!s.to_string().contains("private"));
        assert_eq!(
            s["agents"]["feed"],
            json!([{"source":1,"state":1,"at":1,"tool":"Shell"}])
        );
        m["desk"]["revision"] = json!(27);
        assert!(snapshot(&m).unwrap()["desk"]["config"].is_null());
        m["binding"] = "other".into();
        assert!(snapshot(&m).unwrap()["desk"].is_null());
        m["phase"] = "offline".into();
        assert!(snapshot(&m).unwrap()["name"].is_null());
    }
    #[test]
    fn history_reports_only_known_card_states_even_without_a_window_or_device() {
        let mut m = sample();
        m["history"]["enabled"] = true.into();
        m["history"]["card"] = "saved".into();
        assert!(snapshot(&m).unwrap()["history"]["card"].is_null());
        m["history"]["protocol"] = "H1".into();
        m["history"]["card"] = "private".into();
        assert!(snapshot(&m).unwrap()["history"]["card"].is_null());
        for &card in crate::card::STATUSES {
            m["history"]["card"] = card.into();
            let s = snapshot(&m).unwrap();
            assert_eq!(s["history"]["card"], card);
            assert!(!s.to_string().contains("private"));
        }
        m["phase"] = "offline".into();
        m["history"]["card"] = "unsupported".into();
        let s = snapshot(&m).unwrap();
        assert_eq!(s["history"]["enabled"], true);
        assert_eq!(s["history"]["card"], "unsupported");
        assert!(s["desk"].is_null() && !s.to_string().contains("private"));
    }
    #[test]
    fn verified_shortcut_route_is_independent_of_voice_readiness() {
        let mut s = sample();
        s["voiceReady"] = true.into();
        let d = &mut s["desk"];
        d["trigger"] = 0.into();
        d["mode"] = 1.into();
        d["sync"] = "ready".into();
        d["keyboard"] = "USB".into();
        d["routes"] = json!(["USB", "BLE", "USB", "USB"]);
        let route = |s: &Value| snapshot(s).unwrap()["desk"]["shortcutRoute"].clone();
        assert_eq!(route(&s), "USB");
        s["desk"]["wired"] = false.into();
        assert_eq!(route(&s), "unavailable");
        s["desk"]["keyboard"] = "BLE".into();
        assert_eq!(route(&s), "checking");
        s["desk"]["routes"][0] = "BLE".into();
        assert_eq!(route(&s), "BLE");
        s["desk"]["routes"][1] = "offline".into();
        assert_eq!(route(&s), "unavailable");
        s["voiceReady"] = false.into();
        assert_eq!(route(&s), "BLE");
        s["desk"]["mode"] = 0.into();
        assert_eq!(route(&s), "checking");
        let mut cfg = crate::config::sample();
        cfg[1] = 0;
        s["desk"]["config"] = STANDARD.encode(cfg).into();
        s["desk"]["keyboard"] = "offline".into();
        assert_eq!(route(&s), "audioOnly");
        s["desk"]["trigger"] = 1.into();
        assert_eq!(route(&s), "checking");
        s["desk"]["shortcutRoute"] = "BLE".into();
        s["desk"]["revision"] = 27.into();
        assert!(route(&s).is_null());
        s["verified"] = false.into();
        assert!(route(&s).is_null());
    }
    #[test]
    fn lease_and_rgb332() {
        let mut s = snapshot(&sample()).unwrap();
        let lease = Subscription::request(&s, 2, 42).unwrap();
        assert_eq!(lease.command(), "screen:2:42\n");
        assert!(
            Subscription::request(&s, 3, 42).is_none() && Subscription::request(&s, 2, 0).is_none()
        );
        let mut frame = json!({"generation":2,"ticket":42,"screen":{"pixels":"A".repeat(43200),"route":"USB","page":10}});
        assert!(lease.frame(frame.clone()).is_some());
        for (field, bad) in [
            ("page", json!(1)),
            ("route", json!("other")),
            ("pixels", json!("? ".repeat(21600))),
        ] {
            let mut copy = frame.clone();
            copy["screen"][field] = bad;
            assert!(lease.frame(copy).is_none());
        }
        frame["ticket"] = 43.into();
        assert!(lease.frame(frame).is_none());
        s["voice"]["stage"] = "speaking".into();
        assert!(Subscription::request(&s, 2, 42).is_none());
    }
}
