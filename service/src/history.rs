//! H1. The service loop only changes consent and queues completed utterances.
//! Neither the audio callback nor the radio loop waits for Speech or SQLite.
use crate::telemetry::wall;
use fovea_adv_core::{
    card::{Card, Text},
    recording::Utterance,
};
use fovea_adv_history::{
    location, new_id, Action, Control, Entry, Store, LOCALES, MAX_TEXT, PROTOCOL,
};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering::SeqCst},
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

fn speech(exe: &Path, option: &str, pcm: &[u8], current: &dyn Fn() -> bool) -> Option<String> {
    if !current() || !(option == "--list" || LOCALES.contains(&option)) {
        return None;
    }
    let mut child = Command::new(exe)
        .arg(option)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut input = child.stdin.take()?;
    let output = child.stdout.take()?;
    let deadline = Instant::now() + Duration::from_secs(if option == "--list" { 10 } else { 60 });
    thread::scope(|scope| {
        let write = scope.spawn(move || input.write_all(pcm));
        let read = scope.spawn(move || {
            let mut text = String::new();
            output
                .take(MAX_TEXT as u64 + 1)
                .read_to_string(&mut text)
                .ok()?;
            (text.len() <= MAX_TEXT).then_some(text)
        });
        loop {
            if !current() || Instant::now() >= deadline {
                break;
            }
            match child.try_wait() {
                Ok(Some(code)) => {
                    if !code.success() {
                        return None;
                    }
                    write.join().ok()?.ok()?;
                    return read.join().ok()?;
                }
                Err(_) => break,
                Ok(None) => thread::sleep(Duration::from_millis(25)),
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        None
    })
}
enum Job {
    Check,
    Erase(Option<String>, u64),
    Dictate {
        item: Utterance,
        name: String,
        locale: String,
        at: f64,
    },
}
enum Event {
    Checked(Vec<String>, Option<u64>),
    Erased(Option<u64>),
    Result(u64, Result<Option<Text>, &'static str>),
}
type Recognize = dyn Fn(&str, &[u8], &dyn Fn() -> bool) -> Option<String> + Send;
fn worker(
    home: PathBuf,
    epoch: Arc<AtomicU64>,
    rx: Receiver<Job>,
    tx: mpsc::Sender<Event>,
    recognize: Box<Recognize>,
) {
    while let Ok(job) = rx.recv() {
        let event = match job {
            Job::Check => {
                let list: Vec<String> = recognize("--list", &[], &|| true)
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default();
                let locales = LOCALES
                    .into_iter()
                    .filter(|l| list.iter().any(|v| v == l))
                    .map(str::to_owned)
                    .collect();
                let n = if matches!(
                    location(&home).join("history.sqlite3").try_exists(),
                    Ok(false)
                ) {
                    Some(0)
                } else {
                    Store::open(&home, false).and_then(|s| s.count())
                };
                Event::Checked(locales, n)
            }
            Job::Erase(id, n) => Event::Erased(
                Store::open(&home, true).and_then(|mut db| db.delete(id.as_deref(), n)),
            ),
            Job::Dictate {
                item,
                name,
                locale,
                at,
            } => {
                let current = || epoch.load(SeqCst) == item.epoch;
                let insert = || {
                    if !current() {
                        return Err("skipped");
                    }
                    let text = recognize(&locale, &item.pcm, &current).ok_or("recognition")?;
                    if !current() {
                        return Err("skipped");
                    }
                    if text.trim().is_empty() {
                        return Err("empty");
                    }
                    let id = new_id().ok_or("storage")? + &new_id().ok_or("storage")?;
                    let data = Entry {
                        id: &id,
                        completed: at,
                        duration: (item.pcm.len() / 32) as u32,
                        device: &name,
                        mode: item.mode,
                        locale: &locale,
                        text: &text,
                    };
                    let mut db = Store::open(&home, true).ok_or("storage")?;
                    if !db.insert(data, current).ok_or("storage")? {
                        return Err("skipped");
                    }
                    // Only freshly committed local results may enter the USB queue.
                    Ok(item
                        .card_grant
                        .and_then(|grant| Text::new(grant, &id, text.trim())))
                };
                Event::Result(item.epoch, insert())
            }
        };
        if tx.send(event).is_err() {
            break;
        }
    }
}

pub struct History {
    epoch: Arc<AtomicU64>,
    generation: Option<u64>,
    pub card: Card,
    card_link: Option<u64>,
    tx: SyncSender<Job>,
    rx: Receiver<Event>,
    enabled: bool,
    locale: String,
    locales: Vec<String>,
    revision: String,
    count: u64,
    pending: u8,
    error: &'static str,
    busy: bool,
}
impl Drop for History {
    fn drop(&mut self) {
        self.epoch.fetch_add(1, SeqCst);
    }
}
impl History {
    pub fn start(home: PathBuf) -> Option<Self> {
        let exe = std::env::current_exe().ok()?.with_file_name("FoveaSpeech");
        Self::with_helper(home, exe)
    }
    pub(crate) fn with_helper(home: PathBuf, exe: PathBuf) -> Option<Self> {
        Self::open(
            home,
            Box::new(move |arg, pcm, alive| speech(&exe, arg, pcm, alive)),
        )
    }
    #[cfg(test)]
    pub(crate) fn mock(home: PathBuf) -> Self {
        Self::open(
            home,
            Box::new(|arg, _, _| {
                Some(
                    if arg == "--list" {
                        r#"["zh_CN"]"#
                    } else {
                        "test"
                    }
                    .into(),
                )
            }),
        )
        .unwrap()
    }
    fn open(home: PathBuf, recognize: Box<Recognize>) -> Option<Self> {
        let revision = new_id()?;
        let epoch = Arc::new(AtomicU64::new(1));
        let (tx, jobs) = mpsc::sync_channel(3);
        let (events, rx) = mpsc::channel();
        let counter = epoch.clone();
        thread::Builder::new()
            .name("adv-history".into())
            .spawn(move || worker(home, counter, jobs, events, recognize))
            .ok()?;
        tx.try_send(Job::Check).ok()?;
        Some(Self {
            epoch,
            generation: None,
            card: Card::default(),
            card_link: None,
            tx,
            rx,
            enabled: false,
            locale: String::new(),
            locales: vec![],
            revision,
            count: 0,
            pending: 0,
            error: "",
            busy: true,
        })
    }
    fn invalidate(&mut self) {
        self.card.disable();
        self.epoch.fetch_add(1, SeqCst);
    }
    fn bump(&mut self) {
        if let Some(key) = new_id() {
            self.revision = key
        } else {
            self.enabled = false;
            self.invalidate();
            self.revision.clear();
            self.error = "storage"
        }
    }
    pub fn observe(&mut self, state: &Value) {
        let session = if state["verified"] == true && state["phase"] == "online" {
            state["generation"].as_u64()
        } else {
            None
        };
        let d = &state["desk"];
        let supported = session.is_some() && d["cardProtocol"] == fovea_adv_core::card::PROTOCOL;
        let link = d["usbSession"]
            .as_u64()
            .filter(|&id| supported && id != 0 && d["wired"] == true && d["cardUsb"] == true);
        self.card.observe(supported, link);
        if link != self.card_link {
            self.card_link = link;
            self.bump();
        }
        if session != self.generation {
            self.invalidate();
            self.generation = session;
            self.bump()
        }
    }
    pub fn pending(&self) -> bool {
        self.busy || self.pending != 0 || self.card.busy()
    }
    pub fn status(&self) -> Value {
        json!({"protocol":PROTOCOL,"card":self.card.status(),"enabled":self.enabled,"locale":self.locale,"locales":self.locales,
            "revision":self.revision,"count":self.count,"error":self.error,"pending":self.pending>0})
    }
    pub fn handle(&mut self, request: Control, state: &Value) -> bool {
        if !request.allowed(state)
            || !matches!(request.action, Action::Off | Action::CardOff)
                && (request.revision != self.revision || self.busy)
        {
            return false;
        }
        match request.action {
            Action::CardOn => {
                if !self.enabled || !getrandom::u64().is_ok_and(|n| self.card.enable(n)) {
                    return false;
                }
                self.bump();
                return true;
            }
            Action::CardOff => {
                self.card.disable();
                self.bump();
                return true;
            }
            Action::Off => {
                self.invalidate();
                self.enabled = false;
            }
            Action::Enable(l) => {
                if self.generation.is_none() || !self.locales.contains(&l) {
                    return false;
                }
                self.invalidate();
                self.enabled = true;
                self.locale = l
            }
            Action::Check => {
                if self.tx.try_send(Job::Check).is_err() {
                    return false;
                }
                self.busy = true;
            }
            a => {
                let id = if let Action::Delete(id) = a {
                    Some(id)
                } else {
                    None
                };
                if id.is_none() {
                    self.invalidate()
                }
                if self.tx.try_send(Job::Erase(id, self.count)).is_err() {
                    return false;
                }
                self.busy = true
            }
        }
        self.error = "";
        self.bump();
        true
    }
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(event) = self.rx.try_recv() {
            changed = true;
            match event {
                Event::Checked(locales, n) => {
                    self.busy = false;
                    self.locales = locales;
                    if self.enabled && !self.locales.contains(&self.locale) {
                        self.enabled = false;
                        self.invalidate()
                    }
                    if let Some(n) = n {
                        self.count = n
                    } else {
                        self.error = "storage"
                    }
                    self.bump()
                }
                Event::Erased(n) => {
                    self.busy = false;
                    if let Some(n) = n {
                        self.count = n
                    } else {
                        self.error = "storage"
                    }
                    self.bump()
                }
                Event::Result(id, result) => {
                    self.pending = self.pending.saturating_sub(1);
                    if result.is_ok() {
                        self.count += 1;
                        self.bump()
                    }
                    if id == self.epoch.load(SeqCst) {
                        match result {
                            Ok(text) => {
                                self.error = "";
                                if let Some(item) = text {
                                    self.card.enqueue(item);
                                }
                            }
                            Err(reason) => self.error = reason,
                        }
                    }
                }
            }
        }
        changed
    }
    pub fn permission(&self, mode: u64) -> Option<(u64, u8)> {
        (self.enabled && self.generation.is_some() && mode <= 1)
            .then(|| (self.epoch.load(SeqCst), mode as u8))
    }
    pub fn completed(&mut self, item: Utterance, name: &str) {
        if self.permission(item.mode as u64) != Some((item.epoch, item.mode)) {
            return;
        }
        // Leave a queue slot for cancelling and clearing while speech is busy.
        if self.pending >= 2
            || self
                .tx
                .try_send(Job::Dictate {
                    item,
                    name: name.into(),
                    locale: self.locale.clone(),
                    at: wall(),
                })
                .is_err()
        {
            self.error = "skipped"
        } else {
            self.pending += 1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::Server;
    use std::{
        fs,
        io::{BufRead, BufReader},
        os::unix::{fs::DirBuilderExt, net::UnixStream},
    };
    fn sample(h: &History) -> Utterance {
        let (epoch, mode) = h.permission(1).unwrap();
        Utterance {
            epoch,
            mode,
            card_grant: h.card.grant(),
            pcm: zeroize::Zeroizing::new(vec![0u8; 32000]),
        }
    }
    fn until(server: &mut Server, ready: impl Fn(&History) -> bool) {
        for n in 0..3000 {
            server.pump(n);
            if ready(server.history.as_ref().unwrap()) {
                return;
            }
            thread::sleep(Duration::from_millis(1));
        }
        panic!("worker timeout")
    }
    fn send(root: &Path, server: &mut Server, cmd: &str) -> bool {
        let mut c = UnixStream::connect(root.join("observer.sock")).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        server.pump(1);
        let mut line = String::new();
        BufReader::new(&c).read_line(&mut line).unwrap();
        assert!(!line.contains("机密") && !line.contains("pcm"));
        let state: Value = serde_json::from_str(&line).unwrap();
        let rev = state["history"]["revision"].as_str().unwrap();
        writeln!(c, "hist1:{rev}:{cmd}").unwrap();
        server.pump(2);
        line.clear();
        c.read_to_string(&mut line).unwrap();
        line == "{\"historyResult\":true}\n"
    }
    #[test]
    fn private_socket_revocation_disconnect_and_text_only() {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(new_id().unwrap());
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        fs::create_dir_all(root.join("Library/Application Support")).unwrap();
        let mut server = Server::open(&root).unwrap();
        let (notify, signal) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        server.history = History::open(
            root.clone(),
            Box::new(move |arg, pcm, _| {
                if arg == "--list" {
                    return Some(r#"["zh_CN","other","zh_CN"]"#.into());
                }
                assert_eq!(arg, "zh_CN");
                assert_eq!(pcm.len(), 32000);
                notify.send(()).unwrap();
                gate.recv_timeout(Duration::from_secs(3)).unwrap()
            }),
        );
        server.publish(&json!({"phase":"offline"}));
        until(&mut server, |h| !h.busy);
        assert!(!send(&root, &mut server, "enable:zh_CN"));
        let connected = json!({"phase":"online","verified":true,"binding":"local","generation":58,"name":"DOT-123ABC","statusAt":1.0});
        server.publish(&connected);
        assert!(!send(&root, &mut server, "enable:en_US"));
        assert!(!send(&root, &mut server, "enable:zh_CN:unexpected"));
        assert!(send(&root, &mut server, "enable:zh_CN"));
        for stage in ["disabled", "disconnected", "empty", "failed", "ok", "clear"] {
            let h = server.history.as_mut().unwrap();
            h.completed(sample(h), "DOT-123ABC");
            signal.recv_timeout(Duration::from_secs(2)).unwrap();
            match stage {
                "disabled" => {
                    assert!(send(&root, &mut server, "off"));
                    assert!(send(&root, &mut server, "enable:zh_CN"));
                }
                "disconnected" => {
                    server.publish(&json!({"phase":"offline"}));
                    server.publish(&connected);
                }
                "clear" => assert!(send(&root, &mut server, "clear")),
                _ => (),
            }
            release
                .send(match stage {
                    "empty" => Some(" ".into()),
                    "failed" => None,
                    _ => Some("机密".into()),
                })
                .unwrap();
            until(&mut server, |h| h.pending == 0 && !h.busy);
            let h = server.history.as_ref().unwrap();
            assert_eq!(h.count, u64::from(stage == "ok"));
            if stage == "ok" {
                assert_eq!(
                    Store::open(&root, false)
                        .unwrap()
                        .page("机", 0, None)
                        .unwrap()[0]["text"],
                    "机密"
                );
            } else if stage != "clear" {
                assert!(!location(&root).exists());
            }
        }
        assert!(send(&root, &mut server, "off"));
        assert_eq!(Store::open(&root, false).unwrap().count(), Some(0));
        drop(server);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore = "scripts/check_card.sh builds the C++ receiver and injects a private USB peer"]
    fn sd_end_to_end() {
        use crate::{
            runtime::{Device, Input},
            tests::{authenticate, config, service_manager, state, Ble},
        };
        use fovea_adv_core::{audio::Player, lifecycle::Lifetime};
        use std::{os::fd::OwnedFd, sync::Mutex};
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(new_id().unwrap());
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        fs::create_dir_all(root.join("Library/Application Support")).unwrap();
        let mut server = Server::open(&root).unwrap();
        let text = "机密 · café · 🎤\n复核尾音和 UTF-8 边界。".repeat(12);
        let answer = text.clone();
        server.history = History::open(
            root.clone(),
            Box::new(move |arg, _, _| {
                Some(if arg == "--list" {
                    r#"["zh_CN"]"#.to_string()
                } else {
                    answer.clone()
                })
            }),
        );
        let (s, status, session) = authenticate();
        let audio = Mutex::new(Player::new(48000).unwrap());
        let mut device =
            Device::new(Ble::default(), s, &status, Input::Voice(&audio), 9, 0).unwrap();
        let (mut port, peer) = UnixStream::pair().unwrap();
        let mut child = Command::new(std::env::var_os("FOVEA_CARD_PEER").expect("missing peer"))
            .current_dir(&root)
            .stdin(Stdio::from(OwnedFd::from(peer.try_clone().unwrap())))
            .stdout(Stdio::from(OwnedFd::from(peer)))
            .spawn()
            .unwrap();
        port.write_all(&session).unwrap();
        port.write_all(&state()).unwrap();
        port.write_all(&config()).unwrap();
        port.set_nonblocking(true).unwrap();
        device.open(0, || Some(port));
        server.publish(device.snapshot());
        until(&mut server, |h| !h.busy);
        assert!(send(&root, &mut server, "enable:zh_CN"));
        assert!(!send(&root, &mut server, "cardOn"));
        // Same fields as INFO from an old receiver and then the C1 receiver.
        let mut info = [2, 8, 1, 16, 1, 4, 0, 4, 5, 0, 1, 0, 0, 0, 0x7d, 0x1f, 0, 0];
        device.event(&info, 0).unwrap();
        let mut time = 0;
        let mut drive = |server: &mut Server,
                         device: &mut Device<'_, Ble>,
                         expected: &str,
                         rows: u64| {
            for _ in 0..800 {
                time += 1;
                device.tick(time, 0, false).unwrap();
                server.pump(time);
                let h = server.history.as_mut().unwrap();
                device.advance_card(&mut h.card, time, false);
                server.publish(device.snapshot());
                let h = server.history.as_ref().unwrap();
                if !h.pending()
                    && h.count == rows
                    && h.card.status() == expected
                    && device.snapshot()["desk"]["sync"] == "ready"
                {
                    return;
                }
                thread::sleep(Duration::from_millis(1));
            }
            let h = server.history.as_ref().unwrap();
            let desk = &device.snapshot()["desk"];
            panic!(
                    "expected {expected} rows {rows}, got {} rows {}, pending {}, sync {}, wired {}, USB {}",
                    h.card.status(), h.count, h.pending(), desk["sync"], desk["wired"], desk["usbHealth"]
                );
        };
        drive(&mut server, &mut device, "unsupported", 0);
        assert!(!send(&root, &mut server, "cardOn"));
        info[8] = 6;
        info[15] = 0x3f;
        device.event(&info, 1).unwrap();
        drive(&mut server, &mut device, "off", 0);
        assert!(!send(&root, &mut server, "cardOn")); // unsigned client
        server.supervise(service_manager(Lifetime::Independent));
        let folder = root.join("FOVEA");
        assert!(!folder.exists());
        let before = sample(server.history.as_ref().unwrap());
        assert!(send(&root, &mut server, "cardOn"));
        drive(&mut server, &mut device, "ready", 0);
        let h = server.history.as_mut().unwrap();
        h.completed(before, "DOT-123ABC");
        drive(&mut server, &mut device, "ready", 1);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        let result = |server: &mut Server| {
            let h = server.history.as_mut().unwrap();
            h.completed(sample(h), "DOT-123ABC");
        };
        result(&mut server);
        drive(&mut server, &mut device, "saved", 2);
        let file = fs::read_dir(&folder)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(file.extension().unwrap(), "txt");
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        assert!(send(&root, &mut server, "cardOff"));
        drive(&mut server, &mut device, "off", 2);
        for (name, expected) in [("missing", "missing"), ("readonly", "readOnly")] {
            fs::write(root.join(name), "").unwrap();
            assert!(send(&root, &mut server, "cardOn"));
            drive(&mut server, &mut device, expected, 2);
            fs::remove_file(root.join(name)).unwrap();
        }
        let mut count = 2;
        for (fault, expected) in [
            ("swapped", "changed"),
            ("full", "full"),
            ("removed", "interrupted"),
        ] {
            assert!(send(&root, &mut server, "cardOn"));
            drive(&mut server, &mut device, "ready", count);
            fs::write(root.join(fault), "").unwrap();
            result(&mut server);
            count += 1;
            drive(&mut server, &mut device, expected, count);
            assert_eq!(Store::open(&root, false).unwrap().count(), Some(count));
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
            fs::remove_file(root.join(fault)).unwrap();
        }
        assert!(send(&root, &mut server, "cardOn"));
        drive(&mut server, &mut device, "ready", count);
        result(&mut server);
        assert!(send(&root, &mut server, "cardOff"));
        drive(&mut server, &mut device, "off", count + 1);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        assert!(send(&root, &mut server, "clear"));
        drive(&mut server, &mut device, "off", 0);
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        drop(device);
        assert!(child.wait().unwrap().success());
        drop(server);
        fs::remove_dir_all(root).unwrap();
        println!("PASS C1 local speech fixture -> SQLite -> authenticated USB -> C++ -> TXT and receipt. Old firmware, wrong owner, prior start, missing, read-only, swapped, full, interrupted, revoke and local-only deletion.");
    }
    #[test]
    fn bounded_helper_pipes_and_cancel() {
        let cancel = || false;
        assert!(speech(Path::new("/usr/bin/false"), "en_US", b"", &cancel).is_none());
        assert!(speech(Path::new("/usr/bin/true"), "arbitrary", b"", &|| true).is_none());
        let root = std::env::temp_dir().join(new_id().unwrap());
        use std::os::unix::fs::PermissionsExt;
        fs::create_dir(&root).unwrap();
        let exe = root.join("stub");
        fs::write(&exe, b"#!/bin/sh\nexec /bin/cat\n").unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            speech(&exe, "en_US", &vec![65; 52000], &|| true)
                .unwrap()
                .len(),
            52000
        );
        assert!(speech(&exe, "en_US", &vec![65; MAX_TEXT + 1], &|| true).is_none());
        fs::write(&exe, b"#!/bin/sh\nexec /bin/sleep 10\n").unwrap();
        let now = Instant::now();
        assert!(speech(&exe, "zh_CN", &vec![0; 100000], &|| now.elapsed()
            < Duration::from_millis(80))
        .is_none());
        assert!(now.elapsed() < Duration::from_secs(3));
        fs::remove_dir_all(root).unwrap();
    }
}
