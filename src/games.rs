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
    /// One of its windows covers the whole screen, menu bar included.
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

    /// A full-screen app rather than a desktop, with or without windows on it.
    pub fn off_desktop(&self) -> bool {
        self.fills_screen() || self.menu_bar_tucked
    }

    pub fn fills_screen(&self) -> bool {
        self.native_full_screen || self.menu_bar_removed || self.covers_screen
    }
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
