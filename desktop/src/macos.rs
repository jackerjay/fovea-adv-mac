use crate::app_menu;
use crate::observer::Observer;
use crate::recovery;
use serde_json::Value;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex, OnceLock,
};
use tauri::{
    webview::NewWindowResponse, AppHandle, Manager, State, WebviewWindow, WebviewWindowBuilder,
};

static APP: OnceLock<AppHandle> = OnceLock::new();
static CHANNEL: Mutex<Option<Value>> = Mutex::new(None);
static DESKTOP_CHANNEL: Mutex<Option<Value>> = Mutex::new(None);
extern "C" fn channel_state(data: *const u8, n: usize) {
    if data.is_null() || n == 0 || n > 2048 {
        return;
    }
    // SAFETY: Swift borrows a contiguous Data buffer for the synchronous call.
    let raw = unsafe { std::slice::from_raw_parts(data, n) };
    let Ok(model) = serde_json::from_slice::<Value>(raw) else {
        return;
    };
    let mut safe = serde_json::json!({});
    for k in [
        "stage",
        "track",
        "configured",
        "github",
        "version",
        "build",
        "bytes",
        "progress",
    ] {
        if let Some(v) = model
            .get(k)
            .filter(|v| v.is_boolean() || v.is_string() || v.is_u64())
        {
            safe[k] = v.clone()
        }
    }
    let channel = if model["product"] == "mac" {
        &DESKTOP_CHANNEL
    } else {
        &CHANNEL
    };
    if let Ok(mut current) = channel.lock() {
        *current = Some(safe)
    }
}
extern "C" fn check_package(data: *const u8, n: usize, build: u32) -> i32 {
    use fovea_adv_core::firmware::{Package, HEADER, MAX_IMAGE};
    if data.is_null() || !(HEADER + 257..=MAX_IMAGE + HEADER).contains(&n) {
        return 0;
    }
    // SAFETY: immutable bytes are borrowed from the Swift user-selected package.
    let bytes = unsafe { std::slice::from_raw_parts(data, n) }.to_vec();
    Package::verify(bytes, build).is_ok().into()
}
// Called only from the native confirmation handler on a worker thread.
// The web view has neither the approval digest nor a package submission API.
extern "C" fn submit_package(data: *const u8, n: usize, approved: *const u8) -> i32 {
    use fovea_adv_core::{
        firmware::{HEADER, MAX_IMAGE},
        install,
    };
    let Some(app) = APP.get() else { return 0 };
    let desktop = app.state::<Desktop>();
    if desktop.audit
        || recovery::busy()
        || data.is_null()
        || approved.is_null()
        || !(HEADER + 257..=MAX_IMAGE + HEADER).contains(&n)
    {
        return 0;
    }
    let Some(current) = install::approval(&desktop.observer.current()) else {
        return 0;
    };
    // SAFETY: the Swift caller borrows two immutable Data buffers until return.
    if unsafe { std::slice::from_raw_parts(approved, 32) } != current {
        return 0;
    }
    let Ok(home) = app.path().home_dir() else {
        return 0;
    };
    let bytes = unsafe { std::slice::from_raw_parts(data, n) };
    crate::observer::submit(&home, &current, bytes)
        .is_ok()
        .into()
}
struct Desktop {
    observer: Observer,
    service: crate::supervisor::Manager,
    audit: bool,
    english: AtomicBool,
    background: AtomicBool,
    editing: AtomicBool,
    tray_mode: Mutex<Option<ModeSave>>,
}

struct ModeSave {
    generation: u64,
    revision: u32,
    result: Option<String>,
}

impl ModeSave {
    fn status(&self, data: &Value) -> Option<&str> {
        if data["generation"] != self.generation || data["desk"]["revision"] != self.revision {
            return None;
        }
        // The control only moves when the device observer reports the new
        // config. A "saved" result on the command socket can arrive first.
        match self.result.as_deref() {
            None | Some("saved") => Some("saving"),
            other => other,
        }
    }
}

// SAFETY contract: the AppKit entry points run on the main thread.
// Swift copies the JSON during the call, and retains only a static function.
extern "C" {
    fn fovea_mac_setup(callback: extern "C" fn(i32, i32, i64, i64), visible: i32) -> i32;
    fn fovea_window_attach(window: *mut std::ffi::c_void, width: f64, height: f64);
    fn fovea_menu_language(english: i32);
    fn fovea_mac_update(bytes: *const u8, length: usize, english: i32) -> i32;
    fn fovea_mac_visible(visible: i32);
    fn fovea_mac_bluetooth();
    fn fovea_mac_project(destination: i32);
    fn fovea_audio_inspect() -> i32;
    fn fovea_audio_create() -> i32;
    fn fovea_history_action(kind: i32, bytes: *const u8, n: usize, english: i32) -> i32;
    fn fovea_audio_prompt(kind: i32, english: i32) -> i32;
    fn fovea_excerpt_prompt(english: i32) -> i32;
    fn fovea_service_prompt(action: i32, english: i32) -> i32;
    fn fovea_codex_prompt(kind: i32, bytes: *const u8, length: usize, english: i32) -> i32;
    fn fovea_updates_start(
        publish: extern "C" fn(*const u8, usize),
        check: extern "C" fn(*const u8, usize, u32) -> i32,
        submit: extern "C" fn(*const u8, usize, *const u8) -> i32,
    ) -> i32;
    fn fovea_updates_command(action: i32);
}

extern "C" fn navigate(page: i32, mode: i32, generation: i64, revision: i64) {
    let Some(app) = APP.get() else { return };
    if page == 5 {
        if generation > 0 && matches!(mode, 0 | 1) {
            if let Ok(revision) = u32::try_from(revision) {
                switch_mode(app, generation as u64, revision, mode as u8);
            }
        }
        return;
    }
    if page == 6 && generation > 0 && matches!(mode, 0 | 1) {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let _ = switch_bridge(&app, generation as u64, mode == 1);
        });
        return;
    }
    let Some(name) = ["home", "prefs", "voice", "shortcut", "records"].get(page as usize) else {
        return;
    };
    open_main(app, name);
}

fn refresh_tray(app: &AppHandle) {
    let desktop = app.state::<Desktop>();
    native_update(
        &desktop.observer.current(),
        desktop.english.load(Ordering::Relaxed),
    );
}

// Called only by the native status item. There is no hidden-window write API.
fn switch_mode(app: &AppHandle, generation: u64, revision: u32, mode: u8) {
    use fovea_adv_core::edit::{Outcome, Request};
    let desktop = app.state::<Desktop>();
    if desktop.audit || recovery::busy() || desktop.editing.load(Ordering::Relaxed) {
        return;
    }
    let snapshot = desktop.observer.current();
    let Ok(request) = Request::voice_mode(&snapshot, generation, revision, mode) else {
        refresh_tray(app);
        return;
    };
    {
        let Ok(mut job) = desktop.tray_mode.lock() else {
            return;
        };
        if job
            .as_ref()
            .is_some_and(|j| j.result.is_none() || j.status(&snapshot) == Some("saving"))
        {
            return;
        }
        *job = Some(ModeSave {
            generation,
            revision,
            result: None,
        });
    }
    refresh_tray(app);
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let desktop = app.state::<Desktop>();
        let send = || {
            if recovery::busy() || desktop.editing.load(Ordering::Relaxed) {
                return Err(Outcome::Busy);
            }
            request.check(&desktop.observer.current())?;
            let home = app.path().home_dir().map_err(|_| Outcome::Unavailable)?;
            crate::observer::configure(&home, &request)
        };
        let result = send().unwrap_or_else(|e| e.label().into());
        if let Ok(mut job) = desktop.tray_mode.lock() {
            if let Some(job) = job.as_mut() {
                job.result = Some(result);
            }
        }
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || refresh_tray(&handle));
    });
}

fn reveal_main(app: &AppHandle) -> Option<WebviewWindow> {
    let window = app.get_webview_window("main")?;
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    Some(window)
}

fn open_main(app: &AppHandle, name: &'static str) {
    if let Some(window) = reveal_main(app) {
        // Only fixed tray and application menu destinations. No device strings in eval.
        let _ = window.eval(format!("openFromTray('{name}')"));
    }
}
fn native_update(data: &Value, english: bool) -> i32 {
    let mut model = data.clone();
    model["modeControl"] = false.into();
    if let Some(app) = APP
        .get()
        .filter(|a| !recovery::busy() && !a.state::<Desktop>().audit)
    {
        let desktop = app.state::<Desktop>();
        let editing = desktop.editing.load(Ordering::Relaxed);
        if let Ok(job) = desktop.tray_mode.lock() {
            let status = job.as_ref().and_then(|j| j.status(data));
            let pending =
                job.as_ref().is_some_and(|j| j.result.is_none()) || status == Some("saving");
            let supported = data["desk"]["configProtocol"] == fovea_adv_core::edit::PROTOCOL;
            model["modeControl"] = (supported && !editing && !pending).into();
            if editing {
                model["modeStatus"] = "editing".into();
            } else if let Some(status) = status {
                model["modeStatus"] = status.into();
            }
        }
        let generation = data["generation"].as_u64().unwrap_or(0);
        let enable = data["voiceReady"] != true;
        model["bridgeControl"] = fovea_adv_core::bridge::Request { generation, enable }
            .allowed(data)
            .into();
    }
    if let Some(approval) = fovea_adv_core::install::approval(data) {
        model["nativeApproval"] = serde_json::json!(approval);
    }
    let bytes = model.to_string();
    unsafe { fovea_mac_update(bytes.as_ptr(), bytes.len(), english.into()) }
}

// Commands are reachable only from the single local main window. No generic
// socket, URL opener, shell, filesystem, raw flash or recording commands.
#[tauri::command]
fn observe(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    since: u64,
    screen: Option<(u64, u32)>,
    editing: Option<bool>,
) -> Value {
    if let Some(editing) = editing {
        if !desktop.audit && desktop.editing.swap(editing, Ordering::Relaxed) != editing {
            let app = window.app_handle().clone();
            let _ = window.run_on_main_thread(move || refresh_tray(&app));
        }
    }
    let screen = screen.filter(|_| {
        !desktop.audit
            && window.is_visible().unwrap_or(false)
            && !window.is_minimized().unwrap_or(true)
    });
    let mut result = desktop.observer.read(since, screen);
    if !desktop.audit {
        let (current, revision) = desktop.observer.service_snapshot();
        result["service"] = desktop.service.model(&current, revision, recovery::busy());
    }
    // Keep the full instance and installation fingerprint on the native side.
    if let Some(map) = result.get_mut("snapshot").and_then(Value::as_object_mut) {
        map.remove("service");
    }
    if let Some(a) = result
        .get_mut("snapshot")
        .and_then(|snapshot| snapshot.get_mut("agents"))
        .and_then(Value::as_object_mut)
    {
        let allowed = !desktop.audit
            && a.get("context")
                .is_some_and(|context| codex_registry().is_some_and(|r| context == &r.context()));
        a.remove("context");
        let supported = allowed && a.contains_key("scope");
        a.remove("scope");
        a.insert("canExcerpt".into(), supported.into());
        a.insert("canManage".into(), allowed.into());
    }
    if !desktop.audit {
        if recovery::resources().is_some() {
            result["recovery"] = recovery::model();
        }
        if let Ok(model) = CHANNEL.lock() {
            if let Some(channel) = model.as_ref() {
                result["channel"] = channel.clone()
            }
        }
        if let Ok(model) = DESKTOP_CHANNEL.lock() {
            if let Some(channel) = model.as_ref() {
                result["desktopChannel"] = channel.clone()
            }
        }
    }
    result["audit"] = desktop.audit.into();
    result
}
fn codex_registry() -> Option<fovea_adv_codex::Registry> {
    let home = std::env::home_dir()?;
    let program = std::env::current_exe().ok()?.with_file_name("FoveaService");
    if !home.is_absolute()
        || program.starts_with("/Volumes")
        || program
            .components()
            .any(|p| p.as_os_str() == "AppTranslocation")
    {
        return None;
    }
    Some(fovea_adv_codex::Registry::local(&home, program))
}
#[tauri::command]
async fn excerpts(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    action: String,
    revision: u64,
) -> Result<Value, ()> {
    if desktop.audit || !matches!(action.as_str(), "on" | "off" | "read") {
        return Err(());
    }
    let observer = desktop.observer.clone();
    let english = desktop.english.load(Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        let home = std::env::home_dir().ok_or(())?;
        let registry = codex_registry().ok_or(())?;
        let ctx = registry.context();
        let state = observer.current();
        let agent = &state["agents"];
        let eligible = || {
            let latest = observer.current();
            let a = &latest["agents"];
            window.is_visible().unwrap_or(false)
                && !window.is_minimized().unwrap_or(true)
                && (action == "read" || window.is_focused().unwrap_or(false))
                && latest["verified"] == true
                && a["adapter"] == "native"
                && a["context"] == ctx
                && a["scope"].is_string()
                && a["scope"] == agent["scope"]
                && a["excerpts"] == (action != "on")
                && (action != "read" || a["revision"] == revision && agent["revision"] == revision)
        };
        if !eligible() {
            return Err(());
        }
        if action == "on" {
            let (tx, rx) = std::sync::mpsc::channel();
            window
                .run_on_main_thread(move || {
                    let _ = tx.send(unsafe { fovea_excerpt_prompt(english.into()) } == 1);
                })
                .map_err(|_| ())?;
            if !rx.recv().map_err(|_| ())? {
                return Ok(false.into());
            }
            if !eligible() || registry.inspect() != fovea_adv_codex::Link::Native {
                return Err(());
            }
        }
        let value = crate::observer::excerpts(&home, agent, &action, revision).map_err(|_| ())?;
        if action == "read" && !eligible() {
            return Err(());
        }
        Ok(value)
    })
    .await
    .map_err(|_| ())?
}
#[tauri::command]
async fn codex(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    action: String,
    adapter: String,
) -> Result<bool, ()> {
    use fovea_adv_codex::Change;
    if desktop.audit {
        return Err(());
    }
    let (change, kind) = match (action.as_str(), adapter.as_str()) {
        ("install", "off") => (Change::Install, 1),
        ("remove", "native" | "legacy") => (Change::Remove, 2),
        ("migrate", "legacy") => (Change::Migrate, 3),
        _ => return Err(()),
    };
    let observer = desktop.observer.clone();
    let english = desktop.english.load(Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        static EDIT: Mutex<()> = Mutex::new(());
        let _guard = EDIT.try_lock().map_err(|_| ())?;
        let registry = codex_registry().ok_or(())?;
        let context = registry.context();
        let eligible = || {
            let state = observer.current();
            let a = &state["agents"];
            a["protocol"] == fovea_adv_core::agent::PROTOCOL
                && a["context"] == context
                && a["adapter"] == adapter
                && a["error"] == false
                && window.is_visible().unwrap_or(false)
                && !window.is_minimized().unwrap_or(true)
                && window.is_focused().unwrap_or(false)
        };
        if !eligible() {
            return Err(());
        }
        let plan = registry.prepare(&adapter, change).map_err(|_| ())?;
        let path = plan
            .path()
            .to_str()
            .filter(|s| !s.chars().any(char::is_control))
            .ok_or(())?
            .to_owned();
        let (tx, rx) = std::sync::mpsc::channel();
        window
            .run_on_main_thread(move || {
                // SAFETY: the native alert copies this fixed UTF-8 path synchronously.
                let accepted =
                    unsafe { fovea_codex_prompt(kind, path.as_ptr(), path.len(), english.into()) };
                let _ = tx.send(accepted == 1);
            })
            .map_err(|_| ())?;
        if !rx.recv().map_err(|_| ())? {
            return Ok(false);
        }
        if !eligible() {
            return Err(());
        }
        plan.commit().map_err(|_| ())?;
        Ok(true)
    })
    .await
    .map_err(|_| ())?
}
#[tauri::command]
async fn clear_agents(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    generation: u64,
) -> Result<(), ()> {
    if desktop.audit
        || !window.is_visible().unwrap_or(false)
        || window.is_minimized().unwrap_or(true)
        || !crate::observer::can_clear_agents(&desktop.observer.current(), generation)
    {
        return Err(());
    }
    let home = window.app_handle().path().home_dir().map_err(|_| ())?;
    tauri::async_runtime::spawn_blocking(move || crate::observer::clear_agents(&home, generation))
        .await
        .map_err(|_| ())?
        .map_err(|_| ())
}
#[tauri::command]
async fn configure(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    generation: u64,
    base: Option<String>,
    draft: Option<String>,
) -> Result<String, &'static str> {
    use fovea_adv_core::edit::Request;
    if desktop.audit
        || !window.is_visible().unwrap_or(false)
        || window.is_minimized().unwrap_or(true)
    {
        return Err("unavailable");
    }
    let request = match (base, draft) {
        (Some(b), Some(d)) => Request::save(generation, &b, &d).map_err(|e| e.label())?,
        (None, None) => Request::reload(generation),
        _ => return Err("invalid"),
    };
    request
        .check(&desktop.observer.current())
        .map_err(|e| e.label())?;
    let home = window
        .app_handle()
        .path()
        .home_dir()
        .map_err(|_| "unavailable")?;
    tauri::async_runtime::spawn_blocking(move || crate::observer::configure(&home, &request))
        .await
        .map_err(|_| "unknown")?
        .map_err(|e| e.label())
}

#[tauri::command]
fn preferences(app: AppHandle, desktop: State<'_, Desktop>, english: bool, background: bool) {
    if desktop.audit {
        return;
    }
    desktop.background.store(background, Ordering::Relaxed);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let desktop = handle.state::<Desktop>();
        if desktop.english.swap(english, Ordering::Relaxed) != english {
            match app_menu::build(&handle, english).and_then(|m| handle.set_menu(m)) {
                Ok(_) => unsafe { fovea_menu_language(english.into()) },
                Err(err) => eprintln!("Failed to switch application menu language: {err}"),
            }
        }
        native_update(&desktop.observer.current(), english);
    });
}

fn switch_bridge(app: &AppHandle, generation: u64, enable: bool) -> Result<(), ()> {
    let desktop = app.state::<Desktop>();
    let request = fovea_adv_core::bridge::Request { generation, enable };
    if desktop.audit || recovery::busy() || !request.allowed(&desktop.observer.current()) {
        return Err(());
    }
    let home = app.path().home_dir().map_err(|_| ())?;
    crate::observer::bridge(&home, request).map_err(|_| ())
}
#[tauri::command]
async fn pair(window: WebviewWindow, generation: u64, ticket: u32, cancel: bool) -> Result<(), ()> {
    tauri::async_runtime::spawn_blocking(move || {
        let desktop = window.state::<Desktop>();
        let request = fovea_adv_core::pairing::Request {
            generation,
            ticket,
            cancel,
        };
        if desktop.audit
            || !window.is_visible().unwrap_or(false)
            || window.is_minimized().unwrap_or(true)
            || !window.is_focused().unwrap_or(false)
            || !request.allowed(&desktop.observer.current())
        {
            return Err(());
        }
        let home = window.app_handle().path().home_dir().map_err(|_| ())?;
        crate::observer::pair(&home, request).map_err(|_| ())
    })
    .await
    .map_err(|_| ())?
}
#[tauri::command]
async fn bridge(window: WebviewWindow, generation: u64, enable: bool) -> Result<(), ()> {
    if !window.is_visible().unwrap_or(false)
        || window.is_minimized().unwrap_or(true)
        || !window.is_focused().unwrap_or(false)
    {
        return Err(());
    }
    tauri::async_runtime::spawn_blocking(move || {
        switch_bridge(window.app_handle(), generation, enable)
    })
    .await
    .map_err(|_| ())?
}
fn setup_allowed(state: &Value) -> bool {
    (state["voice"].is_null() || state["voice"]["protocol"] == fovea_adv_core::bridge::PROTOCOL)
        && !fovea_adv_core::install::active(state)
        && state["voiceReady"] != true
        && !matches!(
            state["voice"]["stage"].as_str(),
            Some("speaking" | "draining" | "starting" | "pausing" | "pairing")
        )
        && matches!(state["desk"]["recording"].as_u64(), None | Some(0))
}
// The observer only supplies capabilities and totals. Reads always open the
// fixed private database, and copy always resolves a row ID on the host.
#[tauri::command]
async fn drive(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    job: Value,
) -> Result<Value, &'static str> {
    if desktop.audit {
        return Err("unavailable");
    }
    let observer = desktop.observer.clone();
    let english = desktop.english.load(Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || crate::drive::run(window, observer, english, job))
        .await
        .map_err(|_| "interrupted")?
}

#[tauri::command]
fn drive_transfer(cancel: bool) -> Value {
    crate::drive::progress(cancel)
}

#[tauri::command]
async fn history(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    action: String,
    revision: String,
    value: String,
    offset: u32,
) -> Result<Value, ()> {
    use fovea_adv_history::{valid_id, Control, Store, PROTOCOL};
    if desktop.audit || !valid_id(&revision, 16) || value.len() > 1024 {
        return Err(());
    }
    let home = window.app_handle().path().home_dir().map_err(|_| ())?;
    let observer = desktop.observer.clone();
    let english = desktop.english.load(Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        let visible = || {
            window.is_visible().unwrap_or(false)
                && !window.is_minimized().unwrap_or(true)
                && (action == "page" || window.is_focused().unwrap_or(false))
        };
        let fresh = |state: &Value| {
            state["history"]["protocol"] == PROTOCOL
                && (matches!(action.as_str(), "off" | "cardOff")
                    || state["history"]["revision"] == revision)
        };
        let state = observer.current();
        if !visible() || !fresh(&state) {
            return Err(());
        }
        let count = state["history"]["count"].as_u64().ok_or(())?;
        if action == "page" && count > 0 {
            let rows = Store::open(&home, false)
                .and_then(|db| db.page(&value, offset, None))
                .ok_or(())?;
            if !visible() || !fresh(&observer.current()) {
                return Err(());
            }
            return Ok(Value::Array(rows));
        }
        if offset != 0 {
            return Err(());
        }
        let (kind, body, cmd) = match action.as_str() {
            "enable" => (1, value.clone(), format!("enable:{value}")),
            "delete" => (2, value.clone(), format!("delete:{value}")),
            "clear" if value.is_empty() => (3, count.to_string(), action.clone()),
            "cardOn" if value.is_empty() => (
                5,
                state["name"].as_str().ok_or(())?.to_owned(),
                action.clone(),
            ),
            "check" | "off" | "cardOff" if value.is_empty() => (0, String::new(), action.clone()),
            "copy" if count > 0 && valid_id(&value, 32) => {
                let rows = Store::open(&home, false)
                    .and_then(|db| db.page("", 0, Some(&value)))
                    .ok_or(())?;
                let text = rows.first().and_then(|v| v["text"].as_str()).ok_or(())?;
                (4, text.to_owned(), String::new())
            }
            _ => return Err(()),
        };
        let line = format!("hist1:{revision}:{cmd}");
        if kind != 4 && !Control::parse(&line).is_some_and(|r| r.allowed(&state)) {
            return Err(());
        }
        if kind > 0 {
            static DIALOG: Mutex<()> = Mutex::new(());
            let _guard = DIALOG.try_lock().map_err(|_| ())?;
            let (tx, rx) = std::sync::mpsc::channel();
            let current = observer.clone();
            let stamp = revision.clone();
            window
                .run_on_main_thread(move || {
                    if current.current()["history"]["revision"] != stamp {
                        return;
                    }
                    // SAFETY: native code copies the bounded UTF-8 input during this call.
                    let accepted = unsafe {
                        fovea_history_action(kind, body.as_ptr(), body.len(), english.into())
                    };
                    let _ = tx.send(accepted == 1);
                })
                .map_err(|_| ())?;
            let accepted = rx.recv().map_err(|_| ())?;
            if kind == 4 || !accepted {
                return Ok(Value::Bool(accepted));
            }
        }
        if !visible() || !fresh(&observer.current()) {
            return Err(());
        }
        crate::observer::history(&home, &line).map_err(|_| ())?;
        Ok(Value::Bool(true))
    })
    .await
    .map_err(|_| ())?
}

#[tauri::command]
async fn audio(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    action: String,
) -> Result<&'static str, ()> {
    use fovea_adv_core::audio::device_status;
    if desktop.audit
        || !matches!(action.as_str(), "check" | "install" | "create")
        || !window.is_visible().unwrap_or(false)
        || window.is_minimized().unwrap_or(true)
        || !window.is_focused().unwrap_or(false)
    {
        return Err(());
    }
    let observer = desktop.observer.clone();
    let english = desktop.english.load(Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        static SETUP: Mutex<()> = Mutex::new(());
        let _guard = SETUP.try_lock().map_err(|_| ())?;
        let before = unsafe { fovea_audio_inspect() };
        if !matches!((action.as_str(), before), ("install", -2) | ("create", -3)) {
            return Ok(device_status(before));
        }
        let initial = observer.current();
        if !setup_allowed(&initial) {
            return Err(());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        window
            .run_on_main_thread(move || {
                let response = unsafe { fovea_audio_prompt(before, english.into()) };
                let _ = tx.send(response);
            })
            .map_err(|_| ())?;
        let accepted = rx.recv().map_err(|_| ())? == 1;
        if !accepted || before == -2 {
            return Ok(device_status(before));
        }
        let current = observer.current();
        if !window.is_visible().unwrap_or(false)
            || window.is_minimized().unwrap_or(true)
            || !window.is_focused().unwrap_or(false)
            || current["generation"] != initial["generation"]
            || current["phase"] != initial["phase"]
            || !setup_allowed(&current)
        {
            return Err(());
        }
        let result = unsafe { fovea_audio_create() };
        if result == -3 {
            return Err(());
        }
        Ok(device_status(result))
    })
    .await
    .map_err(|_| ())?
}

#[tauri::command]
fn channel(window: WebviewWindow, desktop: State<'_, Desktop>, action: &str) -> Result<(), ()> {
    if desktop.audit || (!matches!(action, "cancel" | "desktopCancel") && recovery::busy()) {
        return Err(());
    }
    let op = match action {
        "cancel" => 0,
        "source" => 1,
        "check" => 2,
        "download" => 3,
        "choose" => 4,
        "export" => 5,
        "review" => 6,
        "desktopCheck" => 7,
        "desktopDownload" => 8,
        "desktopSave" => 9,
        "desktopCancel" => 10,
        _ => return Err(()),
    };
    if !matches!(op, 0 | 10)
        && (!window.is_visible().unwrap_or(false)
            || window.is_minimized().unwrap_or(true)
            || !window.is_focused().unwrap_or(false))
    {
        return Err(());
    }
    window
        .run_on_main_thread(move || unsafe { fovea_updates_command(op) })
        .map_err(|_| ())
}

#[tauri::command]
fn rom(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    action: &str,
    session: u32,
) -> Result<(), ()> {
    use fovea_adv_recovery::{Action, Mode};
    if desktop.audit || window.label() != "main" {
        return Err(());
    }
    if action == "cancel" {
        if recovery::model()["session"] == session {
            recovery::cancel();
        }
        return Ok(());
    }
    if !window.is_visible().unwrap_or(false)
        || window.is_minimized().unwrap_or(true)
        || !window.is_focused().unwrap_or(false)
    {
        return Err(());
    }
    if matches!(action, "first" | "inspect") {
        if desktop.service.changing() {
            return Err(());
        }
        let current = desktop.observer.current();
        for stage in [
            &current["update"]["stage"],
            &current["desk"]["upgrade"]["stage"],
        ] {
            if matches!(
                stage.as_str(),
                Some("confirm" | "write" | "verify" | "restart")
            ) {
                return Err(());
            }
        }
        if recovery::model()["session"] != session {
            return Err(());
        }
        let app = window.app_handle();
        let dir = app
            .path()
            .home_dir()
            .map_err(|_| ())?
            .join("Library/Caches/com.fovea.adv");
        return recovery::start(
            app.clone(),
            dir,
            if action == "first" {
                Mode::First
            } else {
                Mode::Rescue
            },
        )
        .map_err(|_| ());
    }
    let a = match action {
        "install" => Action::Install,
        "update" => Action::Update,
        "rollback" => Action::Rollback,
        "restore" => Action::Restore,
        _ => return Err(()),
    };
    recovery::request(window, session, a, desktop.english.load(Ordering::Relaxed)).map_err(|_| ())
}

#[tauri::command]
async fn service(
    window: WebviewWindow,
    action: String,
    ticket: u64,
) -> Result<Option<u64>, &'static str> {
    use crate::supervisor::Action;
    use fovea_adv_core::lifecycle::Lifetime;
    if window.label() != "main" || window.state::<Desktop>().audit {
        return Err("invalid");
    }
    tauri::async_runtime::spawn_blocking(move || {
        let desktop = window.state::<Desktop>();
        let home = window
            .app_handle()
            .path()
            .home_dir()
            .map_err(|_| "unsafe")?;
        let visible = || {
            window.is_visible().unwrap_or(false)
                && !window.is_minimized().unwrap_or(true)
                && window.is_focused().unwrap_or(false)
        };
        if !visible() {
            return Err("cancelled");
        }
        desktop
            .service
            .execute(&home, &desktop.observer, &action, ticket, |plan| {
                let kind = match plan {
                    Action::Start(Lifetime::App) => 1,
                    Action::Start(Lifetime::Independent) => 2,
                    Action::Stop(id) if id.lifetime == Lifetime::Independent => 4,
                    Action::Stop(_) => 3,
                };
                if !visible() {
                    return Err("cancelled");
                }
                let english = desktop.english.load(Ordering::Relaxed);
                let (tx, rx) = std::sync::mpsc::channel();
                window
                    .run_on_main_thread(move || {
                        // SAFETY: only a fixed action number and language flag reach AppKit.
                        let accepted = unsafe { fovea_service_prompt(kind, english.into()) } == 1;
                        let _ = tx.send(accepted);
                    })
                    .map_err(|_| "cancelled")?;
                Ok(rx.recv().map_err(|_| "cancelled")? && visible())
            })
    })
    .await
    .map_err(|_| "launch")?
}

#[tauri::command]
fn control(window: WebviewWindow, desktop: State<'_, Desktop>, action: &str) -> Result<(), ()> {
    if desktop.audit {
        return Err(());
    }
    match action {
        "quit" if !recovery::writing() && !desktop.service.changing() => {
            window.app_handle().exit(0)
        }
        "settings" => window
            .run_on_main_thread(|| unsafe { fovea_mac_bluetooth() })
            .map_err(|_| ())?,
        "project:mac" | "project:firmware" | "project:credits" => {
            let index = match action {
                "project:mac" => 0,
                "project:firmware" => 1,
                _ => 2,
            };
            window
                .run_on_main_thread(move || unsafe { fovea_mac_project(index) })
                .map_err(|_| ())?;
        }
        "drag" => window.start_dragging().map_err(|_| ())?,
        _ => return Err(()),
    }
    Ok(())
}

#[tauri::command]
fn audit(app: AppHandle, desktop: State<'_, Desktop>, report: Value) {
    if !desktop.audit {
        return;
    }
    let state = desktop.observer.current();
    let expected = (state["voiceReady"] == true) as i32
        | if state["desk"]["config"].is_string() {
            2
        } else {
            0
        };
    let passed = state["verified"] == true
        && state["phase"] == "online"
        && state["desk"]["config"].is_string()
        && report["agentView"] == true
        && report["pages"] == 9
        && report["facts"] == 6
        && report["keys"] == 56
        && report["matching"] == true
        && report["english"] == true
        && report["readOnly"] == true
        && report["draft"] == true;
    let exit = app.clone();
    let _=app.run_on_main_thread(move||{
        let flags=native_update(&state,false);
        // Only booleans/counts in diagnostics. Never print the snapshot or page text.
        let ok=passed && flags==expected;
        println!("Fovea ADV audit: passed={ok} agentView={} pages={} facts={} keys={} readings={} bilingual={} readonly={} profileDraft={} nativeProfile={} voiceReady={} usb={} firmware={} revision={}",
            report["agentView"]==true,report["pages"].as_u64().unwrap_or(0),report["facts"].as_u64().unwrap_or(0),report["keys"].as_u64().unwrap_or(0),
            report["matching"]==true,report["english"]==true,report["readOnly"]==true,report["draft"]==true,
            flags>=0 && flags&2!=0,flags>=0 && flags&1!=0,state["desk"]["wired"]==true,
            state["firmware"].as_str().unwrap_or("-"),state["desk"]["revision"].as_u64().unwrap_or(0));
        exit.exit(if ok{0}else{1});
    });
}

pub fn run() {
    let checking = std::env::args().any(|arg| arg == "--verify-live");
    let desktop = Desktop {
        observer: Observer::new(),
        service: crate::supervisor::Manager::new(),
        audit: checking,
        english: AtomicBool::new(false),
        background: AtomicBool::new(false),
        editing: AtomicBool::new(false),
        tray_mode: Mutex::new(None),
    };
    let app = tauri::Builder::default()
        .manage(desktop)
        .menu(|app| app_menu::build(app, false))
        .on_menu_event(move |app, event| {
            if !checking {
                match event.id().as_ref() {
                    app_menu::ABOUT => open_main(app, "about"),
                    app_menu::SETTINGS => open_main(app, "prefs"),
                    app_menu::SHOW_MAIN => {
                        reveal_main(app);
                    }
                    _ => {}
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            observe,
            configure,
            clear_agents,
            codex,
            excerpts,
            bridge,
            pair,
            history,
            drive,
            drive_transfer,
            audio,
            channel,
            rom,
            service,
            preferences,
            control,
            audit
        ])
        .setup(move |app| {
            if checking {
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            }
            APP.set(app.handle().clone()).map_err(|_| "duplicate app")?;
            if unsafe { fovea_mac_setup(navigate, (!checking).into()) } == 0 {
                return Err(
                    "Missing native tray resources. Build the .app with scripts/build_desktop.py"
                        .into(),
                );
            }
            if unsafe { fovea_updates_start(channel_state, check_package, submit_package) } != 1 {
                return Err("Missing firmware verification key".into());
            }
            let config = &app.config().app.windows[0];
            let window = WebviewWindowBuilder::from_config(app, config)?
                .on_navigation(|u| {
                    u.scheme() == "tauri"
                        && u.host_str() == Some("localhost")
                        && matches!(u.path(), "/" | "/index.html")
                })
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .build()?;
            // SAFETY: setup runs on the main thread. AppKit borrows this
            // Tauri-owned NSWindow and keeps only a weak reference to it.
            unsafe { fovea_window_attach(window.ns_window()?, config.width, config.height) };
            let handle = app.handle().clone();
            let home = app.path().home_dir()?;
            let state = app.state::<Desktop>();
            state.observer.start(&home, move |_| {
                let app = handle.clone();
                let _ = handle.run_on_main_thread(move || refresh_tray(&app));
            });
            if !checking {
                window.show()?;
            } else {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(15));
                    let state = handle.state::<Desktop>().observer.current();
                    let detail = if state["phase"] == "stopped" {
                        "device service not running or unreachable"
                    } else if state["phase"] != "online" {
                        "waiting for online ADV"
                    } else if state["verified"] != true {
                        "waiting for local verification"
                    } else if !state["desk"]["config"].is_string() {
                        "configuration not ready"
                    } else {
                        "webview did not reply"
                    };
                    eprintln!("Audit timed out: {detail}.");
                    handle.exit(2);
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Resized(_))
                && window.is_minimized().unwrap_or(false)
            {
                window.state::<Desktop>().observer.suspend();
                recovery::cancel();
                unsafe { fovea_updates_command(11) }
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let desktop = window.state::<Desktop>();
                if !desktop.audit {
                    api.prevent_close();
                    if recovery::writing() {
                        return;
                    }
                    recovery::cancel();
                    desktop.observer.suspend();
                    let _ = window.hide();
                    unsafe {
                        fovea_updates_command(11);
                        fovea_mac_visible((!desktop.background.load(Ordering::Relaxed)).into())
                    };
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("Fovea ADV setup");
    app.run(move |app, event| {
        if let tauri::RunEvent::ExitRequested { ref api, .. } = event {
            if recovery::writing() || app.state::<Desktop>().service.changing() {
                api.prevent_exit();
            } else {
                recovery::cancel();
            }
        }
        if let tauri::RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } = event
        {
            if !checking {
                unsafe { fovea_mac_visible(1) };
                reveal_main(app);
            }
        }
    });
}
