//! Watch one existing observer stream without sending a command or acquiring
//! a device lease. Output contains counters, not raw service snapshots.
use crate::{hardware::now, service_peer::private_socket, telemetry::wall};
use fovea_adv_core::{
    observer::{snapshot, Lines},
    usb_health::{Monitor, MonitorError},
};
use serde_json::{json, Value};
use std::{
    io::{ErrorKind, Read},
    os::unix::net::UnixStream,
    path::Path,
    process::ExitCode,
    time::Duration,
};

fn observe(mut stream: UnixStream, duration: u64) -> Result<Value, &'static str> {
    stream
        .set_read_timeout(Some(Duration::from_secs(1)))
        .map_err(|_| "socket")?;
    let mut lines = Lines::default();
    let mut buf = [0; 8192];
    let mut probe: Option<Monitor> = None;
    let mut last = now();
    loop {
        let n = match stream.read(&mut buf) {
            Ok(0) => return Err("disconnected"),
            Ok(n) => n,
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::TimedOut
                ) =>
            {
                0
            }
            Err(_) => return Err("socket"),
        };
        let t = now();
        if t.saturating_sub(last) > 8000 {
            return Err("stalled");
        }
        let mut result = Ok(());
        lines
            .feed(&buf[..n], |raw| {
                if result.is_err() {
                    return;
                }
                let Some(s) = snapshot(&raw) else {
                    result = Err(MonitorError::Unverified);
                    return;
                };
                if s["statusAt"]
                    .as_f64()
                    .is_some_and(|at| (wall() - at).abs() > 12.0)
                {
                    result = Err(MonitorError::Stalled);
                    return;
                }
                match &mut probe {
                    Some(p) => result = p.observe(&s, t),
                    None => match Monitor::start(&s, t) {
                        Ok(p) => probe = Some(p),
                        Err(e) => result = Err(e),
                    },
                }
                last = t;
            })
            .map_err(|_| "invalid")?;
        result.map_err(|e| match e {
            MonitorError::NoUsb => "usbInactive",
            MonitorError::Changed => "sessionChanged",
            MonitorError::Stalled => "stalled",
            MonitorError::MissingHealth => "countersUnavailable",
            MonitorError::Unverified => "unverified",
        })?;
        if let Some(p) = &probe {
            if p.elapsed() >= duration {
                return Ok(p.report());
            }
        }
    }
}

pub fn run(dir: &Path, seconds: &str) -> ExitCode {
    let Ok(n @ 1..=86400) = seconds.parse::<u64>() else {
        eprintln!("FoveaService --check-usb SECONDS (1..86400)");
        return ExitCode::from(64);
    };
    let report = private_socket(dir, "observer.sock")
        .map_err(|_| "unavailable")
        .and_then(|socket| observe(socket, 1000 * n))
        .unwrap_or_else(|error| json!({"stable":false,"error":error}));
    println!("{report}");
    if report["stable"] == true {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::Shutdown;

    fn source() -> Value {
        json!({"phase":"online","verified":true,"binding":"local","generation":5,
            "name":"DOT-123456","tag":"M-777777","voiceReady":true,"firmwareBuild":2026121606,
            "statusAt":wall(),"desk":{"wired":true,"keyboard":"USB","usbHealth":{
            "drops":8,"lateReads":11,"private":"EXCLUDED"}}})
    }

    #[test]
    fn observer_monitor_reports_a_transient_drop_and_sends_no_bytes() {
        let (a, mut b) = UnixStream::pair().unwrap();
        let thread = std::thread::spawn(move || {
            let mut data = source();
            writeln!(b, "{data}").unwrap();
            data["desk"]["usbHealth"]["drops"] = 9.into();
            data["desk"]["usbHealth"]["reason"] = "readError".into();
            data["desk"]["keyboard"] = "BLE".into();
            data["desk"]["wired"] = false.into();
            writeln!(b, "{data}").unwrap();
            let mut ok = source();
            ok["desk"]["usbHealth"] = data["desk"]["usbHealth"].take();
            // Keep sending until the observer has sampled the full interval.
            for _ in 0..100 {
                std::thread::sleep(Duration::from_millis(10));
                if writeln!(b, "{ok}").is_err() {
                    break;
                }
            }
            let mut bytes = [0; 1];
            assert!(!matches!(b.read(&mut bytes), Ok(1)));
        });
        let report = observe(a, 30).unwrap();
        thread.join().unwrap();
        assert_eq!(report["stable"], false);
        assert_eq!(report["drops"], 1);
        assert_eq!(report["keyboardFallbacks"], 1);
        assert_eq!(report["wiredOutages"], 1);
        assert_eq!(report["lastReason"], "readError");
        for field in [
            "config",
            "scope",
            "tag",
            "generation",
            "name",
            "desk",
            "history",
            "agents",
        ] {
            assert!(report.get(field).is_none());
        }
        for excluded in ["DOT-", "M-77", "EXCLUDED"] {
            assert!(!report.to_string().contains(excluded));
        }
    }
    #[test]
    fn observer_monitor_rejects_stale_missing_or_invalid_streams() {
        let read = |data: &[u8]| {
            let (a, mut b) = UnixStream::pair().unwrap();
            b.write_all(data).unwrap();
            b.shutdown(Shutdown::Write).unwrap();
            observe(a, 1)
        };
        let check = |s: &Value| read(format!("{s}\n").as_bytes());
        assert_eq!(read(b"not-json\n"), Err("invalid"));
        assert_eq!(check(&source()), Err("disconnected"));
        let mut s = source();
        s["statusAt"] = json!(wall() - 25.);
        assert_eq!(check(&s), Err("stalled"));
        s = source();
        s["desk"]["wired"] = false.into();
        assert_eq!(check(&s), Err("usbInactive"));
        s = source();
        s["desk"]["usbHealth"] = Value::Null;
        assert_eq!(check(&s), Err("countersUnavailable"));
        s = source();
        s["generation"] = 7.into();
        assert_eq!(
            read(format!("{}\n{s}\n", source()).as_bytes()),
            Err("sessionChanged")
        );
    }
}
