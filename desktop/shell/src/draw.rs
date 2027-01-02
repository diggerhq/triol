//! Rendering. One full frame per call, bottom to top: wallpaper, app windows
//! (frame and title bar by the shell, body by the host), launcher rail, menu
//! bar, dropdown, file panel, notifications, switcher.

use crate::apps::{Kind, CATALOG, MENUS};
use crate::host::WindowHost;
use crate::layout::*;
use crate::shell::{drop_item, menu_title, Shell};
use tirol_bootscreen::Canvas;

fn outline(cv: &mut Canvas<'_>, r: Rect, t: usize, c: u32) {
    cv.fill(Rect { h: t, ..r }, c);
    cv.fill(
        Rect {
            y: r.y + r.h - t,
            h: t,
            ..r
        },
        c,
    );
    cv.fill(Rect { w: t, ..r }, c);
    cv.fill(
        Rect {
            x: r.x + r.w - t,
            w: t,
            ..r
        },
        c,
    );
}

fn grow(r: Rect, d: usize) -> Rect {
    Rect {
        x: r.x - d,
        y: r.y - d,
        w: r.w + 2 * d,
        h: r.h + 2 * d,
    }
}

/// A filled triangle with its apex at (`cx`, `top`) and base at `bottom`.
fn peak(cv: &mut Canvas<'_>, cx: usize, top: usize, bottom: usize, half: usize, c: u32) {
    let h = bottom - top;
    for y in top..bottom {
        let d = (y - top) * half / h;
        cv.fill(
            Rect {
                x: cx - d,
                y,
                w: 2 * d + 1,
                h: 1,
            },
            c,
        );
    }
}

/// Letter centred in a square tile.
fn tile(cv: &mut Canvas<'_>, r: Rect, accent: u32, letter: u8) {
    cv.fill(r, accent);
    let s = 3;
    cv.glyph(
        r.x + (r.w - 5 * s) / 2,
        r.y + (r.h - 7 * s) / 2,
        s,
        letter,
        DARK_TEXT,
    );
}

pub fn render(shell: &Shell, host: &dyn WindowHost, cv: &mut Canvas<'_>) {
    wallpaper(cv);
    // Windows. Only the shell's own focus decides the accent title bar.
    let focused = shell.focused().map(|(_, l)| l);
    for w in host.windows() {
        let r = w.rect;
        outline(cv, grow(r, 1), 1, FRAME);
        let title = Rect { h: TITLE_H, ..r };
        let info = &CATALOG[w.app];
        let tc = if Some(w.launch) == focused {
            info.accent
        } else {
            TITLE_IDLE
        };
        cv.fill(title, tc);
        cv.text(r.x + 8, r.y + 8, 1, info.name, DARK_TEXT);
        let body = Rect {
            y: r.y + TITLE_H,
            h: r.h - TITLE_H,
            ..r
        };
        host.paint_body(w.launch, cv, body);
    }

    chrome(shell, cv);
    match shell.focused() {
        Some((app, _)) => {
            let info = &CATALOG[app];
            let (cx, cw) = menu_title(info.name, 0);
            cv.fill(
                Rect {
                    x: cx,
                    y: CHIP_Y,
                    w: cw,
                    h: CHIP_H,
                },
                info.accent,
            );
            cv.text(cx + CHIP_PAD, CHIP_Y + 7, 1, info.name, DARK_TEXT);
            for (i, menu) in MENUS.iter().enumerate().skip(1) {
                let (mx, _) = menu_title(info.name, i);
                cv.text(mx + 4, CHIP_Y + 7, 1, menu.title.unwrap_or(""), BAR_TEXT);
            }
            if let Some(open) = shell.menu {
                for (k, (label, _)) in MENUS[open].items.iter().enumerate() {
                    let r = drop_item(info.name, open, k);
                    cv.fill(r, PANEL);
                    cv.text(r.x + 10, r.y + 9, 1, label, BAR_TEXT);
                }
            }
        }
        None => cv.text(CHIP_X + CHIP_PAD, CHIP_Y + 7, 1, "TIROL", BAR_TEXT),
    }
    let bell_bg = if shell.unread > 0 { BADGE } else { PANEL };
    cv.fill(BELL, bell_bg);
    let digit = b'0' + shell.unread.min(9) as u8;
    cv.glyph(BELL.x + 11, BELL.y + 7, 1, digit, BAR_TEXT);

    // File panel.
    if let Some(path) = &shell.files {
        cv.fill(FILES, PANEL);
        outline(cv, FILES, 1, CATALOG[3].accent);
        cv.text(FILES.x + 10, FILES.y + 12, 1, path, CATALOG[3].accent);
        for (i, row) in shell.file_rows(host, path).iter().enumerate() {
            let r = files_row(i);
            if r.y + r.h > FILES.y + FILES.h {
                break;
            }
            cv.text(r.x + 4, r.y + 8, 1, &row.name, BAR_TEXT);
            if row.dir {
                cv.glyph(r.x + r.w - 12, r.y + 8, 1, b'/', BAR_TEXT);
            }
        }
    }

    // Notifications: the centre lists all of them; otherwise a toast shows
    // the newest until the next input.
    if shell.center {
        cv.fill(CENTER, TOAST);
        for (i, n) in shell.notes.iter().enumerate().take(8) {
            let y = CENTER.y + 10 + i * 20;
            cv.text(
                CENTER.x + 10,
                y,
                1,
                CATALOG[n.app].name,
                CATALOG[n.app].accent,
            );
            cv.text(CENTER.x + 70, y, 1, &n.text, DARK_TEXT);
        }
    } else if shell.toast {
        if let Some(n) = shell.notes.last() {
            cv.fill(TOAST_RECT, TOAST);
            cv.fill(Rect { w: 6, ..TOAST_RECT }, CATALOG[n.app].accent);
            cv.text(
                TOAST_RECT.x + 16,
                TOAST_RECT.y + 12,
                1,
                CATALOG[n.app].name,
                DARK_TEXT,
            );
            cv.text(TOAST_RECT.x + 16, TOAST_RECT.y + 28, 1, &n.text, DARK_TEXT);
        }
    }

    // Switcher.
    if let Some(sel) = shell.switcher {
        let n = shell.mru.len();
        cv.fill(switcher_rect(n), SWITCHER);
        for (i, l) in shell.mru.iter().enumerate() {
            let Some(app) = shell.app_of(*l) else {
                continue;
            };
            let r = switcher_tile(n, i);
            tile(cv, r, CATALOG[app].accent, CATALOG[app].letter);
            if i == sel {
                outline(cv, grow(r, 5), 3, RUNNING);
            }
        }
        if let Some(app) = shell.mru.get(sel).and_then(|l| shell.app_of(*l)) {
            let name = CATALOG[app].name;
            let p = switcher_rect(n);
            let x = p.x + (p.w - name.len() * 6) / 2;
            cv.text(x, p.y + p.h - 22, 1, name, BAR_TEXT);
        }
    }
}

fn wallpaper(cv: &mut Canvas<'_>) {
    // Wallpaper: a flat dusk with a low range of peaks (original).
    cv.fill(
        Rect {
            x: 0,
            y: 0,
            w: WIDTH,
            h: HEIGHT,
        },
        WALL,
    );
    for (cx, top, half) in [(220, 470, 150), (420, 430, 190), (640, 480, 160)] {
        peak(cv, cx, top, HEIGHT, half, WALL_PEAK);
    }
}
fn chrome(shell: &Shell, cv: &mut Canvas<'_>) {
    if shell.launcher().visible() {
        // Launcher rail: tiles, amber bar for running apps, ring on the focused one.
        cv.fill(
            Rect {
                x: 0,
                y: BAR_H,
                w: RAIL_W,
                h: HEIGHT - BAR_H,
            },
            RAIL,
        );
        let focused_app = shell.focused().map(|(a, _)| a);
        for (i, info) in CATALOG.iter().enumerate() {
            let r = tile_rect(i);
            tile(cv, r, info.accent, info.letter);
            let lit = match info.kind {
                Kind::App => shell.instance(i).is_some(),
                Kind::Files => shell.files.is_some(),
                Kind::Unimplemented(_) => false,
            };
            if lit {
                cv.fill(run_rect(i), RUNNING);
            }
            if focused_app == Some(i) {
                outline(cv, grow(r, 3), 2, RING);
            }
        }
    }
    // Menu bar.
    cv.fill(
        Rect {
            x: 0,
            y: 0,
            w: WIDTH,
            h: BAR_H,
        },
        BAR,
    );
    let m = MARK_RECT;
    peak(cv, m.x + m.w / 2, m.y, m.y + m.h, m.w / 2, MARK);
}

/// Paint the launcher and menu over a compositor frame.
pub fn overlay(launcher: crate::launcher::Launcher, cv: &mut Canvas<'_>) {
    chrome(&Shell::with_launcher(launcher), cv);
}
