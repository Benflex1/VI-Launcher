//! Keeps the window on the screen it opens on, and fills a handheld's or a TV's.

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{LogicalSize, Manager, WebviewWindow, Window};

type Size = LogicalSize<f64>;

/// What a panel or a dock may take. Wayland does not tell how much it is.
const PANEL: f64 = 48.0;

/// The size next to panels and other windows, when `size` fits on none of
/// `screens`: a handheld's, or a Full HD one at 150 or 200 %.
fn smaller(size: Size, screens: &[Size]) -> Option<Size> {
    let fits = |screen: &Size| screen.width >= size.width && screen.height >= size.height + PANEL;
    let widest = |a: &&Size, b: &&Size| a.width.total_cmp(&b.width);
    let screen = screens.iter().max_by(widest)?;
    (!screens.iter().any(fits)).then(|| {
        Size::new(
            size.width.min((screen.width * 0.9).floor()),
            size.height.min((screen.height * 0.8).floor()),
        )
    })
}

/// Fills the screen when the window is too large for it. Before the window is
/// shown, Wayland does not know which screen that is. Then all of them count.
pub fn fit(window: &Window) -> tauri::Result<()> {
    if is_large() || window.is_maximized()? || window.is_fullscreen()? {
        return Ok(());
    }
    let screens = match window.current_monitor()? {
        Some(screen) => vec![screen],
        None => window.available_monitors()?,
    };
    let screens: Vec<Size> = screens
        .iter()
        .map(|screen| screen.work_area().size.to_logical(screen.scale_factor()))
        .collect();
    let size = window.inner_size()?.to_logical(window.scale_factor()?);
    if let Some(size) = smaller(size, &screens) {
        // The size it gets when the user takes it off the whole screen.
        window.set_size(size)?;
        window.maximize()?;
    }
    Ok(())
}

/// The whole screen with large text, for a screen that is small or far away.
static LARGE: AtomicBool = AtomicBool::new(false);
/// It was turned off, and the window has not got its own size back yet.
static LEAVING: AtomicBool = AtomicBool::new(false);

/// Whether that is on by itself: in Steam's gaming mode, which shows one program
/// at a time and is used with a controller.
pub fn is_gaming_mode(variable: impl Fn(&str) -> Option<String>) -> bool {
    variable("SteamGamepadUI").as_deref() == Some("1")
        || variable("XDG_CURRENT_DESKTOP").as_deref() == Some("gamescope")
}

/// How much larger everything is, so that a page has the room of a window of
/// about 1060 × 660 on any screen.
fn zoom(size: Size) -> f64 {
    let larger = (size.height / 660.0).min(size.width / 900.0);
    if larger.is_finite() {
        larger.clamp(1.0, 4.0)
    } else {
        1.0
    }
}

/// Turns the large view on or off.
pub fn set_large(window: &WebviewWindow, large: bool) -> tauri::Result<()> {
    LEAVING.store(is_large() && !large, Ordering::Release);
    LARGE.store(large, Ordering::Release);
    window.set_fullscreen(large)?;
    if !large {
        window.set_zoom(1.0)?;
    }
    resized(&window.as_ref().window())
}

pub fn is_large() -> bool {
    LARGE.load(Ordering::Acquire)
}

/// The desktop gives the window its size a moment after it was asked to.
pub fn resized(window: &Window) -> tauri::Result<()> {
    if is_large()
        && let Some(page) = window.get_webview_window(window.label())
    {
        let size = window.inner_size()?.to_logical(window.scale_factor()?);
        page.set_zoom(zoom(size))?;
    }
    if LEAVING.load(Ordering::Acquire) && !window.is_fullscreen()? {
        LEAVING.store(false, Ordering::Release);
        fit(window)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_has_the_same_room_on_a_handheld_and_on_a_tv() {
        let room = |width: f64, height: f64| {
            let zoom = zoom(Size::new(width, height));
            ((width / zoom).round(), (height / zoom).round())
        };
        assert_eq!(room(1280.0, 800.0), (1056.0, 660.0));
        assert_eq!(room(1920.0, 1080.0), (1173.0, 660.0));
        assert_eq!(room(3840.0, 2160.0), (1173.0, 660.0));
        // A narrow one keeps the width that the pages need.
        assert_eq!(room(1080.0, 1920.0), (900.0, 1600.0));
        assert_eq!(room(800.0, 600.0), (800.0, 600.0));
        assert!((zoom(Size::new(0.0, 0.0)) - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn gaming_mode_is_known_by_what_it_sets() {
        let with = |name: &'static str, value: &'static str| {
            is_gaming_mode(|asked| (asked == name).then(|| value.to_owned()))
        };
        assert!(with("SteamGamepadUI", "1"));
        assert!(with("XDG_CURRENT_DESKTOP", "gamescope"));
        assert!(!with("XDG_CURRENT_DESKTOP", "KDE"));
        assert!(!with("PATH", "1"));
    }

    #[test]
    fn only_a_window_that_fits_on_no_screen_gets_smaller() {
        let usual = Size::new(1360.0, 900.0);
        let on = |screens: &[(f64, f64)]| {
            let screens: Vec<_> = screens.iter().map(|(w, h)| Size::new(*w, *h)).collect();
            smaller(usual, &screens).map(|size| (size.width, size.height))
        };
        assert_eq!(on(&[(1920.0, 1080.0)]), None);
        assert_eq!(on(&[(1536.0, 960.0)]), None);
        // A Steam Deck, Full HD at 200 % and a laptop with a panel.
        assert_eq!(on(&[(1280.0, 800.0)]), Some((1152.0, 640.0)));
        assert_eq!(on(&[(960.0, 540.0)]), Some((864.0, 432.0)));
        assert_eq!(on(&[(1600.0, 900.0)]), Some((1360.0, 720.0)));
        // It may open on the larger one.
        assert_eq!(on(&[(1280.0, 800.0), (1920.0, 1080.0)]), None);
        assert_eq!(on(&[]), None);
    }
}
