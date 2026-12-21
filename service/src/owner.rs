use crate::{
    codex::{self, Registry},
    hardware::{self, now, Bluetooth, Output},
    ipc::{self, Server},
    runtime::{Connect, Device, Fault, Input, Port, Radio, Result},
};
use fovea_adv_core::edit::Outcome;
use serde_json::json;
use std::{
    env,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::atomic::{AtomicBool, Ordering},
    thread::sleep,
    time::Duration,
};
static EXIT: AtomicBool = AtomicBool::new(false);
extern "C" fn stop(_: libc::c_int) {
    EXIT.store(true, Ordering::Relaxed)
}
fn running() -> bool {
    !EXIT.load(Ordering::Relaxed)
}
fn pause(server: &mut Server, ms: u64) {
    let end = now() + ms;
    while running() && now() < end {
        server.pump(now());
        if server.stop_requested() && server.take_stop(None, true) {
            EXIT.store(true, Ordering::Relaxed);
            break;
        }
        sleep(Duration::from_millis(20))
    }
}
pub use fovea_adv_core::audio::device_status as audio_status;

// Keep a failed output paused until an explicit V1 enable. A transient
// Core Audio failure must not continuously tear down the device session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Voice {
    Off,
    On,
    OutputFailed,
    Interrupted,
}
impl Voice {
    fn selected(enable: bool) -> Self {
        if enable {
            Self::On
        } else {
            Self::Off
        }
    }
    pub(crate) fn open<T>(&mut self, audio: &str, start: impl FnOnce() -> Option<T>) -> Option<T> {
        if *self != Self::On || audio != "ready" {
            return None;
        }
        let output = start();
        if output.is_none() {
            *self = Self::OutputFailed;
        }
        output
    }
    pub(crate) fn silent(self, state: &mut crate::telemetry::Telemetry, audio: &str) {
        state.silent(audio);
        if audio == "ready" {
            match self {
                Self::OutputFailed => state.data["voice"]["error"] = "output".into(),
                Self::Interrupted => state.data["voice"]["error"] = "stream".into(),
                _ => (),
            }
        }
    }
}

fn open_output(server: &mut Server) -> Option<Output> {
    let stream = Output::start().ok()?;
    let until = now() + 1200;
    while running() && now() < until {
        if stream.healthy() {
            return Some(stream);
        }
        pause(server, 20)
    }
    None
}

fn session(
    server: &mut Server,
    keys: &Path,
    pin: &mut Option<[u8; 16]>,
    generation: u64,
    voice: &mut Voice,
) -> Result<Option<bool>> {
    let mut radio = Bluetooth::start();
    let mut buf = [0u8; 514];
    let audio = audio_status(hardware::rate());
    let mut connect = Connect::new(generation);
    let mut output: Option<Output> = None;
    let mut deadline = now() + 12000;
    let (session, status) = loop {
        let t = now();
        if !running() || t >= deadline {
            return Err(Fault::Offline);
        }
        server.pump(t);
        if server.stop_requested() && server.take_stop(None, true) {
            return Ok(None);
        }
        if connect.poll(&mut radio, server, t)? {
            deadline = t + 12000;
        }
        if let Some(event) = radio.next(&mut buf)? {
            if event[0] == 1 {
                server.publish(&json!({"phase":"connecting","generation":generation}));
            }
            if event == [4, 3] && !output.as_ref().is_some_and(Output::healthy) {
                return Err(Fault::Audio);
            }
            if let Some(proof) = connect.advance(&mut radio, event, keys, pin, t, || {
                output = voice.open(audio, || open_output(server));
                output.is_some()
            })? {
                break proof;
            }
        } else {
            sleep(Duration::from_millis(5))
        }
    };
    let input = match &output {
        Some(o) => Input::Voice(&o.playback.player),
        None => Input::Silent(audio),
    };
    let mut device = Device::new(radio, session, &status, input, generation, now())?;
    for event in connect.early {
        device.event(&event, now())?
    }
    let (mut publish, mut health, mut probe) = (0, 0, 0);
    while running() {
        let t = now();
        device.check_clock(t)?;
        if t >= health {
            if output.as_ref().is_some_and(|o| !o.healthy()) {
                // A HAL query can span sleep. Expired sessions reconnect with
                // the previous voice choice, unlike a failed output device.
                device.check_clock(now())?;
                return Err(Fault::Audio);
            }
            health = t + 800;
        }
        if output.is_none() && t >= probe && !server.installer.active() {
            voice.silent(&mut device.state, audio_status(hardware::rate()));
            probe = t + 2000;
        }
        match cycle(
            server,
            &mut device,
            now,
            &mut publish,
            hardware::port,
            || output.as_ref().map_or(Ok(0), Output::progress),
        )? {
            Step::Continue => (),
            Step::Stop => return Ok(None),
            Step::Switch(enabled) => return Ok(Some(enabled)),
        }
        sleep(Duration::from_millis(4));
    }
    Ok(None)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Continue,
    Stop,
    Switch(bool),
}

fn complete_history(server: &mut Server, device: &Device<'_, impl Radio>) {
    if let (Some(player), Some(h)) = (device.player(), &mut server.history) {
        let item = player.lock().unwrap().take_utterance();
        if let Some(item) = item {
            h.completed(item, device.state.data["name"].as_str().unwrap_or_default());
        }
    }
}

pub(crate) fn cycle<R: Radio, P: Port + 'static>(
    server: &mut Server,
    device: &mut Device<'_, R>,
    clock: impl Fn() -> u64,
    publish: &mut u64,
    port: impl FnOnce() -> Option<P>,
    progress: impl Fn() -> Result<u64>,
) -> Result<Step> {
    let record = |server: &Server, device: &Device<R>| {
        if let (Some(player), Some(h)) = (device.player(), &server.history) {
            let permission = device.state.data["desk"]["mode"]
                .as_u64()
                .and_then(|m| h.permission(m));
            let mut player = player.lock().unwrap();
            player.recording(permission);
            player.card_permission(h.card.grant());
        }
    };
    // Read the elapsed clock *after* checking the audio callback. A Mac can
    // sleep during a single iteration, including while enumerating a USB port.
    // Check expiry first even if audio is off or the old output stopped.
    let checkpoint = |device: &Device<R>| -> Result<(u64, u64)> {
        let host = progress();
        let t = clock();
        device.check_clock(t)?;
        Ok((t, host?))
    };
    // Reject delayed BLE receipts before processing inbound events.
    let (t, _) = checkpoint(device)?;
    record(server, device);
    if !device.ingest(t)? {
        return Ok(Step::Continue);
    }
    let t = clock();
    device.check_clock(t)?;
    // Only bulk PCM and pixel traffic may wait for the periodic snapshot.
    if device.take_changed() || t >= *publish {
        server.publish(device.snapshot());
        *publish = t + 120;
    }
    // Only a viewer already subscribed when the pixels arrived may receive them.
    if let Some(frame) = device.frame.take() {
        server.frame(frame, t)
    }
    let view = server.pump(t);
    let t = clock();
    device.check_clock(t)?;
    record(server, device);
    if server.stop_requested() {
        // A BLE write receipt can complete a recording during ingest. Queue
        // it under the updated consent before deciding whether exit is safe.
        complete_history(server, device);
        let idle = device.idle_for_bridge();
        if server.take_stop(Some(device.snapshot()), idle) {
            return Ok(Step::Stop);
        }
    }
    if let Some(request) = server.take_edit() {
        if let Err(outcome) = device.submit(request, t) {
            server.finish(outcome)
        }
        server.publish(device.snapshot());
    }
    device.open(t, port);
    let active = server.installer.active();
    // The owner clock can advance while the audio device is stalled. Only
    // a callback observed past the end of the last buffer can confirm it.
    let (t, host) = checkpoint(device)?;
    device.dispatch(t, host, view && !active)?;
    complete_history(server, device);
    if let Some(h) = &mut server.history {
        device.advance_card(&mut h.card, t, active);
    }
    server.installer.advance(device, t);
    server.advance_drive(device, t);
    if server.bridge_requested() {
        let idle = device.idle_for_bridge();
        if let Some(enabled) = server.take_bridge(device.snapshot(), idle) {
            return Ok(Step::Switch(enabled));
        }
    }
    if active != server.installer.active() {
        server.publish(device.snapshot());
    }
    if !server.installer.active() {
        server.agents.relay(|update| device.relay(update, t))?;
        if !active && !server.drive.busy() {
            device.sync_time(t, crate::telemetry::local_clock)?;
        }
    }
    if let Some(outcome) = device.completion() {
        server.publish(device.snapshot());
        server.finish(outcome)
    }
    Ok(Step::Continue)
}

fn serve(mut server: Server, keys: PathBuf, enable: bool) -> ExitCode {
    // Only the main thread owns streams and descriptors. Drop them before releasing both locks.
    unsafe {
        libc::signal(libc::SIGINT, stop as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, stop as *const () as libc::sighandler_t);
    }
    let mut pin = None;
    let mut voice = Voice::selected(enable);
    let mut generation = u64::from(getrandom::u32().unwrap_or(1));
    while running() {
        generation += 1;
        server.publish(&json!({"phase":"searching","generation":generation}));
        match session(&mut server, &keys, &mut pin, generation, &mut voice) {
            Ok(None) => break,
            Ok(Some(enable)) => {
                // Drop only this session. Keep both owner locks and the full
                // bound device ID. Let the old ADV heartbeat expire on pause.
                voice = Voice::selected(enable);
                server.publish(&json!({"phase":"connecting","generation":generation}));
                pause(&mut server, if enable { 150 } else { 3200 });
            }
            Err(fault) => {
                server.installer.offline(now());
                server.finish(Outcome::Unknown);
                server.publish(&json!({"phase":fault.phase(),"generation":generation}));
                if matches!(fault, Fault::Denied | Fault::Identity | Fault::Incompatible) {
                    eprintln!("Fovea ADV: {}", fault.phase());
                    pause(&mut server, 300);
                    return ExitCode::FAILURE;
                }
                let delay = match fault {
                    Fault::Audio => {
                        voice = Voice::Interrupted;
                        // Wait for the old bridge heartbeat to expire.
                        3200
                    }
                    Fault::PoweredOff => 8000,
                    _ => 2500,
                };
                pause(&mut server, delay);
            }
        }
    }
    ExitCode::SUCCESS
}
pub fn main() -> ExitCode {
    let Some(home) = env::home_dir().filter(|p| p.is_absolute()) else {
        return ExitCode::FAILURE;
    };
    let dir = home.join("Library/Caches/com.fovea.adv");
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let registry = || Registry::local(&home, env::current_exe().unwrap_or_default());
    match args.as_slice() {
        ["--verify-managed"] => crate::lifecycle::verify(),
        [action @ ("--verify-package" | "--verify-channel"), arg] => {
            crate::verify::run(action, arg)
        }
        ["--codex-hook"] => {
            let _ = codex::forward(&dir, std::io::stdin().lock());
            ExitCode::SUCCESS
        }
        ["--codex-check"] => {
            println!("{}", registry().inspect().diagnostics());
            ExitCode::SUCCESS
        }
        ["--codex-config"] => {
            let Some(template) = registry().template() else {
                return ExitCode::FAILURE;
            };
            println!("{template}");
            ExitCode::SUCCESS
        }
        ["--check-usb", seconds] => crate::monitor::run(&dir, seconds),
        ["--check"] => {
            let Ok(busy) = ipc::busy(&dir) else {
                eprintln!("Unsafe service directory");
                return ExitCode::FAILURE;
            };
            let rate = hardware::rate();
            let audio = audio_status(rate);
            println!(
                "{}",
                json!({"ownerBusy":busy,"usbCandidates":hardware::ports(),"audio":audio,"rate":rate.max(0),"mode":"inspect"})
            );
            ExitCode::SUCCESS
        }
        ["--service"] | ["--service", "--voice"] | ["--managed"] => {
            let supervisor = if args[0] == "--managed" {
                let Ok((s, None)) = crate::lifecycle::Supervisor::receive(false) else {
                    return ExitCode::from(64);
                };
                Some(s)
            } else {
                None
            };
            match Server::open(&dir) {
                Ok(mut server) => {
                    if let Some(s) = supervisor {
                        if s.detached() {
                            return ExitCode::FAILURE;
                        }
                        server.supervise(s);
                    }
                    server.history = crate::history::History::start(home.clone());
                    server.follow(registry());
                    serve(
                        server,
                        home.join("Library/Application Support/DOT ADV"),
                        args.len() == 2,
                    )
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    eprintln!("Fovea ADV: owner busy");
                    ExitCode::from(75)
                }
                Err(_) => {
                    eprintln!("Fovea ADV: cannot acquire private runtime directory");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!("fovea-adv-service --check | --check-usb SECONDS | --service [--voice] | --codex-check | --codex-config | --codex-hook | --verify-package BUILD | --verify-channel tested|preview");
            ExitCode::from(64)
        }
    }
}
