//! Tells games from other full-screen apps, which should keep the island.

/// What is known about the app in front.
#[derive(Debug, Default)]
pub struct Front {
    /// Full screen in the macOS way, with a menu bar that slides in.
    pub native_full_screen: bool,
    /// The app has removed the menu bar altogether, as many games do.
    pub menu_bar_removed: bool,
    /// One of its windows covers the whole screen; see `fills`.
    pub covers_screen: bool,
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

    pub fn fills_screen(&self) -> bool {
        self.native_full_screen || self.menu_bar_removed || self.covers_screen
    }
}

/// Whose window it is, as far as the desktop is concerned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Owner {
    ThisApp,
    Finder,
    App,
    /// Something without a Dock icon, whose windows may well be invisible.
    Helper,
}

/// Whether the user is on the desktop, given each window in sight and whether
/// it fills the screen. This app's own window is Settings, where the halo has
/// to be seen to be chosen.
pub fn on_desktop(windows: &[(Owner, bool)]) -> bool {
    windows.iter().any(|w| w.0 == Owner::ThisApp)
        || !windows.iter().any(|&(owner, fills)| owner == Owner::App || (owner == Owner::Finder && fills))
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
    fn the_desktop_has_no_app_windows() {
        use Owner::*;
        assert!(on_desktop(&[]));
        assert!(on_desktop(&[(Finder, false), (Helper, true)]));
        assert!(!on_desktop(&[(App, true)]));
        assert!(!on_desktop(&[(Finder, false), (App, false)]));
        assert!(!on_desktop(&[(Finder, true)]));
        assert!(on_desktop(&[(ThisApp, false), (App, true)]));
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
