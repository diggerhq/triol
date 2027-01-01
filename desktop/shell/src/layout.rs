//! Screen geometry and palette. `vectors/layout.json` holds the same numbers
//! for the grader; `layout_matches_vector` checks they agree.
//!
//! The design is original to Tirol: a slate menu bar with a peak mark, a
//! vertical launcher rail on the left with amber running bars, square tiles
//! with a letter, and server-drawn title bars in each app's accent colour.

pub use tirol_bootscreen::Rect;

pub const WIDTH: usize = 800;
pub const HEIGHT: usize = 600;

// Palette (0x00RRGGBB; the framebuffer ignores the top byte).
pub const WALL: u32 = 0x0035_506A;
pub const WALL_PEAK: u32 = 0x002C_4458;
pub const BAR: u32 = 0x0014_1C26;
pub const BAR_TEXT: u32 = 0x00E6_EDF3;
pub const MARK: u32 = 0x00F2_F5F7;
pub const RAIL: u32 = 0x001C_2733;
pub const RUNNING: u32 = 0x00F2_C14E;
pub const RING: u32 = 0x00F2_F5F7;
pub const DARK_TEXT: u32 = 0x001B_2430;
pub const TITLE_IDLE: u32 = 0x0056_616E;
pub const FRAME: u32 = 0x000E_141B;
pub const PANEL: u32 = 0x0023_2F3C;
pub const SWITCHER: u32 = 0x000E_141B;
pub const BADGE: u32 = 0x00E0_5A47;
pub const TOAST: u32 = 0x00F4_F1E8;

// Menu bar.
pub const BAR_H: usize = 28;
pub const MARK_RECT: Rect = Rect {
    x: 8,
    y: 6,
    w: 20,
    h: 16,
};
/// The focused app's name chip; it opens the app menu.
pub const CHIP_X: usize = 36;
pub const CHIP_Y: usize = 4;
pub const CHIP_H: usize = 20;
pub const CHIP_PAD: usize = 8;
/// Menu titles after the chip, each `MENU_W` wide.
pub const MENU_GAP: usize = 12;
pub const MENU_W: usize = 56;
/// Dropdown under a menu title.
pub const DROP_W: usize = 160;
pub const DROP_ITEM_H: usize = 24;
/// Notifications bell at the right of the bar.
pub const BELL: Rect = Rect {
    x: 764,
    y: 4,
    w: 28,
    h: 20,
};

// Launcher rail.
pub const RAIL_W: usize = 64;
pub const TILE: usize = 48;
pub const TILE_X: usize = 8;
pub const TILE_Y0: usize = 40;
pub const TILE_STEP: usize = 60;
/// Running bar left of each tile.
pub const RUN_X: usize = 2;
pub const RUN_W: usize = 4;
pub const RUN_H: usize = 24;

pub fn tile_rect(i: usize) -> Rect {
    Rect {
        x: TILE_X,
        y: TILE_Y0 + i * TILE_STEP,
        w: TILE,
        h: TILE,
    }
}

pub fn run_rect(i: usize) -> Rect {
    Rect {
        x: RUN_X,
        y: TILE_Y0 + i * TILE_STEP + (TILE - RUN_H) / 2,
        w: RUN_W,
        h: RUN_H,
    }
}

// App windows: the host places them; the shell draws frame and title bar.
pub const TITLE_H: usize = 22;

// Switcher overlay, centred.
pub const SW_TILE: usize = 64;
pub const SW_GAP: usize = 16;
pub const SW_Y: usize = 240;
pub const SW_H: usize = 112;

pub fn switcher_rect(n: usize) -> Rect {
    let w = SW_GAP + n * (SW_TILE + SW_GAP);
    Rect {
        x: (WIDTH - w) / 2,
        y: SW_Y,
        w,
        h: SW_H,
    }
}

pub fn switcher_tile(n: usize, i: usize) -> Rect {
    let p = switcher_rect(n);
    Rect {
        x: p.x + SW_GAP + i * (SW_TILE + SW_GAP),
        y: p.y + 16,
        w: SW_TILE,
        h: SW_TILE,
    }
}

// File panel, docked to the rail.
pub const FILES: Rect = Rect {
    x: 72,
    y: 36,
    w: 280,
    h: 320,
};
pub const FILES_ROW_H: usize = 24;
pub const FILES_ROW_Y0: usize = 36 + 32;

pub fn files_row(i: usize) -> Rect {
    Rect {
        x: FILES.x + 8,
        y: FILES_ROW_Y0 + i * FILES_ROW_H,
        w: FILES.w - 16,
        h: FILES_ROW_H - 2,
    }
}

// Notifications.
pub const TOAST_RECT: Rect = Rect {
    x: 552,
    y: 36,
    w: 240,
    h: 48,
};
pub const CENTER: Rect = Rect {
    x: 552,
    y: 36,
    w: 240,
    h: 200,
};

pub fn contains(r: Rect, x: usize, y: usize) -> bool {
    x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h
}
