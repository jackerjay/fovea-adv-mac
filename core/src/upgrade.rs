//! Normal USB update, kind 7 inside an authenticated session. No ROM operations.
//! Each reply consumes one request. Losing a link never resumes on another port.
use crate::{config::Config, firmware::Package};
use serde_json::{json, Value};

const BLOCK: usize = 192;
const RESPONSE_MS: u64 = 3000;
const CONFIRM_MS: u64 = 32000;
// Flash verification advances independently of polling. Slow receivers may
// need many polls. Only increasing byte counts renew the stall deadline.
const VERIFY_STALL_MS: u64 = 20_000;
const VERIFY_LIMIT_MS: u64 = 120_000;
const READBACK_MS: u64 = 45000;

/// Captured by the authenticated owner. usb is unique to a single connection.
/// The device identifier is never published to the web view.
#[derive(PartialEq, Eq, Clone)]
pub struct Target {
    device: [u8; 16],
    usb: u64,
    generation: u64,
    build: u32,
    version: String,
    slot: Option<u8>,
    config: String,
}
impl Target {
    pub fn capture(device: [u8; 16], usb: u64, s: &Value) -> Option<Self> {
        let d = &s["desk"];
        if usb == 0
            || s["phase"] != "online"
            || s["verified"] != true
            || s["binding"] != "local"
            || d["wired"] != true
            || d["direct"] != true
            || d["recording"] != 0
            || crate::install::on_device_update(s)
            || !matches!(d["sync"].as_str(), Some("ready" | "saved"))
            || matches!(
                s["voice"]["stage"].as_str(),
                Some("speaking" | "draining" | "pausing")
            )
        {
            return None;
        }
        let generation = s["generation"].as_u64()?;
        let version = s["firmware"].as_str()?.to_owned();
        let build = u32::try_from(s["firmwareBuild"].as_u64()?).ok()?;
        let config = d["config"].as_str()?;
        if generation == 0
            || build == 0
            || version.is_empty()
            || d["revision"] != Config::decode(config)?.revision()
        {
            return None;
        }
        let slot = match d["slot"].as_str() {
            Some("app0") => Some(0),
            Some("app1") => Some(1),
            None if d["slot"].is_null() && build == 2026121605 && version == "0.4.2" => None,
            _ => return None,
        };
        Some(Self {
            device,
            usb,
            generation,
            build,
            version,
            slot,
            config: config.into(),
        })
    }
    pub fn build(&self) -> u32 {
        self.build
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Target,
    Package,
    Cancelled,
    Busy,
    Write,
    Verify,
    Transport,
    Unconfirmed,
    Readback,
    Configuration,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Confirm,
    Write,
    Verify,
    Restart,
    Complete,
    Failed(Error),
}
enum Command {
    Header,
    Ask,
    Block(usize),
    Finish,
    Verify,
    Commit,
}

pub struct Transfer {
    before: Target,
    pkg: Package,
    stage: Stage,
    pending: Option<Command>,
    header_accepted: bool,
    offset: usize,
    last: u64,
    due: u64,
    verify_limit: u64,
    reply_until: u64,
    until: u64,
}
impl Transfer {
    /// The native review was tied to the approved target. Compare against the
    /// current owner again immediately before requesting physical confirmation.
    pub fn begin(
        approved: &Target,
        current: &Target,
        pkg: Package,
        now: u64,
    ) -> Result<Self, Error> {
        if approved != current {
            return Err(Error::Target);
        }
        if pkg.build() <= current.build {
            return Err(Error::Package);
        }
        Ok(Self {
            before: current.clone(),
            pkg,
            stage: Stage::Confirm,
            pending: None,
            header_accepted: false,
            offset: 0,
            last: now,
            due: now,
            verify_limit: 0,
            reply_until: 0,
            until: now.saturating_add(CONFIRM_MS),
        })
    }
    pub fn stage(&self) -> Stage {
        self.stage
    }
    pub fn stop_for_device_update(&mut self) {
        // A commit already sent may have taken effect. Preserve the readback
        // deadline and wait for a fresh, idle target instead of guessing.
        if matches!(self.stage, Stage::Confirm | Stage::Write | Stage::Verify) {
            let _ = self.fail::<()>(Error::Busy);
        }
    }
    pub fn progress(&self) -> Value {
        let (label, reason) = match self.stage {
            Stage::Confirm => ("confirm", None),
            Stage::Write => ("write", None),
            Stage::Verify => ("verify", None),
            Stage::Restart => ("restart", None),
            Stage::Complete => ("complete", None),
            Stage::Failed(e) => (
                "error",
                Some(match e {
                    Error::Target | Error::Transport => "usb",
                    Error::Unconfirmed => "unconfirmed",
                    Error::Cancelled => "cancel",
                    Error::Busy => "busy",
                    Error::Package => "package",
                    Error::Write => "write",
                    Error::Verify => "verify",
                    Error::Readback => "readback",
                    Error::Configuration => "configuration",
                }),
            ),
        };
        let percent = matches!(self.stage, Stage::Write | Stage::Verify)
            .then(|| self.offset * 100 / self.pkg.image().len());
        json!({"stage":label,"percent":percent,"bytes":percent.map(|_|self.offset),
            "total":self.pkg.image().len(),"reason":reason,"version":self.pkg.version(),"build":self.pkg.build()})
    }
    fn fail<T>(&mut self, e: Error) -> Result<T, Error> {
        self.stage = Stage::Failed(e);
        self.pending = None;
        Err(e)
    }
    fn check(&mut self, now: u64) -> Result<(), Error> {
        if let Stage::Failed(e) = self.stage {
            return Err(e);
        }
        if self.stage == Stage::Complete {
            return Ok(());
        }
        if now < self.last || now >= self.until {
            return self.fail(match self.stage {
                Stage::Confirm => Error::Cancelled,
                Stage::Restart => Error::Unconfirmed,
                _ => Error::Transport,
            });
        }
        self.last = now;
        if self.pending.is_some() && self.stage != Stage::Restart && now >= self.reply_until {
            return self.fail(Error::Transport);
        }
        Ok(())
    }
    pub fn next(&mut self, current: Option<&Target>, now: u64) -> Result<Option<Vec<u8>>, Error> {
        self.check(now)?;
        if matches!(self.stage, Stage::Restart | Stage::Complete) {
            return Ok(None);
        }
        if current != Some(&self.before) {
            return self.fail(Error::Target);
        }
        if self.pending.is_some() || now < self.due {
            return Ok(None);
        }
        let image = self.pkg.image();
        let (command, payload) = match self.stage {
            Stage::Confirm if !self.header_accepted => {
                (Command::Header, [&[1][..], self.pkg.header()].concat())
            }
            Stage::Confirm => (Command::Ask, vec![2]),
            Stage::Write if self.offset < image.len() => {
                let end = (self.offset + BLOCK).min(image.len());
                let mut block = vec![3];
                block.extend_from_slice(&(self.offset as u32).to_le_bytes());
                block.extend_from_slice(&image[self.offset..end]);
                (Command::Block(end), block)
            }
            Stage::Write => (Command::Finish, vec![4]),
            Stage::Verify if self.offset < image.len() => (Command::Verify, vec![2]),
            Stage::Verify => {
                // The commit may succeed even if this write loses its receipt.
                // Move to readback before delivering it. Never repeat it.
                self.stage = Stage::Restart;
                self.until = now.saturating_add(READBACK_MS);
                (Command::Commit, vec![5])
            }
            _ => unreachable!(),
        };
        self.pending = Some(command);
        self.reply_until = now.saturating_add(RESPONSE_MS);
        Ok(Some(payload))
    }
    pub fn reply(&mut self, usb: u64, raw: &[u8], now: u64) -> Result<(), Error> {
        self.check(now)?;
        if self.stage == Stage::Complete {
            return Ok(());
        }
        if self.before.usb != usb || raw.len() != 6 || self.pending.is_none() {
            if self.stage == Stage::Restart {
                return Ok(());
            }
            return self.fail(Error::Transport);
        }
        let command = self.pending.take().unwrap();
        let stage = raw[0];
        let offset = u32::from_le_bytes(raw[2..6].try_into().unwrap()) as usize;
        if stage == 5 {
            return self.fail(match raw[1] {
                2 => Error::Cancelled,
                3 => Error::Write,
                4 => Error::Verify,
                5 => Error::Busy,
                6 => Error::Package,
                _ => Error::Transport,
            });
        }
        if raw[1] != 0 || offset > self.pkg.image().len() {
            if self.stage == Stage::Restart {
                return Ok(());
            }
            return self.fail(Error::Transport);
        }
        match (command, stage, offset) {
            (Command::Header | Command::Ask, 1, 0) => {
                self.header_accepted = true;
                self.due = now.saturating_add(120)
            }
            (Command::Ask, 2, 0) => {
                self.stage = Stage::Write;
                self.until = u64::MAX;
            }
            (Command::Block(end), 2, n) if n == end => self.offset = n,
            (Command::Finish, 3, 0) => {
                self.stage = Stage::Verify;
                self.verify_limit = now.saturating_add(VERIFY_LIMIT_MS);
                self.until = now.saturating_add(VERIFY_STALL_MS);
                self.offset = 0;
                self.due = now.saturating_add(50);
            }
            (Command::Verify, 3, n) if n >= self.offset => {
                if n > self.offset {
                    self.until = now.saturating_add(VERIFY_STALL_MS).min(self.verify_limit);
                }
                self.offset = n;
                self.due = if n < self.pkg.image().len() {
                    now.saturating_add(50)
                } else {
                    now
                };
            }
            (Command::Commit, _, _) => (), // Only a fresh device report settles success.
            _ => return self.fail(Error::Transport),
        }
        Ok(())
    }
    pub fn readback(&mut self, target: &Target, now: u64) -> Result<bool, Error> {
        self.check(now)?;
        if self.stage == Stage::Complete {
            return Ok(true);
        }
        if self.stage != Stage::Restart
            || target.generation == self.before.generation
            || target.device != self.before.device
            || target.usb == self.before.usb
        {
            return Ok(false);
        }
        if target.build != self.pkg.build()
            || target.version != self.pkg.version()
            || target.slot.is_none()
            || target.slot == self.before.slot
        {
            return self.fail(Error::Readback);
        }
        if target.config != self.before.config {
            return self.fail(Error::Configuration);
        }
        self.stage = Stage::Complete;
        self.pending = None;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::firmware::fixtures::Example;
    use base64::{engine::general_purpose::STANDARD, Engine};
    fn state() -> Value {
        json!({"phase":"online","verified":true,"binding":"local","generation":2,"firmware":"0.4.3","firmwareBuild":2026121606,"voice":{"stage":"ready"},"desk":{"wired":true,"direct":true,"recording":0,"sync":"ready","slot":"app1","config":STANDARD.encode(crate::config::sample()),"revision":26}})
    }
    fn before() -> Target {
        Target::capture([7; 16], 3, &state()).unwrap()
    }
    fn after(t: &Target) -> Target {
        Target {
            version: "0.9.8".into(),
            build: t.build + 1,
            generation: t.generation + 1,
            slot: Some(0),
            usb: 5,
            ..t.clone()
        }
    }
    fn start(t: &Target) -> Transfer {
        Transfer::begin(t, t, Example::new(t.build + 1, 385).package(), 0).unwrap()
    }
    fn reply(stage: u8, n: u32) -> Vec<u8> {
        [&[stage, 0][..], &n.to_le_bytes()].concat()
    }
    fn confirmed(t: &Target) -> Transfer {
        let mut x = start(t);
        assert_eq!(x.next(Some(t), 0).unwrap().unwrap().len(), 129);
        assert_eq!(x.next(Some(t), 1), Ok(None));
        x.reply(3, &reply(1, 0), 10).unwrap();
        assert_eq!(x.next(Some(t), 129), Ok(None));
        assert_eq!(x.next(Some(t), 130), Ok(Some(vec![2])));
        x.reply(3, &reply(1, 0), 131).unwrap();
        assert_eq!(x.next(Some(t), 251), Ok(Some(vec![2])));
        x.reply(3, &reply(2, 0), 252).unwrap();
        x
    }
    fn finish(t: &Target) -> Transfer {
        let mut x = confirmed(t);
        let mut offset = 0;
        for end in [192, 384, 385] {
            let b = x.next(Some(t), 300).unwrap().unwrap();
            assert_eq!(b[0], 3);
            assert_eq!(b[1..5], u32::to_le_bytes(offset));
            assert_eq!(b.len(), 5 + (end - offset) as usize);
            x.reply(3, &reply(2, end), 300).unwrap();
            offset = end;
        }
        assert_eq!(x.progress()["percent"], 100);
        assert_eq!(x.next(Some(t), 301), Ok(Some(vec![4])));
        x.reply(3, &reply(3, 0), 302).unwrap();
        assert_eq!(x.next(Some(t), 351), Ok(None));
        assert_eq!(x.next(Some(t), 352), Ok(Some(vec![2])));
        x.reply(3, &reply(3, 100), 353).unwrap();
        x
    }
    fn restart(t: &Target) -> Transfer {
        let mut x = finish(t);
        assert_eq!(x.next(Some(t), 403), Ok(Some(vec![2])));
        x.reply(3, &reply(3, 385), 404).unwrap();
        assert_eq!(x.next(Some(t), 405), Ok(Some(vec![5])));
        assert_eq!(x.stage(), Stage::Restart);
        x
    }
    #[test]
    fn usb_identity_idle_config_and_slot_required() {
        for (key, v) in [
            ("direct", json!(false)),
            ("wired", json!(false)),
            ("sync", json!("saving")),
            ("recording", json!(1)),
            ("privateScreen", json!(true)),
            ("wifiBusy", json!(true)),
            ("slot", Value::Null),
            ("revision", json!(42)),
        ] {
            let mut s = state();
            s["desk"][key] = v;
            assert!(Target::capture([7; 16], 3, &s).is_none());
        }
        let mut s = state();
        s["voice"]["stage"] = "draining".into();
        assert!(Target::capture([7; 16], 3, &s).is_none());
        let mut s = state();
        s["firmware"] = "0.4.2".into();
        s["firmwareBuild"] = 2026121605u32.into();
        s["desk"]["slot"] = Value::Null;
        assert!(Target::capture([7; 16], 3, &s).is_some());
        let t = before();
        assert!(
            Transfer::begin(&t, &after(&t), Example::new(t.build + 1, 385).package(), 1).is_err()
        );
        assert!(Transfer::begin(&t, &t, Example::new(t.build, 385).package(), 1).is_err());
    }
    #[test]
    fn device_update_revokes_an_uncommitted_transfer_but_not_boot_readback() {
        let t = before();
        for mut tx in [start(&t), confirmed(&t), finish(&t)] {
            tx.stop_for_device_update();
            assert_eq!(tx.next(Some(&t), 406), Err(Error::Busy));
            assert_eq!(tx.progress()["reason"], "busy");
        }
        let mut tx = restart(&t);
        tx.stop_for_device_update();
        assert_eq!(tx.next(None, 406), Ok(None));
        assert_eq!(tx.stage(), Stage::Restart);
        assert_eq!(tx.readback(&after(&t), 407), Ok(true));
    }
    #[test]
    fn confirmation_timeouts_and_rejection_stop_writes() {
        let t = before();
        let mut x = start(&t);
        x.next(Some(&t), 0).unwrap();
        assert_eq!(x.reply(3, &reply(2, 0), 1), Err(Error::Transport));
        assert_eq!(x.next(Some(&t), 5), Err(Error::Transport));
        for (reason, err) in [
            (2, Error::Cancelled),
            (3, Error::Write),
            (4, Error::Verify),
            (5, Error::Busy),
            (6, Error::Package),
        ] {
            let mut x = start(&t);
            x.next(Some(&t), 0).unwrap();
            assert_eq!(x.reply(3, &[5, reason, 0, 0, 0, 0], 50), Err(err));
            assert_eq!(x.next(Some(&t), 100), Err(err));
        }
        let mut x = start(&t);
        x.next(Some(&t), 0).unwrap();
        assert_eq!(x.next(Some(&t), 3000), Err(Error::Transport));
        let mut x = start(&t);
        assert_eq!(x.next(Some(&t), 32000), Err(Error::Cancelled));
    }
    #[test]
    fn offsets_timeout_or_unplug_never_replay() {
        let t = before();
        for (port, n) in [(3, 191), (3, 193), (4, 192)] {
            let mut x = confirmed(&t);
            x.next(Some(&t), 300).unwrap();
            assert_eq!(x.reply(port, &reply(2, n), 301), Err(Error::Transport));
            assert_eq!(x.next(Some(&t), 302), Err(Error::Transport));
        }
        let mut x = confirmed(&t);
        assert_eq!(x.next(None, 303), Err(Error::Target));
        assert_eq!(x.next(Some(&t), 304), Err(Error::Target));
        let mut x = finish(&t);
        x.next(Some(&t), 403).unwrap();
        assert_eq!(x.reply(3, &reply(3, 99), 404), Err(Error::Transport));
        let mut stalled = finish(&t);
        assert_eq!(stalled.next(Some(&t), 15000), Ok(Some(vec![2])));
        stalled.reply(t.usb, &reply(3, 100), 15001).unwrap();
        assert_eq!(stalled.next(Some(&t), 20353), Err(Error::Transport));
        let mut trickle = finish(&t);
        for n in 1..=12 {
            let ms = 10_000 * n as u64;
            assert_eq!(trickle.next(Some(&t), ms), Ok(Some(vec![2])));
            trickle.reply(t.usb, &reply(3, 100 + n), ms + 1).unwrap();
        }
        assert_eq!(trickle.next(Some(&t), 120302), Err(Error::Transport));
    }
    #[test]
    fn commit_is_once_and_only_exact_fresh_readback_confirms() {
        let t = before();
        let new = after(&t);
        for lost in [false, true] {
            let mut x = restart(&t);
            if !lost {
                x.reply(3, &reply(4, 0), 406).unwrap()
            }
            assert_eq!(x.next(None, 5000), Ok(None));
            assert_eq!(x.readback(&t, 5001), Ok(false));
            let mut other = new.clone();
            other.device = [1; 16];
            assert_eq!(x.readback(&other, 5002), Ok(false));
            assert_eq!(x.readback(&new, 5003), Ok(true));
            assert_eq!(x.next(Some(&new), 5004), Ok(None));
            assert_eq!(x.stage(), Stage::Complete)
        }
        let mut old = new.clone();
        old.slot = t.slot;
        assert_eq!(restart(&t).readback(&old, 5000), Err(Error::Readback));
        old = new.clone();
        old.build = t.build;
        assert_eq!(restart(&t).readback(&old, 5000), Err(Error::Readback));
        old = new;
        old.config.clear();
        assert_eq!(restart(&t).readback(&old, 5000), Err(Error::Configuration));
        assert_eq!(restart(&t).next(None, 45405), Err(Error::Unconfirmed));
    }

    // Integration checkout only. The peer executes Upgrade.hpp against RAM,
    // simulates pressing Enter and checks every byte read back before reboot.
    #[cfg(feature = "firmware-tests")]
    #[test]
    fn cpp_apply_large_image_then_observe_reboot() {
        use std::{
            io::{Read, Write},
            process::{Command, Stdio},
        };
        let peer = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.build/host-upgrade");
        let out = Command::new(&peer).arg("build").output().unwrap();
        let build = std::str::from_utf8(&out.stdout)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let t = Target { build, ..before() };
        for length in [1_216_080, crate::firmware::MAX_IMAGE] {
            let ex = Example::new(t.build + 1, length);
            let mut update = Transfer::begin(&t, &t, ex.package(), 0).unwrap();
            let mut child = Command::new(&peer)
                .arg("peer")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut input = child.stdin.take().unwrap();
            let mut output = child.stdout.take().unwrap();
            let mut blocks = 0;
            let mut sent = 0;
            let mut checks = 0;
            let mut reply = [0u8; 6];
            let mut now = 0;
            while update.stage() != Stage::Restart {
                now += match update.stage() {
                    Stage::Confirm => 120,
                    Stage::Verify => 50,
                    _ => 4,
                };
                assert!(now < 190_000);
                if let Some(msg) = update.next(Some(&t), now).unwrap() {
                    if msg[0] == 3 {
                        blocks += 1;
                        assert_eq!(msg[1..5], (sent as u32).to_le_bytes());
                        sent += msg.len() - 5
                    }
                    if msg[0] == 2 && update.stage() == Stage::Verify {
                        checks += 1;
                    }
                    input.write_all(&[msg.len() as u8]).unwrap();
                    input.write_all(&msg).unwrap();
                    output.read_exact(&mut reply).unwrap();
                    let stage = update.stage();
                    if let Err(e) = update.reply(t.usb, &reply, now + 1) {
                        panic!("stage={stage:?} time={now} sent={sent} checks={checks} reply={reply:?} {e:?}")
                    }
                }
            }
            assert_eq!(blocks, length.div_ceil(192));
            assert_eq!(sent, length);
            assert_eq!(checks, length.div_ceil(4096));
            drop(input);
            assert!(child.wait().unwrap().success());
            assert_eq!(update.readback(&after(&t), now + 2000), Ok(true));
            assert_eq!(update.stage(), Stage::Complete);
        }
    }
}
