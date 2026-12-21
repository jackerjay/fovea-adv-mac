//! The device owns keyboard, layer and route state. Never infer them from a cable.
use base64::{engine::general_purpose::STANDARD, Engine};
use fovea_adv_core::{
    audio::{Player, Route},
    config::Config,
    session::Status,
};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};
const ROUTES: [&str; 4] = ["unknown", "offline", "BLE", "USB"];
pub fn wall() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

// Read the local offset for this exact instant, including daylight saving.
// A monotonic service tick is not a civil timestamp.
pub fn local_clock() -> Option<(u32, i32)> {
    let epoch = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let t = libc::time_t::try_from(epoch).ok()?;
    let mut local = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: localtime_r writes into our private buffer and returns null on failure.
    if unsafe { libc::localtime_r(&t, local.as_mut_ptr()) }.is_null() {
        return None;
    }
    let offset = unsafe { local.assume_init() }.tm_gmtoff;
    Some((epoch.try_into().ok()?, offset.try_into().ok()?))
}
pub struct Telemetry {
    seq: [Option<u16>; 2],
    pub data: Value,
    ble_only: bool,
    clock_valid: Option<bool>,
}
impl Telemetry {
    pub fn online(generation: u64, status: &Status) -> Self {
        Self {
            seq: [None, None],
            ble_only: false,
            clock_valid: None,
            data: json!({"generation":generation,"phase":"online","name":status.name(),"tag":status.tag(),"verified":true,"binding":"local","statusAt":wall(),"voiceReady":status.ready(),"protocol":"DOT2","desk":{"sync":"reading","wired":false,"configProtocol":fovea_adv_core::edit::PROTOCOL}}),
        }
    }
    pub fn needs_config(&self) -> bool {
        self.data["desk"]["revision"].is_u64() && self.data["desk"]["config"].is_null()
    }
    pub fn idle(&self) -> bool {
        self.data["desk"]["recording"] == 0
    }
    pub fn route(&self) -> Route {
        if self.data["desk"]["wired"] == true && !self.ble_only {
            Route::Usb
        } else {
            Route::Ble
        }
    }
    pub fn wired(&mut self, on: bool) {
        let d = &mut self.data["desk"];
        if !on && d["wired"] == true {
            d["routes"] = Value::Null;
            if d["keyboard"] == "USB" {
                d["keyboard"] = "unknown".into();
                self.data["keyboard"] = Value::Null
            }
        }
        self.data["desk"]["wired"] = on.into();
    }
    pub fn info(&mut self, raw: &[u8]) {
        if raw.len() == 16 && raw[..3] == [1, 16, 1] {
            let build = u32::from_le_bytes(raw[8..12].try_into().unwrap());
            if build > 0 {
                self.data["firmwareBuild"] = build.into();
                self.data["desk"]["clockLocal"] = (raw[13] & 0x10 != 0).into();
                self.data["desk"]["agentTasks"] = (raw[14] & 2 != 0).into();
                self.data["desk"]["clockUTC"] = (raw[14] & 1 != 0).into();
                if raw[14] & 1 != 0 {
                    self.data["desk"]["clockValid"] = self.clock_valid.into();
                }
                self.data["desk"]["drive"] = (raw[13] & 0x80 != 0).into();
                self.data["desk"]["wifiUpdate"] = (raw[13] & 0x40 != 0).into();
                self.data["desk"]["cardProtocol"] = if raw[13] & 0x20 != 0 {
                    fovea_adv_core::card::PROTOCOL.into()
                } else {
                    Value::Null
                };
                self.data["firmware"] = format!("{}.{}.{}", raw[4], raw[5], raw[6]).into();
            }
        }
    }
    pub fn battery(&mut self, level: u8, route: Route) {
        if level <= 100 && self.route() == route {
            self.data["battery"] = level.into();
            self.data["batteryAt"] = wall().into();
            self.data["batterySource"] = if route == Route::Usb { "usb" } else { "read" }.into();
        }
    }
    pub fn silent(&mut self, reason: &str) {
        self.data["voice"] = json!({"enabled":false,"stage":"idle","audio":reason});
    }
    pub fn voice(&mut self, player: &Player) {
        let s = &player.stats;
        self.data["voice"] = json!({"enabled":true,"stage":player.stage(),"audio":"ready","stats":{"rate":player.rate,"completed":s.completed,"failed":s.failed,"aborted":s.aborted,"lost":s.lost,"discarded":s.discarded}});
    }
    pub fn freshness(&mut self) {
        self.data["stale"] = self.data["batteryAt"]
            .as_f64()
            .is_none_or(|t| wall() - t > 45.)
            .into();
    }
    pub fn config(&mut self, raw: &[u8]) {
        let Some(cfg) = raw.try_into().ok().and_then(Config::from_bytes) else {
            return;
        };
        if self.data["desk"]["revision"] != cfg.revision() {
            return;
        }
        self.ble_only = raw[3] == 1;
        self.data["desk"]["config"] = STANDARD.encode(raw).into();
        self.data["desk"]["sync"] = "ready".into()
    }
    pub fn report(&mut self, id: u8, r: &[u8]) {
        if !matches!(id, 9 | 11) || r.len() != 16 || r[..2] != [1, 16] {
            return;
        }
        let seq = u16::from_le_bytes([r[2], r[3]]);
        let last = &mut self.seq[usize::from(id == 11)];
        if last.is_some_and(|s| seq.wrapping_sub(s) >= 32768) {
            return;
        }
        let d = &mut self.data["desk"];
        if id == 9 {
            if r[5] > 3 || r[6] > 3 || r[7] > 3 || r[8] > 1 || r[9] > 2 || r[10] > 12 {
                return;
            }
            let rev = u32::from_le_bytes(r[12..].try_into().unwrap());
            if rev == 0
                || d["revision"]
                    .as_u64()
                    .is_some_and(|old| old > u64::from(rev))
            {
                return;
            }
            if d["revision"] != rev {
                d["sync"] = "reading".into();
                d["config"] = Value::Null;
                d["revision"] = rev.into();
            }
            d["keyboard"] = ROUTES[r[5] as usize].into();
            for (name, n) in ["layer", "recording", "mode", "trigger", "pet"]
                .iter()
                .zip(&r[6..11])
            {
                d[*name] = (*n).into()
            }
            d["screen"] = (r[11] & 1 != 0).into();
            // An unset reserved bit on a legacy device says nothing about its clock.
            self.clock_valid = Some(r[11] & 128 != 0);
            if d["clockUTC"] == true {
                d["clockValid"] = self.clock_valid.into();
            }
            d["privateScreen"] = (r[11] & 32 != 0).into();
            d["wifiBusy"] = (r[11] & 64 != 0).into();
            d["english"] = (r[11] & 2 != 0).into();
            d["direct"] = (r[11] & 4 != 0).into();
            d["slot"] = match r[11] & 24 {
                8 => "app0".into(),
                16 => "app1".into(),
                _ => Value::Null,
            };
            self.data["keyboard"] = match r[5] {
                0 => Value::Null,
                1 => false.into(),
                _ => true.into(),
            };
        } else {
            if r[10..14].iter().any(|x| *x > 3) {
                return;
            }
            d["routeRevision"] = u32::from_le_bytes(r[4..8].try_into().unwrap()).into();
            d["bleMask"] = r[8].into();
            d["usbMask"] = r[9].into();
            d["routes"] = r[10..14]
                .iter()
                .map(|&i| Value::from(ROUTES[i as usize]))
                .collect();
            d["reason"] = r[14].into();
        }
        *last = Some(seq)
    }
}
