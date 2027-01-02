//! The scenes the guest draws. The host's expected frames (`vectors/rects.json`) are written
//! separately; the grader never reads this file.
#![allow(dead_code)]

pub const W: u32 = 320;
pub const H: u32 = 240;
pub const BACKGROUND: u32 = 0x1e2a38;

#[derive(Clone, Copy)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy)]
pub struct Item {
    pub name: &'static str,
    pub r: Rect,
    /// 0xRRGGBB.
    pub rgb: u32,
}

pub struct Checkpoint {
    pub name: &'static str,
    /// Painter's order: later items cover earlier ones.
    pub items: &'static [Item],
    /// Rectangles sent with TRANSFER_TO_HOST_2D and RESOURCE_FLUSH; `None` is the whole frame.
    pub damage: Option<&'static [(&'static str, Rect)]>,
}

const fn r(x: u32, y: u32, w: u32, h: u32) -> Rect {
    Rect { x, y, w, h }
}

const PANEL: Item = Item {
    name: "panel",
    r: r(0, 0, 320, 16),
    rgb: 0xe8e4d8,
};
const WIN_A: Rect = r(16, 32, 128, 96);
const WIN_B: Rect = r(168, 48, 136, 120);
const CURSOR_1: Rect = r(100, 180, 8, 12);
const CURSOR_2: Rect = r(240, 200, 8, 12);

pub const CHECKPOINTS: &[Checkpoint] = &[
    Checkpoint {
        name: "desktop",
        items: &[
            PANEL,
            Item {
                name: "window-a",
                r: WIN_A,
                rgb: 0x3a7bd5,
            },
            Item {
                name: "window-b",
                r: WIN_B,
                rgb: 0xd9822b,
            },
            Item {
                name: "cursor",
                r: CURSOR_1,
                rgb: 0xffffff,
            },
        ],
        damage: None,
    },
    // Focus moves to window-b: window-a dims, window-b brightens, the cursor moves.
    Checkpoint {
        name: "focus",
        items: &[
            PANEL,
            Item {
                name: "window-a",
                r: WIN_A,
                rgb: 0x7a8794,
            },
            Item {
                name: "window-b",
                r: WIN_B,
                rgb: 0xf0a040,
            },
            Item {
                name: "cursor",
                r: CURSOR_2,
                rgb: 0xffffff,
            },
        ],
        damage: Some(&[
            ("window-a", WIN_A),
            ("window-b", WIN_B),
            ("cursor-old", CURSOR_1),
            ("cursor", CURSOR_2),
        ]),
    },
    // window-b closes.
    Checkpoint {
        name: "closed",
        items: &[
            PANEL,
            Item {
                name: "window-a",
                r: WIN_A,
                rgb: 0x7a8794,
            },
            Item {
                name: "cursor",
                r: CURSOR_2,
                rgb: 0xffffff,
            },
        ],
        damage: Some(&[("window-b", WIN_B)]),
    },
];

/// The damage rectangle the `stale-rect` build does not transfer.
pub const STALE: (&str, &str) = ("focus", "window-a");
