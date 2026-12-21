// Integrated only into a disposable test build. Never compiled by the release.
pub(super) static STREAM_STOPS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

extern "C" {
    fn fovea_test_tray(home: i32, generation: i64, revision: i64);
    fn fovea_test_menu(english: i32);
}

#[allow(dead_code)] // Only installed in the live observer build.
extern "C" fn window_navigation(page: i32, _: i32, generation: i64, revision: i64) {
    if matches!(page, 0 | 1) {
        navigate(page, -1, generation, revision);
    }
}

fn check_release(window: &WebviewWindow, expected: usize) -> bool {
    let stopped = STREAM_STOPS.load(std::sync::atomic::Ordering::SeqCst);
    if stopped == expected {
        return true;
    }
    eprintln!("Expected {expected} explicit stops, observed {stopped}");
    window.app_handle().exit(2);
    false
}

#[tauri::command]
fn window_check(
    window: WebviewWindow,
    step: String,
    frame_times: Vec<(String, u32)>,
) -> Result<(), String> {
    let desk = window.state::<Desktop>();
    let snapshot = desk.observer.current();
    let live = std::env::var_os("ADV_OBSERVER_HOME").is_some();
    if (snapshot["firmware"] == "0.4.77") == live
        || snapshot["verified"] != true
        || snapshot["binding"] != "local"
        || snapshot["desk"]["screen"] != true
    {
        return Err("unexpected observer".into());
    }
    let visible = window.is_visible().map_err(|e| e.to_string())?;
    println!("Window check {step}, visible={visible}");
    if !visible {
        return Err("window did not become visible".into());
    }
    match step.as_str() {
        "menu-en" | "menu-zh" if !live => {
            let english = step == "menu-en";
            window
                .run_on_main_thread(move || unsafe { fovea_test_menu(english.into()) })
                .map_err(|e| e.to_string())?;
        }
        "start" => {
            if live {
                let route = match snapshot["desk"]["shortcutRoute"].as_str() {
                    Some(r @ ("USB" | "BLE" | "audioOnly" | "unavailable" | "checking")) => r,
                    _ => "unknown",
                };
                println!("PASS verified local observer, shortcut route {route}");
            }
        }
        "first" => println!("PASS 240x135 RGB332 on both canvases and 480x270 pixelated view"),
        "minimize" => {
            std::thread::spawn(move || {
                let pause = std::time::Duration::from_millis(100);
                window.minimize().unwrap();
                for _ in 0..25 {
                    std::thread::sleep(pause);
                    if window.is_minimized().unwrap_or(false) {
                        std::thread::sleep(pause * 12);
                        if window.is_minimized().unwrap_or(false) {
                            if !check_release(&window, 2) {
                                return;
                            }
                            println!("PASS native window miniaturized");
                            window.unminimize().unwrap();
                            return;
                        }
                    }
                }
                eprintln!("Window not minimized");
                window.app_handle().exit(2);
            });
        }
        "hide" => {
            std::thread::spawn(move || {
                let pause = std::time::Duration::from_millis(100);
                window.app_handle().hide().unwrap();
                // Only hide this disposable application. Never send a global shortcut.
                for _ in 0..24 {
                    std::thread::sleep(pause);
                    if !window.is_visible().unwrap_or(true)
                        && !window.is_minimized().unwrap_or(true)
                    {
                        std::thread::sleep(pause * 9);
                        if !window.is_visible().unwrap_or(true) {
                            if !check_release(&window, 3) {
                                return;
                            }
                            println!("PASS native application hidden without minimizing");
                            window.app_handle().show().unwrap();
                            // Bring the restored test window in front of the app
                            // that became active on hide. WebKit pauses occluded pages.
                            window.set_focus().unwrap();
                            return;
                        }
                    }
                }
                eprintln!("Application did not hide its window");
                window.app_handle().show().unwrap();
                window.app_handle().exit(2);
            });
        }
        "close" | "close-simulated" | "home" | "home-simulated" => {
            let expected = if step.ends_with("-simulated") { 2 } else { 4 };
            let home = step.starts_with("home");
            let generation = snapshot["generation"].as_i64().unwrap_or(-1);
            let revision = snapshot["desk"]["revision"].as_i64().unwrap_or(-1);
            std::thread::spawn(move || {
                let win = window;
                win.close().unwrap();
                std::thread::sleep(std::time::Duration::from_millis(850));
                if win.is_visible().unwrap_or(true) {
                    eprintln!("Window not hidden after close");
                    win.app_handle().exit(2);
                    return;
                }
                if !check_release(&win, expected) {
                    return;
                }
                println!("PASS close kept the app and observer alive");
                let _ = win.run_on_main_thread(move || {
                    // Only this process's test status item, never an installed app.
                    unsafe { fovea_test_tray(home.into(), generation, revision) }
                });
            });
        }
        "tray" if !live && snapshot["history"]["card"] == "sending" => {
            println!("PASS tray and voice storage status agree after the second reopen");
        }
        "pass" | "pass-simulated" => {
            let expected = if step == "pass" { 5 } else { 3 };
            if frame_times.len() != expected
                || frame_times
                    .iter()
                    .any(|(r, _)| !matches!(r.as_str(), "USB" | "BLE"))
            {
                window.app_handle().exit(2);
                return Err("missing first frame measurement".into());
            }
            for (route, elapsed) in frame_times {
                println!("PASS first frame {route} {elapsed} ms");
            }
            if check_release(&window, expected) {
                window.app_handle().exit(0);
            }
        }
        _ => window.app_handle().exit(2),
    }
    Ok(())
}

fn check_timeout(window: &WebviewWindow) {
    let win = window.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        println!(
            "Tauri visible={:?} minimized={:?} size={:?}",
            win.is_visible(),
            win.is_minimized(),
            win.inner_size()
        );
        std::thread::sleep(std::time::Duration::from_secs(35));
        eprintln!("Window test timed out");
        win.app_handle().exit(2);
    });
}
