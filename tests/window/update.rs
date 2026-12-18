// Appended only to the disposable test executable. Never fall back to a live
// home if the runtime, Tauri or the test runner disagrees about the socket.
fn fixture_home() -> std::path::PathBuf {
    let dir = std::path::PathBuf::from(std::env::var_os("FOVEA_TEST_HOME").unwrap());
    assert!(dir.parent() == Some(std::path::Path::new("/tmp")));
    assert!(dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("adv-"));
    assert_eq!(
        dir.canonicalize().unwrap(),
        std::env::current_dir().unwrap().canonicalize().unwrap()
    );
    assert!(dir
        .join("Library/Caches/com.fovea.adv/update.sock")
        .exists());
    dir
}

extern "C" {
    fn fovea_test_decisions() -> i32;
}

#[tauri::command]
fn update_probe(window: WebviewWindow, step: &str) -> bool {
    let home = fixture_home();
    let s = window.state::<Desktop>().observer.current();
    let stage = &s["update"]["stage"];
    match step {
        "focused" => return window.is_focused().unwrap_or(false),
        "retry" => return home.join("retry").exists(),
        "cancelled" if unsafe { fovea_test_decisions() } == 0 && stage.is_null() => return false,
        "cancelled" if unsafe { fovea_test_decisions() } == 1 && stage.is_null() => (),
        "confirm" | "write" | "verify" | "restart" | "complete"
            if stage == step && unsafe { fovea_test_decisions() } == 2 =>
        {
            ()
        }
        _ => {
            eprintln!(
                "Update window failed at {step}, service stage {stage}, focused {:?}",
                window.is_focused()
            );
            window.app_handle().exit(2);
            return false;
        }
    }
    println!("PASS Tauri update window {step}");
    std::fs::write(home.join(step), []).unwrap();
    if step == "complete" {
        window.app_handle().exit(0);
    }
    true
}
