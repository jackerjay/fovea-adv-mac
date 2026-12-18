//! Only an explicitly supervised instance accepts a stop request. A CLI owner
//! is never adopted, and no child asks the kernel to terminate another process.
use crate::{
    ipc::{directory, Server},
    service_peer::{self, Bundle},
};
use fovea_adv_core::lifecycle::{valid, Lifetime, Service};
use std::{
    io::{self, Read},
    path::PathBuf,
    process::ExitCode,
    time::{Duration, Instant},
};

pub struct Supervisor {
    pub service: Service,
    pub parent: libc::pid_t,
    pub app: PathBuf,
}
impl Supervisor {
    pub fn detached(&self) -> bool {
        self.service.lifetime == Lifetime::App && unsafe { libc::getppid() } != self.parent
    }
    pub fn accepts_peer(&self, stream: &std::os::unix::net::UnixStream) -> bool {
        service_peer::peer_matches(stream, &self.app)
            && (self.service.lifetime == Lifetime::Independent
                || service_peer::peer_pid(stream) == Some(self.parent))
    }
    pub fn receive(verification: bool) -> io::Result<(Self, Option<PathBuf>)> {
        let reject = || io::Error::from(io::ErrorKind::PermissionDenied);
        let bundle = Bundle::current("FoveaService")?;
        let parent = unsafe { libc::getppid() };
        if !service_peer::pid_matches(parent, &bundle.app) {
            return Err(reject());
        }
        let mut raw = Vec::new();
        io::stdin().take(99).read_to_end(&mut raw)?;
        let required = if verification { 97 } else { 65 };
        if raw.len() != required || !raw.is_ascii() {
            return Err(reject());
        }
        let input = std::str::from_utf8(&raw).map_err(|_| reject())?;
        let lifetime = match raw[0] {
            b'A' => Lifetime::App,
            b'I' => Lifetime::Independent,
            _ => return Err(reject()),
        };
        let instance = &input[1..33];
        if !valid(instance)
            || input[33..65] != bundle.context
            || unsafe { libc::getppid() } != parent
        {
            return Err(reject());
        }
        let home = if verification {
            Some(service_peer::verification_home(&input[65..])?)
        } else {
            None
        };
        Ok((
            Self {
                service: Service {
                    instance: instance.into(),
                    bundle: bundle.context,
                    lifetime,
                },
                parent,
                app: bundle.app,
            },
            home,
        ))
    }
}

// Explicitly separate, time-bounded packaging check. No Bluetooth, audio,
// credential, history, hook or hardware initializer is reachable on this path.
pub fn verify() -> ExitCode {
    let Ok((supervisor, Some(home))) = Supervisor::receive(true) else {
        return ExitCode::from(64);
    };
    let dir = home.join("Library/Caches/com.fovea.adv");
    for p in [
        &home,
        &home.join("Library"),
        &home.join("Library/Caches"),
        &dir,
    ] {
        if directory(p).is_err() {
            return ExitCode::from(64);
        }
    }
    let mut server = match Server::open(&dir) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return ExitCode::from(75),
        _ => return ExitCode::FAILURE,
    };
    server.supervise(supervisor);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        server.pump(start.elapsed().as_millis() as u64);
        if server.take_stop(None, true) {
            return ExitCode::SUCCESS;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    ExitCode::FAILURE
}
