//! No system devices. Drive the same radio events, signed CDC packets, Unix
//! socket, output clock and acknowledgements consumed by the packaged owner.
use super::{
    ipc::{self, Server},
    runtime::{Connect, Device, Fault, Input, Radio, Result},
    telemetry::Telemetry,
};
use fovea_adv_core::{
    audio::{Player, Route},
    session::{Session, Status},
};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;
use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{symlink, DirBuilderExt, OpenOptionsExt, PermissionsExt},
        io::AsRawFd,
        net::UnixStream,
    },
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    time::Duration,
};
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let dir = PathBuf::from("/tmp").join(format!("adv-{:016x}", getrandom::u64().unwrap()));
        DirBuilder::new().mode(0o700).create(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn json_line(client: &UnixStream) -> Value {
    let mut line = String::new();
    BufReader::new(client).read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}
#[test]
fn leases_across_processes() {
    if let Some(p) = std::env::var_os("ADV_RUST_TEST_DIR") {
        let dir = Path::new(&p);
        assert!(ipc::busy(dir).unwrap());
        assert!(matches!(Server::open(dir),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
        return;
    }
    let root = Temp::new();
    let socket = root.0.join("observer.sock");
    let probe = || {
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::leases_across_processes"])
            .env("ADV_RUST_TEST_DIR", &root.0)
            .output()
            .unwrap();
        assert!(result.status.success());
        assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"))
    };
    assert!(!ipc::busy(&root.0).unwrap());
    assert_eq!(root.0.read_dir().unwrap().count(), 0);
    let lock = OpenOptions::new()
        .mode(0o600)
        .create_new(true)
        .write(true)
        .open(root.0.join("voice.lock"))
        .unwrap();
    assert_eq!(
        unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
        0
    );
    let stale = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)).unwrap();
    probe();
    UnixStream::connect(&socket).unwrap();
    drop(stale);
    drop(lock);
    let mut server = Server::open(&root.0).unwrap();
    probe();
    let client = UnixStream::connect(&socket).unwrap();
    server.pump(1);
    assert_eq!(json_line(&client)["phase"], "searching");
    drop(server);
    assert!(!socket.exists());
    assert!(!ipc::busy(&root.0).unwrap());
}
#[test]
fn private_path_no_symlinks_and_no_key_creation() {
    let t = Temp::new();
    assert!(ipc::key(&t.0, &[0; 16]).is_err());
    let mark = t.0.join("private");
    fs::write(&mark, b"do not replace").unwrap();
    let sock = t.0.join("observer.sock");
    symlink(&mark, &sock).unwrap();
    assert!(Server::open(&t.0).is_err());
    assert_eq!(fs::read(mark).unwrap(), b"do not replace");
    let name = t.0.join("00".repeat(16) + ".key");
    fs::write(&name, [0; 32]).unwrap();
    fs::set_permissions(&name, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(ipc::key(&t.0, &[0; 16]).is_err());
    fs::set_permissions(&name, fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(&name, [0; 33]).unwrap();
    assert!(ipc::key(&t.0, &[0; 16]).is_err());
}
#[test]
fn viewers_are_private_and_expire() {
    let t = Temp::new();
    let mut server = Server::open(&t.0).unwrap();
    let mut state = json!({"generation":9,"phase":"online","verified":true,"binding":"local","name":"DOT-123ABC",
        "statusAt":1,"desk":{"recording":0,"screen":true},"secret":"private","voice":{"stage":"ready"}});
    server.publish(&state);
    let client = || {
        let c = UnixStream::connect(t.0.join("observer.sock")).unwrap();
        c.set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        c
    };
    let (mut a, mut b) = (client(), client());
    server.pump(0);
    assert!(json_line(&a)["secret"].is_null());
    assert!(json_line(&b)["secret"].is_null());
    a.write_all(b"screen:9:").unwrap();
    b.write_all(b"screen:8:4\n").unwrap();
    assert!(!server.pump(1));
    a.write_all(b"3\n").unwrap();
    assert!(server.pump(2));
    server.frame(
        json!({"pixels":"A".repeat(43200),"page":10,"route":"USB"}),
        3,
    );
    // A nonblocking write can be short. Keep pumping until the reader has a frame.
    std::thread::scope(|scope| {
        let rx = scope.spawn(|| json_line(&a));
        while !rx.is_finished() {
            assert!(server.pump(4));
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(rx.join().unwrap()["ticket"], 3);
    });
    b.set_nonblocking(true).unwrap();
    assert!(matches!(b.read(&mut [0]),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
    assert!(!server.pump(2302));
    a.write_all(b"screen:9:4\n").unwrap();
    assert!(server.pump(2400));
    state["voice"]["stage"] = "speaking".into();
    server.publish(&state);
    assert!(!server.pump(2410));
    assert_eq!(json_line(&a)["voice"]["stage"], "speaking");
    a.write_all(b"voice:start:9\n").unwrap();
    server.pump(2420);
    assert_eq!(a.read(&mut [0]).unwrap(), 0);
}

#[cfg(target_os = "macos")]
#[test]
fn screen_stop_during_read_keeps_the_observer_online() {
    for slow_reader in [false, true] {
        let t = Temp::new();
        let mut server = Server::open(&t.0).unwrap();
        let mut state = json!({"generation":9,"phase":"online","verified":true,"binding":"local",
            "name":"DOT-123ABC","statusAt":1,"desk":{"recording":0,"screen":true}});
        server.publish(&state);
        let mut view = UnixStream::connect(t.0.join("observer.sock")).unwrap();
        view.set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        server.pump(0);
        assert_eq!(json_line(&view)["phase"], "online");
        writeln!(view, "screen:9:1").unwrap();
        assert!(server.pump(1));
        server.frame(
            json!({"pixels":"A".repeat(43200),"page":10,"route":"USB"}),
            2,
        );
        assert!(server.pump(2));
        // Cancel after reading a prefix. A slow reader also leaves insufficient
        // room for the next frame, which must not put a partial line on the wire.
        let mut prefix = [0; 1024];
        view.read_exact(&mut prefix).unwrap();
        if slow_reader {
            server.frame(
                json!({"pixels":"B".repeat(43200),"page":11,"route":"USB"}),
                3,
            );
            assert!(server.pump(3));
        }
        writeln!(view, "screen:off").unwrap();
        state["statusAt"] = 2.into();
        server.publish(&state);
        assert!(!server.pump(4));
        let mut reader = BufReader::new(&view);
        let mut frame = prefix.to_vec();
        reader.read_until(b'\n', &mut frame).unwrap();
        assert!(
            frame.ends_with(b"\n"),
            "observer closed after {} bytes",
            frame.len()
        );
        let msg: Value = serde_json::from_slice(&frame).unwrap();
        assert_eq!(msg["ticket"], 1);
        assert_eq!(msg["screen"]["page"], 10);
        let mut status = String::new();
        reader.read_line(&mut status).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&status).unwrap()["statusAt"],
            2
        );
        writeln!(view, "screen:9:2").unwrap();
        assert!(server.pump(5));
        server.frame(
            json!({"pixels":"C".repeat(43200),"page":12,"route":"USB"}),
            6,
        );
        assert!(server.pump(6));
        assert_eq!(json_line(&view)["ticket"], 2);
    }
}
#[derive(Default)]
pub(crate) struct Ble(
    Vec<Vec<u8>>,
    Option<usize>,
    std::collections::VecDeque<Vec<u8>>,
);
impl Radio for Ble {
    fn next<'a>(&mut self, buf: &'a mut [u8; 514]) -> Result<Option<&'a [u8]>> {
        Ok(self.2.pop_front().map(|event| {
            buf[..event.len()].copy_from_slice(&event);
            &buf[..event.len()]
        }))
    }
    fn max_write(&self) -> usize {
        self.1.unwrap_or(96)
    }
    fn send(&mut self, op: u8, id: u8, data: &[u8]) -> Result<()> {
        self.0.push([&[op, id][..], data].concat());
        Ok(())
    }
}
fn mac(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut m = Hmac::<Sha256>::new_from_slice(key).unwrap();
    m.update(data);
    m.finalize().into_bytes().into()
}
pub(crate) fn authenticate() -> (Session, Status, [u8; 32]) {
    handshake(true)
}
fn handshake(voice: bool) -> (Session, Status, [u8; 32]) {
    let (s, st, key, _) = handshake_report(voice);
    (s, st, key)
}
fn handshake_report(voice: bool) -> (Session, Status, [u8; 32], [u8; 72]) {
    handshake_with_output(96, voice, || voice)
}
fn handshake_with_output(
    limit: usize,
    voice: bool,
    mut open: impl FnMut() -> bool,
) -> (Session, Status, [u8; 32], [u8; 72]) {
    let t = Temp::new();
    let key = [17; 32];
    let id = [0xab; 16];
    let challenge = [23; 16];
    let mut f = OpenOptions::new()
        .mode(0o600)
        .write(true)
        .create_new(true)
        .open(t.0.join("ab".repeat(16) + ".key"))
        .unwrap();
    f.write_all(&key).unwrap();
    drop(f);
    let mut status = [0u8; 72];
    status[..4].copy_from_slice(b"DOT2");
    status[4] = 1;
    status[5..21].copy_from_slice(&id);
    status[21..37].copy_from_slice(&challenge);
    status[37..40].copy_from_slice(&mac(&key, &[&b"DOT2/id"[..], &id].concat())[..3]);
    let mut ble = Ble(vec![], Some(limit), Default::default());
    let mut pin = None;
    let mut handshake = Connect::new(1);
    let mut step = |kind, id, data: &[u8]| {
        let result = handshake
            .advance(
                &mut ble,
                &[&[kind, id][..], data].concat(),
                &t.0,
                &mut pin,
                0,
                || {
                    assert_eq!((kind, id), (2, 6));
                    assert_eq!(data[4], 9, "only after the device proof");
                    open()
                },
            )
            .unwrap();
        (result, ble.0.last().unwrap().clone())
    };
    assert_eq!(step(1, 0, b"DOT-ABABAB").1, [1, 5]);
    assert_eq!(step(2, 5, b"DOT2/16000/IMA").1, [1, 6]);
    let proof = step(2, 6, &status).1;
    assert_eq!(proof[..3], [2, 7, b'A']);
    let derive = |role| {
        mac(
            &key,
            &[&b"DOT2"[..], &[role], &id, &challenge, &proof[3..19]].concat(),
        )
    };
    assert_eq!(proof[19..], derive(b'A'));
    status[4] = 9;
    status[40..].copy_from_slice(&derive(b'D'));
    assert_eq!(step(3, 7, &[]).1, [1, 6]);
    if !voice {
        let (s, st) = step(2, 6, &status).0.unwrap();
        assert!(!ble.0.iter().any(|m| m[0] == 3 || m[1] == 4));
        return (s, st, derive(b'S'), status);
    }
    assert_eq!(step(2, 6, &status).1, [3, 2]);
    assert_eq!(step(4, 2, &[]).1, [3, 3]);
    let beat = step(4, 3, &[]).1;
    assert_eq!(beat[..4], [2, 4, 1, 6]);
    let session = derive(b'S');
    assert_eq!(beat[18..], mac(&session, &beat[2..18])[..16]);
    assert_eq!(step(3, 4, &[]).1, [1, 6]);
    status[4] |= 16;
    let (s, st) = step(2, 6, &status).0.unwrap();
    assert_eq!(pin, Some(id));
    (s, st, session, status)
}
pub(crate) fn state() -> [u8; 16] {
    [1, 16, 255, 255, 0, 3, 2, 0, 1, 1, 12, 15, 26, 0, 0, 0]
}
pub(crate) fn config() -> [u8; 464] {
    let mut data = [255; 464];
    data[..16].copy_from_slice(&[1, 1, 12, 0, 26, 0, 0, 0, 0, 0, 0, 210, 25, 5, 0, 210]);
    data
}
#[test]
fn wireless_status_hides_lease_and_rejects_parallel_updates() {
    use fovea_adv_core::{
        install,
        observer::{snapshot, Subscription},
    };
    let (_, s, _) = authenticate();
    let mut t = Telemetry::online(5, &s);
    t.wired(true);
    let mut raw = state();
    raw[11] |= 0x60;
    t.report(9, &raw);
    t.info(&[1, 16, 1, 4, 0, 4, 7, 0, 23, 0, 0, 0, 0x7d, 0x7f, 0, 0]);
    t.config(&config());
    let view = snapshot(&t.data).unwrap();
    assert_eq!(view["desk"]["slot"], "app0");
    for field in ["wifiUpdate", "privateScreen", "wifiBusy"] {
        assert_eq!(view["desk"][field], true);
    }
    assert!(Subscription::request(&view, 5, 1).is_none());
    assert!(install::approval(&view).is_none());
    let mut raw = state();
    raw[2..4].fill(0);
    t.report(9, &raw);
    let view = snapshot(&t.data).unwrap();
    assert!(view["desk"]["privateScreen"].is_null());
    assert!(Subscription::request(&view, 5, 1).is_some());
}
#[test]
fn verified_telemetry_and_revision() {
    let (_, s, _) = authenticate();
    let mut t = Telemetry::online(5, &s);
    t.wired(true);
    let mut raw = state();
    t.report(9, &raw);
    t.report(11, &[1, 16, 3, 0, 6, 0, 0, 0, 2, 3, 3, 2, 3, 3, 2, 0]);
    t.info(&[1, 16, 1, 4, 0, 4, 3, 0, 22, 0, 0, 0, 0, 0, 0, 0]);
    t.battery(80, Route::Usb);
    assert_eq!(t.data["firmware"], "0.4.3");
    assert_eq!(
        t.data["desk"]["routes"],
        json!(["USB", "BLE", "USB", "USB"])
    );
    assert_eq!(t.data["desk"]["slot"], "app0");
    let mut cfg = config();
    cfg[3] = 1;
    t.config(&cfg);
    assert_eq!(t.route(), Route::Ble);
    assert!(!t.needs_config());
    raw[2..4].fill(0);
    raw[12] = 27;
    t.report(9, &raw);
    t.report(9, &state());
    t.config(&config());
    assert!(t.needs_config());
    assert_eq!(t.data["desk"]["revision"], 27);
    assert!(t.data["desk"]["config"].is_null());
    t.wired(false);
    assert_eq!(t.data["desk"]["keyboard"], "unknown");
}

fn packet(kind: u8, sid: u8) -> Vec<u8> {
    let mut raw = vec![1, kind, sid, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    if kind <= 2 {
        raw[8..10].copy_from_slice(&320u16.to_le_bytes())
    }
    if kind == 2 {
        raw.extend_from_slice(&[0, 10, 3, 0]);
        raw.extend_from_slice(&[0; 160]);
    }
    raw
}
fn signed(key: &[u8], kind: u8, seq: u32, data: &[u8]) -> Vec<u8> {
    let mut msg = [
        &b"U4"[..],
        &(data.len() as u16).to_le_bytes(),
        &[kind],
        &seq.to_le_bytes(),
        data,
    ]
    .concat();
    let sig = mac(key, &msg);
    msg.extend_from_slice(&sig[..16]);
    msg
}
fn recv(port: &mut UnixStream, key: &[u8], kind: u8) -> Vec<u8> {
    let mut header = [0u8; 9];
    port.read_exact(&mut header).unwrap();
    assert_eq!(header[..2], *b"H4");
    assert_eq!(header[4], kind);
    let mut body = vec![0; u16::from_le_bytes([header[2], header[3]]) as usize];
    port.read_exact(&mut body).unwrap();
    let mut tag = [0; 16];
    port.read_exact(&mut tag).unwrap();
    assert_eq!(mac(key, &[&header[..], &body].concat())[..16], tag);
    body
}
const OLD_CLOCK_INFO: [u8; 16] = [1, 16, 1, 4, 0, 4, 10, 0, 1, 0, 0, 0, 0x7d, 0xff, 0, 0];
const UTC_CLOCK_INFO: [u8; 16] = [1, 16, 1, 4, 0, 4, 11, 0, 2, 0, 0, 0, 0x7d, 0xff, 1, 0];

#[test]
fn clock_waits_for_info_idle_and_one_minute_then_wraps_local_midnight() {
    let (s, status, session) = handshake(false);
    let mut d = Device::new(Ble::default(), s, &status, Input::Silent("ready"), 9, 0).unwrap();
    let (mut peer, key) = wired(&mut d, &session);
    let never = || panic!("unexpected clock sample");
    d.sync_time(5, never).unwrap();
    d.state.info(&OLD_CLOCK_INFO);
    assert!(d.snapshot()["desk"]["clockValid"].is_null());
    for (name, value, reset) in [
        ("recording", json!(1), json!(0)),
        ("recording", json!(2), json!(0)),
        ("wifiBusy", json!(true), json!(false)),
    ] {
        d.state.data["desk"][name] = value;
        d.sync_time(6, never).unwrap();
        d.state.data["desk"][name] = reset;
    }
    d.sync_time(7, || Some((0, 0))).unwrap();
    d.sync_time(8, || Some((1_704_067_200, 28_800))).unwrap();
    assert_eq!(recv(&mut peer, &key, 4), [5, 128, 112, 0, 0]);
    d.sync_time(60_007, never).unwrap();
    d.sync_time(60_008, || Some((1_704_067_260, -12_600)))
        .unwrap();
    assert_eq!(
        recv(&mut peer, &key, 4),
        [&[5][..], &73_860u32.to_le_bytes()].concat()
    );
}

#[test]
fn utc_clock_switches_from_usb_to_ble_without_a_preview_or_an_edit() {
    let (s, status, session) = handshake(false);
    let mut d = Device::new(Ble::default(), s, &status, Input::Silent("ready"), 9, 0).unwrap();
    let (mut peer, key) = wired(&mut d, &session);
    d.event(&[&[2, 8][..], &UTC_CLOCK_INFO].concat(), 5)
        .unwrap();
    for bad in [
        (1_704_067_199, 0),
        (4_102_444_800, 0),
        (1_704_067_200, -43_260),
        (1_704_067_200, 50_460),
        (1_704_067_200, 1),
    ] {
        d.sync_time(6, || Some(bad)).unwrap();
    }
    assert_eq!(d.snapshot()["desk"]["clockValid"], false);
    let clock = || Some((1_704_067_200, -12_600));
    d.sync_time(7, clock).unwrap();
    let expected = [
        &[5][..],
        &1_704_067_200u32.to_le_bytes(),
        &(-210i16).to_le_bytes(),
    ]
    .concat();
    assert_eq!(recv(&mut peer, &key, 4), expected);
    peer.shutdown(std::net::Shutdown::Both).unwrap();
    d.tick(8, 0, false).unwrap();
    assert_eq!(d.state.route(), Route::Ble);
    let mut ack = state();
    ack[2..4].fill(0);
    ack[11] |= 128;
    d.event(&[&[2, 9][..], &ack].concat(), 9).unwrap();
    assert_eq!(d.snapshot()["desk"]["clockValid"], true);
    d.sync_time(10, clock).unwrap();
    let frame = d.radio().0.last().unwrap();
    let n = frame.len() - 16;
    assert_eq!(&frame[8..n], expected.as_slice());
    assert_eq!(frame[n..], mac(&session, &frame[2..n])[..16]);
    d.sync_time(60_010, || panic!("pending management write"))
        .unwrap();
    d.event(&[3, 14], 60_011).unwrap();
    d.sync_time(60_012, || Some((1_704_067_260, 20_700)))
        .unwrap();
    assert_eq!(&d.radio().0.last().unwrap()[13..15], &345i16.to_le_bytes());
}

fn wired(device: &mut Device<'_, Ble>, session: &[u8]) -> (UnixStream, [u8; 32]) {
    wired_via(device, session, |port| port)
}
fn wired_via<P: crate::runtime::Port + 'static>(
    device: &mut Device<'_, Ble>,
    session: &[u8],
    wrap: impl FnOnce(UnixStream) -> P,
) -> (UnixStream, [u8; 32]) {
    let (port, mut peer) = UnixStream::pair().unwrap();
    port.set_nonblocking(true).unwrap();
    peer.set_write_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    peer.set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    device.open(0, || Some(wrap(port)));
    let nonce = [42; 16];
    let key = mac(session, &nonce);
    // A CDC candidate is never reported as wired until a signed answer.
    peer.write_all(&signed(&[3; 32], 0, 1, &nonce)).unwrap();
    device.tick(1, 0, false).unwrap();
    assert_eq!(device.state.route(), Route::Ble);
    peer.write_all(&signed(&key, 0, 1, &nonce)).unwrap();
    device.tick(2, 0, false).unwrap();
    assert!(recv(&mut peer, &key, 1).is_empty());
    assert_eq!(device.state.route(), Route::Ble);
    let summary = [
        &state()[..],
        &[1, 16, 3, 0, 6, 0, 0, 0, 2, 3, 3, 2, 3, 3, 2, 0],
        &[77],
    ]
    .concat();
    peer.write_all(&signed(&key, 1, 2, &summary)).unwrap();
    device.tick(3, 0, false).unwrap();
    assert_eq!(device.state.route(), Route::Usb);
    assert_eq!(device.snapshot()["battery"], 77);
    assert!(recv(&mut peer, &key, 3).is_empty());
    peer.write_all(&signed(&key, 3, 3, &config())).unwrap();
    device.tick(4, 0, false).unwrap();
    assert_eq!(device.snapshot()["desk"]["sync"], "ready");
    (peer, key)
}
#[test]
fn reconnect_empty_ble_battery_after_signed_usb_does_not_end_the_owner() {
    let (session, status, key) = authenticate();
    let audio = Mutex::new(Player::new(48000).unwrap());
    let mut d = Device::new(Ble::default(), session, &status, Input::Voice(&audio), 1, 0).unwrap();
    assert!(d.radio().0.contains(&vec![1, 15]));
    let (_peer, _) = wired(&mut d, &key);
    let before = d.snapshot()["batteryAt"].clone();
    // The last optional GATT read can complete after the signed USB snapshot.
    d.radio()
        .2
        .extend([vec![2, 15], vec![2, 15, 1, 2], vec![2, 15, 42]]);
    d.tick(20, 0, false).unwrap();
    assert_eq!(d.state.route(), Route::Usb);
    let s = d.snapshot();
    assert_eq!(s["battery"], 77);
    assert_eq!(s["batteryAt"], before);
    assert_eq!(s["batterySource"], "usb");
    assert_eq!(s["desk"]["sync"], "ready");
    assert_eq!(s["voiceReady"], true);
    assert_eq!(s["desk"]["emptyBleBatteryReads"], 1);
    let report = fovea_adv_core::observer::snapshot(s).unwrap();
    assert_eq!(report["desk"]["emptyBleBatteryReads"], 1);
    // Unknown characteristics and a damaged identity still fail closed.
    assert_eq!(d.event(&[2, 16], 21), Err(Fault::Incompatible));
    assert_eq!(d.event(&[2, 6], 22), Err(Fault::Identity));
}

#[test]
fn reconnect_ble_battery_waits_for_a_valid_sample_before_reporting_charge() {
    let (session, status, _) = handshake(false);
    let mut d = Device::new(
        Ble::default(),
        session,
        &status,
        Input::Silent("ready"),
        3,
        0,
    )
    .unwrap();
    for payload in [&[2, 15][..], &[2, 15, 255], &[2, 15, 10, 0]] {
        d.event(payload, 1).unwrap();
        assert!(d.snapshot()["battery"].is_null());
        assert!(d.snapshot()["batteryAt"].is_null());
    }
    d.event(&[2, 15, 0], 2).unwrap();
    assert_eq!(d.snapshot()["battery"], 0);
    let t = d.snapshot()["batteryAt"].clone();
    d.event(&[2, 15], 3).unwrap();
    assert_eq!(d.snapshot()["batteryAt"], t);
    d.event(&[2, 15, 87], 4).unwrap();
    assert_eq!(d.snapshot()["battery"], 87);
    assert_eq!(d.snapshot()["batterySource"], "read");
}

#[test]
fn reconnect_ble_polling_defers_nonessential_reads_until_speech_receipt() {
    let (session, status, _, raw) = handshake_report(true);
    let audio = Mutex::new(Player::new(16000).unwrap());
    let mut d = Device::new(Ble::default(), session, &status, Input::Voice(&audio), 7, 0).unwrap();
    for time in [900, 1800, 2700, 3600, 4500] {
        d.tick(time, 0, false).unwrap();
        d.event(&[3, 4], time + 5).unwrap();
        d.event(&[&[2, 6][..], &raw].concat(), time + 10).unwrap();
    }
    d.radio().0.clear();
    for kind in [1, 2] {
        d.event(
            &[&[2, if kind == 1 { 2 } else { 3 }][..], &packet(kind, 3)].concat(),
            4900,
        )
        .unwrap();
    }
    d.tick(5400, 0, false).unwrap();
    let reads = |d: &mut Device<'_, Ble>| {
        d.radio()
            .0
            .iter()
            .filter(|v| v[0] == 1)
            .map(|v| v[1])
            .collect::<Vec<_>>()
    };
    assert_eq!(reads(&mut d), [6]); // still verify the session
    d.event(&[3, 4], 5401).unwrap();
    d.event(&[&[2, 6][..], &raw].concat(), 5402).unwrap();
    d.event(&[&[2, 2][..], &packet(3, 3)].concat(), 5403)
        .unwrap();
    d.tick(5404, 0, false).unwrap();
    audio.lock().unwrap().render(&mut [0.; 640], 5_405_000_000);
    d.tick(5430, 5_430_000_000, false).unwrap();
    assert_eq!(reads(&mut d), [6]);
    d.event(&[3, 4], 5431).unwrap();
    d.tick(5432, 5_432_000_000, false).unwrap();
    assert_eq!(d.snapshot()["voice"]["stats"]["completed"], 1);
    assert_eq!(reads(&mut d), [6, 9, 11, 15, 8]);
}

// A 240 x 135 screen can queue more than 16 reads of a CDC endpoint. A valid
// ACK at the back of that burst must count while the lease is still live.
#[test]
fn usb_ack_after_screen_budget_stays_on_the_same_link() {
    struct Chunks(UnixStream);
    impl Read for Chunks {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = buf.len().min(64);
            self.0.read(&mut buf[..n])
        }
    }
    impl Write for Chunks {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.write(buf)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.0.flush()
        }
    }
    let (s, status, session) = authenticate();
    let audio = Mutex::new(Player::new(48000).unwrap());
    let mut device = Device::new(Ble::default(), s, &status, Input::Voice(&audio), 9, 0).unwrap();
    let (mut peer, key) = wired_via(&mut device, &session, Chunks);
    let id = device.snapshot()["desk"]["usbSession"].as_u64().unwrap();
    let mut burst = Vec::new();
    // Signed display fragments and then a newer state/route heartbeat.
    for seq in 4..10 {
        burst.extend(signed(&key, 6, seq, &[0xa5; 224]));
    }
    let mut summary = [0; 33];
    summary[..16].copy_from_slice(&state());
    summary[16..32].copy_from_slice(&[1, 16, 4, 0, 6, 0, 0, 0, 2, 3, 3, 2, 3, 3, 2, 0]);
    summary[32] = 0;
    burst.extend(signed(&key, 1, 10, &summary));
    peer.write_all(&burst).unwrap();
    device.tick(1360, 0, false).unwrap();
    device.tick(1364, 0, false).unwrap();
    assert_eq!(device.state.route(), Route::Usb);
    assert_eq!(device.snapshot()["desk"]["usbSession"], id);
    assert_eq!(device.snapshot()["battery"], 0);
    assert_eq!(
        device.snapshot()["desk"]["usbHealth"],
        json!({"drops":0,"lateReads":1})
    );
    assert!(recv(&mut peer, &key, 1).is_empty());
}

#[test]
fn usb_failure_reason_survives_fallback_until_the_ble_session_ends() {
    for reason in ["heartbeat", "newChallenge", "leaseExpired"] {
        let (s, status, session) = authenticate();
        let audio = Mutex::new(Player::new(48000).unwrap());
        let mut device =
            Device::new(Ble::default(), s, &status, Input::Voice(&audio), 9, 0).unwrap();
        let (mut peer, _) = wired(&mut device, &session);
        if reason == "newChallenge" {
            let nonce = [21; 16];
            peer.write_all(&signed(&mac(&session, &nonce), 0, 1, &nonce))
                .unwrap();
        }
        let now = if reason == "leaseExpired" { 1452 } else { 1360 };
        device.tick(now, 0, false).unwrap();
        assert_eq!(device.state.route(), Route::Ble);
        let d = &device.snapshot()["desk"];
        assert!(
            d["usbSession"].is_null() && d["updateProtocol"].is_null() && d["routes"].is_null()
        );
        assert_eq!(
            d["usbHealth"],
            json!({"drops":1,"lateReads":0,"reason":reason,"ackAgeMs":now-3,"pollGapMs":now-4})
        );
        device.tick(now + 10, 0, false).unwrap();
        assert_eq!(device.snapshot()["desk"]["usbHealth"]["drops"], 1);
    }
}

#[test]
fn usb_unplug_mid_speech_then_ble_tail_and_sleep() {
    let (s, status, session) = authenticate();
    let audio = Mutex::new(Player::new(48000).unwrap());
    let mut device = Device::new(Ble::default(), s, &status, Input::Voice(&audio), 9, 0).unwrap();
    let (mut peer, key) = wired(&mut device, &session);
    device.tick(10, 0, true).unwrap();
    let token = recv(&mut peer, &key, 4);
    assert_eq!(token[0], 4);
    assert_ne!(&token[1..], &[0; 4]);
    for k in [1, 2] {
        peer.write_all(&signed(&key, 2, 3 + u32::from(k), &packet(k, 1)))
            .unwrap()
    }
    device.tick(20, 0, true).unwrap();
    assert_eq!(recv(&mut peer, &key, 4), [4, 0, 0, 0, 0]);
    assert_eq!(device.snapshot()["voice"]["stage"], "speaking");
    peer.shutdown(std::net::Shutdown::Both).unwrap();
    drop(peer);
    device.tick(24, 0, false).unwrap();
    assert_eq!(device.state.route(), Route::Ble);
    assert_eq!(device.snapshot()["voice"]["stats"]["aborted"], 1);
    assert_eq!(
        device.snapshot()["desk"]["usbHealth"]["reason"],
        "readError"
    );
    device
        .event(&[&[2, 2][..], &packet(3, 1)].concat(), 25)
        .unwrap();
    assert_eq!(device.snapshot()["voice"]["stage"], "ready");
    let mut output = [1.; 1920];
    audio.lock().unwrap().render(&mut output, 26_000_000);
    assert!(output.iter().all(|sample| *sample == 0.));
    for k in [1, 2, 3] {
        device
            .event(
                &[&[2, if k == 2 { 3 } else { 2 }][..], &packet(k, 2)].concat(),
                30,
            )
            .unwrap()
    }
    device.tick(32, 0, false).unwrap();
    audio.lock().unwrap().render(&mut output, 34_000_000);
    assert!(output.iter().any(|sample| *sample != 0.));
    device.tick(52, 53_999_999, false).unwrap();
    assert!(!device.radio().0.iter().any(|op| op.starts_with(&[2, 4])));
    device.tick(56, 54_000_000, false).unwrap();
    let ack = device.radio().0.last().unwrap();
    assert_eq!(ack[..5], [2, 4, 1, 7, 2]);
    assert_eq!(ack[18..], mac(&session, &ack[2..18])[..16]);
    assert_eq!(device.snapshot()["voice"]["stats"]["completed"], 0);
    device.event(&[3, 4], 57).unwrap();
    assert_eq!(device.snapshot()["voice"]["stats"]["completed"], 1);
    assert_eq!(device.tick(1700, 999_000_000, false), Err(Fault::Offline));
}
#[test]
fn usb_tail_not_copied_to_ble_and_bad_receipt_stops() {
    let (s, status, session) = authenticate();
    let audio = Mutex::new(Player::new(16000).unwrap());
    let mut device = Device::new(Ble::default(), s, &status, Input::Voice(&audio), 10, 0).unwrap();
    let (mut peer, key) = wired(&mut device, &session);
    for k in [1, 2, 3] {
        peer.write_all(&signed(&key, 2, 3 + u32::from(k), &packet(k, 7)))
            .unwrap()
    }
    device.tick(10, 0, false).unwrap();
    audio.lock().unwrap().render(&mut [0.; 640], 10_000_000);
    device.tick(30, 30_000_000, false).unwrap();
    assert_eq!(
        recv(&mut peer, &key, 2),
        [1, 7, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(device.snapshot()["voice"]["stats"]["completed"], 1);
    assert!(!device.radio().0.iter().any(|op| op.starts_with(&[2, 4])));
    let mut bad = [0; 74];
    bad[..6].copy_from_slice(b"\x02\x06DOT2");
    bad[6] = 25;
    assert_eq!(device.event(&bad, 31), Err(Fault::Identity));
}

// Invoke explicitly after packaging. Use a unique test-only firmware version
// to prove the hidden WebView really read this server, never the live owner.
#[test]
#[ignore = "runs a packaged, hidden Tauri window in a disposable home"]
fn isolated_webview() {
    use std::process::Stdio;
    let program = std::env::var_os("FOVEA_AUDIT_APP").expect("package the preview first");
    let home = Temp::new();
    let cache = home.0.join("Library/Caches");
    fs::create_dir_all(&cache).unwrap();
    let mut server = Server::open(&cache.join("com.fovea.adv")).unwrap();
    let (s, status, session) = authenticate();
    let audio = Mutex::new(Player::new(48000).unwrap());
    let mut device = Device::new(Ble::default(), s, &status, Input::Voice(&audio), 23, 0).unwrap();
    let (_peer, _key) = wired(&mut device, &session);
    device
        .event(
            &[2, 8, 1, 16, 1, 4, 0, 4, 77, 0, 22, 0, 0, 0, 0, 0, 0, 0],
            5,
        )
        .unwrap();
    server.publish(device.snapshot());
    // Exercise the shipped Rust adapter under an isolated HOME, using the exact
    // absolute command the packaged service advertises. Never run shell text.
    let service = Path::new(&program)
        .with_file_name("FoveaService")
        .canonicalize()
        .unwrap();
    let config = home.0.join(".codex");
    fs::create_dir(&config).unwrap();
    let cli = |option: &str| {
        let mut cmd = Command::new(&service);
        cmd.env("HOME", &home.0)
            .env("CFFIXED_USER_HOME", &home.0)
            .env("CODEX_HOME", &config)
            .arg(option);
        cmd
    };
    let template = cli("--codex-config").output().unwrap();
    assert!(template.status.success());
    let registry = || crate::codex::Registry::new(&home.0, &config, service.clone());
    registry()
        .prepare("off", fovea_adv_codex::Change::Install)
        .unwrap()
        .commit()
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&template.stdout).unwrap(),
        serde_json::from_slice::<Value>(&fs::read(config.join("hooks.json")).unwrap()).unwrap()
    );
    let diag = cli("--codex-check").output().unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&diag.stdout).unwrap()["native"],
        true
    );
    server.follow(crate::codex::Registry::new(
        &home.0,
        &config,
        service.clone(),
    ));
    server.supervise(service_manager(
        fovea_adv_core::lifecycle::Lifetime::Independent,
    ));
    let mut hook = cli("--codex-hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    hook.stdin
        .take()
        .unwrap()
        .write_all(
            br#"{"hook_event_name":"PermissionRequest","tool_name":"Bash","prompt":"private"}"#,
        )
        .unwrap();
    let since = std::time::Instant::now();
    while hook.try_wait().unwrap().is_none() {
        assert!(since.elapsed() < Duration::from_secs(4));
        server.pump(6);
        std::thread::sleep(Duration::from_millis(4))
    }
    let done = hook.wait_with_output().unwrap();
    assert!(done.status.success() && done.stdout.is_empty() && done.stderr.is_empty());
    server.pump(7);
    assert_eq!(server.agents.status()["feed"][0]["state"], 2);
    assert_eq!(server.agents.status()["feed"][0]["tool"], "Shell");
    println!("PASS packaged Codex hook in temporary HOME");
    let stop = |server: &mut Server, text: &str| {
        let mut hook = cli("--codex-hook")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let raw =
            json!({"hook_event_name":"Stop","last_assistant_message":text,"prompt":"ignored"});
        hook.stdin
            .take()
            .unwrap()
            .write_all(raw.to_string().as_bytes())
            .unwrap();
        let timeout = std::time::Instant::now() + Duration::from_secs(4);
        while hook.try_wait().unwrap().is_none() {
            assert!(std::time::Instant::now() < timeout);
            server.pump(8);
            std::thread::sleep(Duration::from_millis(2));
        }
        let done = hook.wait_with_output().unwrap();
        assert!(done.status.success() && done.stdout.is_empty() && done.stderr.is_empty());
        server.pump(9);
    };
    let request = |server: &mut Server, action: &str| {
        codex::excerpt_request(server, &cache.join("com.fovea.adv"), action).unwrap()
    };
    stop(&mut server, "未启用的合成消息");
    assert_eq!(request(&mut server, "on"), true);
    // This observer belongs to the test executable, not the packaged
    // service. Even after opt-in the shipped hook must send status only.
    stop(&mut server, "合成回复");
    let rev = server.agents.status()["revision"].as_u64().unwrap();
    assert_eq!(
        request(&mut server, &format!("read:{rev}")),
        json!([null, null, null])
    );
    stop(&mut server, "token=fixture");
    assert_eq!(
        request(&mut server, &format!("read:{}", rev + 1))[0],
        Value::Null
    );
    assert_eq!(request(&mut server, "off"), true);
    assert_eq!(server.agents.status()["feed"], json!([]));
    stop(&mut server, "撤回后的合成消息");
    assert_eq!(server.agents.status()["excerpts"], false);
    println!(
        "PASS packaged native registration, status only for a different observer, sensitive marker and revoke"
    );
    let mut child = Command::new(program)
        .arg("--verify-live")
        .env("HOME", &home.0)
        .env("CFFIXED_USER_HOME", &home.0)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(22) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("isolated desktop did not exit")
        }
        assert!(
            !server.pump(start.elapsed().as_millis() as u64),
            "hidden UI requested pixels"
        );
        std::thread::sleep(Duration::from_millis(4));
    }
    let out = child.wait_with_output().unwrap();
    let log = String::from_utf8(out.stdout).unwrap();
    println!("{log}");
    assert!(
        out.status.success()
            && log.contains("passed=true")
            && log.contains("firmware=0.4.77")
            && log.contains("usb=true")
    );
    registry()
        .prepare("native", fovea_adv_codex::Change::Remove)
        .unwrap()
        .commit()
        .unwrap();
    assert_eq!(registry().inspect(), crate::codex::Link::Off);
}

#[test]
fn failed_output_stays_authenticated_without_voice_until_explicit_retry() {
    use crate::owner::Voice;
    use fovea_adv_core::{bridge::Request, observer::snapshot};
    let mut voice = Voice::On;
    let mut attempts = 0;
    let (session, status, secret, _) = handshake_with_output(96, false, || {
        voice
            .open("ready", || {
                attempts += 1;
                None::<()>
            })
            .is_some()
    });
    assert_eq!(attempts, 1);
    assert_eq!(voice, Voice::OutputFailed);
    let mut device = Device::new(
        Ble::default(),
        session,
        &status,
        Input::Silent("ready"),
        9,
        0,
    )
    .unwrap();
    let (mut peer, key) = wired(&mut device, &secret);
    for (mode, error) in [(voice, "output"), (Voice::Interrupted, "stream")] {
        let mut mode = mode;
        assert!(mode
            .open::<()>("ready", || panic!("must not reopen by itself"))
            .is_none());
        mode.silent(&mut device.state, "missingDriver");
        assert!(device.snapshot()["voice"]["error"].is_null());
        mode.silent(&mut device.state, "ready");
        let s = snapshot(device.snapshot()).unwrap();
        assert_eq!(s["phase"], "online");
        assert_eq!(s["desk"]["keyboard"], "USB");
        assert_eq!(s["voice"]["error"], error);
        assert_eq!(s["voiceReady"], false);
        assert!(Request {
            generation: 9,
            enable: true
        }
        .allowed(&s));
    }
    device.tick(950, 0, true).unwrap();
    assert!(recv(&mut peer, &key, 1).is_empty()); // USB status poll, not an audio beat
    assert_eq!(recv(&mut peer, &key, 4)[0], 4);
    assert!(!device.radio().0.iter().any(|m| m.starts_with(&[2, 4])));
    let mut retry = Voice::On;
    let (_, status, _, _) =
        handshake_with_output(96, true, || retry.open("ready", || Some(())).is_some());
    assert!(status.ready());
}

#[test]
fn short_ble_packets_never_start_the_output_or_send_a_beat() {
    let (s, status, secret, _) = handshake_with_output(95, false, || panic!("MTU too small"));
    let mut device = Device::new(
        Ble(vec![], Some(95), Default::default()),
        s,
        &status,
        Input::Silent("ready"),
        9,
        0,
    )
    .unwrap();
    let (_peer, _) = wired(&mut device, &secret);
    let snapshot = device.snapshot();
    assert_eq!(snapshot["voice"]["capacity"], false);
    assert_eq!(snapshot["voice"]["error"], "mtu");
    assert_eq!(snapshot["voiceReady"], false);
    assert!(!fovea_adv_core::bridge::Request {
        generation: 9,
        enable: true
    }
    .allowed(snapshot));
}

#[test]
fn no_driver_or_silent_still_serves_keyboard_and_screen() {
    for (rate, label) in [
        (48000, "ready"),
        (-2, "missingDriver"),
        (-3, "missingChannel"),
        (-4, "conflict"),
        (12345, "unavailable"),
    ] {
        assert_eq!(crate::owner::audio_status(rate), label);
        let (s, status, session) = handshake(false);
        let mut device =
            Device::new(Ble::default(), s, &status, Input::Silent(label), 9, 0).unwrap();
        let (mut peer, key) = wired(&mut device, &session);
        device.tick(10, 0, true).unwrap();
        assert_eq!(recv(&mut peer, &key, 4)[0], 4);
        let snapshot = device.snapshot();
        assert_eq!(snapshot["voiceReady"], false);
        assert_eq!(snapshot["desk"]["keyboard"], "USB");
        assert_eq!(snapshot["voice"]["audio"], label);
        device.tick(950, 0, false).unwrap();
        assert!(!device
            .radio()
            .0
            .iter()
            .any(|m| m.starts_with(&[2, 4]) || m.starts_with(&[3, 2]) || m.starts_with(&[3, 3])));
    }
}

fn black_frame(token: &[u8]) -> Vec<Vec<u8>> {
    let mut rle = [255u8, 0].repeat(249);
    rle.extend_from_slice(&[155, 0]);
    let sum = (0..240 * 135).fold(2166136261u32, |s, _| s.wrapping_mul(16777619));
    rle.chunks(160)
        .enumerate()
        .map(|(i, chunk)| {
            [
                &[245, 1][..],
                token,
                &[1, 0],
                &((i * 160) as u16).to_le_bytes(),
                &(rle.len() as u16).to_le_bytes(),
                &[10, 12],
                &sum.to_le_bytes(),
                chunk,
            ]
            .concat()
        })
        .collect()
}
#[test]
fn mirror_changes_route_discards_old_frames_and_stops() {
    let (s, status, session) = handshake(false);
    let mut device = Device::new(
        Ble::default(),
        s,
        &status,
        Input::Silent("missingDriver"),
        9,
        0,
    )
    .unwrap();
    let (mut peer, key) = wired(&mut device, &session);
    device.tick(10, 0, true).unwrap();
    let start = recv(&mut peer, &key, 4);
    let old = black_frame(&start[1..]);
    for (i, chunk) in old.iter().enumerate() {
        peer.write_all(&signed(&key, 6, 4 + i as u32, chunk))
            .unwrap()
    }
    device.tick(20, 0, true).unwrap();
    let frame = device.frame.take().unwrap();
    assert_eq!(frame["route"], "USB");
    assert_eq!(frame["pixels"], "A".repeat(43200));
    peer.shutdown(std::net::Shutdown::Both).unwrap();
    drop(peer);
    device.tick(24, 0, true).unwrap();
    let command = device.radio().0.last().unwrap();
    assert_eq!(command[..4], [2, 14, b'F', b'4']);
    assert_eq!(command[8], 4);
    assert_eq!(command[13..], mac(&session, &command[2..13])[..16]);
    let fresh = black_frame(&command[9..13]);
    for chunk in old {
        device.event(&[&[2, 9][..], &chunk].concat(), 30).unwrap()
    }
    assert!(device.frame.is_none());
    for chunk in &fresh {
        device.event(&[&[2, 9][..], chunk].concat(), 40).unwrap()
    }
    assert_eq!(device.frame.take().unwrap()["route"], "BLE");
    device.event(&[3, 14], 49).unwrap();
    device.tick(50, 0, false).unwrap();
    assert_eq!(device.radio().0.last().unwrap()[8..13], [4, 0, 0, 0, 0]);
    for chunk in fresh {
        device.event(&[&[2, 9][..], &chunk].concat(), 60).unwrap()
    }
    assert!(device.frame.is_none());
}

mod configuration {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};
    use fovea_adv_core::edit::{exchange, Outcome, Request};
    fn draft() -> [u8; 464] {
        let mut data = config();
        data[2] = 8;
        data[8..12].copy_from_slice(&[110, 0, 1, 210]);
        data[14] = 2;
        for (layer, key, code, arg) in [
            (0, 15, 241, 2),
            (1, 15, 110, 0),
            (2, 16, 241, 3),
            (3, 17, 6, 8),
        ] {
            let off = 16 + 2 * (layer * 56 + key);
            data[off..off + 2].copy_from_slice(&[code, arg]);
        }
        data
    }
    fn request() -> Request {
        Request::save(9, &STANDARD.encode(config()), &STANDARD.encode(draft())).unwrap()
    }
    fn usb_upload(
        device: &mut Device<'_, Ble>,
        peer: &mut UnixStream,
        key: &[u8],
        expected: [u8; 464],
    ) -> Vec<u8> {
        let mut data = vec![];
        let mut tx = None;
        for now in 10..=14 {
            device.tick(now, 0, false).unwrap();
            let body = recv(peer, key, 4);
            if let Some(id) = &tx {
                assert_eq!(&body[1..5], id)
            } else {
                tx = Some(body[1..5].to_vec())
            }
            if now == 14 {
                assert_eq!(body[0], 2);
                assert_eq!(body.len(), 5)
            } else {
                assert_eq!(body[0], 1);
                assert_eq!(u16::from_le_bytes([body[5], body[6]]) as usize, data.len());
                data.extend_from_slice(&body[7..])
            }
        }
        assert_eq!(data, expected);
        device.tick(74, 0, false).unwrap();
        assert!(recv(peer, key, 5).is_empty());
        let mut receipt = tx.unwrap();
        receipt.extend_from_slice(&[1, 27, 0, 0, 0]);
        peer.write_all(&signed(key, 5, 4, &receipt)).unwrap();
        device.tick(78, 0, false).unwrap();
        assert!(recv(peer, key, 3).is_empty());
        assert_eq!(device.snapshot()["desk"]["sync"], "saving");
        assert!(device.completion().is_none());
        data[4] = 27;
        data
    }
    #[test]
    fn socket_usb_and_exact_verified_reply() {
        usb_config_roundtrip(false);
    }
    #[test]
    fn tray_voice_switch_uses_the_confirmed_profile_and_verified_reply() {
        usb_config_roundtrip(true);
    }
    fn usb_config_roundtrip(tray: bool) {
        let t = Temp::new();
        let mut server = Server::open(&t.0).unwrap();
        let (s, status, session) = handshake(false);
        let mut device =
            Device::new(Ble::default(), s, &status, Input::Silent("ready"), 9, 0).unwrap();
        let (mut peer, key) = wired(&mut device, &session);
        server.publish(device.snapshot());
        let stream = UnixStream::connect(t.0.join("observer.sock")).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let (req, expected) = if tray {
            let snapshot = fovea_adv_core::observer::snapshot(device.snapshot()).unwrap();
            let mut hold = config();
            hold[1] = 0;
            (Request::voice_mode(&snapshot, 9, 26, 0).unwrap(), hold)
        } else {
            (request(), draft())
        };
        let task = std::thread::spawn(move || exchange(&mut &stream, &req));
        let mut job = None;
        for _ in 0..500 {
            server.pump(5);
            job = server.take_edit();
            if job.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        device.submit(job.unwrap(), 5).unwrap();
        assert_eq!(device.submit(request(), 6), Err(Outcome::Busy));
        let data = usb_upload(&mut device, &mut peer, &key, expected);
        peer.write_all(&signed(&key, 3, 5, &data)).unwrap();
        device.tick(83, 0, false).unwrap();
        let outcome = device.completion().unwrap();
        assert_eq!(outcome, Outcome::Saved);
        assert_eq!(device.snapshot()["desk"]["config"], STANDARD.encode(data));
        assert_eq!(device.snapshot()["desk"]["revision"], 27);
        server.publish(device.snapshot());
        server.finish(outcome);
        server.pump(84);
        assert_eq!(task.join().unwrap().unwrap(), "saved");
        assert_eq!(device.submit(request(), 86), Err(Outcome::Conflict));
    }
    #[test]
    fn mismatched_readback_requires_reload() {
        let (s, status, session) = handshake(false);
        let mut device =
            Device::new(Ble::default(), s, &status, Input::Silent("ready"), 9, 0).unwrap();
        let (mut peer, key) = wired(&mut device, &session);
        device.submit(request(), 5).unwrap();
        let mut data = usb_upload(&mut device, &mut peer, &key, draft());
        data[2] = 9;
        peer.write_all(&signed(&key, 3, 5, &data)).unwrap();
        device.tick(83, 0, false).unwrap();
        assert_eq!(device.completion(), Some(Outcome::Mismatch));
        assert!(device.snapshot()["desk"]["config"].is_null());
        device.submit(Request::reload(9), 85).unwrap();
        device.tick(88, 0, false).unwrap();
        assert!(recv(&mut peer, &key, 3).is_empty());
        peer.write_all(&signed(&key, 3, 6, &data)).unwrap();
        device.tick(89, 0, false).unwrap();
        assert_eq!(device.completion(), Some(Outcome::Ready));
        assert_eq!(device.snapshot()["desk"]["config"], STANDARD.encode(data));
    }
    #[test]
    fn signed_ble_waits_for_each_write_and_fresh_receipt() {
        let (s, status, session) = handshake(false);
        let mut device =
            Device::new(Ble::default(), s, &status, Input::Silent("ready"), 9, 0).unwrap();
        let mut r = state();
        r[5] = 2;
        device.event(&[&[2, 9][..], &r].concat(), 1).unwrap();
        device.tick(2, 0, false).unwrap();
        assert_eq!(device.radio().0.last().unwrap(), &[1, 12]);
        device
            .event(&[&[2, 12][..], &config()].concat(), 3)
            .unwrap();
        device.submit(request(), 4).unwrap();
        let mut assembled = Vec::new();
        let mut tx = None;
        let mut now = 5;
        for serial in 1..=8u32 {
            device.tick(now, 0, false).unwrap();
            let wire = device.radio().0.last().unwrap();
            assert!(wire.len() <= 98);
            assert_eq!(&wire[..4], &[2, 14, b'F', b'4']);
            assert_eq!(&wire[4..8], &serial.to_le_bytes());
            let n = wire.len() - 16;
            assert_eq!(wire[n..], mac(&session, &wire[2..n])[..16]);
            let body = &wire[8..n];
            if let Some(id) = &tx {
                assert_eq!(&body[1..5], id)
            } else {
                tx = Some(body[1..5].to_vec())
            }
            if serial < 8 {
                assert_eq!(body[0], 1);
                assert_eq!(
                    u16::from_le_bytes([body[5], body[6]]) as usize,
                    assembled.len()
                );
                assembled.extend_from_slice(&body[7..]);
            } else {
                assert_eq!(body[0], 2);
                assert_eq!(body.len(), 5)
            }
            let count = device.radio().0.len();
            device.tick(now + 4, 0, false).unwrap();
            assert_eq!(device.radio().0.len(), count);
            device.event(&[3, 14], now + 8).unwrap();
            now += 10;
        }
        assert_eq!(assembled, draft());
        device.tick(150, 0, false).unwrap();
        assert_eq!(device.radio().0.last().unwrap(), &[1, 13]);
        device
            .event(&[2, 13, 0, 0, 0, 0, 1, 27, 0, 0, 0], 151)
            .unwrap();
        let count = device.radio().0.len();
        device.tick(200, 0, false).unwrap();
        assert_eq!(device.radio().0.len(), count);
        device.tick(220, 0, false).unwrap();
        assert_eq!(device.radio().0.last().unwrap(), &[1, 13]);
        device
            .event(
                &[&[2, 13][..], &tx.unwrap(), &[1, 27, 0, 0, 0]].concat(),
                221,
            )
            .unwrap();
        device.tick(222, 0, false).unwrap();
        assert_eq!(device.radio().0.last().unwrap(), &[1, 12]);
        assembled[4] = 27;
        device
            .event(&[&[2, 12][..], &assembled].concat(), 240)
            .unwrap();
        assert_eq!(device.completion(), Some(Outcome::Saved));
        device
            .event(&[&[2, 9][..], &state()].concat(), 255)
            .unwrap();
        assert_eq!(device.snapshot()["desk"]["revision"], 27);
    }
    #[test]
    fn recording_and_unplug_abort_without_rerouting() {
        for unplug in [false, true] {
            let (s, status, session) = authenticate();
            let audio = Mutex::new(Player::new(16000).unwrap());
            let mut device =
                Device::new(Ble::default(), s, &status, Input::Voice(&audio), 9, 0).unwrap();
            let (mut peer, key) = wired(&mut device, &session);
            device.submit(request(), 5).unwrap();
            device.tick(6, 0, false).unwrap();
            assert_eq!(recv(&mut peer, &key, 4)[0], 1);
            if unplug {
                // Signal EOF explicitly. Dropping a local fd is not itself a
                // synchronous disconnect during concurrent process tests.
                peer.shutdown(std::net::Shutdown::Both).unwrap();
                drop(peer)
            } else {
                device
                    .event(&[&[2, 2][..], &packet(1, 4)].concat(), 7)
                    .unwrap();
            }
            device.tick(8, 0, false).unwrap();
            assert_eq!(
                device.completion(),
                Some(if unplug {
                    Outcome::Unknown
                } else {
                    Outcome::Busy
                })
            );
            assert!(!device.radio().0.iter().any(|op| op.starts_with(&[2, 14])));
        }
    }
}

mod codex {
    use super::*;
    use crate::codex::{forward, Agents, Link, Registry};
    use fovea_adv_core::agent::{Event, Update, HOOKS};

    fn event() -> Update {
        Update::Activity(
            Event::hook(br#"{"hook_event_name":"PermissionRequest","tool_name":"apply_patch"}"#)
                .unwrap(),
        )
    }
    fn enrolled(home: &Path) -> Registry {
        let reg = Registry::new(home, home, home.join("Bob's Fovea ADV.app/FoveaService"));
        let mut template = reg.template().unwrap();
        template["hooks"]["Stop"]
            .as_array_mut()
            .unwrap()
            .push(json!({"hooks":[{"type":"command","command":"other"}]}));
        fs::write(home.join("hooks.json"), template.to_string()).unwrap();
        reg
    }
    pub(super) fn excerpt_request(server: &mut Server, dir: &Path, action: &str) -> Option<Value> {
        let mut client = UnixStream::connect(dir.join("observer.sock")).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        server.pump(10);
        let status = json_line(&client);
        assert!(!status.to_string().contains("合成"));
        let scope = status["agents"]["scope"].as_str().unwrap();
        writeln!(client, "agents:excerpt:{scope}:{action}").unwrap();
        server.pump(11);
        let mut data = String::new();
        BufReader::new(client).read_line(&mut data).unwrap();
        if data.is_empty() {
            return None;
        }
        Some(serde_json::from_str::<Value>(&data).unwrap()["excerptResult"].clone())
    }
    fn active() -> Value {
        json!({"phase":"online","verified":true,"binding":"local","generation":1,
               "name":"DOT-C0DE00","statusAt":1.0})
    }
    #[test]
    fn excerpt_access_follows_the_owner_even_with_a_current_session() {
        use fovea_adv_core::lifecycle::Lifetime;
        let temp = Temp::new();
        let mut s = Server::open(&temp.0).unwrap();
        s.follow(enrolled(&temp.0));
        s.publish(&active());
        let foreign = || {
            let mut wrong = service_manager(Lifetime::Independent);
            wrong.app.set_file_name("different-app");
            wrong
        };
        s.supervise(foreign());
        assert_eq!(excerpt_request(&mut s, &temp.0, "on"), None);
        assert_eq!(s.agents.status()["excerpts"], false);
        s.supervise(service_manager(Lifetime::Independent));
        assert_eq!(excerpt_request(&mut s, &temp.0, "on"), Some(true.into()));
        let scope = s.agents.status()["scope"].as_str().unwrap().to_owned();
        assert!(s.agents.final_event(&format!("{scope}:\"合成\"")));
        s.publish(&active());
        let rev = s.agents.status()["revision"].as_u64().unwrap();
        let read = format!("read:{rev}");
        assert_eq!(
            excerpt_request(&mut s, &temp.0, &read),
            Some(json!(["合成"]))
        );
        s.supervise(service_manager(Lifetime::App)); // right path, different launcher PID
        assert_eq!(excerpt_request(&mut s, &temp.0, &read), None);
        s.supervise(foreign());
        assert_eq!(excerpt_request(&mut s, &temp.0, &read), None);
        // A stale installation can still revoke, but cannot enable or fetch.
        assert_eq!(excerpt_request(&mut s, &temp.0, "off"), Some(true.into()));
        assert_eq!(s.agents.status()["feed"], json!([]));
    }
    #[test]
    fn excerpt_delivery_rechecks_registration_at_stop() {
        use fovea_adv_core::lifecycle::Lifetime;
        // In the child exercise the real hook entry from the same executable
        // as the owner. Neither role touches the user's observer or settings.
        if let Ok(case) = std::env::var("ADV_SYNTHETIC_STOP") {
            let home = std::env::home_dir().unwrap();
            assert_eq!(home.parent(), Some(Path::new("/tmp")));
            assert!(home
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("adv-"));
            let message = match case.as_str() {
                "plain" => "合成回复",
                "sensitive" => "token=synthetic",
                _ => panic!("unexpected scenario"),
            };
            let raw = json!({"hook_event_name":"Stop","last_assistant_message":message,"prompt":"ignored"});
            forward(&home, raw.to_string().as_bytes()).unwrap();
            return;
        }
        let temp = Temp::new();
        let home = &temp.0;
        let bin = std::env::current_exe().unwrap();
        let reg = Registry::new(home, home, bin.clone());
        let cfg = home.join("hooks.json");
        fs::write(&cfg, reg.template().unwrap().to_string()).unwrap();
        let mut s = Server::open(home).unwrap();
        s.supervise(service_manager(Lifetime::Independent));
        s.follow(reg);
        s.publish(&active());
        assert_eq!(excerpt_request(&mut s, home, "on"), Some(true.into()));
        let deliver = |server: &mut Server, case: &str| {
            let mut hook = Command::new(&bin)
                .args([
                    "--exact",
                    "tests::codex::excerpt_delivery_rechecks_registration_at_stop",
                ])
                .env("ADV_SYNTHETIC_STOP", case)
                .env("HOME", home)
                .env("CFFIXED_USER_HOME", home)
                .env("CODEX_HOME", home)
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let start = std::time::Instant::now();
            while hook.try_wait().unwrap().is_none() {
                assert!(start.elapsed() < Duration::from_secs(4));
                server.pump(12);
                std::thread::sleep(Duration::from_millis(2));
            }
            let done = hook.wait_with_output().unwrap();
            assert!(
                done.status.success()
                    && String::from_utf8_lossy(&done.stdout).contains("1 passed;")
            );
            server.pump(13);
        };
        deliver(&mut s, "plain");
        assert_eq!(
            excerpt_request(&mut s, home, "read:1"),
            Some(json!(["合成回复"]))
        );
        deliver(&mut s, "sensitive");
        assert_eq!(
            excerpt_request(&mut s, home, "read:2"),
            Some(json!([null, "合成回复"]))
        );
        // A Stop can race the service's periodic registration check.
        fs::remove_file(cfg).unwrap();
        deliver(&mut s, "plain");
        assert_eq!(
            excerpt_request(&mut s, home, "read:3"),
            Some(json!([null, null, "合成回复"]))
        );
    }
    #[test]
    fn checks_all_six_hooks_without_writing() {
        let t = Temp::new();
        let path = t.0.join("hooks.json");
        let reg = enrolled(&t.0);
        let raw = fs::read(&path).unwrap();
        assert_eq!(reg.inspect(), Link::Native);
        assert_eq!(fs::read(&path).unwrap(), raw);
        assert!(String::from_utf8(raw).unwrap().contains("--codex-hook"));
        let mut config = reg.template().unwrap();
        config["hooks"]["Interrupt"] = json!([]);
        fs::write(&path, config.to_string()).unwrap();
        assert_eq!(reg.inspect(), Link::Invalid);
        let legacy =
            t.0.join("Library/Application Support/com.fovea.adv/codex.py");
        fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        for key in HOOKS {
            config["hooks"][key] = json!([{"hooks":[{"type":"command","command":format!("/usr/bin/python3 -I '{}'",legacy.display()),"timeout":2,"async":true}]}]);
        }
        fs::write(&path, config.to_string()).unwrap();
        assert_eq!(reg.inspect(), Link::Invalid);
        fs::write(&legacy, b"# stub").unwrap();
        assert_eq!(reg.inspect(), Link::Legacy);
        fs::write(&path, "{}").unwrap();
        assert_eq!(reg.inspect(), Link::Off);
        fs::write(&path, "{").unwrap();
        assert_eq!(reg.inspect(), Link::Invalid);
        fs::remove_file(&path).unwrap();
        assert_eq!(reg.inspect(), Link::Off);
        symlink(&legacy, &path).unwrap();
        assert_eq!(reg.inspect(), Link::Invalid);
    }

    #[test]
    fn socket_to_usb_automatic_privacy_and_clear() {
        let t = Temp::new();
        let mut server = Server::open(&t.0).unwrap();
        let (s, status, session) = handshake(false);
        let mut device =
            Device::new(Ble::default(), s, &status, Input::Silent("ready"), 9, 0).unwrap();
        let (mut peer, key) = wired(&mut device, &session);
        server.follow(enrolled(&t.0));
        server.publish(device.snapshot());
        let socket = t.0.join("observer.sock");
        let watcher = UnixStream::connect(&socket).unwrap();
        watcher
            .set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        server.pump(5);
        assert_eq!(json_line(&watcher)["agents"]["installed"], true);
        let raw=br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":"do not forward","prompt":"private"}"#;
        std::thread::scope(|scope| {
            let client = scope.spawn(|| forward(&t.0, &raw[..]));
            let start = std::time::Instant::now();
            while !client.is_finished() {
                assert!(start.elapsed() < Duration::from_secs(2));
                server.pump(6);
                std::thread::sleep(Duration::from_millis(2));
            }
            client.join().unwrap().unwrap();
        });
        server.pump(7);
        let a = json_line(&watcher);
        assert_eq!(a["agents"]["feed"][0]["tool"], "Shell");
        assert_eq!(a["agents"]["feed"][0]["state"], 1);
        assert!(!a.to_string().contains("private"));
        let legacy = |server: &mut Server, bytes: &[u8]| {
            let mut c = UnixStream::connect(&socket).unwrap();
            c.write_all(bytes).unwrap();
            server.pump(8);
            server.pump(9);
        };
        legacy(
            &mut server,
            b"event:{\"source\":1,\"state\":4,\"tool\":\"\",\"text\":\"private\"}\n",
        );
        let a = json_line(&watcher);
        assert_eq!(a["agents"]["feed"][0]["state"], 4);
        assert!(!a.to_string().contains("private"));
        legacy(
            &mut server,
            b"event:{\"source\":2,\"state\":3,\"tool\":\"Web\"}\n",
        );
        legacy(&mut server, b"agents:clear:8\n");
        assert_eq!(server.agents.status()["feed"].as_array().unwrap().len(), 2);
        device.state.data["desk"]["recording"] = 1.into();
        server.agents.relay(|u| device.relay(u, 11)).unwrap();
        device.state.data["desk"]["recording"] = 0.into();
        server.agents.relay(|u| device.relay(u, 12)).unwrap();
        let b = recv(&mut peer, &key, 4);
        assert_eq!(&b[5..], &[1, 4]);
        legacy(&mut server, b"agents:clear:9\n");
        assert_eq!(json_line(&watcher)["agents"]["feed"], json!([]));
        server.agents.relay(|u| device.relay(u, 120)).unwrap();
        assert_eq!(&recv(&mut peer, &key, 4)[5..], &[0, 0]);
    }
    #[test]
    fn keyed_activity_from_hook_to_usb_and_ble() {
        let (s, status, session) = handshake(false);
        let mut device =
            Device::new(Ble::default(), s, &status, Input::Silent("ready"), 9, 0).unwrap();
        let (mut peer, key) = wired(&mut device, &session);
        let mut agents = Agents::default();
        agents.configure(Link::Native);
        agents.observe(&json!({"phase":"online","verified":true,"generation":9,"binding":"local"}));
        let raw = |id: &str, name: &str| {
            json!({"hook_event_name":name,"session_id":id,"tool_name":"apply_patch","prompt":"never-forward"}).to_string()
        };
        let mut info = [1, 16, 1, 4, 0, 4, 14, 0, 1, 0, 0, 0, 0x7d, 255, 3, 0];
        device.state.info(&info);
        let mut ids = Vec::new();
        for (id, name) in [
            ("private-1", "PreToolUse"),
            ("private-2", "PreToolUse"),
            ("private-1", "PermissionRequest"),
        ] {
            let event = Event::hook(raw(id, name).as_bytes()).unwrap();
            assert!(!event.line().contains("private"));
            let parsed =
                Event::from_message(&serde_json::from_str(&event.line()[6..]).unwrap()).unwrap();
            let u = Update::Activity(parsed);
            ids.push(u.task());
            agents.accept(u);
        }
        assert_ne!(ids[0], ids[1]);
        assert_eq!(ids[0], ids[2]);
        assert!(!agents.status().to_string().contains("never-forward"));
        for (i, id) in ids.iter().enumerate() {
            agents
                .relay(|u| device.relay(u, 110 + i as u64 * 110))
                .unwrap();
            let packet = recv(&mut peer, &key, 4);
            assert_eq!(packet[0], 6);
            assert_eq!(packet[6], if i == 2 { 2 } else { 1 });
            assert_eq!(&packet[7..11], &id.to_le_bytes());
            assert_eq!(&packet[11..], b"Edit");
        }
        let u = Update::Activity(Event::hook(raw("private-1", "Stop").as_bytes()).unwrap());
        info[14] = 1;
        device.state.info(&info);
        assert!(device.relay(u, 550).unwrap());
        assert_eq!(recv(&mut peer, &key, 4)[0], 3);
        let (s, status, session) = handshake(false);
        let mut ble =
            Device::new(Ble::default(), s, &status, Input::Silent("ready"), 9, 0).unwrap();
        ble.event(&[&[2, 9][..], &state()].concat(), 1).unwrap();
        ble.event(&[&[2, 12][..], &config()].concat(), 2).unwrap();
        info[14] = 3;
        ble.state.info(&info);
        assert!(ble.relay(u, 3).unwrap());
        let wire = ble.radio().0.last().unwrap();
        let n = wire.len() - 16;
        assert_eq!(wire[n..], mac(&session, &wire[2..n])[..16]);
        assert_eq!(wire[8], 6);
        assert_eq!(&wire[15..19], &ids[0].to_le_bytes());
    }
    #[test]
    fn signed_ble_does_not_interleave_with_management() {
        let (s, status, session) = handshake(false);
        let mut device =
            Device::new(Ble::default(), s, &status, Input::Silent("ready"), 9, 0).unwrap();
        assert!(!device.relay(event(), 0).unwrap());
        device.event(&[&[2, 9][..], &state()].concat(), 1).unwrap();
        device
            .event(&[&[2, 12][..], &config()].concat(), 2)
            .unwrap();
        assert!(device.relay(event(), 3).unwrap());
        let wire = device.radio().0.last().unwrap();
        assert_eq!(wire[8], 3);
        let n = wire.len() - 16;
        assert_eq!(wire[n..], mac(&session, &wire[2..n])[..16]);
        assert_eq!(&wire[13..n], b"\x01\x02Edit");
        assert!(!device.relay(event(), 160).unwrap());
        device.event(&[3, 14], 161).unwrap();
        device
            .submit(fovea_adv_core::edit::Request::reload(9), 162)
            .unwrap();
        assert!(!device.relay(event(), 163).unwrap());
    }
    #[test]
    fn excerpts_are_bound_to_one_registration_and_session() {
        let mut a = Agents::default();
        let mut d = json!({"phase":"online","verified":true,"generation":1,"binding":"local"});
        a.observe(&d);
        a.configure(Link::Legacy);
        assert!(a.status()["scope"].is_null());
        a.configure(Link::Native);
        let token = |a: &Agents| a.status()["scope"].as_str().unwrap().to_string();
        let initial = token(&a);
        assert!(a.request(&format!("{initial}:on")).is_some());
        let enabled = token(&a);
        assert_ne!(initial, enabled);
        assert!(!a.final_event(&format!("{initial}:\"unapproved\"")));
        assert!(a.final_event(&format!("{enabled}:\"仅供测试\"")));
        let rev = a.status()["revision"].as_u64().unwrap();
        assert!(a.request(&format!("{enabled}:read:{}", rev + 1)).is_none());
        assert!(!a.status().to_string().contains("仅供测试"));
        assert_eq!(
            a.request(&format!("{enabled}:read:{rev}")).unwrap().0[0],
            "仅供测试"
        );
        assert!(a.accept(Update::Clear));
        let renewed = token(&a);
        assert_ne!(enabled, renewed);
        assert!(!a.final_event(&format!("{enabled}:\"delayed\"")));
        assert!(a.status()["feed"].as_array().unwrap().is_empty());
        assert!(a.final_event(&format!("{renewed}:\"fresh\"")));
        d["generation"] = 2.into();
        a.observe(&d);
        assert_eq!(a.status()["excerpts"], false);
        assert!(a.status()["feed"].as_array().unwrap().is_empty());
        a.relay(|_| panic!("discarded on disconnect")).unwrap();
        assert!(!a.final_event(&format!("{renewed}:\"old\"")));
    }
    #[test]
    fn drop_queued_event_on_generation_change_or_removal() {
        let mut feed = Agents::default();
        assert!(!feed.accept(event()));
        feed.configure(Link::Native);
        let mut d = json!({"phase":"online","verified":true,"binding":"local","generation":1});
        feed.observe(&d);
        feed.accept(event());
        d["generation"] = 2.into();
        feed.observe(&d);
        feed.relay(|_| panic!("old generation")).unwrap();
        feed.accept(event());
        feed.configure(Link::Off);
        assert!(feed.status()["feed"].as_array().unwrap().is_empty());
        assert!(!feed.accept(event()));
        let mut clear = false;
        feed.relay(|u| {
            clear = matches!(u, Update::Clear);
            Ok(true)
        })
        .unwrap();
        assert!(clear);
        feed.relay(|_| panic!("must not replay events after unlink"))
            .unwrap();
    }
}

mod installation {
    use super::*;
    use fovea_adv_core::{
        edit::{Outcome, Request},
        install,
        observer::{snapshot, Subscription},
    };
    use std::{thread, time::Instant};
    fn info(device: &mut Device<'_, Ble>, package: Option<&[u8]>) {
        let mut data = [2, 8, 1, 16, 1, 4, 0, 4, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        data[10..14].copy_from_slice(&2026121606u32.to_le_bytes());
        if let Some(p) = package {
            data[6..9].copy_from_slice(&p[48..51]);
            data[10..14].copy_from_slice(&p[8..12]);
        }
        device.event(&data, 5).unwrap();
    }
    fn approval(device: &mut Device<'_, Ble>) -> [u8; 32] {
        let view = snapshot(device.snapshot()).unwrap();
        let token = install::approval(&view).unwrap();
        assert_eq!(Some(token), install::approval(device.snapshot()));
        for flag in ["privateScreen", "wifiBusy"] {
            let mut busy = view.clone();
            busy["desk"][flag] = true.into();
            assert_eq!(install::approval(&busy), None);
            assert_eq!(
                Request::reload(view["generation"].as_u64().unwrap()).check(&busy),
                Err(Outcome::Busy)
            );
        }
        token
    }
    fn submit(
        root: &Temp,
        server: &mut Server,
        device: &mut Device<'_, Ble>,
        token: [u8; 32],
        bytes: Vec<u8>,
    ) -> bool {
        let mut stream = UnixStream::connect(root.0.join("update.sock")).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let client = thread::spawn(move || install::submit(&mut stream, &token, &bytes));
        let start = Instant::now();
        while !client.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(6));
            server.installer.advance(device, 6);
            thread::yield_now();
        }
        client.join().unwrap().is_ok()
    }
    fn progress(server: &Server) -> Value {
        let mut state = json!({"phase":"searching","generation":2});
        server.installer.report(&mut state);
        snapshot(&state).unwrap()["update"].clone()
    }
    #[test]
    fn untrusted_or_expired_approval_never_sends_a_header() {
        let t = Temp::new();
        let mut server = Server::open(&t.0).unwrap();
        let (s, status, key) = handshake(false);
        let mut d = Device::new(Ble::default(), s, &status, Input::Silent("ready"), 1, 0).unwrap();
        let (mut peer, _) = wired(&mut d, &key);
        info(&mut d, None);
        let token = approval(&mut d);
        assert!(!submit(&t, &mut server, &mut d, [0; 32], vec![1; 512]));
        assert!(!submit(&t, &mut server, &mut d, token, vec![1; 512]));
        assert!(!server.installer.active());
        let mut stream = UnixStream::connect(t.0.join("update.sock")).unwrap();
        stream.write_all(b"FAU1").unwrap();
        server.installer.advance(&mut d, 10);
        assert!(server.installer.active());
        server.installer.advance(&mut d, 5010);
        assert!(!server.installer.active());
        let mut changed = config();
        changed[2] = 3;
        d.state.config(&changed);
        assert_ne!(token, approval(&mut d));
        d.state.config(&config());
        assert_eq!(token, approval(&mut d));
        d.state.data["desk"]["recording"] = 1.into();
        assert!(install::approval(d.snapshot()).is_none());
        assert!(!submit(&t, &mut server, &mut d, token, vec![1; 512]));
        peer.set_nonblocking(true).unwrap();
        assert_eq!(
            peer.read(&mut [0]).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        drop(server);
        assert!(!t.0.join("update.sock").exists());
    }

    #[test]
    #[ignore = "needs a signed package newer than 0.4.3"]
    fn signed_usb_update_cancel_and_unplug() {
        for cancel in [true, false] {
            let t = Temp::new();
            let mut server = Server::open(&t.0).unwrap();
            let (s, st, k) = handshake(false);
            let mut d = Device::new(Ble::default(), s, &st, Input::Silent("ready"), 1, 0).unwrap();
            let (mut peer, key) = wired(&mut d, &k);
            info(&mut d, None);
            let token = approval(&mut d);
            let bytes = fs::read(std::env::var_os("FOVEA_SIGNED_FIXTURE").unwrap()).unwrap();
            assert!(submit(&t, &mut server, &mut d, token, bytes));
            assert_eq!(recv(&mut peer, &key, 7)[0], 1);
            peer.write_all(&signed(&key, 7, 4, &[1, 0, 0, 0, 0, 0]))
                .unwrap();
            for t in [7, 128] {
                d.tick(t, 0, false).unwrap();
                server.installer.advance(&mut d, t);
            }
            assert_eq!(recv(&mut peer, &key, 7), [2]);
            let reply = if cancel {
                [5, 2, 0, 0, 0, 0]
            } else {
                [2, 0, 0, 0, 0, 0]
            };
            peer.write_all(&signed(&key, 7, 5, &reply)).unwrap();
            d.tick(129, 0, false).unwrap();
            server.installer.advance(&mut d, 129);
            if cancel {
                assert_eq!(progress(&server)["reason"], "cancel");
                peer.set_nonblocking(true).unwrap();
                assert_eq!(
                    peer.read(&mut [0]).unwrap_err().kind(),
                    std::io::ErrorKind::WouldBlock
                );
            } else {
                assert_eq!(recv(&mut peer, &key, 7)[0], 3);
                peer.shutdown(std::net::Shutdown::Both).unwrap();
                d.tick(130, 0, false).unwrap();
                server.installer.advance(&mut d, 130);
                assert_eq!(progress(&server)["reason"], "usb");
                assert_eq!(d.state.route(), Route::Ble);
                assert!(install::approval(d.snapshot()).is_none());
                assert!(!d.radio().0.iter().any(|m| m.starts_with(&[2, 14])));
            }
            assert!(!server.installer.active());
        }
    }
    #[test]
    #[ignore = "needs a signed package newer than 0.4.3"]
    fn signed_usb_update_stops_when_the_device_updater_appears() {
        for flag in [32, 64] {
            let t = Temp::new();
            let mut server = Server::open(&t.0).unwrap();
            let (s, st, k) = handshake(false);
            let mut d = Device::new(Ble::default(), s, &st, Input::Silent("ready"), 1, 0).unwrap();
            let (mut peer, key) = wired(&mut d, &k);
            info(&mut d, None);
            let token = approval(&mut d);
            let bytes = fs::read(std::env::var_os("FOVEA_SIGNED_FIXTURE").unwrap()).unwrap();
            assert!(submit(&t, &mut server, &mut d, token, bytes));
            assert_eq!(recv(&mut peer, &key, 7)[0], 1);
            peer.write_all(&signed(&key, 7, 4, &[1, 0, 0, 0, 0, 0]))
                .unwrap();
            for now in [7, 128] {
                d.tick(now, 0, false).unwrap();
                server.installer.advance(&mut d, now);
            }
            assert_eq!(recv(&mut peer, &key, 7), [2]);
            // The confirmation reply and the state change reach the same
            // service tick. Never deliver a block under the older approval.
            peer.write_all(&signed(&key, 7, 5, &[2, 0, 0, 0, 0, 0]))
                .unwrap();
            d.tick(129, 0, false).unwrap();
            let mut report = state();
            report[11] |= flag;
            d.event(&[&[2, 9][..], &report].concat(), 129).unwrap();
            assert!(install::approval(d.snapshot()).is_none());
            server.installer.advance(&mut d, 129);
            peer.set_nonblocking(true).unwrap();
            assert!(
                matches!(peer.read(&mut [0]),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock),
                "unexpected USB data after state flag {flag}"
            );
            assert_eq!(progress(&server)["reason"], "busy");
            assert!(!server.installer.active());
        }
    }
    #[test]
    #[ignore = "needs a signed package and host C++ receiver with 0.4.3 build number"]
    fn signed_usb_update() {
        round_trip(false);
    }

    #[test]
    #[ignore = "scripts/check_update_path.py supplies an isolated Tauri client and HTTPS channel"]
    fn https_window_usb() {
        round_trip(true);
    }

    // The window has its own home and can only reach this test's Unix sockets.
    // Hold the simulated device clock at each milestone until WebKit renders it.
    struct Window {
        child: std::process::Child,
        home: PathBuf,
    }
    impl Window {
        fn launch(home: &Path) -> Self {
            let child = Command::new(std::env::var_os("FOVEA_TEST_WINDOW").unwrap())
                .current_dir(home)
                .env("HOME", home)
                .env("CFFIXED_USER_HOME", home)
                .env("TMPDIR", home)
                .env("CODEX_HOME", home.join(".codex"))
                .env("FOVEA_TEST_HOME", home)
                .spawn()
                .unwrap();
            Self {
                child,
                home: home.to_owned(),
            }
        }
        fn wait(&mut self, server: &mut Server, state: &Value, now: u64, step: &str) {
            server.publish(state);
            let start = Instant::now();
            let marker = self.home.join(step);
            loop {
                assert!(!server.pump(now));
                if marker.is_file() {
                    return;
                }
                assert!(
                    self.child.try_wait().unwrap().is_none(),
                    "window quit before {step}"
                );
                assert!(
                    start.elapsed() < Duration::from_secs(18),
                    "window did not show {step}"
                );
                thread::sleep(Duration::from_millis(5));
            }
        }
        fn finish(&mut self) {
            let start = Instant::now();
            while self.child.try_wait().unwrap().is_none() {
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "window did not exit"
                );
                thread::sleep(Duration::from_millis(5));
            }
            assert!(self.child.wait().unwrap().success());
        }
    }
    impl Drop for Window {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    fn round_trip(online: bool) {
        use std::process::Stdio;
        let home = Temp::new();
        let t = Temp(home.0.join("Library/Caches/com.fovea.adv"));
        fs::create_dir_all(t.0.parent().unwrap()).unwrap();
        let mut server = Server::open(&t.0).unwrap();
        let (s, st, k, report) = handshake_report(false);
        let mut d = Device::new(Ble::default(), s, &st, Input::Silent("ready"), 1, 0).unwrap();
        let (mut peer, key) = wired(&mut d, &k);
        info(&mut d, None);
        let token = approval(&mut d);
        let data = fs::read(std::env::var_os("FOVEA_SIGNED_FIXTURE").unwrap()).unwrap();
        let mut window = online.then(|| Window::launch(&home.0));
        if let Some(app) = &mut window {
            app.wait(&mut server, d.snapshot(), 6, "cancelled");
            server.installer.advance(&mut d, 6);
            assert!(
                !server.installer.active(),
                "request submitted before confirmation"
            );
            fs::write(home.0.join("retry"), []).unwrap();
            let start = Instant::now();
            while progress(&server)["stage"] != "confirm" {
                assert!(!server.pump(6));
                server.installer.advance(&mut d, 6);
                assert!(app.child.try_wait().unwrap().is_none());
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "no U1 submission"
                );
                thread::sleep(Duration::from_millis(2));
            }
            app.wait(&mut server, d.snapshot(), 6, "confirm");
        } else {
            let mut corrupt = data.clone();
            *corrupt.last_mut().unwrap() ^= 1;
            assert!(!submit(&t, &mut server, &mut d, token, corrupt));
            let mut old = token;
            old[0] ^= 1;
            assert!(!submit(&t, &mut server, &mut d, old, data.clone()));
            assert!(submit(&t, &mut server, &mut d, token, data.clone()));
        }
        server.publish(d.snapshot());
        let viewer = UnixStream::connect(t.0.join("observer.sock")).unwrap();
        assert!(!server.pump(6));
        let live = json_line(&viewer);
        assert_eq!(live["update"]["stage"], "confirm");
        assert!(install::approval(&live).is_none());
        assert!(Subscription::request(&live, 1, 1).is_none());
        assert_eq!(Request::reload(1).check(&live), Err(Outcome::Busy));
        assert!(!submit(&t, &mut server, &mut d, token, data.clone()));
        let mut cpp = Command::new(std::env::var_os("FOVEA_TEST_PEER").unwrap())
            .arg("peer")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = cpp.stdin.take().unwrap();
        let mut output = cpp.stdout.take().unwrap();
        let (mut t, mut beat, mut seq, mut checked) = (6u64, 2, 4, 0);
        let (mut bytes, mut blocks, mut checks) = (0, 0, 0);
        let mut shown = [false; 2];
        loop {
            let body = recv(&mut peer, &key, 7);
            let status = progress(&server);
            if let Some(app) = &mut window {
                for (i, step) in ["write", "verify"].into_iter().enumerate() {
                    if !shown[i]
                        && status["stage"] == step
                        && status["percent"].as_u64().unwrap() >= 25
                    {
                        app.wait(&mut server, d.snapshot(), t, step);
                        shown[i] = true;
                    }
                }
            }
            match body[0] {
                1 => assert_eq!(body[1..], data[..128]),
                2 => assert!(matches!(
                    status["stage"].as_str(),
                    Some("confirm" | "verify")
                )),
                3 => {
                    assert_eq!(status["stage"], "write");
                    assert_eq!(status["bytes"], bytes);
                    assert_eq!(body[1..5], (bytes as u32).to_le_bytes());
                    assert_eq!(body[5..], data[128 + bytes..128 + bytes + body.len() - 5]);
                    bytes += body.len() - 5;
                    blocks += 1;
                }
                4 => assert_eq!(bytes, data.len() - 128),
                5 => assert_eq!(status["stage"], "restart"),
                _ => panic!("unexpected update command"),
            }
            input.write_all(&[body.len() as u8]).unwrap();
            input.write_all(&body).unwrap();
            let mut reply = [0u8; 6];
            output.read_exact(&mut reply).unwrap();
            assert_eq!(reply[1], 0);
            if body[0] == 5 {
                assert_eq!(reply[0], 4);
                // Simulate a device that reboots before its commit receipt arrives.
                break;
            }
            if reply[0] == 3 {
                checks += 1
            }
            peer.write_all(&signed(&key, 7, seq, &reply)).unwrap();
            seq += 1;
            let wait = match reply[0] {
                1 => 120,
                3 if (u32::from_le_bytes(reply[2..6].try_into().unwrap()) as usize) < bytes => 50,
                _ => 0,
            };
            for advance in [4, wait].into_iter().filter(|dt| *dt > 0) {
                t += advance;
                assert!(t < 90000);
                if t - checked >= 900 {
                    d.event(&[&[2, 6][..], &report].concat(), t).unwrap();
                    checked = t;
                }
                d.tick(t, 0, false).unwrap();
                if t - beat >= 360 {
                    assert!(recv(&mut peer, &key, 1).is_empty());
                    beat = t;
                    let msg = [&state()[..], &[0; 17]].concat();
                    peer.write_all(&signed(&key, 1, seq, &msg)).unwrap();
                    seq += 1;
                }
                server.installer.advance(&mut d, t);
            }
        }
        drop(input);
        assert!(cpp.wait().unwrap().success());
        assert_eq!(bytes, data.len() - 128);
        assert_eq!(blocks, bytes.div_ceil(192));
        assert_eq!(checks, 1 + bytes.div_ceil(4096));
        drop(peer);
        drop(d);
        server.installer.offline(t + 500);
        assert_eq!(progress(&server)["stage"], "restart");
        if let Some(app) = &mut window {
            assert_eq!(shown, [true; 2]);
            app.wait(
                &mut server,
                &json!({"phase":"searching","generation":2}),
                t + 500,
                "restart",
            );
        }
        let (s, status, k) = handshake(false);
        let mut next =
            Device::new(Ble::default(), s, &status, Input::Silent("ready"), 2, 0).unwrap();
        let (_peer, _key) = wired(&mut next, &k);
        server.installer.advance(&mut next, t + 1800);
        assert_eq!(progress(&server)["stage"], "restart");
        info(&mut next, Some(&data));
        let mut report = state();
        report[11] = 23;
        next.event(&[&[2, 9][..], &report].concat(), t + 1900)
            .unwrap();
        assert_ne!(approval(&mut next), token);
        server.installer.advance(&mut next, t + 2000);
        let result = progress(&server);
        assert_eq!(result["stage"], "complete");
        assert_eq!(
            result["build"],
            u32::from_le_bytes(data[8..12].try_into().unwrap())
        );
        assert!(!server.installer.active());
        if let Some(app) = &mut window {
            app.wait(&mut server, next.snapshot(), t + 2000, "complete");
            app.finish();
        }
        println!("PASS signed service socket and C++ receiver: {bytes} bytes, {blocks} blocks, {} verify polls, missing commit receipt, fresh app1 and exact config",checks-1);
    }
}

#[test]
fn bridge_switch_rechecks_audio_after_socket_request() {
    use fovea_adv_core::bridge::Request;
    let temp = Temp::new();
    let mut server = Server::open(&temp.0).unwrap();
    for enabled in [false, true] {
        let (session, status, key) = handshake(enabled);
        let audio = Mutex::new(Player::new(48000).unwrap());
        let input = if enabled {
            Input::Voice(&audio)
        } else {
            Input::Silent("ready")
        };
        let generation = 12 + u64::from(enabled);
        let mut device =
            Device::new(Ble::default(), session, &status, input, generation, 0).unwrap();
        let (_peer, _wirekey) = wired(&mut device, &key);
        server.publish(device.snapshot());
        let request = Request {
            generation,
            enable: !enabled,
        };
        let client = |server: &mut Server, request: Request| {
            let mut stream = UnixStream::connect(temp.0.join("observer.sock")).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            server.pump(5);
            let live = json_line(&stream);
            assert_eq!(live["voice"]["protocol"], "V1");
            writeln!(stream, "{}", request.line()).unwrap();
            server.pump(6);
            stream
        };
        for bad in [
            Request {
                generation: generation - 1,
                ..request
            },
            Request {
                enable: enabled,
                ..request
            },
        ] {
            let mut old = client(&mut server, bad);
            assert!(!server.bridge_requested());
            assert_eq!(old.read(&mut [0]).unwrap(), 0);
        }
        let mut racing = client(&mut server, request);
        assert!(server.bridge_requested());
        // The latest private telemetry may be newer than the last broadcast.
        device.state.data["desk"]["recording"] = 1.into();
        assert_eq!(server.take_bridge(device.snapshot(), true), None);
        assert_eq!(racing.read(&mut [0]).unwrap(), 0);
        device.state.data["desk"]["recording"] = 0.into();
        let mut busy = client(&mut server, request);
        assert_eq!(server.take_bridge(device.snapshot(), false), None);
        assert_eq!(busy.read(&mut [0]).unwrap(), 0);
        let good = client(&mut server, request);
        assert!(device.idle_for_bridge());
        assert_eq!(server.take_bridge(device.snapshot(), true), Some(!enabled));
        assert_eq!(json_line(&good), json!({"bridge":"switching"}));
        assert_eq!(server.take_bridge(device.snapshot(), true), None);
        assert!(!server.bridge_requested());
    }
}

#[test]
#[ignore = "requires packaged Swift helper, installed model and synthetic firmware frames"]
fn synthetic_usb_speech() {
    use fovea_adv_history::{Control, Store};
    let locale = std::env::var("ADV_FIXTURE_LOCALE").unwrap();
    let keyword = std::env::var("ADV_FIXTURE_KEYWORD").unwrap();
    let helper = PathBuf::from(std::env::var_os("ADV_FIXTURE_HELPER").unwrap());
    let frames = fs::read(std::env::var_os("ADV_FIXTURE_FRAMES").unwrap()).unwrap();
    let home = Temp::new();
    let root = home.0.canonicalize().unwrap();
    fs::create_dir_all(root.join("Library/Application Support")).unwrap();
    let mut history = crate::history::History::with_helper(root.clone(), helper).unwrap();
    let (s, status, session, report) = handshake_report(true);
    let output = fovea_adv_core::audio::Playback::new(48000).unwrap();
    let audio = &output.player;
    output.render(&mut [0.; 64], 1, 1_000_000, 1_000_000);
    let mut device = Device::new(Ble::default(), s, &status, Input::Voice(audio), 10, 0).unwrap();
    let (mut peer, key) = wired(&mut device, &session);
    let mut snapshot = device.snapshot().clone();
    history.observe(&snapshot);
    let until = std::time::Instant::now() + Duration::from_secs(12);
    while !history.poll() {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(Duration::from_millis(10));
    }
    snapshot["history"] = history.status();
    let revision = snapshot["history"]["revision"].as_str().unwrap();
    let activate = Control::parse(&format!("hist1:{revision}:enable:{locale}")).unwrap();
    assert!(history.handle(activate, &snapshot));
    let mode = snapshot["desk"]["mode"].as_u64().unwrap();
    audio.lock().unwrap().recording(history.permission(mode));
    peer.write_all(&signed(&key, 2, 4, &packet(1, 7))).unwrap();
    let n = frames.len() / 176;
    assert!(n > 0 && n < 1000);
    let mut seq = 5;
    let mut beat = 2;
    let summary = [
        &state()[..],
        &[1, 16, 3, 0, 6, 0, 0, 0, 2, 3, 3, 2, 3, 3, 2, 0],
        &[77],
    ]
    .concat();
    for (i, part) in frames.as_chunks::<176>().0.iter().enumerate() {
        peer.write_all(&signed(&key, 2, seq, part)).unwrap();
        seq += 1;
        // Simulated 20 ms transport and DAC. Complete heartbeat writes separately.
        let now = 10 + i as u64 * 20;
        let previous = device.radio().0.len();
        device
            .tick(now, output.progress(|| now).unwrap(), false)
            .unwrap();
        if now - beat >= 360 {
            assert!(recv(&mut peer, &key, 1).is_empty());
            beat = now;
            peer.write_all(&signed(&key, 1, seq, &summary)).unwrap();
            seq += 1;
        }
        if device.radio().0[previous..]
            .iter()
            .any(|op| op.starts_with(&[2, 4]))
        {
            device.event(&[3, 4], now).unwrap();
            device.event(&[&[2, 6][..], &report].concat(), now).unwrap();
        }
        output.render(&mut [0.; 1920], now, now * 1_000_000, now * 1_000_000);
    }
    let now = 10 + n as u64 * 20;
    let mut end = packet(3, 7);
    end[6..8].copy_from_slice(&((n - 1) as u16).to_le_bytes());
    peer.write_all(&signed(&key, 2, seq, &end)).unwrap();
    device
        .tick(now, output.progress(|| now).unwrap(), false)
        .unwrap();
    assert!(audio.lock().unwrap().take_utterance().is_none());
    output.render(&mut [0.; 5760], now, now * 1_000_000, now * 1_000_000);
    assert!(output.player.lock().unwrap().take_utterance().is_none());
    let tail = now + 60;
    output.render(&mut [0.; 64], tail, tail * 1_000_000, tail * 1_000_000);
    device
        .tick(tail, output.progress(|| tail).unwrap(), false)
        .unwrap();
    if now + 60 - beat >= 360 {
        assert!(recv(&mut peer, &key, 1).is_empty());
    }
    let ack = recv(&mut peer, &key, 2);
    assert_eq!(&ack[..6], &[1, 7, 7, 0, 0, 0]);
    let utterance = audio.lock().unwrap().take_utterance().unwrap();
    assert_eq!(utterance.pcm.len(), 640 * n);
    history.completed(utterance, snapshot["name"].as_str().unwrap());
    let until = std::time::Instant::now() + Duration::from_secs(65);
    while !history.poll() {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(Duration::from_millis(20));
    }
    let observed = history.status();
    assert_eq!(observed["error"], "");
    assert_eq!(observed["count"], 1);
    assert!(!observed.to_string().contains(&keyword));
    let db = Store::open(&root, false).unwrap();
    let rows = db.page(&keyword, 0, None).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["duration"], 20 * n);
    assert_eq!(rows[0]["device"], snapshot["name"]);
    println!("PASS synthetic speech: {n} C++ ADPCM frames, signed USB fixture and tail, Swift {locale}, SQLite keyword match, no body in status");
}

mod pairing {
    use super::*;
    use crate::pairing::{Action, Enrollment};
    use fovea_adv_core::pairing::Request;
    const ID: [u8; 16] = [0xab; 16];

    fn status(flags: u8, nonce: u8, key: Option<&[u8]>) -> [u8; 72] {
        let mut raw = [0u8; 72];
        raw[..4].copy_from_slice(b"DOT2");
        raw[4] = flags;
        raw[5..21].copy_from_slice(&ID);
        raw[21..37].fill(nonce);
        if let Some(k) = key {
            raw[37..40].copy_from_slice(&mac(k, &[&b"DOT2/id"[..], &ID].concat())[..3]);
        }
        raw
    }
    fn event(
        c: &mut Connect,
        ble: &mut Ble,
        keys: &Path,
        kind: u8,
        id: u8,
        data: &[u8],
    ) -> Result<Option<(Session, Status)>> {
        c.advance(
            ble,
            &[&[kind, id][..], data].concat(),
            keys,
            &mut None,
            100,
            || false,
        )
    }
    fn start(keys: &Path) -> (Connect, Ble) {
        let mut c = Connect::new(7);
        let mut ble = Ble::default();
        event(&mut c, &mut ble, keys, 1, 0, b"DOT-ABABAB").unwrap();
        event(&mut c, &mut ble, keys, 2, 5, b"DOT2/16000/IMA").unwrap();
        (c, ble)
    }
    fn peer(dir: &Temp, server: &mut Server) -> (UnixStream, Value) {
        let socket = UnixStream::connect(dir.0.join("observer.sock")).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        server.pump(101);
        let row = json_line(&socket);
        (socket, row)
    }
    #[test]
    fn first_pairing_needs_click_fresh_status_enter_and_receipt() {
        let dir = Temp::new();
        let keys = dir.0.join("private");
        let mut server = Server::open(&dir.0).unwrap();
        let (mut c, mut ble) = start(&keys);
        event(&mut c, &mut ble, &keys, 2, 6, &status(0, 1, None)).unwrap();
        assert!(c.poll(&mut ble, &mut server, 101).unwrap());
        let (_, idle) = peer(&dir, &mut server);
        assert_eq!(idle["binding"], "unbound");
        assert_eq!(idle["verified"], false);
        assert!(idle["voice"]["pairTicket"].is_null());
        assert!(!keys.exists());
        c.poll(&mut ble, &mut server, 1010).unwrap();
        let window = status(2, 2, None);
        event(&mut c, &mut ble, &keys, 2, 6, &window).unwrap();
        c.poll(&mut ble, &mut server, 103).unwrap();
        let (mut socket, model) = peer(&dir, &mut server);
        let ticket = model["voice"]["pairTicket"].as_u64().unwrap();
        assert_eq!(model["binding"], "window");
        assert!(!keys.exists());
        writeln!(socket, "pair1:7:{ticket}:start").unwrap();
        server.pump(104);
        c.poll(&mut ble, &mut server, 104).unwrap();
        assert_eq!(json_line(&socket)["pair"], "received");
        assert_eq!(ble.0.last().unwrap(), &[1, 6]);
        assert!(!keys.exists());
        event(&mut c, &mut ble, &keys, 2, 6, &window).unwrap();
        let proposal = ble.0.last().unwrap().clone();
        assert_eq!(&proposal[..3], &[2, 7, b'B']);
        assert_eq!(&proposal[3..19], &[2; 16]);
        let secret = &proposal[19..];
        let staged = ipc::secret_path(&keys, &ID, "candidate");
        assert_eq!(
            fs::metadata(&staged).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(&keys).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert!(ipc::key(&keys, &ID).is_err());
        c.poll(&mut ble, &mut server, 105).unwrap();
        event(&mut c, &mut ble, &keys, 3, 7, &[]).unwrap();
        let pending = status(6, 2, Some(secret));
        event(&mut c, &mut ble, &keys, 2, 6, &pending).unwrap();
        c.poll(&mut ble, &mut server, 107).unwrap();
        let (_, model) = peer(&dir, &mut server);
        assert_eq!(
            model["voice"]["pairTag"],
            Status::parse(&pending).unwrap().tag()
        );
        assert_eq!(model["voice"]["stage"], "pairing");
        assert_eq!(model["verified"], false);
        assert!(model["desk"].is_null() && model["tag"].is_null());
        assert_eq!(ble.0.iter().filter(|m| m[0] == 2).count(), 1);
        c.poll(&mut ble, &mut server, 450).unwrap();
        // A matching short ID and changed nonce after Enter are insufficient.
        let committed = status(1, 3, Some(secret));
        event(&mut c, &mut ble, &keys, 2, 6, &committed).unwrap();
        assert_eq!(ble.0.last().unwrap()[2], b'A');
        assert!(ipc::key(&keys, &ID).is_err());
        event(&mut c, &mut ble, &keys, 3, 7, &[]).unwrap();
        assert!(matches!(
            event(&mut c, &mut ble, &keys, 2, 6, &status(9, 4, Some(secret))),
            Err(Fault::Identity)
        ));
        assert!(ipc::key(&keys, &ID).is_err());
        // A lost/corrupt receipt may be recovered without a second B proposal.
        let (mut c, mut ble) = start(&keys);
        event(&mut c, &mut ble, &keys, 2, 6, &committed).unwrap();
        let req = ble.0.last().unwrap();
        assert_eq!(req[2], b'A');
        let mut verified = status(9, 4, Some(secret));
        verified[40..].copy_from_slice(&mac(
            secret,
            &[&b"DOT2D"[..], &ID, &[3; 16], &req[3..19]].concat(),
        ));
        event(&mut c, &mut ble, &keys, 3, 7, &[]).unwrap();
        assert!(event(&mut c, &mut ble, &keys, 2, 6, &verified)
            .unwrap()
            .is_some());
        assert!(!staged.exists());
        assert!(ipc::key(&keys, &ID).unwrap().as_slice() == secret);
        let (mut c, mut ble) = start(&keys);
        event(&mut c, &mut ble, &keys, 2, 6, &committed).unwrap();
        assert_eq!(ble.0.last().unwrap()[2], b'A');
    }
    fn observe(e: &mut Enrollment, dir: &Path, raw: &[u8], t: u64) -> Result<Action> {
        e.observe(dir, &Status::parse(raw).unwrap(), 7, t)
    }
    fn request(e: &mut Enrollment, cancel: bool) {
        let ticket = e.snapshot.as_ref().unwrap()["voice"]["pairTicket"]
            .as_u64()
            .unwrap() as u32;
        e.request(Request {
            generation: 7,
            ticket,
            cancel,
        })
    }
    #[test]
    fn stop_esc_timeout_and_conflicting_windows_preserve_old_key() {
        let t = Temp::new();
        let dir = &t.0;
        let old = [7u8; 32];
        let mut f = OpenOptions::new()
            .mode(0o600)
            .create_new(true)
            .write(true)
            .open(ipc::secret_path(dir, &ID, "key"))
            .unwrap();
        f.write_all(&old).unwrap();
        drop(f);
        for (i, cancel) in [true, false].into_iter().enumerate() {
            let mut e = Enrollment::default();
            let window = status(3, 5, Some(&old));
            observe(&mut e, dir, &window, 0).unwrap();
            request(&mut e, false);
            let Action::Send(b) = observe(&mut e, dir, &window, 5).unwrap() else {
                panic!()
            };
            assert!(b[17..] != old);
            let pending = status(7, 5, Some(&b[17..]));
            observe(&mut e, dir, &pending, 6).unwrap();
            if cancel {
                request(&mut e, true);
            }
            assert!(matches!(
                observe(&mut e, dir, &pending, 10 + i as u64 * 60_000),
                Ok(Action::Poll)
            ));
            let model = e.snapshot.as_ref().unwrap();
            assert!(model["voice"]["pairTag"].is_null() && model["voice"]["pairTicket"].is_null());
            assert!(matches!(
                observe(&mut e, dir, &status(1, 5, Some(&old)), 60001),
                Ok(Action::Authenticate(_))
            ));
            assert!(ipc::key(dir, &ID).unwrap().as_slice() == old);
            assert!(!ipc::secret_path(dir, &ID, "candidate").exists());
        }
        let mut e = Enrollment::default();
        observe(&mut e, dir, &status(3, 5, Some(&old)), 0).unwrap();
        request(&mut e, false);
        assert!(matches!(
            observe(&mut e, dir, &status(3, 6, Some(&old)), 1),
            Ok(Action::Poll)
        ));
        request(&mut e, false);
        assert!(matches!(
            observe(&mut e, dir, &status(7, 6, Some(&[12; 32])), 2),
            Ok(Action::Poll)
        ));
        assert!(e.snapshot.as_ref().unwrap()["voice"]["pairTag"].is_null());
        let mut other = status(3, 7, Some(&old));
        other[20] ^= 1;
        assert!(matches!(
            observe(&mut e, dir, &other, 3),
            Err(Fault::Identity)
        ));
        assert!(!ipc::secret_path(dir, &ID, "candidate").exists());
    }
    #[test]
    fn candidate_rejects_links_and_unexpected_local_replacement() {
        let t = Temp::new();
        let dir = &t.0;
        let mut e = Enrollment::default();
        let window = status(2, 5, None);
        let staged = ipc::secret_path(dir, &ID, "candidate");
        symlink(dir.join("unrelated"), &staged).unwrap();
        observe(&mut e, dir, &window, 0).unwrap();
        request(&mut e, false);
        assert!(matches!(
            observe(&mut e, dir, &window, 1),
            Err(Fault::Identity)
        ));
        assert!(!dir.join("unrelated").exists());
        fs::remove_file(&staged).unwrap();
        request(&mut e, false);
        let Action::Send(b) = observe(&mut e, dir, &window, 2).unwrap() else {
            panic!()
        };
        let committed = status(1, 6, Some(&b[17..]));
        assert!(matches!(
            observe(&mut e, dir, &committed, 3),
            Ok(Action::Authenticate(_))
        ));
        let mut f = OpenOptions::new()
            .mode(0o600)
            .create_new(true)
            .write(true)
            .open(ipc::secret_path(dir, &ID, "key"))
            .unwrap();
        f.write_all(&[99; 32]).unwrap();
        drop(f);
        assert_eq!(e.verified(dir, &ID), Err(Fault::Identity));
        assert!(*ipc::key(dir, &ID).unwrap() == [99; 32]);
    }
}

pub(crate) fn service_manager(
    lifetime: fovea_adv_core::lifecycle::Lifetime,
) -> crate::lifecycle::Supervisor {
    crate::lifecycle::Supervisor {
        service: fovea_adv_core::lifecycle::Service {
            instance: "a".repeat(32),
            bundle: "b".repeat(32),
            lifetime,
        },
        app: std::env::current_exe().unwrap().canonicalize().unwrap(),
        parent: unsafe { libc::getppid() },
    }
}

mod ownership {
    use super::*;
    use crate::owner::{cycle, Step};
    use fovea_adv_core::lifecycle::Lifetime;

    fn client(t: &Temp) -> UnixStream {
        let c = UnixStream::connect(t.0.join("observer.sock")).unwrap();
        c.set_read_timeout(Some(Duration::from_millis(250)))
            .unwrap();
        c
    }
    fn run(server: &mut Server, device: &mut Device<'_, Ble>, at: u64) -> Step {
        // Next periodic refresh is deliberately far away.
        cycle(
            server,
            device,
            || at,
            &mut 120,
            || None::<UnixStream>,
            || Ok(at * 1_000_000),
        )
        .unwrap()
    }
    fn summary(key: &[u8], flags: u8) -> Vec<u8> {
        let mut data = [0; 33];
        data[..16].copy_from_slice(&state());
        data[2..4].fill(0);
        data[11] |= flags;
        data[32] = 76;
        signed(key, 1, 4, &data)
    }

    #[test]
    fn owner_sends_utc_even_with_voice_off_and_no_observers() {
        let t = Temp::new();
        let mut server = Server::open(&t.0).unwrap();
        let (s, status, session) = handshake(false);
        let mut d = Device::new(Ble::default(), s, &status, Input::Silent("ready"), 9, 0).unwrap();
        let (mut peer, key) = wired(&mut d, &session);
        d.state.info(&UTC_CLOCK_INFO);
        let before = crate::telemetry::local_clock().unwrap();
        assert_eq!(run(&mut server, &mut d, 5), Step::Continue);
        let packet = recv(&mut peer, &key, 4);
        let after = crate::telemetry::local_clock().unwrap();
        assert_eq!((packet[0], packet.len()), (5, 7));
        let utc = u32::from_le_bytes(packet[1..5].try_into().unwrap());
        assert!((before.0..=after.0).contains(&utc));
        let offset = i32::from(i16::from_le_bytes(packet[5..].try_into().unwrap())) * 60;
        assert!([before.1, after.1].contains(&offset));
    }

    #[test]
    fn usb_start_precedes_stop_and_tail_is_delivered_once() {
        let t = Temp::new();
        let mut server = Server::open(&t.0).unwrap();
        let manager = service_manager(Lifetime::Independent);
        let stop = manager.service.stop_line();
        server.supervise(manager);
        let (s, status, session) = authenticate();
        let audio = Mutex::new(Player::new(16000).unwrap());
        let mut d = Device::new(Ble::default(), s, &status, Input::Voice(&audio), 9, 0).unwrap();
        let (mut port, key) = wired(&mut d, &session);
        server.publish(d.snapshot());
        d.take_changed();
        let stop_client = client(&t);
        server.pump(5);
        assert_eq!(json_line(&stop_client)["voice"]["stage"], "ready");
        writeln!(&stop_client, "{stop}").unwrap();
        // A short CDC read can end inside a signed Begin just after a burst.
        let start = signed(&key, 2, 4, &packet(1, 7));
        port.write_all(&[0u8; 4096]).unwrap();
        port.write_all(&start[..11]).unwrap();
        assert_eq!(run(&mut server, &mut d, 7), Step::Continue);
        assert_eq!(d.snapshot()["voice"]["stage"], "ready");
        port.write_all(&start[11..]).unwrap();
        for k in [2, 3] {
            port.write_all(&signed(&key, 2, 3 + u32::from(k), &packet(k, 7)))
                .unwrap();
        }
        assert_eq!(run(&mut server, &mut d, 10), Step::Continue);
        assert_eq!(json_line(&stop_client)["serviceResult"], "busy");
        audio.lock().unwrap().render(&mut [0.; 640], 10_000_000);
        assert_eq!(run(&mut server, &mut d, 30), Step::Continue);
        assert_eq!(recv(&mut port, &key, 2)[..3], [1, 7, 7]);
        assert_eq!(d.snapshot()["voice"]["stats"]["completed"], 1);
        let retry = client(&t);
        assert_eq!(run(&mut server, &mut d, 31), Step::Continue);
        assert_eq!(json_line(&retry)["voice"]["stage"], "ready");
        writeln!(&retry, "{stop}").unwrap();
        assert_eq!(run(&mut server, &mut d, 32), Step::Stop);
        assert_eq!(json_line(&retry)["serviceResult"], "stopping");
        assert!(!d.radio().0.iter().any(|m| m.starts_with(&[2, 4])));
    }

    #[test]
    fn usb_private_page_precedes_edit_and_queued_pixels() {
        let t = Temp::new();
        let mut server = Server::open(&t.0).unwrap();
        let (s, status, session) = handshake(false);
        let mut d = Device::new(Ble::default(), s, &status, Input::Silent("ready"), 9, 0).unwrap();
        let (mut port, key) = wired(&mut d, &session);
        server.publish(d.snapshot());
        d.take_changed();
        let (edit, view) = (client(&t), client(&t));
        server.pump(5);
        for c in [&edit, &view] {
            assert_eq!(json_line(c)["desk"]["recording"], 0);
        }
        writeln!(&view, "screen:9:1").unwrap();
        assert_eq!(run(&mut server, &mut d, 6), Step::Continue);
        let start = recv(&mut port, &key, 4);
        assert_ne!(&start[1..], &[0; 4]);
        server.frame(
            json!({"pixels":"A".repeat(43200),"page":10,"route":"USB"}),
            7,
        );
        port.write_all(&summary(&key, 32)).unwrap();
        writeln!(&edit, "cfg1:9:read").unwrap();
        assert_eq!(run(&mut server, &mut d, 8), Step::Continue);
        assert_eq!(json_line(&edit)["configResult"], "busy");
        assert_eq!(recv(&mut port, &key, 4), [4, 0, 0, 0, 0]);
        let state = json_line(&view);
        assert!(state["screen"].is_null());
        assert_eq!(state["desk"]["privateScreen"], true);
        assert!(d.idle_for_bridge());
    }

    #[test]
    fn simultaneous_usb_loss_and_ble_begin_preserve_the_new_utterance_only() {
        let t = Temp::new();
        let mut server = Server::open(&t.0).unwrap();
        let (s, status, session) = authenticate();
        let audio = Mutex::new(Player::new(16000).unwrap());
        let mut d = Device::new(Ble::default(), s, &status, Input::Voice(&audio), 9, 0).unwrap();
        let (mut port, key) = wired(&mut d, &session);
        for k in [1, 2] {
            port.write_all(&signed(&key, 2, 3 + u32::from(k), &packet(k, 1)))
                .unwrap();
        }
        assert_eq!(run(&mut server, &mut d, 6), Step::Continue);
        assert_eq!(audio.lock().unwrap().active(), Some(Route::Usb));
        port.shutdown(std::net::Shutdown::Both).unwrap();
        // The final USB SID must not continue on BLE. The next G0 has its own SID.
        for (kind, sid) in [(3, 1), (1, 2), (2, 2), (3, 2)] {
            let id = if kind == 2 { 3 } else { 2 };
            d.radio()
                .2
                .push_back([&[2, id][..], &packet(kind, sid)].concat());
        }
        let observer = client(&t);
        assert_eq!(run(&mut server, &mut d, 8), Step::Continue);
        let state = json_line(&observer);
        assert_eq!(state["desk"]["wired"], false);
        assert_eq!(state["voice"]["stage"], "draining");
        assert_eq!(state["voice"]["stats"]["aborted"], 1);
        assert_eq!(audio.lock().unwrap().active(), Some(Route::Ble));
        audio.lock().unwrap().render(&mut [0.; 640], 9_000_000);
        assert_eq!(run(&mut server, &mut d, 29), Step::Continue);
        let ack = d
            .radio()
            .0
            .iter()
            .filter(|m| m.starts_with(&[2, 4]))
            .collect::<Vec<_>>();
        assert_eq!(ack.len(), 1);
        assert_eq!(ack[0][..5], [2, 4, 1, 7, 2]);
        assert_eq!(ack[0][18..], mac(&session, &ack[0][2..18])[..16]);
        assert_eq!(d.snapshot()["voice"]["stats"]["completed"], 0);
        d.radio().2.push_back(vec![3, 4]);
        assert_eq!(run(&mut server, &mut d, 31), Step::Continue);
        assert_eq!(d.snapshot()["voice"]["stats"]["completed"], 1);
    }

    #[test]
    fn usb_returns_during_ble_speech_waits_for_receipt_and_new_handshake() {
        let root = Temp::new();
        let mut server = Server::open(&root.0).unwrap();
        let (s, status, session, raw) = handshake_report(true);
        let audio = Mutex::new(Player::new(16000).unwrap());
        let mut d = Device::new(Ble::default(), s, &status, Input::Voice(&audio), 9, 0).unwrap();
        let (port, old_key) = wired(&mut d, &session);
        let old_session = d.snapshot()["desk"]["usbSession"].clone();
        port.shutdown(std::net::Shutdown::Both).unwrap();
        run(&mut server, &mut d, 10);
        assert_eq!(d.state.route(), Route::Ble);
        let mut state = state();
        state[2..4].fill(0);
        state[5] = 2;
        d.radio().2.push_back([&[2, 9][..], &state].concat());
        run(&mut server, &mut d, 1000);
        d.radio().2.push_back(vec![3, 4]);
        d.radio().2.push_back([&[2, 6][..], &raw].concat());
        for kind in [1, 2, 3] {
            let id = if kind == 2 { 3 } else { 2 };
            d.radio()
                .2
                .push_back([&[2, id][..], &packet(kind, 8)].concat());
        }
        // Port probing becomes due at 1810. Defer it through the write
        // receipt, even after the last audio sample has been played.
        let (port, mut peer) = UnixStream::pair().unwrap();
        port.set_nonblocking(true).unwrap();
        peer.set_read_timeout(Some(Duration::from_millis(250)))
            .unwrap();
        let mut candidate = Some(port);
        for at in [1810, 1835, 1836, 1837] {
            if at == 1835 {
                audio.lock().unwrap().render(&mut [0.; 640], 1_812_000_000);
            }
            if at == 1837 {
                d.radio().2.push_back(vec![3, 4]);
            }
            let result = cycle(
                &mut server,
                &mut d,
                || at,
                &mut 120,
                || candidate.take(),
                || Ok(at * 1_000_000),
            );
            assert_eq!(result, Ok(Step::Continue));
            assert_eq!(d.state.route(), Route::Ble);
            assert_eq!(candidate.is_none(), at == 1837, "opened at {at}");
        }
        assert_eq!(d.snapshot()["voice"]["stats"]["completed"], 1);
        let acks = d
            .radio()
            .0
            .iter()
            .filter(|m| m.starts_with(&[2, 4, 1, 7, 8]))
            .count();
        assert_eq!(acks, 1);
        peer.write_all(&signed(&old_key, 1, 4, &[0; 33])).unwrap();
        run(&mut server, &mut d, 1840);
        assert_eq!(d.state.route(), Route::Ble);
        let nonce = [54; 16];
        let key = mac(&session, &nonce);
        peer.write_all(&signed(&key, 0, 1, &nonce)).unwrap();
        run(&mut server, &mut d, 1841);
        assert!(recv(&mut peer, &key, 1).is_empty());
        assert_eq!(d.state.route(), Route::Ble);
        state[2] = 1;
        state[5] = 3;
        let routes = [1, 16, 4, 0, 7, 0, 0, 0, 15, 15, 3, 3, 3, 3, 0, 0];
        let body = [&state[..], &routes, &[75]].concat();
        peer.write_all(&signed(&key, 1, 2, &body)).unwrap();
        run(&mut server, &mut d, 1842);
        let current = d.snapshot();
        assert_eq!(
            current["desk"]["routes"],
            json!(["USB", "USB", "USB", "USB"])
        );
        assert_eq!(current["desk"]["keyboard"], "USB");
        assert_eq!(current["desk"]["usbHealth"]["drops"], 1);
        assert_ne!(current["desk"]["usbSession"], old_session);
        assert_eq!(current["voice"]["stats"]["completed"], 1);
    }

    #[test]
    fn bounded_ble_backlog_and_sleep_never_authorize_stale_stop() {
        let t = Temp::new();
        let mut server = Server::open(&t.0).unwrap();
        let manager = service_manager(Lifetime::Independent);
        let stop = manager.service.stop_line();
        server.supervise(manager);
        let (s, status, _) = authenticate();
        let audio = Mutex::new(Player::new(16000).unwrap());
        let mut d = Device::new(Ble::default(), s, &status, Input::Voice(&audio), 9, 0).unwrap();
        d.event(&[&[2, 9][..], &state()].concat(), 1).unwrap();
        let c = client(&t);
        assert_eq!(run(&mut server, &mut d, 3), Step::Continue);
        assert_eq!(json_line(&c)["voice"]["stage"], "ready");
        writeln!(&c, "{stop}").unwrap();
        d.radio().2.extend((0..48).map(|_| vec![2, 9, 245, 1]));
        d.radio().2.push_back([&[2, 2][..], &packet(1, 2)].concat());
        assert_eq!(run(&mut server, &mut d, 4), Step::Continue);
        assert_eq!(d.radio().2.len(), 1);
        assert_eq!(run(&mut server, &mut d, 5), Step::Continue);
        assert_eq!(json_line(&c)["serviceResult"], "busy");
        d.radio().2.push_back([&[2, 2][..], &packet(3, 2)].concat());
        assert_eq!(
            cycle(
                &mut server,
                &mut d,
                || 1600,
                &mut 120,
                || None::<UnixStream>,
                || Ok(0)
            ),
            Err(Fault::Offline)
        );
        assert_eq!(d.radio().2.len(), 1);
        assert_eq!(audio.lock().unwrap().stats.completed, 0);
    }

    #[test]
    fn queued_frame_is_dropped_before_same_viewer_falls_back_to_ble() {
        let t = Temp::new();
        let mut server = Server::open(&t.0).unwrap();
        let (s, status, session) = handshake(false);
        let mut d = Device::new(Ble::default(), s, &status, Input::Silent("ready"), 9, 0).unwrap();
        let (mut port, key) = wired(&mut d, &session);
        let view = client(&t);
        assert_eq!(run(&mut server, &mut d, 5), Step::Continue);
        assert!(json_line(&view)["desk"]["usbSession"].is_u64());
        writeln!(&view, "screen:9:1").unwrap();
        assert_eq!(run(&mut server, &mut d, 6), Step::Continue);
        assert_eq!(recv(&mut port, &key, 4)[0], 4);
        server.frame(
            json!({"pixels":"A".repeat(43200),"page":10,"route":"USB"}),
            7,
        );
        port.shutdown(std::net::Shutdown::Both).unwrap();
        assert_eq!(run(&mut server, &mut d, 8), Step::Continue);
        let state = json_line(&view);
        assert!(state["screen"].is_null());
        assert_eq!(state["desk"]["wired"], false);
        let start = d.radio().0.last().unwrap();
        assert_eq!(start[8], 4);
        assert_ne!(&start[9..13], &[0; 4]);
    }

    fn await_history(server: &mut Server, t: u64) {
        for _ in 0..1000 {
            server.pump(t);
            if !server.history.as_ref().unwrap().pending() {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("test history did not settle")
    }

    #[test]
    fn history_enable_cannot_capture_buffered_usb_speech() {
        let t = Temp::new();
        fs::create_dir_all(t.0.join("Library/Application Support")).unwrap();
        let mut server = Server::open(&t.0).unwrap();
        server.history = Some(crate::history::History::mock(t.0.canonicalize().unwrap()));
        let (s, status, session) = authenticate();
        let audio = Mutex::new(Player::new(16000).unwrap());
        let mut d = Device::new(Ble::default(), s, &status, Input::Voice(&audio), 9, 0).unwrap();
        let (mut port, key) = wired(&mut d, &session);
        server.publish(d.snapshot());
        d.take_changed();
        await_history(&mut server, 5);
        let stream = client(&t);
        server.pump(6);
        let status = json_line(&stream);
        assert_eq!(status["history"]["enabled"], false);
        writeln!(
            &stream,
            "hist1:{}:enable:zh_CN",
            status["history"]["revision"].as_str().unwrap()
        )
        .unwrap();
        for n in 0..2u8 {
            let at = 10 + u64::from(n) * 30;
            for k in [1, 2, 3] {
                port.write_all(&signed(
                    &key,
                    2,
                    3 + u32::from(k + n * 3),
                    &packet(k, n + 1),
                ))
                .unwrap();
            }
            assert_eq!(run(&mut server, &mut d, at), Step::Continue);
            if n == 0 {
                assert_eq!(json_line(&stream)["historyResult"], true);
            }
            audio.lock().unwrap().render(&mut [0.; 640], at * 1_000_000);
            assert_eq!(run(&mut server, &mut d, at + 20), Step::Continue);
            assert_eq!(recv(&mut port, &key, 2)[..3], [1, 7, n + 1]);
            assert_eq!(server.history.as_ref().unwrap().pending(), n == 1);
        }
        await_history(&mut server, 70);
        assert_eq!(server.history.as_ref().unwrap().status()["count"], 1);
    }

    #[test]
    fn ble_tail_and_stop_wait_for_the_authorized_history_job() {
        let t = Temp::new();
        fs::create_dir_all(t.0.join("Library/Application Support")).unwrap();
        let mut server = Server::open(&t.0).unwrap();
        let manager = service_manager(Lifetime::Independent);
        let stop = manager.service.stop_line();
        server.supervise(manager);
        server.history = Some(crate::history::History::mock(t.0.canonicalize().unwrap()));
        let (s, status, _) = authenticate();
        let audio = Mutex::new(Player::new(16000).unwrap());
        let mut d = Device::new(Ble::default(), s, &status, Input::Voice(&audio), 9, 0).unwrap();
        d.event(&[&[2, 9][..], &state()].concat(), 1).unwrap();
        assert_eq!(run(&mut server, &mut d, 2), Step::Continue);
        await_history(&mut server, 3);
        let hist = client(&t);
        server.pump(4);
        let state = json_line(&hist);
        writeln!(
            &hist,
            "hist1:{}:enable:zh_CN",
            state["history"]["revision"].as_str().unwrap()
        )
        .unwrap();
        assert_eq!(run(&mut server, &mut d, 5), Step::Continue);
        assert_eq!(json_line(&hist)["historyResult"], true);
        for k in [1, 2, 3] {
            d.radio()
                .2
                .push_back([&[2, if k == 2 { 3 } else { 2 }][..], &packet(k, 4)].concat());
        }
        assert_eq!(run(&mut server, &mut d, 6), Step::Continue);
        audio.lock().unwrap().render(&mut [0.; 640], 6_000_000);
        assert_eq!(run(&mut server, &mut d, 26), Step::Continue);
        let c = client(&t);
        assert_eq!(run(&mut server, &mut d, 27), Step::Continue);
        assert_eq!(json_line(&c)["voice"]["stage"], "ready");
        writeln!(&c, "{stop}").unwrap();
        d.radio().2.push_back(vec![3, 4]);
        assert_eq!(run(&mut server, &mut d, 28), Step::Continue);
        assert_eq!(json_line(&c)["serviceResult"], "busy");
        await_history(&mut server, 29);
        assert_eq!(server.history.as_ref().unwrap().status()["count"], 1);
    }
}

#[test]
fn service_stop_rechecks_voice_transaction_and_peer_before_receipt() {
    use fovea_adv_core::lifecycle::Lifetime;
    let t = Temp::new();
    let mut server = Server::open(&t.0).unwrap();
    let manager = service_manager(Lifetime::Independent);
    let id = manager.service.clone();
    let request = |s: &mut Server| {
        let stream = UnixStream::connect(t.0.join("observer.sock")).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        s.pump(1);
        assert_eq!(json_line(&stream)["service"], id.snapshot());
        writeln!(&stream, "{}", id.stop_line()).unwrap();
        s.pump(2);
        assert!(s.stop_requested());
        stream
    };
    server.supervise(manager);
    for (state, idle) in [
        (json!({"voice":{"stage":"draining"}}), true),
        (json!({"desk":{"sync":"saving"}}), true),
        (json!({"update":{"stage":"write"}}), true),
        (json!({"phase":"online"}), false),
    ] {
        let peer = request(&mut server);
        assert!(!server.take_stop(Some(&state), idle));
        assert_eq!(json_line(&peer), json!({"serviceResult":"busy"}));
        assert!(!server.stop_requested());
    }
    let mut wrong = service_manager(Lifetime::Independent);
    wrong.app.set_file_name("unrelated");
    server.supervise(wrong);
    let mut peer = request(&mut server);
    assert!(!server.take_stop(None, true));
    assert_eq!(peer.read(&mut [0; 1]).unwrap(), 0);
    server.supervise(service_manager(Lifetime::Independent));
    let peer = request(&mut server);
    assert!(server.take_stop(None, true));
    assert_eq!(json_line(&peer), json!({"serviceResult":"stopping"}));
}

#[test]
fn service_attached_needs_launcher_pid_and_defers_exit_until_idle() {
    use fovea_adv_core::lifecycle::Lifetime;
    let t = Temp::new();
    let mut server = Server::open(&t.0).unwrap();
    let mut manager = service_manager(Lifetime::App);
    let id = manager.service.clone();
    server.supervise(service_manager(Lifetime::App));
    let mut peer = UnixStream::connect(t.0.join("observer.sock")).unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
    server.pump(1);
    assert_eq!(json_line(&peer)["service"], id.snapshot());
    writeln!(&peer, "{}", id.stop_line()).unwrap();
    server.pump(2);
    // Same path, different PID from our launcher.
    assert!(!server.take_stop(None, true));
    assert_eq!(peer.read(&mut [0; 1]).unwrap(), 0);
    manager.parent = 0;
    server.supervise(manager);
    assert!(server.stop_requested());
    assert!(!server.take_stop(Some(&json!({"voice":{"stage":"speaking"}})), true));
    assert!(!server.take_stop(Some(&json!({"update":{"stage":"restart"}})), true));
    assert!(!server.take_stop(None, false));
    assert!(server.take_stop(None, true));
}

#[test]
fn service_cli_never_adopts_supervisor_from_telemetry() {
    let t = Temp::new();
    let mut server = Server::open(&t.0).unwrap();
    let id = service_manager(fovea_adv_core::lifecycle::Lifetime::Independent).service;
    server.publish(&json!({"phase":"searching","service":id.snapshot()}));
    let mut stream = UnixStream::connect(t.0.join("observer.sock")).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    server.pump(1);
    assert!(json_line(&stream).get("service").is_none());
    writeln!(&stream, "{}", id.stop_line()).unwrap();
    server.pump(2);
    assert!(!server.stop_requested());
    assert!(!server.take_stop(None, true));
    assert_eq!(stream.read(&mut [0; 1]).unwrap(), 0);
    assert!(crate::service_peer::verification_home("../../").is_err());
}

mod playback {
    use super::*;
    use crate::owner::{cycle, Step};
    use fovea_adv_core::audio::Playback;

    #[test]
    fn wake_during_usb_enumeration_expires_the_session_before_dispatch() {
        use std::cell::Cell;
        for voice in [false, true] {
            let t = Temp::new();
            let mut server = Server::open(&t.0).unwrap();
            let (s, status, _) = handshake(voice);
            let out = Playback::new(16000).unwrap();
            let input = if voice {
                Input::Voice(&out.player)
            } else {
                Input::Silent("ready")
            };
            let mut d = Device::new(Ble::default(), s, &status, input, 9, 0).unwrap();
            let elapsed = Cell::new(910);
            out.render(&mut [0.; 640], 909, 909_000_000, 909_000_000);
            let before = d.radio().0.len();
            // IOKit can return after the Mac has slept. The owner tick began
            // with a good audio stream and a heartbeat due for transmission.
            let result = cycle(
                &mut server,
                &mut d,
                || elapsed.get(),
                &mut 120,
                || {
                    elapsed.set(5910);
                    None::<UnixStream>
                },
                || {
                    if voice {
                        out.progress(|| elapsed.get()).ok_or(Fault::Audio)
                    } else {
                        Ok(0)
                    }
                },
            );
            assert_eq!(result, Err(Fault::Offline), "voice={voice}");
            assert_eq!(
                d.radio().0.len(),
                before,
                "no stale status read or heartbeat"
            );
        }
    }

    #[test]
    fn playback_usb_and_ble_wait_for_the_output_callback() {
        for route in [Route::Usb, Route::Ble] {
            for stall in [false, true] {
                let t = Temp::new();
                let mut server = Server::open(&t.0).unwrap();
                let (s, status, session) = authenticate();
                let out = Playback::new(16000).unwrap();
                let mut d =
                    Device::new(Ble::default(), s, &status, Input::Voice(&out.player), 9, 0)
                        .unwrap();
                let mut wire = (route == Route::Usb).then(|| wired(&mut d, &session));
                for kind in [1, 2, 3] {
                    let bytes = packet(kind, 5);
                    if let Some((peer, key)) = wire.as_mut() {
                        peer.write_all(&signed(key, 2, 3 + u32::from(kind), &bytes))
                            .unwrap();
                    } else {
                        let id = if kind == 2 { 3 } else { 2 };
                        d.radio().2.push_back([&[2, id][..], &bytes].concat());
                    }
                }
                let mut step = |dev: &mut Device<'_, Ble>, at| {
                    cycle(
                        &mut server,
                        dev,
                        || at,
                        &mut 120,
                        || None::<UnixStream>,
                        || out.progress(|| at).ok_or(Fault::Audio),
                    )
                };
                let mut stereo = [0.; 640];
                out.render(&mut stereo, 5, 5_000_000, 5_000_000);
                assert_eq!(step(&mut d, 9), Ok(Step::Continue));
                out.render(&mut stereo, 10, 10_000_000, 15_000_000);
                assert!(stereo.iter().all(|v| *v > 0.));
                // Wall time advanced well past the expected end of the last sample.
                assert_eq!(step(&mut d, 100), Ok(Step::Continue));
                assert_eq!(d.snapshot()["voice"]["stage"], "draining");
                assert!(!d.radio().0.iter().any(|m| m.starts_with(&[2, 4])));
                if let Some((peer, _)) = &mut wire {
                    peer.set_nonblocking(true).unwrap();
                    assert_eq!(
                        peer.read(&mut [0]).unwrap_err().kind(),
                        std::io::ErrorKind::WouldBlock
                    );
                    peer.set_nonblocking(false).unwrap();
                }
                if stall {
                    assert_eq!(step(&mut d, 510), Err(Fault::Audio));
                    drop(d);
                    let mut player = out.player.lock().unwrap();
                    assert_eq!(player.stats.completed, 0);
                    assert_eq!(player.stats.aborted, 1);
                    assert!(player.take_utterance().is_none());
                    continue;
                }
                out.render(&mut stereo, 101, 101_000_000, 106_000_000);
                assert_eq!(step(&mut d, 102), Ok(Step::Continue));
                if let Some((peer, key)) = &mut wire {
                    assert_eq!(recv(peer, key, 2)[..3], [1, 7, 5]);
                } else {
                    let msg = d.radio().0.last().unwrap();
                    assert_eq!(msg[..5], [2, 4, 1, 7, 5]);
                    assert_eq!(msg[18..], mac(&session, &msg[2..18])[..16]);
                    assert_eq!(d.snapshot()["voice"]["stats"]["completed"], 0);
                    d.radio().2.push_back(vec![3, 4]);
                    assert_eq!(step(&mut d, 103), Ok(Step::Continue));
                }
                assert_eq!(d.snapshot()["voice"]["stats"]["completed"], 1);
            }
        }
    }

    #[test]
    fn playback_stall_while_servicing_frontend_blocks_dispatch() {
        use std::cell::Cell;
        let t = Temp::new();
        let mut server = Server::open(&t.0).unwrap();
        let (s, status, _) = authenticate();
        let out = Playback::new(16000).unwrap();
        let mut d =
            Device::new(Ble::default(), s, &status, Input::Voice(&out.player), 9, 0).unwrap();
        out.render(&mut [0.; 640], 1, 1_000_000, 1_000_000);
        let elapsed = Cell::new(20);
        let result = cycle(
            &mut server,
            &mut d,
            || 20,
            &mut 120,
            || {
                elapsed.set(520);
                None::<UnixStream>
            },
            || out.progress(|| elapsed.get()).ok_or(Fault::Audio),
        );
        assert_eq!(result, Err(Fault::Audio));
        assert!(!d.radio().0.iter().any(|m| m.starts_with(&[2, 4])));
    }
}

#[test]
fn drive_verified_peer_private_key_and_authenticated_cdc_only() {
    let t = Temp::new();
    let mut server = Server::open(&t.0).unwrap();
    let (session, status, secret) = authenticate();
    let audio = Mutex::new(Player::new(48000).unwrap());
    let mut device = Device::new(
        Ble::default(),
        session,
        &status,
        Input::Voice(&audio),
        42,
        0,
    )
    .unwrap();
    let (mut peer, key) = wired(&mut device, &secret);
    let mut info = [1, 16, 1, 4, 0, 4, 8, 0, 1, 2, 3, 4, 0x7d, 0x7f, 0, 0];
    device.state.info(&info);
    let usb = device.snapshot()["desk"]["usbSession"].as_u64().unwrap();
    let connect = |generation: u64, u: u64| {
        let mut c = UnixStream::connect(t.0.join("drive.sock")).unwrap();
        c.set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        c.write_all(&[generation.to_le_bytes(), u.to_le_bytes()].concat())
            .unwrap();
        c
    };
    let mut buf = [0; 32];
    let mut c = connect(42, usb);
    server.drive.advance(&mut device, 5, false, |_| true);
    assert!(c.read_exact(&mut buf).is_err());
    info[13] = 0xff;
    info[6] = 9;
    device.state.info(&info);
    for (g, u, owner, updating) in [
        (42, usb, false, false),
        (42, usb, true, true),
        (41, usb, true, false),
        (42, usb + 1, true, false),
    ] {
        let mut c = connect(g, u);
        server.drive.advance(&mut device, 6, updating, |_| owner);
        assert!(c.read_exact(&mut buf).is_err());
    }
    for u in [0, usb] {
        c = connect(42, u);
        server.drive.advance(&mut device, 7, false, |_| true);
        c.read_exact(&mut buf).unwrap();
        assert_eq!(buf, mac(&secret, b"Fovea/Drive/1"));
        assert_ne!(buf, secret);
    }
    c.write_all(&[3, 0, 2, 17, 27]).unwrap();
    server.drive.advance(&mut device, 8, false, |_| true);
    assert_eq!(recv(&mut peer, &key, 9), [2, 17, 27]);
    peer.write_all(&signed(&key, 9, 4, &[2, 74])).unwrap();
    device.tick(9, 0, false).unwrap();
    server.drive.advance(&mut device, 9, false, |_| true);
    c.read_exact(&mut buf[..4]).unwrap();
    assert_eq!(&buf[..4], &[2, 0, 2, 74]);
    device.state.data["desk"]["privateScreen"] = true.into();
    server.drive.advance(&mut device, 10, false, |_| true);
    assert!(c.read_exact(&mut buf).is_err());
}
