//! The launcher catalogue. The order is the rail order.

/// Index into [`CATALOG`].
pub type AppId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A separate app the window host launches.
    App,
    /// The shell's own file panel.
    Files,
    /// A rail entry whose implementation does not exist yet (traps UNSUPPORTED).
    Unimplemented(&'static str),
}

pub struct AppInfo {
    pub name: &'static str,
    pub letter: u8,
    pub accent: u32,
    pub kind: Kind,
}

pub const CATALOG: [AppInfo; 5] = [
    AppInfo {
        name: "NOTES",
        letter: b'N',
        accent: 0x005F_B3A1,
        kind: Kind::App,
    },
    AppInfo {
        name: "SKETCH",
        letter: b'S',
        accent: 0x00E0_7A5F,
        kind: Kind::App,
    },
    AppInfo {
        name: "TALLY",
        letter: b'T',
        accent: 0x0081_B1E0,
        kind: Kind::App,
    },
    AppInfo {
        name: "FILES",
        letter: b'F',
        accent: 0x00C9_A6E0,
        kind: Kind::Files,
    },
    AppInfo {
        name: "SETTINGS",
        letter: b'=',
        accent: 0x009A_A5B1,
        kind: Kind::Unimplemented("shell_settings"),
    },
];

pub fn by_name(name: &str) -> Option<AppId> {
    CATALOG.iter().position(|a| a.name == name)
}

/// What a menu item does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Quit,
    /// Sent to the app as a command (the stub app counts documents).
    New,
    /// Not implemented yet: traps as `T0 UNSUPPORTED <launch> <what>`.
    Unsupported(&'static str),
}

pub struct Menu {
    /// `None` is the app menu, titled with the app's name (the chip).
    pub title: Option<&'static str>,
    pub items: &'static [(&'static str, Action)],
}

/// Every app in this catalogue exposes the same global menus. A later ticket
/// (X02's menu protocol) lets apps publish their own.
pub const MENUS: [Menu; 3] = [
    Menu {
        title: None,
        items: &[
            ("ABOUT", Action::Unsupported("menu_about")),
            ("QUIT", Action::Quit),
        ],
    },
    Menu {
        title: Some("FILE"),
        items: &[("NEW", Action::New)],
    },
    Menu {
        title: Some("EDIT"),
        items: &[("UNDO", Action::Unsupported("menu_undo"))],
    },
];
