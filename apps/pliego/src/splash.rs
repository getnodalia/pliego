//! The loading banner: Pliego's icon beside a page of the Kelmscott Press while the window gets
//! ready. The Nodalia apps share it (`nodalia-splash`).

use nodalia_splash::{Colors, Splash};
use pliego_ui_egui::theme::Tokens;
use pliego_ui_egui::{UiState, i18n};

const BACKDROP: &[u8] = include_bytes!("../../../assets/splash/pliego.jpg");
/// Who printed the page, as the banner prints it.
const CREDIT: &str = "Kelmscott Press, 1896";

/// The banner in the saved theme and language, or `None` when it was switched off.
pub fn banner() -> Option<Splash> {
    let mut ui = crate::saved_ui().unwrap_or_default();
    ui.follow_system_language(i18n::system_language());
    let mut splash = from_ui(&ui)?;
    splash = splash.with_home(crate::profile::config_dir().filter(|_| !crate::no_prefs()), &["ui.json"], &ui.language);
    // Preferences: keep the banner at least this long.
    if let Some(seconds) = ui.loading_banner_stay.parse::<u64>().ok().filter(|s| *s > 0) {
        splash = splash.with_min_visible(std::time::Duration::from_secs(seconds.min(10)));
    }
    Some(splash)
}

fn from_ui(ui: &UiState) -> Option<Splash> {
    if !ui.loading_banner {
        return None;
    }
    let t = Tokens::nodalia(ui.brightness);
    let colors = Colors::new(t.app_bar, t.panel, t.text, t.text_dim, t.accent, t.divider);
    let mut splash = Splash::new("Pliego", env!("CARGO_PKG_VERSION"), colors)
        .with_status(i18n::tr(&ui.language, "Starting…"))
        .with_backdrop_jpeg(BACKDROP)
        .with_credit(CREDIT);
    let icon = crate::app_icon().picture(256);
    if icon.width > 0 {
        splash = splash.with_icon_rgba(icon.rgba, icon.width, icon.height);
    }
    Some(splash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_banner_shows_until_it_is_switched_off() {
        assert!(from_ui(&UiState::default()).is_some());
        let mut off = UiState::default();
        off.loading_banner = false;
        assert!(from_ui(&off).is_none());
    }
}
