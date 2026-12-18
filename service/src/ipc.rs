//! Single-owner compatibility with the installed service. No general command RPC.
use crate::codex::{Agents, Link, Registry};
use fovea_adv_core::agent::{Event, Update};
use fovea_adv_core::bridge;
use fovea_adv_core::edit::{Outcome, Request, MAX_LINE};
use fovea_adv_core::observer::{snapshot, Subscription};
use fovea_adv_core::pairing;
use serde_json::{json, Value};
use std::{
    fs::{self, DirBuilder, File, Metadata, OpenOptions, Permissions},
    io::{self, ErrorKind, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        io::AsRawFd,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

fn private(m: &Metadata) -> io::Result<()> {
    if m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0 {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(())
}
pub(crate) fn directory(path: &Path) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    private(&meta)?;
    if !meta.is_dir() || meta.mode() & 0o777 != 0o700 {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(())
}
// The observer is shared by same-user clients. A ticket identifies a session,
// but does not by itself authorize a reader or a new disclosure of text.
fn owning_app(supervisor: Option<&crate::lifecycle::Supervisor>, stream: &UnixStream) -> bool {
    supervisor.map_or_else(
        || {
            crate::service_peer::Bundle::current("FoveaService")
                .is_ok_and(|bundle| crate::service_peer::peer_matches(stream, &bundle.app))
        },
        |manager| manager.accepts_peer(stream),
    )
}
fn file(path: &Path, create: bool) -> io::Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .write(create)
        .create(create)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)?;
    let m = f.metadata()?;
    private(&m)?;
    if !m.is_file() || m.nlink() != 1 {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(f)
}
pub fn key(dir: &Path, device: &[u8; 16]) -> io::Result<Zeroizing<[u8; 32]>> {
    read_secret(dir, device, "key")
}
pub(crate) fn secret_path(dir: &Path, device: &[u8; 16], extension: &str) -> PathBuf {
    let name: String = device.iter().map(|b| format!("{b:02x}")).collect();
    dir.join(name).with_extension(extension)
}
pub(crate) fn read_secret(
    dir: &Path,
    device: &[u8; 16],
    extension: &str,
) -> io::Result<Zeroizing<[u8; 32]>> {
    directory(dir)?;
    let mut f = file(&secret_path(dir, device, extension), false)?;
    let mut bytes = Zeroizing::new([0; 32]);
    f.read_exact(bytes.as_mut())?;
    if f.read(&mut [0])? != 0 {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}
fn lock(path: &Path, create: bool) -> io::Result<File> {
    let f = file(path, create)?;
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(f)
}
// Diagnostics do not create a directory, file, socket or radio session.
pub fn busy(dir: &Path) -> io::Result<bool> {
    if !dir.try_exists()? {
        return Ok(false);
    }
    directory(dir)?;
    for name in ["observer.lock", "voice.lock"] {
        match lock(&dir.join(name), false) {
            Ok(_) => (),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(true),
            Err(e) => return Err(e),
        }
    }
    Ok(false)
}

pub struct Server {
    socket: Socket,
    supervisor: Option<crate::lifecycle::Supervisor>,
    pub history: Option<crate::history::History>,
    pub installer: crate::installer::Installer,
    pub drive: crate::drive::Relay,
    clients: Vec<Viewer>,
    pub agents: Agents,
    registration: Option<std::sync::mpsc::Receiver<Link>>,
    editing: bool,
    state: Value,
    line: Vec<u8>,
    stamp: u64,
    // Drop both sockets before another owner can acquire the locks.
    _locks: [File; 2],
}
impl Server {
    pub fn open(dir: &Path) -> io::Result<Self> {
        if !dir.try_exists()? {
            DirBuilder::new().mode(0o700).create(dir)?;
        }
        directory(dir)?;
        let locks = [
            lock(&dir.join("observer.lock"), true)?,
            lock(&dir.join("voice.lock"), true)?,
        ];
        let mut host = Self {
            _locks: locks,
            supervisor: None,
            socket: Socket::bind(dir, "observer.sock")?,
            installer: crate::installer::Installer::new(Socket::bind(dir, "update.sock")?),
            drive: crate::drive::Relay::new(Socket::bind(dir, "drive.sock")?),
            clients: vec![],
            history: None,
            agents: Agents::default(),
            registration: None,
            editing: false,
            state: Value::Null,
            line: vec![],
            stamp: 0,
        };
        host.publish(&json!({"phase":"searching","generation":0}));
        Ok(host)
    }
    pub fn supervise(&mut self, supervisor: crate::lifecycle::Supervisor) {
        self.supervisor = Some(supervisor);
        self.replace(self.state.clone());
    }
    pub fn stop_requested(&self) -> bool {
        self.supervisor
            .as_ref()
            .is_some_and(|s| s.detached() || self.clients.iter().any(|c| c.stop.is_some()))
    }
    // Check the live player and transaction state in the same loop turn as the request.
    // Losing the parent while busy defers shutdown, unlike an explicit stop, which fails.
    pub fn take_stop(&mut self, live: Option<&Value>, idle: bool) -> bool {
        let Some(manager) = &self.supervisor else {
            return false;
        };
        let ready = idle
            && !self.installer.active()
            && !self.editing
            && !self.history.as_ref().is_some_and(|h| h.pending())
            && !fovea_adv_core::lifecycle::busy(live.unwrap_or(&self.state))
            && !self.clients.iter().any(|c| {
                c.pairing.is_some() || c.bridge.is_some() || matches!(c.edit, Edit::Queued(_))
            });
        let mut stop = manager.detached() && ready;
        self.clients.retain_mut(|c| {
            let Some(cmd) = c.stop.take() else {
                return true;
            };
            if !manager.service.accepts(&cmd)
                || !c.pending.is_empty()
                || c.stamp == 0
                || !manager.accepts_peer(&c.stream)
            {
                return false;
            }
            if ready && !stop {
                if c.stream
                    .write_all(b"{\"serviceResult\":\"stopping\"}\n")
                    .is_ok()
                {
                    stop = true;
                }
            } else {
                let _ = c.stream.write_all(b"{\"serviceResult\":\"busy\"}\n");
            }
            false
        });
        stop
    }
    // Never read users' hook files in the device/audio loop.
    pub fn follow(&mut self, registry: Registry) {
        self.agents.context = Some(registry.context());
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.registration = Some(rx);
        self.agents.configure(registry.inspect());
        self.refresh_agents();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if tx.send(registry.inspect()).is_err() {
                break;
            }
        });
    }
    fn refresh_agents(&mut self) {
        let mut state = self.state.clone();
        state["agents"] = self.agents.status();
        self.replace(state);
    }
    pub fn publish(&mut self, src: &Value) {
        let mut state = snapshot(src).unwrap_or_else(|| json!({"phase":"offline"}));
        if let Some(history) = &mut self.history {
            history.observe(&state);
            state["history"] = history.status();
        }
        self.installer.report(&mut state);
        self.agents.observe(&state);
        if self.registration.is_some() {
            state["agents"] = self.agents.status();
        }
        self.replace(state)
    }
    fn replace(&mut self, mut state: Value) {
        if let Some(manager) = &self.supervisor {
            state["service"] = manager.service.snapshot();
        } else if let Some(map) = state.as_object_mut() {
            map.remove("service");
        }
        if self.state == state {
            return;
        }
        self.line = serde_json::to_vec(&state).unwrap();
        self.line.push(b'\n');
        self.state = state;
        self.stamp += 1;
    }
    // All peer I/O is bounded and nonblocking, including slow or unresponsive readers.
    pub fn pump(&mut self, now: u64) -> bool {
        if let Some(h) = &mut self.history {
            if h.poll() {
                let mut state = self.state.clone();
                state["history"] = h.status();
                self.replace(state);
            }
        }
        if self.state["phase"] != "online" || self.state["verified"] != true {
            let active = self.installer.active();
            self.installer.offline(now);
            if active && !self.installer.active() {
                let mut state = self.state.clone();
                self.installer.report(&mut state);
                self.replace(state);
            }
        }
        for _ in 0..4 {
            let Some(stream) = self.socket.accept() else {
                break;
            };
            if self.clients.len() >= 8 {
                continue;
            }
            self.clients.push(Viewer {
                stream,
                stop: None,
                edit: Edit::Unused,
                bridge: None,
                pairing: None,
                history: None,
                excerpts: None,
                update: None,
                input: vec![],
                pending: vec![],
                queued_frame: None,
                lease: None,
                stamp: 0,
            });
        }
        let mut changed = self
            .registration
            .as_ref()
            .and_then(|r| r.try_recv().ok())
            .is_some_and(|link| self.agents.configure(link));
        let mut history_changed = false;
        self.clients.retain_mut(|c| {
            if c.tick(&self.state, &self.line, self.stamp, now).is_err() {
                return false;
            }
            if let Some(line) = c.excerpts.take() {
                if let Some(data) = line.strip_prefix("excerpt:") {
                    // The hook is a separate invocation of this very service.
                    if crate::codex::same_program(&c.stream) {
                        changed |= self.agents.final_event(data);
                    }
                } else if c.pending.is_empty() {
                    // Revocation may still come from an old window. The scope
                    // must match, and the only reply in that case is a bool.
                    if !line.split_once(':').is_some_and(|(_, op)| op == "off")
                        && !owning_app(self.supervisor.as_ref(), &c.stream)
                    {
                        return false;
                    }
                    if let Some((value, dirty)) = self.agents.request(&line) {
                        changed |= dirty;
                        let _ = c
                            .stream
                            .write_all(format!("{}\n", json!({"excerptResult":value})).as_bytes());
                    }
                }
                return false;
            }
            if let Some(request) = c.history.take() {
                // Only the owning installation can enable sending local text off this Mac.
                // Revocation is always possible, even after replacing the app bundle.
                if request.action == fovea_adv_history::Action::CardOn
                    && (self.installer.active() || !owning_app(self.supervisor.as_ref(), &c.stream))
                {
                    return false;
                }
                if c.pending.is_empty()
                    && self
                        .history
                        .as_mut()
                        .is_some_and(|h| h.handle(request, &self.state))
                {
                    history_changed = true;
                    let _ = c.stream.write_all(b"{\"historyResult\":true}\n");
                }
                return false;
            }
            if let Some(update) = c.update.take() {
                changed |= self.agents.accept(update);
                return false;
            }
            true
        });
        if history_changed {
            let mut state = self.state.clone();
            state["history"] = self.history.as_ref().unwrap().status();
            self.replace(state);
        }
        if changed {
            self.refresh_agents()
        }
        self.clients.iter().any(|c| c.lease.is_some())
    }
    pub fn advance_drive(
        &mut self,
        device: &mut crate::runtime::Device<'_, impl crate::runtime::Radio>,
        now: u64,
    ) {
        let manager = self.supervisor.as_ref();
        self.drive
            .advance(device, now, self.installer.active(), |s| {
                owning_app(manager, s)
            })
    }
    pub fn bridge_requested(&self) -> bool {
        self.clients.iter().any(|c| c.bridge.is_some())
    }
    pub fn take_pair(&mut self) -> Option<pairing::Request> {
        let mut selected = None;
        self.clients.retain_mut(|c| {
            let Some(request) = c.pairing.take() else {
                return true;
            };
            if selected.is_none()
                && !self.editing
                && !self.installer.active()
                && request.allowed(&self.state)
                && c.pending.is_empty()
                && c.stream.write_all(b"{\"pair\":\"received\"}\n").is_ok()
            {
                selected = Some(request);
            }
            false
        });
        selected
    }
    // Process the request once, in the same tick as the fresh device check.
    // A receipt acknowledges the transition, not a working audio stream.
    pub fn take_bridge(&mut self, live: &Value, idle: bool) -> Option<bool> {
        let available = idle
            && !self.editing
            && !self.installer.active()
            && !self.history.as_ref().is_some_and(|h| h.pending());
        let mut selected = None;
        self.clients.retain_mut(|c| {
            let Some(request) = c.bridge.take() else {
                return true;
            };
            if available
                && selected.is_none()
                && request.allowed(live)
                && c.pending.is_empty()
                && c.stream.write_all(b"{\"bridge\":\"switching\"}\n").is_ok()
            {
                selected = Some(request.enable);
            }
            false
        });
        selected
    }
    // Each configuration operation owns a short connection. It cannot join
    // a screen lease or enqueue another operation while a save is outstanding.
    pub fn take_edit(&mut self) -> Option<Request> {
        let mut accepted = None;
        for c in &mut self.clients {
            if matches!(c.edit, Edit::Queued(_)) {
                if self.editing || self.installer.active() {
                    c.edit = Edit::Reply(Outcome::Busy);
                    continue;
                }
                if let Edit::Queued(req) = std::mem::replace(&mut c.edit, Edit::Waiting) {
                    self.editing = true;
                    accepted = Some(req);
                }
            }
        }
        accepted
    }
    pub fn finish(&mut self, outcome: Outcome) {
        self.editing = false;
        for c in &mut self.clients {
            if matches!(c.edit, Edit::Waiting) {
                c.edit = Edit::Reply(outcome)
            }
        }
    }
    pub fn frame(&mut self, frame: Value, now: u64) {
        for c in &mut self.clients {
            if let Some((s, end)) = c.lease {
                if now < end
                    && c.pending.is_empty()
                    && Subscription::request(&self.state, s.generation, s.ticket).is_some()
                {
                    c.pending = serde_json::to_vec(
                        &json!({"generation":s.generation,"ticket":s.ticket,"screen":frame}),
                    )
                    .unwrap();
                    c.pending.push(b'\n');
                    c.queued_frame =
                        Some((c.pending.len(), self.state["desk"]["usbSession"].as_u64()));
                }
            }
        }
    }
}
pub struct Socket {
    listener: UnixListener,
    path: PathBuf,
    inode: u64,
}
impl Socket {
    fn bind(dir: &Path, name: &str) -> io::Result<Self> {
        let path = dir.join(name);
        match path.symlink_metadata() {
            Ok(m) => {
                private(&m)?;
                if !m.file_type().is_socket() {
                    return Err(ErrorKind::AlreadyExists.into());
                }
                fs::remove_file(&path)?;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
        let listener = UnixListener::bind(&path)?;
        let inode = path.symlink_metadata()?.ino();
        fs::set_permissions(&path, Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            path,
            inode,
        })
    }
    pub fn accept(&self) -> Option<UnixStream> {
        let (stream, _) = self.listener.accept().ok()?;
        stream.set_nonblocking(true).ok()?;
        let (mut uid, mut gid) = (0, 0);
        // SAFETY: the accepted stream and both output addresses are live.
        if unsafe {
            libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) != 0 || uid != libc::geteuid()
        } {
            return None;
        }
        Some(stream)
    }
}
impl Drop for Socket {
    fn drop(&mut self) {
        if self
            .path
            .symlink_metadata()
            .is_ok_and(|m| m.ino() == self.inode && m.file_type().is_socket())
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}
enum Edit {
    Unused,
    Queued(Request),
    Waiting,
    Reply(Outcome),
    Sent,
}
struct Viewer {
    edit: Edit,
    stop: Option<String>,
    bridge: Option<bridge::Request>,
    pairing: Option<pairing::Request>,
    history: Option<fovea_adv_history::Control>,
    excerpts: Option<String>,
    update: Option<Update>,
    stream: UnixStream,
    input: Vec<u8>,
    pending: Vec<u8>,
    // Original byte count and physical link when a frame was queued.
    queued_frame: Option<(usize, Option<u64>)>,
    lease: Option<(Subscription, u64)>,
    stamp: u64,
}
// Darwin's default Unix stream buffer can split a 43 KB screen line across
// several pump ticks. Prefer one nonblocking write or WouldBlock, including
// when an earlier frame is still queued. This is a hint, not an atomicity
// guarantee: the partial-frame revocation check below remains mandatory.
#[cfg(target_os = "macos")]
fn prepare_screen_writes(stream: &UnixStream) {
    let bytes: libc::c_int = 64 * 1024;
    for option in [libc::SO_SNDBUF, libc::SO_SNDLOWAT] {
        // SAFETY: the stream lives through the call and both options take an int.
        let result = unsafe {
            libc::setsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                option,
                std::ptr::addr_of!(bytes).cast(),
                std::mem::size_of_val(&bytes) as libc::socklen_t,
            )
        };
        if result != 0 {
            break;
        }
    }
}
impl Viewer {
    fn tick(&mut self, state: &Value, line: &[u8], stamp: u64, now: u64) -> io::Result<()> {
        let prior = self.lease.map(|v| v.0);
        self.lease = self.lease.filter(|(s, end)| {
            now < *end && Subscription::request(state, s.generation, s.ticket).is_some()
        });
        let mut buf = [0; MAX_LINE];
        match self.stream.read(&mut buf) {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                for &b in &buf[..n] {
                    if b == b'\n' {
                        let cmd =
                            std::str::from_utf8(&self.input).map_err(|_| ErrorKind::InvalidData)?;
                        if !matches!(self.edit, Edit::Unused) {
                            return Err(ErrorKind::InvalidData.into());
                        }
                        if self.lease.is_none() {
                            if cmd.starts_with("service1:") {
                                let owner =
                                    fovea_adv_core::lifecycle::Service::parse(&state["service"])
                                        .ok_or(ErrorKind::InvalidData)?;
                                if !owner.accepts(cmd) {
                                    return Err(ErrorKind::InvalidData.into());
                                }
                                self.stop = Some(cmd.into());
                                self.input.clear();
                                return Ok(());
                            }
                            if let Some(line) = cmd.strip_prefix("agents:excerpt:") {
                                self.excerpts = Some(line.to_owned());
                                return Ok(());
                            }
                            if cmd.starts_with("excerpt:") {
                                self.excerpts = Some(cmd.to_owned());
                                return Ok(());
                            }
                            if cmd.starts_with("hist1:") {
                                let request = fovea_adv_history::Control::parse(cmd)
                                    .ok_or(ErrorKind::InvalidData)?;
                                self.history = Some(request);
                                return Ok(());
                            }
                            if cmd.starts_with("pair1:") {
                                self.pairing = Some(
                                    pairing::Request::parse(cmd)
                                        .filter(|r| r.allowed(state))
                                        .ok_or(ErrorKind::InvalidData)?,
                                );
                                self.input.clear();
                                return Ok(());
                            }
                            if cmd.starts_with("bridge1:") {
                                let request = bridge::Request::parse(cmd)
                                    .filter(|r| r.allowed(state))
                                    .ok_or(ErrorKind::InvalidData)?;
                                self.bridge = Some(request);
                                self.input.clear();
                                return Ok(());
                            }
                            if let Some(payload) = cmd.strip_prefix("event:") {
                                let item = serde_json::from_str(payload)?;
                                let event =
                                    Event::from_message(&item).ok_or(ErrorKind::InvalidData)?;
                                self.update = Some(Update::Activity(event));
                                return Ok(());
                            }
                            if let Some(raw) = cmd.strip_prefix("agents:clear:") {
                                let generation =
                                    raw.parse::<u64>().map_err(|_| ErrorKind::InvalidData)?;
                                if state["generation"] != generation {
                                    return Err(ErrorKind::InvalidData.into());
                                }
                                self.update = Some(Update::Clear);
                                return Ok(());
                            }
                        }
                        if cmd.starts_with("cfg1:") && self.lease.is_none() {
                            self.edit = match Request::parse(cmd).and_then(|r| {
                                r.check(state)?;
                                Ok(r)
                            }) {
                                Ok(request) => Edit::Queued(request),
                                Err(result) => Edit::Reply(result),
                            };
                            self.input.clear();
                            continue;
                        }
                        self.lease = match cmd.split(':').collect::<Vec<_>>().as_slice() {
                            ["screen", "off"] => None,
                            ["screen", g, t] => Subscription::request(
                                state,
                                g.parse().map_err(|_| ErrorKind::InvalidData)?,
                                t.parse().map_err(|_| ErrorKind::InvalidData)?,
                            )
                            .map(|s| (s, now + 2300)),
                            _ => return Err(ErrorKind::InvalidData.into()),
                        };
                        self.input.clear();
                    } else if self.input.len() >= MAX_LINE {
                        return Err(ErrorKind::InvalidData.into());
                    } else {
                        self.input.push(b)
                    }
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => (),
            Err(e) => return Err(e),
        }
        #[cfg(target_os = "macos")]
        if prior.is_none() && self.lease.is_some() {
            prepare_screen_writes(&self.stream);
        }
        if let Some((size, link)) = self.queued_frame {
            if prior != self.lease.map(|v| v.0) || link != state["desk"]["usbSession"].as_u64() {
                // Never finish a revoked frame or relabel it for a new ticket.
                // If any bytes left the socket, only EOF can delimit the prefix.
                if self.pending.len() != size {
                    return Err(ErrorKind::ConnectionAborted.into());
                }
                self.pending.clear();
                self.queued_frame = None;
            }
        }
        if self.pending.is_empty() {
            match self.edit {
                Edit::Reply(outcome) => {
                    self.pending =
                        serde_json::to_vec(&json!({"configResult":outcome.label()})).unwrap();
                    self.pending.push(b'\n');
                    self.edit = Edit::Sent;
                }
                Edit::Unused if self.stamp != stamp => {
                    self.pending.extend_from_slice(line);
                    self.stamp = stamp
                }
                Edit::Sent => return Err(ErrorKind::ConnectionAborted.into()),
                _ => (),
            }
        }
        if !self.pending.is_empty() {
            match self.stream.write(&self.pending) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => {
                    self.pending.drain(..n);
                    if self.pending.is_empty() {
                        self.queued_frame = None;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => (),
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}
