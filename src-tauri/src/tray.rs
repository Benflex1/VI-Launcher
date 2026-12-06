use std::process::Command;
use tauri::{
    App, AppHandle, Manager,
    menu::{MenuBuilder, MenuItemBuilder},
    tray::TrayIconBuilder,
};

pub fn setup(app: &App) {
    let (Ok(open), Ok(quit)) = (
        MenuItemBuilder::with_id("vi-open", "Open VI Launcher").build(app),
        MenuItemBuilder::with_id("vi-quit", "Quit").build(app),
    ) else {
        return;
    };
    let Ok(menu) = MenuBuilder::new(app).items(&[&open, &quit]).build() else {
        return;
    };
    let mut tray = TrayIconBuilder::with_id("vi-tray")
        .menu(&menu)
        .tooltip("VI Launcher")
        .on_menu_event(|app, event| {
            let Some(window) = app.get_webview_window("main") else {
                return;
            };
            match event.id().as_ref() {
                "vi-open" => {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
                "vi-quit" => {
                    let _ = window.show();
                    let _ = window.close();
                }
                _ => {}
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    let _ = tray.build(app);
}

fn watcher() -> bool {
    Command::new("/usr/bin/busctl")
        .args([
            "--user",
            "--timeout=1s",
            "call",
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            "s",
            "org.kde.StatusNotifierWatcher",
        ])
        .output()
        .is_ok_and(|out| out.status.success() && out.stdout == b"b true\n")
}

#[tauri::command]
pub fn minimize_launcher(app: AppHandle) -> Result<bool, String> {
    let window = app
        .get_webview_window("main")
        .ok_or("Launcher window is unavailable")?;
    let has_tray = app.tray_by_id("vi-tray").is_some() && watcher();
    if has_tray {
        window.hide()
    } else {
        window.minimize()
    }
    .map_err(|error| error.to_string())?;
    Ok(has_tray)
}
