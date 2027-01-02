//! Desktop-owned launcher. Temporary reveal overlays the work area.
use crate::apps::CATALOG;
use crate::layout::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Launcher {
    #[default]
    Pinned,
    Hidden,
    Overlay,
}

impl Launcher {
    pub fn auto_hide(self) -> bool {
        self != Self::Pinned
    }
    pub fn visible(self) -> bool {
        self != Self::Hidden
    }
    pub fn work_area(self) -> Rect {
        let x = if self.auto_hide() { 0 } else { RAIL_W };
        Rect {
            x,
            y: BAR_H,
            w: WIDTH - x,
            h: HEIGHT - BAR_H,
        }
    }
    pub fn set_auto_hide(&mut self, enable: bool) -> bool {
        if enable == self.auto_hide() {
            return false;
        }
        *self = if enable { Self::Hidden } else { Self::Pinned };
        true
    }
    pub fn motion(&mut self, x: usize, y: usize) -> bool {
        if !self.auto_hide() {
            return false;
        }
        let old = *self;
        if x >= RAIL_W || !(BAR_H..HEIGHT).contains(&y) {
            *self = Self::Hidden;
        } else if x == 0 {
            *self = Self::Overlay;
        }
        old != *self
    }
    pub fn captures(self, x: usize, y: usize) -> bool {
        self.visible() && x < RAIL_W && (BAR_H..HEIGHT).contains(&y)
    }
    pub fn tile(self, x: usize, y: usize) -> Option<usize> {
        if !self.captures(x, y) {
            return None;
        }
        (0..CATALOG.len()).find(|&i| contains(tile_rect(i), x, y))
    }
}
