use super::*;
use core::fmt::Write;

fn vector_font() -> Vec<(String, [u8; 7])> {
    let text = include_str!("../vectors/font.txt");
    let mut out = Vec::new();
    let mut lines = text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with(';'));
    while let Some(head) = lines.next() {
        let name = head
            .strip_prefix("glyph ")
            .expect("glyph header")
            .to_string();
        let mut rows = [0u8; 7];
        for r in rows.iter_mut() {
            let l = lines.next().expect("glyph row");
            assert_eq!(l.len(), 5, "{name}: {l}");
            *r = l.bytes().fold(0, |a, b| (a << 1) | u8::from(b == b'#'));
        }
        out.push((name, rows));
    }
    out
}

#[test]
fn font_matches_vector() {
    let v = vector_font();
    assert_eq!(v.len(), GLYPHS.len() + 1);
    for (name, rows) in &v {
        let expect = match name.as_str() {
            "box" => BOX,
            "space" => glyph(b' '),
            n => {
                assert_eq!(n.len(), 1);
                glyph(n.as_bytes()[0])
            }
        };
        assert_eq!(*rows, expect, "glyph {name}");
    }
}

#[test]
fn glyphs_are_distinct_and_lower_case_maps() {
    let mut all: Vec<[u8; 7]> = GLYPHS.iter().map(|g| g.1).collect();
    all.push(BOX);
    let n = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), n);
    assert_eq!(glyph(b'r'), glyph(b'R'));
    assert_eq!(glyph(b'~'), BOX);
    assert_ne!(glyph(b'O'), glyph(b'0'));
}

#[test]
fn canvas_rejects_short_buffers_and_small_stride() {
    let mut px = vec![0u32; 10 * 4];
    assert!(Canvas::new(&mut px, 10, 4, 9).is_none());
    assert!(Canvas::new(&mut px, 10, 5, 10).is_none());
    assert!(Canvas::new(&mut px, 10, 4, 10).is_some());
}

#[test]
fn canvas_clips_and_respects_stride() {
    let mut px = vec![0u32; 12 * 3];
    let mut cv = Canvas::new(&mut px, 10, 3, 12).unwrap();
    cv.fill(
        Rect {
            x: 8,
            y: 1,
            w: 10,
            h: 10,
        },
        7,
    );
    cv.put(50, 50, 9);
    // Row 1 and 2: x 8..10 set; the two stride padding pixels untouched.
    for y in 0..3 {
        for x in 0..12 {
            let want = if y >= 1 && (8..10).contains(&x) { 7 } else { 0 };
            assert_eq!(px[y * 12 + x], want, "({x},{y})");
        }
    }
}

#[test]
fn glyph_blocks_are_scaled() {
    let mut px = vec![0u32; 30 * 21];
    let mut cv = Canvas::new(&mut px, 30, 21, 30).unwrap();
    cv.glyph(0, 0, 3, b'T', 1);
    // Top row of T is all ink: 15 pixels wide, 3 tall.
    for y in 0..3 {
        for x in 0..15 {
            assert_eq!(cv.get(x, y), Some(1));
        }
        assert_eq!(cv.get(15, y), Some(0));
    }
    // Stem: middle column only.
    assert_eq!(cv.get(7, 10), Some(1));
    assert_eq!(cv.get(2, 10), Some(0));
}

fn scene() -> Vec<u32> {
    let mut px = vec![0u32; WIDTH * HEIGHT];
    let mut cv = Canvas::new(&mut px, WIDTH, HEIGHT, WIDTH).unwrap();
    draw_scene(&mut cv);
    px
}

#[test]
fn scene_has_logo_elements() {
    let px = scene();
    let at = |x: usize, y: usize| px[y * WIDTH + x];
    assert_eq!(at(0, 0), BG);
    assert_eq!(at(WIDTH - 1, HEIGHT - 1), BG);
    assert_eq!(at(470, 75), SNOW); // back peak apex
    assert_eq!(at(470, 150), PEAK_BACK);
    assert_eq!(at(330, 240), PEAK_FRONT);
    assert_eq!(at(SUN_CENTER.0 + 20, SUN_CENTER.1 - 20), SUN);
    assert_eq!(at(MARK_X + 1, MARK_Y + 1), SNOW); // T's top bar
    assert_eq!(at(BAR.x + 1, BAR.y + 1), SUN);
    assert_eq!(at(PANEL_RECT.x + 1, PANEL_RECT.y + 1), PANEL);
    // Nothing is drawn outside the palette.
    let pal = [BG, SUN, PEAK_BACK, PEAK_FRONT, SNOW, PANEL];
    assert!(px.iter().all(|p| pal.contains(p)));
}

#[test]
fn screen_mirrors_text_into_grid() {
    let mut px = scene();
    let mut s = Screen::new(Canvas::new(&mut px, WIDTH, HEIGHT, WIDTH).unwrap());
    write!(s, "TIROL BOOT\nL").unwrap();
    let at = |x: usize, y: usize| px[y * WIDTH + x];
    // 'T' at row 0 col 0: top-left block is ink.
    assert_eq!(at(TEXT_X, TEXT_Y), TEXT);
    // 'L' at row 1 col 0: first column ink, top-right block background.
    assert_eq!(at(TEXT_X, TEXT_Y + CELL_H), TEXT);
    assert_eq!(at(TEXT_X + 4 * TEXT_SCALE, TEXT_Y + CELL_H), PANEL);
    // The space at col 5 leaves the panel colour.
    assert_eq!(at(TEXT_X + 5 * CELL_W + 1, TEXT_Y + 1), PANEL);
}

#[test]
fn screen_wraps_and_drops_after_last_row() {
    let mut px = scene();
    let before = px.clone();
    let mut s = Screen::new(Canvas::new(&mut px, WIDTH, HEIGHT, WIDTH).unwrap());
    for _ in 0..ROWS {
        s.byte(b'\n');
    }
    s.write_str("XXXX").unwrap();
    assert_eq!(px, before, "text past the last row must not be drawn");

    let mut px = scene();
    let mut s = Screen::new(Canvas::new(&mut px, WIDTH, HEIGHT, WIDTH).unwrap());
    for _ in 0..COLS + 1 {
        s.byte(b'I');
    }
    // The 61st 'I' wraps to row 1, col 0; its top bar starts one block in.
    assert_eq!(px[(TEXT_Y + CELL_H) * WIDTH + TEXT_X + TEXT_SCALE], TEXT);
}

#[test]
fn history_bounds() {
    let mut h = History::default();
    h.write_str("abc").unwrap();
    assert_eq!(h.bytes(), b"abc");
    assert!(!h.overflowed());
    for _ in 0..400 {
        h.write_str("xyz").unwrap();
    }
    assert_eq!(h.bytes().len(), 1024);
    assert!(h.overflowed());
}

#[test]
fn ramfb_config_layout() {
    let c = ramfb_config(0x4100_4000, 800, 600, 3200);
    assert_eq!(
        c,
        [
            0, 0, 0, 0, 0x41, 0x00, 0x40, 0x00, // addr
            b'4', b'2', b'R', b'X', // 'XR24' as a big-endian u32
            0, 0, 0, 0, // flags
            0, 0, 0x03, 0x20, // 800
            0, 0, 0x02, 0x58, // 600
            0, 0, 0x0c, 0x80, // 3200
        ]
    );
    assert_eq!(dma_write_control(0x0020), 0x0020_0018);
}

fn dir(entries: &[(&[u8], u16, u32)], count: u32) -> Vec<u8> {
    let mut d = count.to_be_bytes().to_vec();
    for (name, sel, size) in entries {
        let mut e = [0u8; 64];
        e[0..4].copy_from_slice(&size.to_be_bytes());
        e[4..6].copy_from_slice(&sel.to_be_bytes());
        e[8..8 + name.len()].copy_from_slice(name);
        d.extend_from_slice(&e);
    }
    d
}

fn find(d: &[u8], name: &[u8]) -> Option<(u16, u32)> {
    let mut it = d.iter().copied().chain(core::iter::repeat(0));
    find_file(|| it.next().unwrap(), name)
}

#[test]
fn file_dir_lookup() {
    let d = dir(
        &[
            (b"etc/ramfb-x", 0x21, 1),
            (b"etc/ramfb", 0x2a, 28),
            (b"etc/ramf", 0x22, 3),
        ],
        3,
    );
    assert_eq!(find(&d, b"etc/ramfb"), Some((0x2a, 28)));
    assert_eq!(find(&d, b"etc/ram"), None);
    // Count says 1: the real entry is never reached.
    let d1 = dir(&[(b"etc/ramfb-x", 0x21, 1), (b"etc/ramfb", 0x2a, 28)], 1);
    assert_eq!(find(&d1, b"etc/ramfb"), None);
    // Absurd count is refused rather than scanned.
    assert_eq!(find(&dir(&[], MAX_FILES + 1), b"etc/ramfb"), None);
    assert_eq!(find(&d, b""), None);
}

#[test]
fn challenge_block_matches_e07_transcript() {
    // Binary bytes, including control characters and 0xff, come out as hex.
    let c = [
        0x00, 0x0a, 0x0d, 0x1b, 0x7f, 0x80, 0xff, 0x41, 0x54, 0x30, 0x20, 0x45, 0x4e, 0x44, 0x01,
        0xfe,
    ];
    let mut out = String::new();
    write_challenge(&c, &mut out).unwrap();
    assert_eq!(
        out,
        "T0 BOOT 14\nT0 START 1\nT0 DATA 1 1 000a0d1b7f80ff41543020454e4401fe\nT0 EXIT 1 0\nT0 END\n"
    );
    let mut zeros = String::new();
    write_challenge(&[0; 16], &mut zeros).unwrap();
    assert_ne!(out, zeros);
}

#[test]
fn full_transcript_fits_the_panel() {
    // Six TIROL lines and the five-line T0 block: the last row must be drawn.
    let mut px = scene();
    let mut s = Screen::new(Canvas::new(&mut px, WIDTH, HEIGHT, WIDTH).unwrap());
    for _ in 0..ROWS - 1 {
        s.byte(b'\n');
    }
    s.write_str("T0 END").unwrap();
    assert_eq!(px[(TEXT_Y + (ROWS - 1) * CELL_H) * WIDTH + TEXT_X], TEXT);
}
