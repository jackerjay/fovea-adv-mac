//! Native lifecycle control for the signed sibling only. An unrelated running
//! service remains observable and can't be stopped or replaced by this host.
use crate::{
    observer::{self, Observer},
    service_peer::{self, Bundle},
};
use fovea_adv_core::lifecycle::{self, Lifetime, Service};
use serde_json::{json, Value};
use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, BufRead, BufReader, ErrorKind, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        io::AsRawFd,
        net::UnixStream,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, &'static str>;
const CACHE: &str = "Library/Caches/com.fovea.adv";
const RESPONSE: Duration = Duration::from_millis(750);
fn nonce() -> Result<String> {
    let mut raw = [0; 32];
    getrandom::fill(&mut raw).map_err(|_| "launch")?;
    Ok(lifecycle::identifier(&raw))
}
fn vacant(home: &Path) -> Result<bool> {
    let dir = home.join(CACHE);
    if !dir.try_exists().map_err(|_| "unsafe")? {
        return Ok(true);
    }
    let root = dir.symlink_metadata().map_err(|_| "unsafe")?;
    let uid = unsafe { libc::geteuid() };
    if !root.is_dir() || root.mode() & 0o777 != 0o700 || root.uid() != uid {
        return Err("unsafe");
    }
    let mut locks = Vec::with_capacity(2);
    for name in ["observer.lock", "voice.lock"] {
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(dir.join(name))
        {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            _ => return Err("unsafe"),
        };
        let m = file.metadata().map_err(|_| "unsafe")?;
        if !m.is_file() || m.nlink() != 1 || m.uid() != uid || m.mode() & 0o077 != 0 {
            return Err("unsafe");
        }
        // Read-only preflight. The child takes the actual locks before it opens any device.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return if io::Error::last_os_error().kind() == ErrorKind::WouldBlock {
                Ok(false)
            } else {
                Err("unsafe")
            };
        }
        locks.push(file);
    }
    Ok(true)
}
fn check_bundle(bundle: &Bundle) -> Result<()> {
    if Bundle::current("FoveaADV").ok().as_ref() != Some(bundle) {
        return Err("bundle");
    }
    let dir = bundle.app.ancestors().nth(3).ok_or("bundle")?;
    let signed = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(dir)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if !signed.is_ok_and(|s| s.success()) {
        return Err("bundle");
    }
    Ok(())
}
fn instance(bundle: &Bundle, lifetime: Lifetime) -> Result<Service> {
    Ok(Service {
        bundle: bundle.context.clone(),
        instance: nonce()?,
        lifetime,
    })
}
fn spawn(bundle: &Bundle, service: &Service, fixture: Option<&str>) -> Result<Child> {
    if !lifecycle::valid(&service.instance)
        || service.bundle != bundle.context
        || fixture.is_some_and(|v| !lifecycle::valid(v))
    {
        return Err("bundle");
    }
    let mut command = Command::new(&bundle.service);
    command
        .arg(if fixture.is_some() {
            "--verify-managed"
        } else {
            "--managed"
        })
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    let mut child = command.spawn().map_err(|_| "launch")?;
    let role = if service.lifetime == Lifetime::App {
        'A'
    } else {
        'I'
    };
    let header = format!(
        "{role}{}{}{}",
        service.instance,
        bundle.context,
        fixture.unwrap_or("")
    );
    if child
        .stdin
        .take()
        .is_none_or(|mut pipe| pipe.write_all(header.as_bytes()).is_err())
    {
        thread::spawn(move || {
            let _ = child.wait();
        });
        return Err("launch");
    }
    Ok(child)
}
fn peer(home: &Path, bundle: &Bundle) -> Result<UnixStream> {
    let stream =
        observer::private_socket(&home.join(CACHE), "observer.sock").map_err(|_| "offline")?;
    if !service_peer::peer_matches(&stream, &bundle.service) {
        return Err("external");
    }
    stream
        .set_read_timeout(Some(RESPONSE))
        .map_err(|_| "offline")?;
    stream
        .set_write_timeout(Some(RESPONSE))
        .map_err(|_| "offline")?;
    Ok(stream)
}
fn line(input: &mut impl BufRead) -> Result<Value> {
    let mut data = vec![];
    input
        .take(65537)
        .read_until(b'\n', &mut data)
        .map_err(|_| "offline")?;
    if data.len() > 65536 || !data.ends_with(b"\n") {
        return Err("offline");
    }
    serde_json::from_slice(&data).map_err(|_| "offline")
}
fn probe(home: &Path, bundle: &Bundle) -> Result<Service> {
    let mut reader = BufReader::new(peer(home, bundle)?);
    Service::parse(&line(&mut reader)?["service"]).ok_or("external")
}
fn wait_start(home: &Path, bundle: &Bundle, id: &Service, child: &mut Child) -> Result<()> {
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        if let Some(exit) = child.try_wait().map_err(|_| "launch")? {
            return Err(if exit.code() == Some(75) {
                "occupied"
            } else {
                "launch"
            });
        }
        match probe(home, bundle) {
            Ok(s) if &s == id => return Ok(()),
            Ok(_) | Err("external") => return Err("occupied"),
            _ => {}
        }
        if Instant::now() >= until {
            return Err("unconfirmed");
        }
        thread::sleep(Duration::from_millis(60));
    }
}
fn stop(home: &Path, bundle: &Bundle, id: &Service) -> Result<()> {
    let stream = peer(home, bundle)?;
    let mut reader = BufReader::new(&stream);
    let check = |state: &Value| -> Result<()> {
        if Service::parse(&state["service"]).as_ref() != Some(id) {
            return Err("changed");
        }
        if lifecycle::busy(state) {
            return Err("busy");
        }
        Ok(())
    };
    check(&line(&mut reader)?)?;
    writeln!(&stream, "{}", id.stop_line()).map_err(|_| "offline")?;
    let until = Instant::now() + Duration::from_secs(4);
    loop {
        if Instant::now() >= until {
            return Err("unconfirmed");
        }
        let msg = line(&mut reader)?;
        match msg["serviceResult"].as_str() {
            Some("stopping") => break,
            Some("busy") => return Err("busy"),
            _ => check(&msg)?,
        }
    }
    // A receipt alone does not mean the radio, audio stream or owner locks have been released.
    while Instant::now() < until {
        if vacant(home)? {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(40));
    }
    Err("unconfirmed")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Start(Lifetime),
    Stop(Service),
}
pub struct Manager {
    bundle: Option<Bundle>,
    launched: Mutex<Option<Service>>,
    operation: Mutex<()>,
    // Only the packaging verifier can supply a nonce. Fixed resources, no path from IPC.
    fixture: Option<String>,
}
impl Manager {
    pub fn new() -> Self {
        Self {
            bundle: Bundle::current("FoveaADV").ok(),
            launched: Mutex::new(None),
            operation: Mutex::new(()),
            fixture: None,
        }
    }
    pub fn changing(&self) -> bool {
        self.operation.try_lock().is_err()
    }
    fn allowed(&self, id: &Service) -> bool {
        self.bundle
            .as_ref()
            .is_some_and(|b| id.user_can_stop(&b.context, self.launched.lock().unwrap().as_ref()))
    }
    pub fn model(&self, s: &Value, revision: u64, rom: bool) -> Value {
        let id = Service::parse(&s["service"]).filter(|id| self.allowed(id));
        let offline = s["phase"] == "stopped" && id.is_none();
        let role = id
            .as_ref()
            .map_or(if offline { "stopped" } else { "external" }, |i| {
                i.lifetime.label()
            });
        let ticket = id.as_ref().map_or(revision, |i| i.ticket());
        json!({"protocol":"S1","mode":role,"ticket":ticket,"installed":self.bundle.is_some(),
               "changing":self.changing(),"busy":lifecycle::busy(s)||rom})
    }
    fn plan(&self, observer: &Observer, command: &str, ticket: u64) -> Result<Action> {
        let (state, rev) = observer.service_snapshot();
        if lifecycle::busy(&state) || crate::recovery::busy() {
            return Err("busy");
        }
        if let Some(lifetime) = Lifetime::parse(command) {
            if state["phase"] != "stopped" || rev != ticket {
                return Err("occupied");
            }
            return Ok(Action::Start(lifetime));
        }
        if command != "stop" {
            return Err("invalid");
        }
        let id = Service::parse(&state["service"]).ok_or("external")?;
        if !self.allowed(&id) || id.ticket() != ticket {
            return Err("changed");
        }
        Ok(Action::Stop(id))
    }
    pub fn execute(
        &self,
        home: &Path,
        observer: &Observer,
        command: &str,
        ticket: u64,
        consent: impl FnOnce(&Action) -> Result<bool>,
    ) -> Result<Option<u64>> {
        let _guard = self.operation.try_lock().map_err(|_| "busy")?;
        let bundle = self.bundle.as_ref().ok_or("bundle")?;
        if let Some(key) = &self.fixture {
            if service_peer::verification_home(key).map_err(|_| "fixture")? != home {
                return Err("fixture");
            }
        }
        let plan = self.plan(observer, command, ticket)?;
        if matches!(plan, Action::Start(_)) && !vacant(home)? {
            return Err("occupied");
        }
        check_bundle(bundle)?;
        if !consent(&plan)? {
            return Ok(None);
        }
        if self.plan(observer, command, ticket)? != plan {
            return Err("changed");
        }
        check_bundle(bundle)?;
        match plan {
            Action::Start(lifetime) => {
                if !vacant(home)? {
                    return Err("occupied");
                }
                let id = instance(bundle, lifetime)?;
                let mut child = spawn(bundle, &id, self.fixture.as_deref())?;
                *self.launched.lock().unwrap() = Some(id.clone());
                let outcome = wait_start(home, bundle, &id, &mut child);
                thread::spawn(move || {
                    let _ = child.wait();
                });
                outcome?;
                Ok(Some(id.ticket()))
            }
            Action::Stop(id) => {
                stop(home, bundle, &id)?;
                *self.launched.lock().unwrap() = None;
                Ok(Some(0))
            }
        }
    }
}

// Exercise both packaged executables and real process boundaries in a disposable
// cache. Verification calls only --verify-managed. Its service has no device loop.
struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn temporary(key: &str) -> Result<Temporary> {
    let path = service_peer::verification_home(key).map_err(|_| "fixture")?;
    DirBuilder::new()
        .mode(0o700)
        .create(&path)
        .map_err(|_| "fixture")?;
    let home = Temporary(path);
    for d in ["Library", "Library/Caches", CACHE] {
        DirBuilder::new()
            .mode(0o700)
            .create(home.0.join(d))
            .map_err(|_| "fixture")?;
    }
    Ok(home)
}
fn await_release(home: &Path) -> Result<()> {
    let until = Instant::now() + Duration::from_secs(4);
    while Instant::now() < until {
        if vacant(home)?
            && !home.join(CACHE).join("observer.sock").exists()
            && !home.join(CACHE).join("update.sock").exists()
        {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(30));
    }
    Err("still owned")
}
fn observe_fixture(home: &Path, expected: &Service) -> Result<Observer> {
    let observer = Observer::new();
    let (tx, rx) = std::sync::mpsc::channel();
    observer.start(home, move |v| {
        let _ = tx.send(Service::parse(&v["service"]));
    });
    if rx
        .recv_timeout(Duration::from_secs(2))
        .ok()
        .flatten()
        .as_ref()
        != Some(expected)
    {
        return Err("observer handshake");
    }
    Ok(observer)
}
pub fn verify_parent() -> Result<()> {
    let bundle = Bundle::current("FoveaADV").map_err(|_| "bundle")?;
    if !service_peer::pid_matches(unsafe { libc::getppid() }, &bundle.app) {
        return Err("parent");
    }
    let mut request = String::new();
    io::stdin()
        .take(60)
        .read_to_string(&mut request)
        .map_err(|_| "fixture")?;
    let (role, key) = request.split_once(':').ok_or("request")?;
    let home = service_peer::verification_home(key).map_err(|_| "fixture")?;
    let lifetime = Lifetime::parse(role).ok_or("scope")?;
    let manager = Manager {
        fixture: Some(key.into()),
        ..Manager::new()
    };
    let initial = Observer::new();
    if manager
        .execute(&home, &initial, role, 1, |_| Ok(false))?
        .is_some()
        || !vacant(&home)?
    {
        return Err("cancelled start");
    }
    let started = manager.execute(&home, &initial, role, 1, |plan| {
        Ok(plan == &Action::Start(lifetime))
    })?;
    let id = probe(&home, &bundle)?;
    let observer = observe_fixture(&home, &id)?;
    if started != Some(id.ticket())
        || id.lifetime != lifetime
        || manager.model(&observer.current(), 2, false)["mode"] != role
        || manager
            .execute(&home, &observer, "stop", id.ticket(), |_| Ok(false))?
            .is_some()
    {
        return Err("observed lifecycle");
    }
    if vacant(&home)? {
        return Err("missing locks");
    }
    let other = instance(&bundle, Lifetime::App)?;
    let mut duplicate = spawn(&bundle, &other, Some(key))?;
    if duplicate.wait().ok().and_then(|s| s.code()) != Some(75) {
        return Err("lock conflict");
    }
    // A successful instance must survive a second attempt and an obsolete stop.
    if stop(&home, &bundle, &other) != Err("changed") || probe(&home, &bundle)? != id {
        return Err("wrong identity");
    }
    // A different process in this installation may reconnect only to independent owners.
    if lifetime == Lifetime::App && Manager::new().allowed(&id) {
        return Err("foreign attached");
    }
    Ok(())
}
pub fn verify() -> Result<()> {
    let bundle = Bundle::current("FoveaADV").map_err(|_| "bundle")?;
    check_bundle(&bundle)?;
    let key = nonce()?;
    let home = temporary(&key)?;
    for lifetime in [Lifetime::App, Lifetime::Independent] {
        let mut parent = Command::new(&bundle.app)
            .arg("--verify-service-parent")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .map_err(|_| "verification host")?;
        write!(
            parent.stdin.take().ok_or("pipe")?,
            "{}:{key}",
            lifetime.label()
        )
        .map_err(|_| "pipe")?;
        if !parent.wait().is_ok_and(|s| s.success()) {
            return Err("parent check");
        }
        if lifetime == Lifetime::Independent {
            let mut id = probe(&home.0, &bundle)?;
            if id.lifetime != lifetime || !Manager::new().allowed(&id) {
                return Err("reopen");
            }
            let exact = id.clone();
            id.instance = nonce()?;
            if stop(&home.0, &bundle, &id) != Err("changed") {
                return Err("stale stop");
            }
            let observer = observe_fixture(&home.0, &exact)?;
            let reopened = Manager {
                fixture: Some(key.clone()),
                ..Manager::new()
            };
            if reopened.execute(&home.0, &observer, "stop", exact.ticket(), |plan| {
                Ok(plan == &Action::Stop(exact.clone()))
            })? != Some(0)
            {
                return Err("stop receipt");
            }
        }
        await_release(&home.0)?;
    }
    println!("PASS service lifecycle: signed siblings, cancelled start/stop, observed instance, duplicate owner refused, parent exit, independent reopen, stale stop rejected, both locks released");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Manager {
        Manager {
            bundle: Some(Bundle {
                app: "test".into(),
                service: "test".into(),
                context: "a".repeat(32),
            }),
            launched: Mutex::new(None),
            operation: Mutex::new(()),
            fixture: None,
        }
    }
    #[test]
    fn manager_distinguishes_foreign_attached_and_reopened_service() {
        let m = sample();
        let mut s = json!({"phase":"stopped"});
        assert_eq!(m.model(&s, 1, false)["mode"], "stopped");
        s["phase"] = "online".into();
        assert_eq!(m.model(&s, 2, false)["mode"], "external");
        let mut id = instance(m.bundle.as_ref().unwrap(), Lifetime::App).unwrap();
        s["service"] = id.snapshot();
        assert_eq!(m.model(&s, 3, false)["mode"], "external");
        *m.launched.lock().unwrap() = Some(id.clone());
        assert_eq!(m.model(&s, 4, false)["mode"], "app");
        id.lifetime = Lifetime::Independent;
        s["service"] = id.snapshot();
        let next = sample().model(&s, 5, false);
        assert_eq!(next["mode"], "independent");
        assert_eq!(next["ticket"], id.ticket());
        assert!(!next.to_string().contains(&id.instance));
        assert!(!next.to_string().contains(&id.bundle));
        s["service"]["bundle"] = "b".repeat(32).into();
        assert_eq!(m.model(&s, 6, false)["mode"], "external");
    }
    #[test]
    fn preflight_rejects_unsafe_cache_and_simultaneous_owner() {
        let t = temporary(&nonce().unwrap()).unwrap();
        let path = t.0.join(CACHE).join("observer.lock");
        assert!(vacant(&t.0).unwrap());
        let lease = OpenOptions::new()
            .mode(0o600)
            .create_new(true)
            .write(true)
            .open(&path)
            .unwrap();
        assert_eq!(
            unsafe { libc::flock(lease.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
            0
        );
        assert!(!vacant(&t.0).unwrap());
        drop(lease);
        assert!(vacant(&t.0).unwrap());
        std::os::unix::fs::symlink(&path, t.0.join(CACHE).join("voice.lock")).unwrap();
        assert_eq!(vacant(&t.0), Err("unsafe"));
    }
    #[test]
    fn invalid_and_stale_service_actions_are_never_launched() {
        let m = sample();
        let o = Observer::new();
        assert_eq!(m.plan(&o, "app", 0), Err("occupied"));
        assert_eq!(m.plan(&o, "stop", 1), Err("external"));
        assert_eq!(m.plan(&o, "shell", 1), Err("invalid"));
        assert_eq!(m.plan(&o, "app", 1), Ok(Action::Start(Lifetime::App)));
        assert_eq!(
            m.plan(&o, "independent", 1),
            Ok(Action::Start(Lifetime::Independent))
        );
        let _guard = m.operation.lock().unwrap();
        assert!(m.changing());
        assert_eq!(
            m.execute(Path::new("/unused"), &o, "app", 1, |_| panic!(
                "unexpected prompt"
            )),
            Err("busy")
        );
    }
}
