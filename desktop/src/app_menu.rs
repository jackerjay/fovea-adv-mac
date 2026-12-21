//! macOS application menus use the same language preference as the window and tray.
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem as Native, Submenu, HELP_SUBMENU_ID},
    AppHandle, Wry,
};

pub const ABOUT: &str = "fovea.about";
pub const SETTINGS: &str = "fovea.settings";
pub const SHOW_MAIN: &str = "fovea.show-main";

pub fn build(app: &AppHandle, english: bool) -> tauri::Result<Menu<Wry>> {
    let t = |zh: &'static str, en: &'static str| if english { en } else { zh };
    let name = &app.package_info().name;
    let close = || Native::close_window(app, Some(t("关闭窗口", "Close Window")));
    // Keep AppKit's responder chain and accelerators for system commands.
    let application = Submenu::with_items(
        app,
        name,
        true,
        &[
            &MenuItem::with_id(
                app,
                ABOUT,
                t("关于 Fovea ADV", "About Fovea ADV"),
                true,
                None::<&str>,
            )?,
            &Native::separator(app)?,
            &MenuItem::with_id(
                app,
                SETTINGS,
                t("偏好设置…", "Settings…"),
                true,
                Some("Cmd+,"),
            )?,
            &Native::separator(app)?,
            &Native::services(app, Some(t("服务", "Services")))?,
            &Native::separator(app)?,
            &Native::hide(app, Some(&format!("{} {name}", t("隐藏", "Hide"))))?,
            &Native::hide_others(app, Some(t("隐藏其他", "Hide Others")))?,
            &Native::separator(app)?,
            &Native::quit(app, Some(&format!("{} {name}", t("退出", "Quit"))))?,
        ],
    )?;
    let file = Submenu::with_items(app, t("文件", "File"), true, &[&close()?])?;
    let edit = Submenu::with_items(
        app,
        t("编辑", "Edit"),
        true,
        &[
            &Native::undo(app, Some(t("撤销", "Undo")))?,
            &Native::redo(app, Some(t("重做", "Redo")))?,
            &Native::separator(app)?,
            &Native::cut(app, Some(t("剪切", "Cut")))?,
            &Native::copy(app, Some(t("复制", "Copy")))?,
            &Native::paste(app, Some(t("粘贴", "Paste")))?,
            &Native::select_all(app, Some(t("全选", "Select All")))?,
        ],
    )?;
    let view = Submenu::with_items(
        app,
        t("显示", "View"),
        true,
        &[&MenuItem::with_id(
            app,
            SHOW_MAIN,
            t("显示主窗口", "Show Main Window"),
            true,
            None::<&str>,
        )?],
    )?;
    // The one fixed-size window has no tiling or zoom actions. Registering
    // this as AppKit's multi-window list would add those actions back.
    let window = Submenu::with_items(
        app,
        t("窗口", "Window"),
        true,
        &[
            &Native::minimize(app, Some(t("最小化", "Minimize")))?,
            &Native::separator(app)?,
            &close()?,
        ],
    )?;
    let help = Submenu::with_id_and_items(app, HELP_SUBMENU_ID, t("帮助", "Help"), true, &[])?;
    Menu::with_items(app, &[&application, &file, &edit, &view, &window, &help])
}
