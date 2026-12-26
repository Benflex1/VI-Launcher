use crate::tools::Tools;
use std::process::Command;
use tauri::{
    App, AppHandle, Manager,
    menu::{MenuBuilder, MenuItemBuilder},
    tray::TrayIconBuilder,
};

/// The libraries the tray backend (`libappindicator-sys`) tries, in its
/// order. It panics on first use when none of them loads, so the tray is only
/// built after one of them has been loaded here.
pub const APPINDICATOR_LIBRARIES: &[&str] = &[
    "libayatana-appindicator3.so.1",
    "libappindicator3.so.1",
    "libayatana-appindicator3.so",
    "libappindicator3.so",
];

/// The first appindicator library the dynamic loader can open, if any.
pub fn appindicator_library() -> Option<&'static str> {
    first_loadable(APPINDICATOR_LIBRARIES)
}

fn first_loadable(names: &[&'static str]) -> Option<&'static str> {
    names.iter().copied().find(|name| {
        let Ok(name) = std::ffi::CString::new(*name) else {
            return false;
        };
        // SAFETY: `name` is a valid C string. The handle is closed at once;
        // the tray backend opens the library again itself.
        unsafe {
            let handle = libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
            if handle.is_null() {
                return false;
            }
            libc::dlclose(handle);
        }
        true
    })
}

pub fn setup(app: &App) {
    if appindicator_library().is_none() {
        // Without the library the tray backend panics and the launcher exits
        // (#16). Minimize then minimizes the window instead of hiding it.
        eprintln!(
            "Pierhead: no system tray, because libayatana-appindicator3 or libappindicator3 is not installed"
        );
        return;
    }
    let (Ok(open), Ok(quit)) = (
        MenuItemBuilder::with_id("vi-open", "Open Pierhead").build(app),
        MenuItemBuilder::with_id("vi-quit", "Quit").build(app),
    ) else {
        return;
    };
    let Ok(menu) = MenuBuilder::new(app).items(&[&open, &quit]).build() else {
        return;
    };
    let mut tray = TrayIconBuilder::with_id("vi-tray")
        .menu(&menu)
        .tooltip("Pierhead")
        .on_menu_event(|app, event| {
            let Some(window) = app.get_webview_window("main") else {
                return;
            };
            match event.id().as_ref() {
                "vi-open" => show(app),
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

/// Brings the window to the front.
pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn watcher(tools: &Tools) -> bool {
    let Some(busctl) = tools.find("busctl") else {
        return false;
    };
    Command::new(busctl)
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
pub fn minimize_launcher(
    app: AppHandle,
    state: tauri::State<'_, crate::App>,
) -> Result<bool, String> {
    let tools = crate::engine(&state)?.tools.clone();
    let window = app
        .get_webview_window("main")
        .ok_or("Launcher window is unavailable")?;
    let has_tray = app.tray_by_id("vi-tray").is_some() && watcher(&tools);
    if has_tray {
        window.hide()
    } else {
        window.minimize()
    }
    .map_err(|error| error.to_string())?;
    Ok(has_tray)
}

#[tauri::command]
pub fn window_control(app: AppHandle, action: &str) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or("Launcher window is unavailable")?;
    match action {
        "drag" => window.start_dragging(),
        "minimize" => window.minimize(),
        "maximize" => {
            if window.is_maximized().map_err(|error| error.to_string())? {
                window.unmaximize()
            } else {
                window.maximize()
            }
        }
        "close" => window.close(),
        _ => return Err(format!("Unknown window action: {action}")),
    }
    .map_err(|error| error.to_string())
}

/// The page has no rounded corners then.
#[tauri::command]
pub fn window_maximized(app: AppHandle) -> bool {
    app.get_webview_window("main").is_some_and(|window| {
        window.is_maximized().unwrap_or_default() || window.is_fullscreen().unwrap_or_default()
    })
}

/// Sends a desktop notification through the freedesktop notification service.
/// Arguments go straight to busctl without a shell, and failures are ignored.
pub fn notify(tools: &Tools, title: &str, body: &str) {
    let Some(busctl) = tools.find("busctl") else {
        return;
    };
    let _ = Command::new(busctl)
        .args([
            "--user",
            "--timeout=2s",
            "call",
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            "Notify",
            "susssasa{sv}i",
            "Pierhead",
            "0",
            "pierhead",
            title,
            body,
            "0",
            "1",
            "desktop-entry",
            "s",
            "pierhead",
            // Milliseconds on screen. busctl would read -1 (server default) as an option.
            "8000",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_library_is_not_reported_as_loadable() {
        assert_eq!(
            first_loadable(&["libvi-launcher-does-not-exist.so.0"]),
            None
        );
    }

    #[test]
    fn the_first_library_that_loads_is_chosen() {
        assert_eq!(
            first_loadable(&[
                "libvi-launcher-does-not-exist.so.0",
                "libc.so.6",
                "libm.so.6"
            ]),
            Some("libc.so.6")
        );
    }

    #[test]
    fn the_probe_covers_the_names_the_tray_backend_loads() {
        // libappindicator-sys 0.10 loads these two first; the unversioned
        // names are its `backcompat` fallbacks.
        assert_eq!(
            &APPINDICATOR_LIBRARIES[..2],
            ["libayatana-appindicator3.so.1", "libappindicator3.so.1"]
        );
    }
}
