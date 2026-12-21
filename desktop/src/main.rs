#[cfg(target_os = "macos")]
mod app_menu;
#[cfg(target_os = "macos")]
mod downloader;
#[cfg(target_os = "macos")]
mod drive;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod observer;
#[cfg(target_os = "macos")]
mod recovery;
#[cfg(target_os = "macos")]
#[path = "../../platform/macos/service_peer.rs"]
mod service_peer;
#[cfg(target_os = "macos")]
mod supervisor;

#[cfg(target_os = "macos")]
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--verify-recovery") {
        if !recovery::verify() {
            eprintln!("Invalid recovery resources");
            std::process::exit(2);
        }
        println!("PASS packaged recovery: six pinned resources, ECDSA image and build verified");
        return;
    }
    let audit = match std::env::args().nth(1).as_deref() {
        Some("--verify-service") => supervisor::verify(),
        Some("--verify-service-parent") => supervisor::verify_parent(),
        _ => return macos::run(),
    };
    if let Err(reason) = audit {
        eprintln!("Service verification failed: {reason}");
        std::process::exit(2);
    }
}
#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("Fovea ADV desktop requires the macOS adapter in this preview.");
    std::process::exit(1)
}
