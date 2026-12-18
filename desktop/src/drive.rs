//! File URLs originate exclusively from AppKit. User-selected files are
//! streamed here, never in the observer, the audio loop or the WebView.
use crate::{
    observer::Observer,
    service_peer::{peer_matches, private_socket, Bundle},
};
use fovea_adv_core::drive::{self, Channel, Result, Transport, BLOCK, SEALED};
use serde_json::{json, Value};
use std::{
    ffi::CString,
    fs::{self, OpenOptions},
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt, net::UnixStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
    time::Duration,
};
use tauri::{Manager, WebviewWindow};
use zeroize::Zeroizing;

static JOB: Mutex<()> = Mutex::new(());
static STOP: AtomicBool = AtomicBool::new(false);
static DONE: AtomicU64 = AtomicU64::new(0);
static SIZE: AtomicU64 = AtomicU64::new(0);
pub fn progress(cancel: bool) -> Value {
    if cancel {
        STOP.store(true, Ordering::Relaxed)
    }
    json!({"done":DONE.load(Ordering::Relaxed),"size":SIZE.load(Ordering::Relaxed)})
}
extern "C" {
    fn fovea_drive_panel(
        action: i32,
        english: i32,
        label: *const std::ffi::c_char,
        out: *mut u8,
        len: i32,
    ) -> i32;
}
fn panel(w: &WebviewWindow, english: bool, kind: i32, label: &str) -> Result<Zeroizing<Vec<u8>>> {
    let label = CString::new(label).map_err(|_| "invalid")?;
    let (tx, rx) = std::sync::mpsc::channel();
    w.run_on_main_thread(move || {
        let mut data = Zeroizing::new(vec![0u8; 4096]);
        // SAFETY: both buffers outlive the synchronous main-thread dialog.
        let n = unsafe {
            fovea_drive_panel(
                kind,
                english.into(),
                label.as_ptr(),
                data.as_mut_ptr(),
                data.len() as i32,
            )
        };
        if n > 0 && n as usize <= data.len() {
            data.truncate(n as usize);
            let _ = tx.send(data);
        }
    })
    .map_err(|_| "unavailable")?;
    rx.recv().map_err(|_| "cancelled")
}
enum Link {
    Usb(UnixStream),
    Lan(TcpStream),
}
fn roundtrip(io: &mut (impl Read + Write), data: &[u8], max: usize) -> Result<Vec<u8>> {
    let mut head = (data.len() as u16).to_le_bytes();
    io.write_all(&head)
        .and_then(|_| io.write_all(data))
        .and_then(|_| io.read_exact(&mut head))
        .map_err(|_| "interrupted")?;
    let n = u16::from_le_bytes(head) as usize;
    if n == 0 || n > max {
        return Err("interrupted");
    }
    let mut b = vec![0; n];
    io.read_exact(&mut b).map_err(|_| "interrupted")?;
    Ok(b)
}
impl Transport for Link {
    fn hello(&mut self, h: [u8; 16]) -> Result<([u8; 16], bool)> {
        match self {
            Self::Usb(s) => {
                let mut req = [0; 17];
                req[1..].copy_from_slice(&h);
                let reply = roundtrip(s, &req, 464)?;
                match reply.as_slice() {
                    [0, nonce @ ..] if nonce.len() == 16 => Ok((nonce.try_into().unwrap(), false)),
                    _ => Err("busy"),
                }
            }
            Self::Lan(s) => {
                let mut buf = [0; 20];
                buf[..4].copy_from_slice(b"FAD1");
                buf[4..].copy_from_slice(&h);
                s.write_all(&buf)
                    .and_then(|_| s.read_exact(&mut buf))
                    .map_err(|_| "offline")?;
                if &buf[..4] != b"FAD1" {
                    return Err("auth");
                }
                Ok((buf[4..].try_into().unwrap(), true))
            }
        }
    }
    fn exchange(&mut self, p: &[u8]) -> Result<Vec<u8>> {
        match self {
            Self::Usb(s) => drive::fragments(p, |part| roundtrip(s, part, 464)),
            Self::Lan(s) => roundtrip(s, p, SEALED),
        }
    }
}
fn address(ip: &str) -> Result<Ipv4Addr> {
    let addr = ip.parse::<Ipv4Addr>().map_err(|_| "invalid")?;
    if !addr.is_private() || addr.octets()[3] == 255 {
        return Err("invalid");
    }
    Ok(addr)
}
fn connect(home: &Path, g: u64, u: u64, ip: &str) -> Result<Channel<Link>> {
    let mut socket = private_socket(&home.join("Library/Caches/com.fovea.adv"), "drive.sock")
        .map_err(|_| "unavailable")?;
    let peer = Bundle::current("FoveaADV").map_err(|_| "unavailable")?;
    if !peer_matches(&socket, &peer.service) {
        return Err("auth");
    }
    let mut key = Zeroizing::new([0; 32]);
    socket
        .set_read_timeout(Some(Duration::from_secs(4)))
        .and_then(|_| socket.set_write_timeout(Some(Duration::from_secs(3))))
        .and_then(|_| socket.write_all(&g.to_le_bytes()))
        .and_then(|_| socket.write_all(&u.to_le_bytes()))
        .and_then(|_| socket.read_exact(&mut *key))
        .map_err(|_| "busy")?;
    let io = if ip.is_empty() {
        socket
            .set_read_timeout(Some(Duration::from_secs(23)))
            .map_err(|_| "unavailable")?;
        Link::Usb(socket)
    } else {
        let tcp =
            TcpStream::connect_timeout(&(address(ip)?, drive::PORT).into(), Duration::from_secs(4))
                .map_err(|_| "offline")?;
        let t = Some(Duration::from_secs(6));
        tcp.set_nodelay(true)
            .and_then(|_| tcp.set_read_timeout(t))
            .and_then(|_| tcp.set_write_timeout(t))
            .map_err(|_| "offline")?;
        Link::Lan(tcp)
    };
    let mut nonce = [0; 16];
    getrandom::fill(&mut nonce).map_err(|_| "unavailable")?;
    Channel::open(io, &key, nonce)
}
fn number(data: &[u8]) -> u32 {
    u32::from_le_bytes(data[..4].try_into().unwrap())
}
fn status(p: &[u8]) -> Result<Value> {
    if p.len() < 9 || p[8] > 32 || 9 + p[8] as usize > p.len() {
        return Err("invalid");
    }
    let (ssid, server) = p[9..].split_at(p[8] as usize);
    let ip = Ipv4Addr::new(p[4], p[5], p[6], p[7]);
    Ok(
        json!({"up":p[1]==1,"saved":p[2]==1,"mode":p[3],"ip":ip.to_string(),
        "ssid":String::from_utf8_lossy(ssid),"server":String::from_utf8_lossy(server)}),
    )
}
fn scan(mut d: &[u8]) -> Result<Value> {
    let mut list = vec![];
    while !d.is_empty() {
        let n = d[0] as usize;
        if n == 0 || n > 32 || d.len() < 2 + n {
            return Err("invalid");
        }
        if let Ok(name) = std::str::from_utf8(&d[2..2 + n]) {
            if !name.chars().any(char::is_control) {
                list.push(json!({"name":name,"dbm":d[1] as i8}))
            }
        }
        d = &d[2 + n..];
    }
    Ok(json!(list))
}
fn entries(reply: &[u8]) -> Result<Value> {
    if reply.len() < 2 {
        return Err("invalid");
    }
    let mut d = &reply[2..];
    let mut rows = vec![];
    while !d.is_empty() {
        if d.len() < 6 || d[0] > 1 {
            return Err("invalid");
        }
        let n = d[5] as usize;
        if n == 0 || d.len() < n + 6 {
            return Err("invalid");
        }
        let name = std::str::from_utf8(&d[6..6 + n]).map_err(|_| "invalid")?;
        if name.contains('/') {
            return Err("invalid");
        }
        rows.push(json!({"name":drive::path(name,false)?,"folder":d[0]==1,"size":number(&d[1..])}));
        d = &d[6 + n..];
    }
    if reply[1] != 0 && rows.is_empty() {
        return Err("invalid");
    }
    Ok(json!({"rows":rows,"more":reply[1]!=0}))
}

fn importing<T: Transport>(
    c: &mut Channel<T>,
    token: u32,
    dir: &str,
    local: &Path,
    check: impl Fn() -> Result<()>,
) -> Result<Value> {
    let name = local
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or("invalid")?;
    let target = if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    };
    drive::path(&target, false)?;
    let mut f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(local)
        .map_err(|_| "io")?;
    let meta = f.metadata().map_err(|_| "io")?;
    if !meta.is_file() || meta.len() > u32::MAX as u64 {
        return Err("invalid");
    }
    let size = meta.len();
    SIZE.store(size, Ordering::Relaxed);
    let mut b = (size as u32).to_le_bytes().to_vec();
    b.extend(target.as_bytes());
    c.file(16, token, &b)?;
    let mut block = Zeroizing::new([0; BLOCK]);
    let mut sent = 0;
    while sent < size {
        check()?;
        let n = BLOCK.min((size - sent) as usize);
        f.read_exact(&mut block[..n]).map_err(|_| "io")?;
        c.file(18, token, &block[..n])?;
        sent += n as u64;
        DONE.store(sent, Ordering::Relaxed);
    }
    check()?;
    let after = f.metadata().map_err(|_| "io")?;
    if after.len() != size || after.modified().ok() != meta.modified().ok() {
        return Err("changed");
    }
    c.file(19, token, &[])?;
    Ok(json!({"bytes":size,"name":name}))
}
struct Partial(PathBuf);
impl Drop for Partial {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn exporting<T: Transport>(
    c: &mut Channel<T>,
    token: u32,
    remote: &str,
    dest: &Path,
    check: impl Fn() -> Result<()>,
) -> Result<Value> {
    if dest.try_exists().map_err(|_| "io")? {
        return Err("exists");
    }
    let path = dest.with_file_name(format!(
        ".fovea-{:032x}.part",
        getrandom::u64().map_err(|_| "io")?
    ));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .map_err(|_| "io")?;
    let tmp = Partial(path);
    let head = c.file(15, token, remote.as_bytes())?;
    if head.len() != 5 {
        return Err("invalid");
    }
    let size = number(&head[1..]) as u64;
    SIZE.store(size, Ordering::Relaxed);
    let mut got = 0;
    while got < size {
        check()?;
        let p = c.file(17, token, &[])?;
        let len = p.len() - 1;
        if len == 0 || len > BLOCK || got + len as u64 > size {
            return Err("invalid");
        }
        file.write_all(&p[1..]).map_err(|_| "io")?;
        got += len as u64;
        DONE.store(got, Ordering::Relaxed);
    }
    check()?;
    c.file(19, token, &[])?;
    file.sync_all().map_err(|_| "io")?;
    drop(file);
    check()?;
    let src = CString::new(tmp.0.as_os_str().as_bytes()).map_err(|_| "io")?;
    let dst = CString::new(dest.as_os_str().as_bytes()).map_err(|_| "io")?;
    // SAFETY: both NUL-terminated paths live for the call. Publish only if
    // nobody created the destination while the transfer was in flight.
    if unsafe { libc::renamex_np(src.as_ptr(), dst.as_ptr(), libc::RENAME_EXCL) } != 0 {
        return Err(
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::AlreadyExists {
                "exists"
            } else {
                "io"
            },
        );
    }
    Ok(json!({"bytes":size}))
}
pub fn run(w: WebviewWindow, obs: Observer, english: bool, j: Value) -> Result<Value> {
    let _guard = JOB.try_lock().map_err(|_| "busy")?;
    DONE.store(0, Ordering::Relaxed);
    SIZE.store(0, Ordering::Relaxed);
    STOP.store(false, Ordering::Relaxed);
    let g = j["generation"].as_u64().filter(|n| *n > 0).ok_or("stale")?;
    let action = j["action"].as_str().ok_or("invalid")?;
    let ip = j["ip"].as_str().unwrap_or("");
    let u = if ip.is_empty() {
        j["session"].as_u64().filter(|n| *n > 0).ok_or("stale")?
    } else {
        address(ip)?;
        0
    };
    let check = || {
        if STOP.load(Ordering::Relaxed) {
            return Err("cancelled");
        }
        let s = obs.current();
        let d = &s["desk"];
        if s["verified"] != true
            || s["binding"] != "local"
            || s["generation"] != g
            || d["drive"] != true
            || (u != 0 && d["usbSession"] != u)
            || d["privateScreen"] == true
            || d["wifiBusy"] == true
            || !w.is_visible().unwrap_or(false)
            || w.is_minimized().unwrap_or(true)
        {
            return Err("stale");
        }
        Ok(())
    };
    check()?;
    if !w.is_focused().unwrap_or(false) {
        return Err("unavailable");
    }
    let token = u32::try_from(j["token"].as_u64().unwrap_or(0)).map_err(|_| "invalid")?;
    let remote = j["path"].as_str().unwrap_or("");
    let arg = j["arg"].as_str().unwrap_or("");
    if !ip.is_empty()
        && matches!(
            action,
            "join" | "saved" | "forget" | "leave" | "channel" | "scan"
        )
    {
        return Err("locked");
    }
    if matches!(
        action,
        "import" | "export" | "move" | "mkdir" | "delete" | "list"
    ) {
        drive::path(remote, matches!(action, "list" | "import"))?;
    }
    let mut body = Zeroizing::new(Vec::new());
    let mut local = PathBuf::new();
    match action {
        "join" => {
            if arg.is_empty() || arg.len() > 32 || arg.chars().any(char::is_control) {
                return Err("invalid");
            }
            let pass = panel(&w, english, 1, arg)?;
            if !(8..=63).contains(&pass.len()) || !pass.iter().all(|b| (32..=126).contains(b)) {
                return Err("password");
            }
            body.reserve(98);
            body.push(arg.len() as u8);
            body.extend(arg.as_bytes());
            body.extend_from_slice(&pass);
        }
        "channel" => {
            if !arg.is_empty() {
                if arg.len() > 127
                    || !arg
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"./_-".contains(&b))
                {
                    return Err("invalid");
                }
                panel(&w, english, 4, arg)?;
            }
            body.push(u8::from(!arg.is_empty()));
            body.extend(arg.as_bytes());
        }
        "forget" => {
            panel(&w, english, 2, "")?;
        }
        "delete" => {
            panel(&w, english, 3, remote)?;
        }
        "import" | "export" => {
            let (kind, name) = if action == "import" {
                (10, remote)
            } else {
                (11, remote.rsplit('/').next().ok_or("invalid")?)
            };
            let bytes = panel(&w, english, kind, name)?;
            local = PathBuf::from(std::str::from_utf8(&bytes).map_err(|_| "invalid")?);
            if !local.is_absolute() {
                return Err("invalid");
            }
        }
        "move" => {
            drive::path(arg, false)?;
            body.extend(remote.as_bytes());
            body.push(0);
            body.extend(arg.as_bytes());
        }
        "list" => {
            let offset = u32::try_from(j["offset"].as_u64().unwrap_or(0)).map_err(|_| "invalid")?;
            body.extend(offset.to_le_bytes());
            body.extend(remote.as_bytes());
        }
        "status" | "saved" | "scan" | "leave" | "mount" | "mkdir" | "eject" => (),
        _ => return Err("invalid"),
    }
    check()?;
    let home = w
        .app_handle()
        .path()
        .home_dir()
        .map_err(|_| "unavailable")?;
    let mut c = connect(&home, g, u, ip)?;
    check()?;
    let value = match action {
        "scan" => scan(&c.request(2, &[])?[1..]),
        "mount" => {
            let p = c.request(10, &[])?;
            if p.len() != 21 {
                return Err("invalid");
            }
            Ok(
                json!({"token":number(&p[1..]),"total":u64::from_le_bytes(p[5..13].try_into().unwrap()),
                      "free":u64::from_le_bytes(p[13..21].try_into().unwrap())}),
            )
        }
        "list" => entries(&c.file(11, token, &body)?),
        "import" | "export" => {
            let r = if action == "import" {
                importing(&mut c, token, remote, &local, check)
            } else {
                exporting(&mut c, token, remote, &local, check)
            };
            if r.is_err() {
                let _ = c.file(20, token, &[]);
            }
            r
        }
        "mkdir" | "move" | "delete" | "eject" => {
            let (op, data) = match action {
                "mkdir" => (12, remote.as_bytes()),
                "move" => (13, body.as_slice()),
                "delete" => (14, remote.as_bytes()),
                _ => (21, &[][..]),
            };
            c.file(op, token, data)?;
            Ok(json!(true))
        }
        _ => {
            let op = match action {
                "status" => 1,
                "join" => 3,
                "saved" => 4,
                "leave" => 5,
                "forget" => 6,
                "channel" => 7,
                _ => return Err("invalid"),
            };
            status(&c.request(op, &body)?)
        }
    }?;
    check()?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        net::TcpListener,
        os::fd::OwnedFd,
        process::{Command, Stdio},
    };

    #[test]
    fn addresses_and_directory_entries_are_bounded() {
        for bad in [
            "localhost",
            "localhost:22",
            "192.168.0.1:22",
            "8.8.8.8",
            "127.0.0.1",
            "192.168.1.255",
            "::1",
        ] {
            assert!(address(bad).is_err())
        }
        assert!(address("10.0.2.1").is_ok());
        for bad in [
            &[0, 1][..],
            &[0, 0, 1, 0, 0, 0, 0, 2, 46, 46],
            &[0, 0, 1, 0, 0, 0, 0, 1, 47],
            &[0, 0, 2, 0, 0, 0, 0, 1, 97],
        ] {
            assert!(entries(bad).is_err());
        }
        assert!(status(&[0; 5]).is_err());
        assert!(scan(&[2, 16, 1]).is_err());
    }

    #[test]
    #[ignore = "needs tests/drive_peer.cpp compiled in the integration checkout"]
    fn cpp_drive_roundtrip() {
        let binary = std::env::var("FOVEA_DRIVE_PEER").unwrap();
        // HMAC-SHA256 of the public fixture session [17;32], "Fovea/Drive/1".
        let key = [
            139, 85, 113, 246, 124, 129, 144, 11, 254, 0, 47, 98, 128, 84, 111, 17, 27, 174, 251,
            30, 148, 113, 225, 39, 41, 41, 126, 92, 78, 245, 172, 142,
        ];
        for lan in [false, true] {
            let base =
                std::env::temp_dir().join(format!("drive-{:016x}", getrandom::u64().unwrap()));
            let sd = base.join("sd");
            fs::create_dir_all(&sd).unwrap();
            // A short alias mirrors the ESP32 VFS mount point.
            let alias = PathBuf::from(format!("/tmp/fadv-{:016x}", getrandom::u64().unwrap()));
            std::os::unix::fs::symlink(&sd, &alias).unwrap();
            let (client, peer): (Link, OwnedFd) = if lan {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let c = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
                c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                c.set_nodelay(true).unwrap();
                let s = listener.accept().unwrap().0;
                s.set_nodelay(true).unwrap();
                (Link::Lan(c), s.into())
            } else {
                let (c, s) = UnixStream::pair().unwrap();
                c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                (Link::Usb(c), s.into())
            };
            let mut child = Command::new(&binary)
                .arg(&alias)
                .arg(if lan { "lan" } else { "usb" })
                .stdin(Stdio::from(peer.try_clone().unwrap()))
                .stdout(Stdio::from(peer))
                .spawn()
                .unwrap();
            let mut c = Channel::open(client, &key, [42; 16]).unwrap();
            let net = status(&c.request(1, &[]).unwrap()).unwrap();
            assert_eq!(net["ip"], "192.168.1.60");
            if !lan {
                let nets = scan(&c.request(2, &[]).unwrap()[1..]).unwrap();
                assert_eq!(nets, json!([{"name":"网络","dbm":-44}]));
                assert_eq!(c.request(3, b"\x03netwrongkey"), Err("offline"));
                assert_eq!(
                    status(&c.request(3, b"\x03netexample1").unwrap()).unwrap()["ssid"],
                    "net"
                );
                let settings = status(&c.request(7, b"\x01updates.example/adv").unwrap()).unwrap();
                assert_eq!(settings["mode"], 1);
                assert!(!settings.to_string().contains("example1"));
            } else {
                assert_eq!(c.request(6, &[]), Err("locked"));
            }
            let token = number(&c.request(10, &[]).unwrap()[1..]);
            let data = (0..65853).map(|n| (n * 13) as u8).collect::<Vec<_>>();
            let source = base.join("record.bin");
            fs::write(&source, &data).unwrap();
            c.file(12, token, b"folder").unwrap();
            let result = importing(&mut c, token, "folder", &source, || Ok(())).unwrap();
            assert_eq!(result["bytes"], data.len());
            assert_eq!(fs::read(sd.join("folder/record.bin")).unwrap(), data);
            let list = entries(&c.file(11, token, b"\0\0\0\0folder").unwrap()).unwrap();
            assert_eq!(list["rows"][0]["name"], "record.bin");
            let dest = base.join("out.bin");
            exporting(&mut c, token, "folder/record.bin", &dest, || Ok(())).unwrap();
            assert_eq!(fs::read(&dest).unwrap(), data);
            assert_eq!(
                exporting(&mut c, token, "folder/record.bin", &dest, || Ok(())),
                Err("exists")
            );
            c.file(14, token, b"folder/record.bin").unwrap();
            assert_eq!(
                importing(&mut c, token, "folder", &source, || Err("cancelled")),
                Err("cancelled")
            );
            c.file(20, token, &[]).unwrap();
            assert_eq!(fs::read_dir(&sd).unwrap().count(), 1);
            c.file(14, token, b"folder").unwrap();
            c.file(21, token, &[]).unwrap();
            assert_eq!(c.file(12, token, b"blocked"), Err("missing"));
            drop(c);
            assert!(child.wait().unwrap().success());
            fs::remove_file(alias).unwrap();
            fs::remove_dir_all(base).unwrap();
        }
    }
}
