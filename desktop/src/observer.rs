//! Existing services remain read-only. Configuration uses a fresh same-UID
//! connection, never a queued request that can survive a reconnect.
use fovea_adv_core::edit::{Outcome, Request};
use fovea_adv_core::observer::{snapshot, Lines, Subscription};
use serde_json::{json, Value};
use std::{
    io::{self, ErrorKind, Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

struct Current {
    revision: u64,
    data: Value,
    frame: Option<Value>,
    request: Option<(Subscription, Instant)>,
}

#[derive(Clone)]
pub struct Observer(Arc<Mutex<Current>>);
impl Observer {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Current {
            revision: 1,
            data: json!({"phase":"stopped"}),
            frame: None,
            request: None,
        })))
    }
    fn publish(&self, data: Value) {
        let mut c = self.0.lock().unwrap();
        if c.data == data {
            return;
        }
        if c.data["name"] != data["name"]
            || c.data["generation"] != data["generation"]
            || c.request.is_some_and(|(sub, _)| {
                Subscription::request(&data, sub.generation, sub.ticket).is_none()
            })
        {
            c.request = None;
            c.frame = None;
        } else if c.data["desk"]["usbSession"] != data["desk"]["usbSession"]
            || c.data["desk"]["wired"] != data["desk"]["wired"]
        {
            // Keep the viewer, but never show a buffered frame from the old link.
            c.frame = None;
        }
        c.data = data;
        c.revision += 1;
    }

    pub fn current(&self) -> Value {
        self.0.lock().unwrap().data.clone()
    }
    pub fn service_snapshot(&self) -> (Value, u64) {
        let current = self.0.lock().unwrap();
        (current.data.clone(), current.revision)
    }
    pub fn suspend(&self) {
        let mut c = self.0.lock().unwrap();
        c.request = None;
        c.frame = None;
    }
    pub fn read(&self, since: u64, wanted: Option<(u64, u32)>) -> Value {
        let mut c = self.0.lock().unwrap();
        let desired = wanted.and_then(|(g, t)| Subscription::request(&c.data, g, t));
        let now = Instant::now();
        if desired != c.request.map(|r| r.0) || c.request.is_some_and(|r| r.1 <= now) {
            c.frame = None;
        }
        c.request = desired.map(|s| (s, now + Duration::from_millis(1400)));
        let mut result = json!({"revision":c.revision});
        if since != c.revision {
            result["snapshot"] = c.data.clone()
        }
        if let Some(frame) = c.frame.take() {
            result["frame"] = frame
        }
        result
    }

    fn serve(&self, mut socket: UnixStream, on_change: &impl Fn(Value)) -> io::Result<()> {
        socket.set_read_timeout(Some(Duration::from_millis(100)))?;
        socket.set_write_timeout(Some(Duration::from_millis(300)))?;
        let mut lines = Lines::default();
        let mut buf = [0; 8192];
        let mut tick = Instant::now();
        let mut last_message = Instant::now();
        let mut active = None;
        loop {
            if last_message.elapsed() > Duration::from_secs(34) {
                return Err(ErrorKind::TimedOut.into());
            }
            let request = self
                .0
                .lock()
                .unwrap()
                .request
                .filter(|r| r.1 > Instant::now())
                .map(|r| r.0);
            if request != active
                || (active.is_some() && tick.elapsed() >= Duration::from_millis(800))
            {
                if active.is_some() && active != request {
                    socket.write_all(b"screen:off\n")?;
                }
                if let Some(sub) = request {
                    socket.write_all(sub.command().as_bytes())?;
                }
                active = request;
                tick = Instant::now();
            }
            match socket.read(&mut buf) {
                Ok(0) => return Ok(()),
                Ok(n) => lines.feed(&buf[..n], |msg| {
                    if msg.get("screen").is_some() {
                        let mut c = self.0.lock().unwrap();
                        if let Some((sub, until)) = c.request {
                            if active == Some(sub) && until > Instant::now() {
                                if let Some(frame) = sub.frame(msg) {
                                    c.frame = Some(frame);
                                }
                            }
                        }
                    } else if let Some(data) = snapshot(&msg) {
                        last_message = Instant::now();
                        self.publish(data.clone());
                        on_change(data);
                    }
                })?,
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::TimedOut
                    ) => {}
                Err(e) => return Err(e),
            }
        }
    }
    fn session(&self, path: &Path, on_change: &impl Fn(Value)) {
        if let Ok(stream) = connect(path) {
            let _ = self.serve(stream, on_change);
        }
        let offline = json!({"phase":"stopped"});
        if self.current() != offline {
            self.publish(offline.clone());
            on_change(offline);
        }
    }

    pub fn start(&self, home: &Path, on_change: impl Fn(Value) + Send + 'static) {
        let path = home.join("Library/Caches/com.fovea.adv");
        let observer = self.clone();
        thread::spawn(move || loop {
            observer.session(&path, &on_change);
            thread::sleep(Duration::from_secs(2));
        });
    }
}

pub fn can_clear_agents(state: &Value, generation: u64) -> bool {
    state["generation"] == generation
        && state["agents"]["protocol"] == fovea_adv_core::agent::PROTOCOL
        && state["agents"]["installed"] == true
        && state["agents"]["feed"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
}
pub fn clear_agents(home: &Path, generation: u64) -> io::Result<()> {
    use std::io::BufRead;
    let mut stream = connect(&home.join("Library/Caches/com.fovea.adv"))?;
    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
    stream.set_write_timeout(Some(Duration::from_millis(300)))?;
    let mut line = Vec::new();
    std::io::BufReader::new((&stream).take(65536)).read_until(b'\n', &mut line)?;
    if !line.ends_with(b"\n") || !can_clear_agents(&serde_json::from_slice(&line)?, generation) {
        return Err(ErrorKind::InvalidData.into());
    }
    writeln!(stream, "agents:clear:{generation}")?;
    // The observer snapshot is authoritative. Never clear the UI optimistically.
    let _ = stream.read(&mut [0; 1]);
    Ok(())
}

pub fn configure(home: &Path, request: &Request) -> Result<String, Outcome> {
    let mut stream =
        connect(&home.join("Library/Caches/com.fovea.adv")).map_err(|_| Outcome::Unavailable)?;
    stream
        .set_read_timeout(Some(Duration::from_millis(500)))
        .map_err(|_| Outcome::Unavailable)?;
    stream
        .set_write_timeout(Some(Duration::from_millis(300)))
        .map_err(|_| Outcome::Unavailable)?;
    fovea_adv_core::edit::exchange(&mut stream, request)
}

pub fn pair(home: &Path, request: fovea_adv_core::pairing::Request) -> io::Result<()> {
    control(
        home,
        &request.line(),
        |s| request.allowed(s),
        |msg| msg["pair"] == "received",
    )
}
pub fn bridge(home: &Path, request: fovea_adv_core::bridge::Request) -> io::Result<()> {
    control(
        home,
        &request.line(),
        |s| request.allowed(s),
        |msg| msg["bridge"] == "switching",
    )
}
pub fn history(home: &Path, line: &str) -> io::Result<()> {
    let request = fovea_adv_history::Control::parse(line).ok_or(ErrorKind::InvalidInput)?;
    control(
        home,
        line,
        |s| request.allowed(s),
        |msg| msg["historyResult"] == true,
    )
}
pub fn excerpts(home: &Path, a: &Value, action: &str, revision: u64) -> io::Result<Value> {
    use fovea_adv_core::agent::Excerpt;
    let Some(scope) = a["scope"]
        .as_str()
        .filter(|s| s.len() == 16 && s.bytes().all(|c| c.is_ascii_hexdigit()))
    else {
        return Err(ErrorKind::InvalidInput.into());
    };
    let op = match action {
        "on" | "off" => action.to_owned(),
        "read" => format!("read:{revision}"),
        _ => return Err(ErrorKind::InvalidInput.into()),
    };
    let mut result = Value::Null;
    control(
        home,
        &format!("agents:excerpt:{scope}:{op}"),
        |s| {
            let current = &s["agents"];
            s["verified"] == true
                && current["adapter"] == "native"
                && current["context"] == a["context"]
                && current["scope"] == scope
                && current["excerpts"] == (action != "on")
                && (action != "read" || current["revision"] == revision)
        },
        |msg| {
            let Some(data) = msg.get("excerptResult") else {
                return false;
            };
            result = data.clone();
            true
        },
    )?;
    if action == "read" {
        let rows = result
            .as_array()
            .filter(|v| v.len() <= 12 && v.len() == a["feed"].as_array().map_or(0, Vec::len))
            .ok_or(ErrorKind::InvalidData)?;
        return Ok(rows
            .iter()
            .enumerate()
            .map(|(idx, v)| {
                if a["feed"][idx]["state"] != 4 {
                    return Value::Null;
                }
                v.as_str()
                    .and_then(Excerpt::new)
                    .map_or(Value::Null, |e| e.text().into())
            })
            .collect());
    }
    if result == true {
        Ok(result)
    } else {
        Err(ErrorKind::InvalidData.into())
    }
}
fn control(
    home: &Path,
    line_out: &str,
    allowed: impl Fn(&Value) -> bool,
    mut received: impl FnMut(&Value) -> bool,
) -> io::Result<()> {
    use std::io::BufRead;
    let stream = connect(&home.join("Library/Caches/com.fovea.adv"))?;
    stream.set_read_timeout(Some(Duration::from_millis(800)))?;
    stream.set_write_timeout(Some(Duration::from_millis(300)))?;
    let mut input = std::io::BufReader::new((&stream).take(131072));
    let mut line = Vec::new();
    input.read_until(b'\n', &mut line)?;
    if !line.ends_with(b"\n") || !allowed(&serde_json::from_slice(&line)?) {
        return Err(ErrorKind::InvalidData.into());
    }
    writeln!(&stream, "{line_out}")?;
    loop {
        line.clear();
        input.read_until(b'\n', &mut line)?;
        if !line.ends_with(b"\n") {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        let msg: Value = serde_json::from_slice(&line)?;
        if received(&msg) {
            return Ok(());
        }
        if !allowed(&msg) {
            return Err(ErrorKind::InvalidData.into());
        }
    }
}

fn connect(dir: &Path) -> io::Result<UnixStream> {
    private_socket(dir, "observer.sock")
}
pub fn submit(home: &Path, approval: &[u8; 32], bytes: &[u8]) -> io::Result<()> {
    let mut socket = private_socket(&home.join("Library/Caches/com.fovea.adv"), "update.sock")?;
    socket.set_write_timeout(Some(Duration::from_secs(6)))?;
    socket.set_read_timeout(Some(Duration::from_secs(6)))?;
    fovea_adv_core::install::submit(&mut socket, approval, bytes)
}
pub(crate) use crate::service_peer::private_socket;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    #[test]
    fn cached_pixels_never_cross_usb_loss_or_an_expired_viewer() {
        let viewer = Observer::new();
        let mut data = json!({"generation":7,"phase":"online","verified":true,"binding":"local",
                            "desk":{"screen":true,"recording":0,"wired":true,"usbSession":51}});
        let wanted = Some((7, 8));
        viewer.publish(data.clone());
        viewer.read(0, wanted);
        viewer.0.lock().unwrap().frame = Some(json!("old USB"));
        data["desk"]["wired"] = false.into();
        data["desk"]["usbSession"] = Value::Null;
        viewer.publish(data);
        assert!(viewer.0.lock().unwrap().request.is_some());
        assert!(viewer.read(0, wanted)["frame"].is_null());
        {
            let mut c = viewer.0.lock().unwrap();
            c.frame = Some(json!("late BLE"));
            c.request.as_mut().unwrap().1 = Instant::now();
        }
        assert!(viewer.read(0, wanted)["frame"].is_null());
    }
    #[test]
    fn passive_until_requested_off_on_hide() {
        let observer = Observer::new();
        let (client, mut server) = UnixStream::pair().unwrap();
        server
            .set_read_timeout(Some(Duration::from_millis(800)))
            .unwrap();
        let probe = observer.clone();
        let worker = thread::spawn(move || probe.serve(client, &|_| {}));
        let data = json!({"generation":7,"name":"DOT-123456","phase":"online","statusAt":1,"verified":true,"binding":"local","desk":{"screen":true,"recording":0}});
        writeln!(server, "{data}").unwrap();
        for _ in 0..30 {
            if observer.current()["phase"] == "online" {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let state = observer.read(0, None);
        assert_eq!(state["snapshot"]["name"], "DOT-123456");
        let mut reader = BufReader::new(&server);
        observer.read(0, Some((7, 4)));
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line, "screen:7:4\n");
        // Rapid tab changes may advance the ticket before the next socket read.
        observer.read(0, Some((7, 5)));
        line.clear();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line, "screen:off\n");
        line.clear();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line, "screen:7:5\n");
        observer.suspend();
        line.clear();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line, "screen:off\n");
        drop(server);
        worker.join().unwrap().unwrap();
    }

    #[test]
    fn service_restarts_and_untrusted_socket() {
        use std::{
            fs,
            os::unix::{
                fs::{DirBuilderExt, PermissionsExt},
                net::UnixListener,
            },
            sync::mpsc,
        };
        let dir = std::env::temp_dir().join(format!("adv-check-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let path = dir.join("observer.sock");
        let observer = Observer::new();
        for generation in [4, 5] {
            let listener = UnixListener::bind(&path).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o666)).unwrap();
            assert_eq!(
                connect(&dir).unwrap_err().kind(),
                ErrorKind::PermissionDenied
            );
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
            let probe = observer.clone();
            let (tx, rx) = mpsc::channel();
            let root = dir.clone();
            let worker = thread::spawn(move || probe.session(&root, &|v| tx.send(v).unwrap()));
            let (mut server, _) = listener.accept().unwrap();
            let state = json!({"phase":"online","binding":"local","verified":true,"name":"DOT-000001",
                "generation":generation,"statusAt":123.5,"desk":{"screen":true,"recording":0}});
            writeln!(server, "{state}").unwrap();
            assert_eq!(
                rx.recv_timeout(Duration::from_secs(2)).unwrap()["generation"],
                generation
            );
            assert!(observer.read(0, Some((4, 8)))["frame"].is_null());
            if generation == 5 {
                assert!(observer.0.lock().unwrap().request.is_none());
            }
            drop(server);
            worker.join().unwrap();
            assert_eq!(observer.current(), json!({"phase":"stopped"}));
            assert!(observer.0.lock().unwrap().request.is_none());
            fs::remove_file(&path).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}

#[cfg(test)]
mod service_control {
    use super::*;
    use fovea_adv_core::bridge::Request;
    use std::{
        fs,
        io::{BufRead, BufReader},
        os::unix::{fs::PermissionsExt, net::UnixListener},
    };

    #[test]
    fn history_ignores_legacy_and_expired_clear_but_allows_revocation() {
        // Unix domain socket names have a short limit on macOS.
        let home = Path::new("/tmp").join(fovea_adv_history::new_id().unwrap());
        let root = home.join("Library/Caches/com.fovea.adv");
        fs::create_dir_all(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let path = root.join("observer.sock");
        let listener = UnixListener::bind(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let old = "0123456789abcdef";
        let new = "0123456789abcdee";
        for (protocol, revision, op, expected) in [
            ("", old, "off", false),
            ("H1", new, "clear", false),
            ("H1", new, "off", true),
            ("H1", old, "clear", true),
        ] {
            let client = home.clone();
            let msg = format!("hist1:{old}:{op}");
            let request = msg.clone();
            let job = thread::spawn(move || history(&client, &request));
            let (mut peer, _) = listener.accept().unwrap();
            peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
            let state = json!({"phase":"offline","history":{"protocol":protocol,"revision":revision,"count":1}});
            writeln!(peer, "{state}").unwrap();
            let mut line = String::new();
            BufReader::new(&peer).read_line(&mut line).unwrap();
            if expected {
                assert_eq!(line, format!("{msg}\n"));
                peer.write_all(b"{\"historyResult\":true}\n").unwrap();
            } else {
                assert!(line.is_empty())
            }
            assert_eq!(job.join().unwrap().is_ok(), expected);
        }
        drop(listener);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn pairing_checks_the_live_window_before_sending() {
        let home = Path::new("/tmp").join(fovea_adv_history::new_id().unwrap());
        let root = home.join("Library/Caches/com.fovea.adv");
        fs::create_dir_all(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let path = root.join("observer.sock");
        let listener = UnixListener::bind(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        for (ticket, ack) in [(92, true), (93, false), (93, true)] {
            let client = home.clone();
            let job = thread::spawn(move || {
                pair(
                    &client,
                    fovea_adv_core::pairing::Request {
                        generation: 13,
                        ticket: 93,
                        cancel: false,
                    },
                )
            });
            let (mut peer, _) = listener.accept().unwrap();
            peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
            let state = json!({"generation":13,"phase":"online","verified":false,"binding":"window","voiceReady":false,"voice":{"stage":"idle","pairProtocol":"B1","pairTicket":ticket}});
            writeln!(peer, "{state}").unwrap();
            let mut line = String::new();
            BufReader::new(&peer).read_line(&mut line).unwrap();
            if ticket == 93 {
                assert_eq!(line, "pair1:13:93:start\n");
                if ack {
                    peer.write_all(b"{\"pair\":\"received\"}\n").unwrap();
                }
            } else {
                assert!(line.is_empty());
            }
            drop(peer);
            assert_eq!(job.join().unwrap().is_ok(), ticket == 93 && ack);
        }
        drop(listener);
        fs::remove_dir_all(home).unwrap();
    }
    #[test]
    fn voice_switch_requires_new_snapshot_and_explicit_receipt() {
        let home = std::path::PathBuf::from(format!("/tmp/adv-bridge-{}", std::process::id()));
        let root = home.join("Library/Caches/com.fovea.adv");
        fs::create_dir(&home).unwrap();
        fs::create_dir_all(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let path = root.join("observer.sock");
        let listener = UnixListener::bind(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        for (generation, receipt) in [(18, true), (19, false), (19, true)] {
            let client = home.clone();
            let job = thread::spawn(move || {
                bridge(
                    &client,
                    Request {
                        generation: 19,
                        enable: false,
                    },
                )
            });
            let (mut peer, _) = listener.accept().unwrap();
            peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
            let msg = json!({"generation":generation,"phase":"online","verified":true,"binding":"local",
                "voice":{"protocol":"V1","enabled":true,"stage":"ready"},"voiceReady":true,
                "desk":{"recording":0,"sync":"ready"}});
            writeln!(peer, "{msg}").unwrap();
            let mut request = String::new();
            BufReader::new(&peer).read_line(&mut request).unwrap();
            if generation == 19 {
                assert_eq!(request, "bridge1:19:off\n");
                if receipt {
                    writeln!(peer, "{msg}").unwrap();
                    peer.write_all(b"{\"bridge\":\"switching\"}\n").unwrap();
                }
            } else {
                assert!(request.is_empty())
            }
            drop(peer);
            assert_eq!(job.join().unwrap().is_ok(), generation == 19 && receipt);
        }
        drop(listener);
        fs::remove_dir_all(home).unwrap();
    }
}
