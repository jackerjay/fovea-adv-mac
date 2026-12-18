//! Only the service owns credentials. A physical Fn+P, a live Mac command,
//! Enter on the device, and a full reciprocal proof are separate steps.
use crate::{
    ipc,
    runtime::{Fault, Result},
    telemetry::wall,
};
use fovea_adv_core::{
    pairing::{Request, PROTOCOL},
    session::Status,
};
use serde_json::{json, Value};
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
};
use zeroize::Zeroizing;
type Secret = Zeroizing<[u8; 32]>;
type Proposal = Zeroizing<[u8; 49]>;
fn optional(result: io::Result<Secret>) -> Result<Option<Secret>> {
    match result {
        Ok(key) => Ok(Some(key)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Fault::Identity),
    }
}
fn candidate(dir: &Path, id: &[u8; 16]) -> Result<Option<Secret>> {
    optional(ipc::read_secret(dir, id, "candidate"))
}
// Keep the new candidate across a lost connection immediately after Enter.
// Never send the existing device secret as an enrollment proposal.
fn stage(dir: &Path, id: &[u8; 16], key: &Secret) -> io::Result<()> {
    if !dir.try_exists()? {
        DirBuilder::new().mode(0o700).create(dir)?
    }
    ipc::directory(dir)?;
    let path = ipc::secret_path(dir, id, "candidate");
    let tmp = dir.join(format!(
        ".pair-{:016x}",
        getrandom::u64().map_err(|_| ErrorKind::Other)?
    ));
    let mut f = OpenOptions::new()
        .mode(0o600)
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let result = (|| {
        f.write_all(&key[..])?;
        f.sync_all()?;
        // Reject existing unsafe files before replacing a stale candidate.
        if let Err(e) = ipc::read_secret(dir, id, "candidate") {
            if e.kind() != ErrorKind::NotFound {
                return Err(e);
            }
        }
        fs::rename(&tmp, &path)?;
        File::open(dir)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
pub enum Action {
    Poll,
    Send(Proposal),
    Authenticate(Secret),
}
#[derive(Default)]
pub struct Enrollment {
    last: Option<Status>,
    opened_at: u64,
    ticket: u32,
    requested: bool,
    stopped: bool,
    sent: Option<String>,
    staged: Option<Secret>,
    promotion: Option<(Secret, Option<Secret>)>,
    pub snapshot: Option<Value>,
    pub due: u64,
}
impl Enrollment {
    pub fn request(&mut self, request: Request) {
        if request.ticket != self.ticket || self.stopped {
            return;
        }
        if request.cancel {
            self.stopped = true;
            self.requested = false;
        } else if self.sent.is_none() {
            self.requested = true;
        }
        self.due = 0;
    }
    pub fn observe(
        &mut self,
        dir: &Path,
        status: &Status,
        generation: u64,
        now: u64,
    ) -> Result<Action> {
        let id = &status.device;
        if self.last.as_ref().is_some_and(|last| last.device != *id) {
            return Err(Fault::Identity);
        }
        if status.ready() {
            return Err(Fault::Offline);
        }
        if status.waiting() && !status.window() {
            return Err(Fault::Incompatible);
        }
        let existing = optional(ipc::key(dir, id))?;
        let mut action = Action::Poll;
        if !status.window() {
            // Esc or time-out closes an uncommitted window without changing
            // the old credential. An uncertain disconnect retains the candidate.
            if let Some(k) = self.staged.take() {
                if !status.bound() || !status.matches(&k) {
                    discard_candidate(dir, id, &k)?;
                }
            }
            if status.bound() {
                if let Some(old) = existing.as_ref().filter(|k| status.matches(k)) {
                    return Ok(Action::Authenticate(old.clone()));
                }
                if let Some(new) = candidate(dir, id)?.filter(|k| status.matches(k)) {
                    self.promotion = Some((new.clone(), existing));
                    return Ok(Action::Authenticate(new));
                }
            }
            self.ticket = 0;
            self.sent = None;
            self.requested = false;
        } else if !self.last.as_ref().is_some_and(|s| s.same_window(status)) {
            self.ticket = getrandom::u32().map_err(|_| Fault::Offline)?.max(1);
            self.opened_at = now;
            self.sent = None;
            self.stopped = false;
            self.requested = false;
        }
        let elapsed = now.saturating_sub(self.opened_at);
        if status.window() && elapsed >= 60000 {
            self.stopped = true;
        }
        // Only a new STATUS read after the click can authorize the B write.
        if std::mem::take(&mut self.requested)
            && !self.stopped
            && status.window()
            && !status.waiting()
            && self.sent.is_none()
        {
            let mut key = Zeroizing::new([0; 32]);
            getrandom::fill(&mut *key).map_err(|_| Fault::Offline)?;
            let (tag, payload) = status.proposal(&key)?;
            stage(dir, id, &key).map_err(|_| Fault::Identity)?;
            self.sent = Some(tag);
            self.staged = Some(key);
            action = Action::Send(payload);
        }
        let ours = !self.stopped
            && status.waiting()
            && self.sent.as_ref().is_some_and(|t| *t == status.tag());
        let binding = if status.window() {
            if status.waiting() || self.stopped || self.sent.is_some() {
                "pending"
            } else {
                "window"
            }
        } else if !status.bound() {
            "unbound"
        } else if existing.is_some() {
            "other"
        } else {
            "noKey"
        };
        let mut voice = json!({"stage":"idle","enabled":false,"pairProtocol":PROTOCOL});
        if matches!(action, Action::Send(_)) {
            voice["stage"] = "starting".into();
        }
        if binding == "window" || ours {
            voice["pairTicket"] = self.ticket.into();
        }
        if ours {
            voice["stage"] = "pairing".into();
            voice["pairTag"] = json!(self.sent);
            voice["remaining"] = (60000 - elapsed).div_ceil(1000).into();
        }
        let mut model = json!({"phase":"online","verified":false,"generation":generation,"name":status.name(),
            "statusAt":wall(),"protocol":"DOT2","binding":binding,"voiceReady":false,"voice":voice});
        if status.bound() && !status.window() {
            model["tag"] = status.tag().into();
        }
        self.snapshot = Some(model);
        self.last = Some(status.clone());
        self.due = now
            + if binding == "window" || binding == "pending" {
                300
            } else {
                900
            };
        Ok(action)
    }
    // Called only after Challenge::complete has checked the full receipt.
    pub fn verified(&mut self, dir: &Path, id: &[u8; 16]) -> Result<()> {
        let Some((new, old)) = self.promotion.take() else {
            return Ok(());
        };
        if optional(ipc::key(dir, id))? != old || candidate(dir, id)?.as_ref() != Some(&new) {
            return Err(Fault::Identity);
        }
        let path = ipc::secret_path(dir, id, "key");
        let pending = ipc::secret_path(dir, id, "candidate");
        fs::rename(pending, path).map_err(|_| Fault::Identity)?;
        File::open(dir)
            .and_then(|d| d.sync_all())
            .map_err(|_| Fault::Identity)?;
        if ipc::key(dir, id).map_err(|_| Fault::Identity)? != new {
            return Err(Fault::Identity);
        }
        Ok(())
    }
}
fn discard_candidate(dir: &Path, id: &[u8; 16], expected: &Secret) -> Result<()> {
    if candidate(dir, id)?.as_ref() != Some(expected) {
        return Err(Fault::Identity);
    }
    fs::remove_file(ipc::secret_path(dir, id, "candidate")).map_err(|_| Fault::Identity)
}
