//! Tells games from other full-screen apps, which should keep the island.

/// What is known about the app in front.
#[derive(Debug, Default)]
pub struct Front {
    /// Full screen in the macOS way, with a menu bar that slides in.
    pub native_full_screen: bool,
    /// The app has removed the menu bar altogether, as many games do.
    pub menu_bar_removed: bool,
    /// The menu bar slides in on demand, as it does over full-screen apps.
    pub menu_bar_tucked: bool,
    /// One of its windows covers the whole screen; see `fills`.
    pub covers_screen: bool,
    /// It has a window open here, and is neither Finder nor this app.
    pub has_window: bool,
    pub path: String,
    /// `LSApplicationCategoryType`, such as `public.app-category.strategy-games`.
    pub category: String,
    /// The app asks macOS for Game Mode.
    pub game_mode: bool,
}

impl Front {
    pub fn is_game(&self) -> bool {
        self.game_mode || self.category.ends_with("games") || self.path.to_lowercase().contains("/steamapps/")
    }

    pub fn hides_island(&self) -> bool {
        self.is_game() && self.fills_screen()
    }

    /// The user is in an app, not on the desktop.
    pub fn off_desktop(&self) -> bool {
        self.fills_screen() || self.menu_bar_tucked || self.has_window
    }

    pub fn fills_screen(&self) -> bool {
        self.native_full_screen || self.menu_bar_removed || self.covers_screen
    }
}

/// Whether a window of this size is a full-screen one. Beside a notch macOS
/// leaves a black strip `notch` high above full-screen windows.
pub fn fills(window: (f64, f64), screen: (f64, f64), notch: f64) -> bool {
    window.0 >= screen.0 - 1.0 && window.1 >= screen.1 - notch - 2.0
}

#[cfg(test)]
mod tests {
    use super::*;
    const HOI: &str = "/Users/a/Library/Application Support/Steam/steamapps/common/Hearts of Iron IV/hoi4.app";

    #[test]
    fn full_screen_apps_keep_the_island() {
        let claude = Front {
            native_full_screen: true,
            covers_screen: true,
            path: "/Applications/Claude.app".into(),
            category: "public.app-category.productivity".into(),
            ..Front::default()
        };
        assert!(!claude.hides_island());
        assert!(claude.off_desktop());
        assert!(Front { menu_bar_tucked: true, ..Front::default() }.off_desktop());
        assert!(!Front::default().off_desktop());
        // However macOS describes it, an app that is no game keeps the island.
        let odd = Front { menu_bar_removed: true, covers_screen: true, ..Front::default() };
        assert!(!odd.hides_island());
    }

    #[test]
    fn full_screen_windows_stop_below_the_notch() {
        let screen = (1512.0, 982.0);
        assert!(fills((1512.0, 982.0), screen, 32.0));
        assert!(fills((1512.0, 950.0), screen, 32.0));
        // Zoomed on a desktop, above the Dock.
        assert!(!fills((1512.0, 870.0), screen, 32.0));
        assert!(!fills((756.0, 950.0), screen, 32.0));
    }

    #[test]
    fn an_app_with_a_window_is_not_the_desktop() {
        let app = Front { has_window: true, ..Front::default() };
        assert!(app.off_desktop());
        assert!(!app.hides_island());
    }

    #[test]
    fn games_hide_it_only_in_full_screen() {
        let game = |full| Front { native_full_screen: full, path: HOI.into(), ..Front::default() };
        assert!(game(true).hides_island());
        assert!(!game(false).hides_island());
        assert!(Front { covers_screen: true, path: HOI.into(), ..Front::default() }.hides_island());
        assert!(Front { menu_bar_removed: true, path: HOI.into(), ..Front::default() }.hides_island());
        let store = Front { category: "public.app-category.strategy-games".into(), ..Front::default() };
        assert!(store.is_game());
        assert!(!Front { path: "/Applications/Steam.app".into(), ..Front::default() }.is_game());
    }
}
