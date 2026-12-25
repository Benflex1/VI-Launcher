//! Keeps the window on the screen it opens on.

use tauri::{LogicalSize, Window};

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
    if window.is_maximized()? || window.is_fullscreen()? {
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

#[cfg(test)]
mod tests {
    use super::*;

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
