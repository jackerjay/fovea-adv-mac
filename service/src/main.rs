//! A single device owner, launched manually or through an explicit Mac confirmation.
#[cfg(target_os = "macos")]
mod codex;
#[cfg(target_os = "macos")]
mod drive;
#[cfg(target_os = "macos")]
mod hardware;
#[cfg(target_os = "macos")]
mod history;
#[cfg(target_os = "macos")]
mod installer;
#[cfg(target_os = "macos")]
mod ipc;
#[cfg(target_os = "macos")]
mod lifecycle;
#[cfg(target_os = "macos")]
mod monitor;
#[cfg(target_os = "macos")]
mod owner;
#[cfg(target_os = "macos")]
mod pairing;
#[cfg(target_os = "macos")]
mod runtime;
#[cfg(target_os = "macos")]
#[path = "../../platform/macos/service_peer.rs"]
mod service_peer;
#[cfg(target_os = "macos")]
mod telemetry;
#[cfg(all(test, target_os = "macos"))]
mod tests;
#[cfg(target_os = "macos")]
mod verify;

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    owner::main()
}
#[cfg(not(target_os = "macos"))]
fn main() -> std::process::ExitCode {
    eprintln!("No device adapter for this platform.");
    std::process::ExitCode::FAILURE
}
