//! Foreground-only ROM jobs. The UI may propose a catalog action for this
//! inspection. Only the native alert can authorize it on the held descriptor.
use crate::downloader::Device;
use fovea_adv_recovery::{
    hex, inspect, Action, Identity, Images, Inspection, Journal, Mode, Pending, Result,
};
use serde_json::{json, Value};
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{Read, Write},
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
        Arc, LazyLock, Mutex,
    },
    time::Instant,
};
use tauri::{AppHandle, WebviewWindow};

extern "C" {
    fn fovea_recovery_prompt(bytes: *const u8, n: usize, english: i32, seconds: f64) -> i32;
    fn fovea_recovery_finished();
}

pub fn resources() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if exe.parent()?.file_name()? != "MacOS" {
        return None;
    }
    let dir = exe.parent()?.parent()?.join("Resources/recovery");
    (dir.is_dir() && !dir.is_symlink()).then_some(dir)
}
pub fn verify() -> bool {
    resources().is_some_and(|p| Images::load(&p).is_ok())
}

struct Lease {
    dir: PathBuf,
    _lock: File,
}
fn private(f: &File) -> Result<()> {
    let m = f.metadata().map_err(|_| "journal")?;
    if !m.is_file()
        || m.nlink() != 1
        || m.uid() != unsafe { libc::geteuid() }
        || m.mode() & 0o777 != 0o600
    {
        return Err("journal");
    }
    Ok(())
}
fn options() -> OpenOptions {
    let mut o = OpenOptions::new();
    o.read(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    o
}
impl Lease {
    fn acquire(dir: PathBuf) -> Result<Self> {
        if !dir.try_exists().map_err(|_| "journal")? {
            DirBuilder::new()
                .mode(0o700)
                .create(&dir)
                .map_err(|_| "journal")?;
        }
        let meta = dir.symlink_metadata().map_err(|_| "journal")?;
        if !meta.is_dir()
            || meta.mode() & 0o777 != 0o700
            || meta.uid() != unsafe { libc::geteuid() }
        {
            return Err("journal");
        }
        let lock = options()
            .write(true)
            .create(true)
            .open(dir.join("voice.lock"))
            .map_err(|_| "busy")?;
        private(&lock)?;
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err("busy");
        }
        Ok(Self { dir, _lock: lock })
    }
    fn path(&self, id: &Identity) -> PathBuf {
        self.dir.join(format!("rom-{}.json", hex(id)))
    }
}
impl Journal for Lease {
    fn load(&self, id: &Identity) -> Result<Option<Pending>> {
        // Never reuse a legacy marker as permission for a newer target.
        if self
            .dir
            .join(format!("pending-{}", hex(id)))
            .try_exists()
            .map_err(|_| "journal")?
        {
            return Err("journal");
        }
        let file = match options().open(self.path(id)) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("journal"),
        };
        private(&file)?;
        let mut data = Vec::new();
        file.take(1025)
            .read_to_end(&mut data)
            .map_err(|_| "journal")?;
        if data.len() > 1024 {
            return Err("journal");
        }
        serde_json::from_slice(&data)
            .map(Some)
            .map_err(|_| "journal")
    }
    fn save(&self, id: &Identity, p: &Pending) -> Result<()> {
        let target = self.path(id);
        if self.load(id)?.is_some() {
            return Err("changed");
        }
        let nonce = getrandom::u64().map_err(|_| "journal")?;
        let tmp = self.dir.join(format!(".rom-{nonce:x}"));
        let mut f = options()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|_| "journal")?;
        let result = (|| {
            private(&f)?;
            serde_json::to_writer(&mut f, p).map_err(|_| "journal")?;
            f.flush()
                .and_then(|_| f.sync_all())
                .map_err(|_| "journal")?;
            fs::rename(&tmp, &target).map_err(|_| "journal")?;
            File::open(&self.dir)
                .and_then(|d| d.sync_all())
                .map_err(|_| "journal")?;
            if self.load(id)?.as_ref() != Some(p) {
                return Err("journal");
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
    fn clear(&self, id: &Identity) -> Result<()> {
        fs::remove_file(self.path(id)).map_err(|_| "journal")
    }
}

#[derive(Default)]
struct Coordinator {
    epoch: u32,
    model: Value,
    job: Option<Job>,
}
struct Job {
    cancel: Arc<AtomicBool>,
    approval: Option<Sender<Action>>,
    deadline: Option<Instant>,
    prompt: Option<Action>,
    committed: bool,
}
impl Coordinator {
    fn start(&mut self, mode: Mode) -> Result<(u32, Arc<AtomicBool>)> {
        if self.job.is_some() {
            return Err("busy");
        }
        self.epoch = self.epoch.checked_add(1).ok_or("expired")?;
        self.model = json!({"mode":mode,"stage":"inspect","session":self.epoch});
        let cancel = Arc::new(AtomicBool::new(false));
        self.job = Some(Job {
            cancel: cancel.clone(),
            approval: None,
            deadline: None,
            prompt: None,
            committed: false,
        });
        Ok((self.epoch, cancel))
    }
    fn publish(&mut self, mut value: Value) {
        value["mode"] = self.model["mode"].clone();
        value["session"] = self.epoch.into();
        self.model = value;
    }
    fn cancel(&mut self) {
        if let Some(job) = self.job.as_mut().filter(|j| !j.committed) {
            job.cancel.store(true, Ordering::Release);
            job.approval.take();
        }
    }
    fn review(&mut self, model: Value, tx: Sender<Action>, until: Instant) -> Result<()> {
        let job = self
            .job
            .as_mut()
            .filter(|j| !j.cancel.load(Ordering::Acquire))
            .ok_or("cancelled")?;
        job.approval = Some(tx);
        job.deadline = Some(until);
        self.publish(model);
        Ok(())
    }
    fn prompt(&mut self, id: u32, action: Action) -> Result<(String, f64)> {
        if self.epoch != id || self.model["stage"] != "review" {
            return Err("expired");
        }
        let job = self.job.as_mut().ok_or("expired")?;
        if job.prompt.is_some() || job.committed || job.cancel.load(Ordering::Acquire) {
            return Err("expired");
        }
        let wait = job
            .deadline
            .ok_or("expired")?
            .saturating_duration_since(Instant::now());
        if wait.is_zero() {
            return Err("expired");
        }
        let mut model = self.model.clone();
        let plan = model["options"]
            .as_array()
            .and_then(|items| items.iter().find(|v| v["action"] == json!(action)))
            .ok_or("expired")?
            .clone();
        model.as_object_mut().ok_or("expired")?.remove("options");
        model["plan"] = plan;
        job.prompt = Some(action);
        Ok((model.to_string(), wait.as_secs_f64()))
    }
    fn decide(&mut self, id: u32, choice: Option<Action>) -> bool {
        if id != self.epoch {
            return false;
        }
        let Some(job) = self.job.as_mut() else {
            return false;
        };
        if job.prompt.is_none() || job.committed || job.cancel.load(Ordering::Acquire) {
            return false;
        }
        if let Some(a) = choice.filter(|&a| {
            job.prompt == Some(a) && job.deadline.is_some_and(|end| Instant::now() < end)
        }) {
            if job.approval.take().is_some_and(|tx| tx.send(a).is_ok()) {
                job.committed = true;
                self.publish(json!({"stage":"recheck"}));
                return true;
            }
        }
        self.cancel();
        false
    }
    fn finish(&mut self, result: Result<Value>) -> bool {
        let Some(job) = self.job.take() else {
            return false;
        };
        let value = if job.cancel.load(Ordering::Acquire) {
            json!({"stage":"cancelled"})
        } else {
            result.unwrap_or_else(
                |reason| json!({"stage":"error","reason":reason,"failedAt":self.model["stage"]}),
            )
        };
        self.publish(value);
        job.committed
    }
}
static STATE: LazyLock<Mutex<Coordinator>> = LazyLock::new(|| Mutex::new(Coordinator::default()));
pub fn model() -> Value {
    let state = STATE.lock().unwrap();
    if state.model.is_null() {
        json!({"stage":"idle","session":0})
    } else {
        state.model.clone()
    }
}
pub fn busy() -> bool {
    STATE.lock().unwrap().job.is_some()
}
pub fn writing() -> bool {
    STATE
        .lock()
        .unwrap()
        .job
        .as_ref()
        .is_some_and(|j| j.committed)
}
pub fn cancel() {
    STATE.lock().unwrap().cancel();
}

fn worker(dir: PathBuf, root: &Path, mode: Mode, cancelled: Arc<AtomicBool>) -> Result<Value> {
    let lease = Lease::acquire(dir)?;
    let images = Images::load(root)?;
    if cancelled.load(Ordering::Acquire) {
        return Err("cancelled");
    }
    let mut board = Device::open(cancelled)?;
    let inspection = inspect(&mut board, &lease, &images, mode)?;
    let review = match inspection {
        Inspection::Verified(done) => return Ok(done),
        Inspection::Ready(r) => r,
    };
    let (send, recv) = mpsc::channel();
    let plan = review.model(&images, board.name());
    STATE
        .lock()
        .unwrap()
        .review(plan, send, Instant::now() + review.remaining())?;
    drop(images);
    let a = recv
        .recv_timeout(review.remaining())
        .map_err(|_| "expired")?;
    review.confirm(a, &mut board, &lease, root, |m| {
        STATE.lock().unwrap().publish(m)
    })
}

pub fn start(app: AppHandle, dir: PathBuf, mode: Mode) -> Result<()> {
    let root = resources().ok_or("image")?;
    let (_, cancelled) = STATE.lock().unwrap().start(mode)?;
    let launch = std::thread::Builder::new()
        .name("ADV ROM".into())
        .spawn(move || {
            let outcome = std::panic::catch_unwind(|| worker(dir, &root, mode, cancelled))
                .unwrap_or(Err("helper"));
            if STATE.lock().unwrap().finish(outcome) {
                let _ = app.run_on_main_thread(|| unsafe { fovea_recovery_finished() });
            }
        });
    if launch.is_err() {
        STATE.lock().unwrap().finish(Err("helper"));
        return Err("helper");
    }
    Ok(())
}
pub fn request(window: WebviewWindow, id: u32, action: Action, english: bool) -> Result<()> {
    let worker = window.clone();
    window
        .run_on_main_thread(move || {
            let Ok((payload, seconds)) = STATE.lock().unwrap().prompt(id, action) else {
                return;
            };
            let visible = || {
                worker.is_visible().unwrap_or(false)
                    && !worker.is_minimized().unwrap_or(true)
                    && worker.is_focused().unwrap_or(false)
            };
            // SAFETY: AppKit borrows this exact Rust-generated plan during the modal call only.
            let consent = visible()
                && unsafe {
                    fovea_recovery_prompt(payload.as_ptr(), payload.len(), english.into(), seconds)
                } == 1;
            let decision = (consent && visible()).then_some(action);
            let committed = STATE.lock().unwrap().decide(id, decision);
            if consent && !committed {
                unsafe { fovea_recovery_finished() };
            }
        })
        .map_err(|_| "helper")
}

#[cfg(test)]
mod tests {
    use super::*;
    use fovea_adv_recovery::TIMEOUT;
    fn pending() -> (Coordinator, mpsc::Receiver<Action>) {
        let mut state = Coordinator::default();
        state.start(Mode::Rescue).unwrap();
        let (tx, rx) = mpsc::channel();
        state
            .review(
                json!({"stage":"review","options":[{"action":"update"},{"action":"restore"}]}),
                tx,
                Instant::now() + TIMEOUT,
            )
            .unwrap();
        (state, rx)
    }
    #[test]
    fn consent_is_for_one_displayed_action_only() {
        let (mut state, rx) = pending();
        assert!(state.start(Mode::First).is_err());
        assert!(state.prompt(0, Action::Update).is_err());
        assert!(state.prompt(1, Action::Install).is_err());
        assert!(!state.decide(1, Some(Action::Restore)));
        let (payload, _) = state.prompt(1, Action::Update).unwrap();
        assert!(!payload.contains("restore"));
        assert!(state.prompt(1, Action::Restore).is_err());
        assert!(!state.decide(1, Some(Action::Restore)));
        assert!(rx.try_recv().is_err());
        assert!(!state.finish(Err("expired")));
        assert_eq!(state.model["stage"], "cancelled");
    }
    #[test]
    fn dismissal_timeout_or_close_invalidates_review() {
        for why in 0..3 {
            let (mut state, rx) = pending();
            state.prompt(1, Action::Restore).unwrap();
            if why == 0 {
                state.cancel();
            }
            if why == 1 {
                state.job.as_mut().unwrap().deadline = Some(Instant::now());
            }
            assert!(!state.decide(1, (why != 2).then_some(Action::Restore)));
            assert!(rx.try_recv().is_err());
            state.finish(Err("expired"));
            let (next, _) = state.start(Mode::First).unwrap();
            assert_eq!(next, 2);
            assert!(!state.decide(1, Some(Action::Restore)));
        }
    }
    #[test]
    fn committed_write_cannot_be_cancelled_or_repeated() {
        let (mut state, rx) = pending();
        state.prompt(1, Action::Update).unwrap();
        assert!(state.decide(1, Some(Action::Update)));
        assert_eq!(rx.recv().unwrap(), Action::Update);
        assert!(!state.decide(1, Some(Action::Update)));
        state.publish(json!({"stage":"verify"}));
        state.cancel();
        assert!(state.finish(Err("verify")));
        assert_eq!(state.model["stage"], "error");
        assert_eq!(state.model["failedAt"], "verify");
        assert_eq!(state.model["mode"], "rescue");
    }
    #[test]
    fn lease_excludes_other_owners_and_private_marker_roundtrips() {
        let root = std::env::temp_dir().join(format!("rom-test-{}", getrandom::u64().unwrap()));
        let lease = Lease::acquire(root.clone()).unwrap();
        assert_eq!(Lease::acquire(root.clone()).err(), Some("busy"));
        let id = [7; 32];
        let value = json!({"id":id,"mode":"rescue","action":"update","slot":65536,"selector":id,"image":id});
        let marker: Pending = serde_json::from_value(value).unwrap();
        lease.save(&id, &marker).unwrap();
        assert!(lease.save(&id, &marker).is_err());
        drop(lease);
        let lease = Lease::acquire(root.clone()).unwrap();
        assert_eq!(lease.load(&id).unwrap(), Some(marker));
        lease.clear(&id).unwrap();
        std::os::unix::fs::symlink(root.join("voice.lock"), lease.path(&id)).unwrap();
        assert_eq!(lease.load(&id), Err("journal"));
        drop(lease);
        fs::remove_dir_all(root).unwrap();
    }
}
