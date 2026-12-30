//! Where the overlay window belongs, and keeping it there.
//!
//! The window used to be placed only when its content changed size. Anything that
//! moved the ground under it in between stayed wrong until the next TAB: League's
//! fullscreen on a Mac switches the display to another number of points, and a
//! resize can be lost or come late. So the place is worked out again all the time
//! the window is up (`Keeper::next`), from the screen as it is now, and compared
//! with where the window really is.
//!
//! Everything here is in logical pixels (points on macOS), from the top left.

/// Room left to the edges of the screen, as MARGIN in BoxPlacer.tsx.
pub const MARGIN: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    /// The same to within what rounding between logical and physical pixels does.
    pub fn near(&self, o: &Rect) -> bool {
        let close = |a: f64, b: f64| (a - b).abs() <= 1.5;
        close(self.x, o.x) && close(self.y, o.y) && close(self.w, o.w) && close(self.h, o.h)
    }
}

/// Where a window that asks for `size` goes on `screen`. "custom" is `spot`, a
/// share of the room it can move in: the same sum as in BoxPlacer.tsx. Always
/// wholly on the screen.
pub fn target(position: &str, spot: [f64; 2], screen: Rect, size: (f64, f64)) -> Rect {
    let w = size.0.min(screen.w - 2.0 * MARGIN).max(1.0).ceil();
    let h = size.1.min(screen.h - 2.0 * MARGIN).max(1.0).ceil();
    let (right, bottom) = ((screen.w - w - MARGIN).max(0.0), (screen.h - h - MARGIN).max(0.0));
    let (x, y) = match position {
        "top-right" => (right, MARGIN),
        "bottom-left" => (MARGIN, bottom),
        "bottom-right" => (right, bottom),
        "custom" => (
            MARGIN + (right - MARGIN).max(0.0) * spot[0].clamp(0.0, 1.0),
            MARGIN + (bottom - MARGIN).max(0.0) * spot[1].clamp(0.0, 1.0),
        ),
        "center" => ((screen.w - w) / 2.0, (screen.h - h) / 2.0),
        _ => (MARGIN, MARGIN),
    };
    Rect { x: (screen.x + x).floor(), y: (screen.y + y).floor(), w, h }
}

/// Remembers what was asked for, so a window that is not there is asked again.
pub struct Keeper {
    target: Option<Rect>,
    /// Added to what is asked, when the window lands beside it.
    fix: (f64, f64),
    tries: u32,
}

/// After this many in a row, ask only now and then: the system wants it elsewhere.
const TRIES: u32 = 8;
const NOW_AND_THEN: u32 = 20;

impl Keeper {
    pub const fn new() -> Self {
        Keeper { target: None, fix: (0.0, 0.0), tries: 0 }
    }

    /// What to ask the system for, or None when the window is where it belongs.
    /// `window` is where the toolkit has it, `real` where the system draws it if
    /// that can be told. `settled`: the last request has had time to work, so a
    /// window that is still elsewhere really is.
    pub fn next(&mut self, target: Rect, window: Rect, real: Option<Rect>, settled: bool) -> Option<Rect> {
        if self.target != Some(target) {
            // The correction stays: what was off for the last place is off for this one.
            *self = Keeper { target: Some(target), fix: self.fix, tries: 0 };
        }
        let asked = |fix: (f64, f64)| Rect { x: target.x + fix.0, y: target.y + fix.1, ..target };
        let in_place = window.near(&asked(self.fix));
        if in_place && (!settled || real.is_none_or(|r| r.near(&target))) {
            if settled {
                self.tries = 0;
            }
            return None;
        }
        if settled {
            self.tries += 1;
            if self.tries > TRIES && self.tries % NOW_AND_THEN != 0 {
                return None;
            }
            // The toolkit thinks it is right and it is not. The same request again
            // would be skipped as no change, so ask for as much less.
            if let (true, Some(r)) = (in_place, real) {
                let (dx, dy) = (target.x - r.x, target.y - r.y);
                // Only the size is off: move it a point, which sends it all again.
                let nudge = if dx.abs() <= 1.5 && dy.abs() <= 1.5 { 2.0 } else { 0.0 };
                self.fix = (self.fix.0 + dx - nudge, self.fix.1 + dy);
            }
        }
        Some(asked(self.fix))
    }

    /// How often in a row the window was not where it was asked to be.
    pub fn tries(&self) -> u32 {
        self.tries
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: Rect = Rect { x: 0.0, y: 0.0, w: 1512.0, h: 982.0 };
    /// League's fullscreen on the same MacBook.
    const GAME: Rect = Rect { x: 0.0, y: 0.0, w: 3024.0, h: 1964.0 };
    const SPOT: [f64; 2] = [1.0, 0.65];

    fn inside(r: Rect, s: Rect) -> bool {
        r.x >= s.x && r.y >= s.y && r.x + r.w <= s.x + s.w && r.y + r.h <= s.y + s.h
    }

    /// A window system: what it was asked, what the toolkit says, what is drawn.
    struct System {
        window: Rect,
        real: Rect,
        /// How far beside the request it draws.
        off: (f64, f64),
        /// Requests to lose.
        lose: u32,
    }

    impl System {
        fn at(r: Rect) -> Self {
            System { window: r, real: r, off: (0.0, 0.0), lose: 0 }
        }
        fn ask(&mut self, r: Rect) {
            if self.lose > 0 {
                self.lose -= 1;
            } else if !r.near(&self.window) {
                self.window = r;
                self.real = Rect { x: r.x + self.off.0, y: r.y + self.off.1, ..r };
            }
        }
        /// Runs the loop and returns how many rounds it took.
        fn run(&mut self, k: &mut Keeper, t: Rect) -> u32 {
            for round in 0..40 {
                match k.next(t, self.window, Some(self.real), true) {
                    Some(r) => self.ask(r),
                    None if self.real.near(&t) => return round,
                    None => {}
                }
            }
            panic!("never got to {t:?}, stays at {:?}", self.real);
        }
    }

    #[test]
    fn always_on_the_screen() {
        for screen in [DESKTOP, GAME, Rect { x: 1512.0, y: -200.0, w: 1280.0, h: 720.0 }] {
            for size in [(80.0, 24.0), (329.0, 61.0), (1600.0, 90.0), (5000.0, 5000.0)] {
                for p in ["top-left", "top-right", "bottom-left", "bottom-right", "center", "custom"] {
                    for spot in [[0.0, 0.0], SPOT, [1.0, 1.0], [7.0, -3.0]] {
                        let r = target(p, spot, screen, size);
                        assert!(inside(r, screen), "{p} {size:?} {spot:?}: {r:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_box_that_grows_keeps_its_right_edge() {
        let right = |w| { let r = target("custom", SPOT, GAME, (w, 61.0)); r.x + r.w };
        assert_eq!(right(80.0), right(329.0));
    }

    #[test]
    fn follows_the_screen_when_the_game_changes_it() {
        let size = (329.0, 61.0);
        let (small, big) = (target("custom", SPOT, DESKTOP, size), target("custom", SPOT, GAME, size));
        for (from, to, screen) in [(small, big, GAME), (big, small, DESKTOP)] {
            let (mut k, mut s) = (Keeper::new(), System::at(from));
            assert_eq!(s.run(&mut k, from), 0);
            s.run(&mut k, to);
            assert!(inside(s.real, screen));
        }
    }

    #[test]
    fn asks_again_when_a_request_is_lost() {
        // The box as in the report: placed while it was still empty.
        let empty = target("custom", SPOT, DESKTOP, (80.0, 24.0));
        let full = target("custom", SPOT, DESKTOP, (329.0, 61.0));
        let (mut k, mut s) = (Keeper::new(), System::at(Rect { w: 329.0, h: 61.0, ..empty }));
        assert!(!inside(s.real, DESKTOP));
        s.lose = 3;
        s.run(&mut k, full);
        assert!(inside(s.real, DESKTOP));
    }

    #[test]
    fn moves_it_when_only_the_screen_shows_it_elsewhere() {
        let t = target("custom", SPOT, GAME, (329.0, 61.0));
        // The toolkit has it right, but it is drawn where it was before.
        let (mut k, mut s) = (Keeper::new(), System::at(t));
        s.real = Rect { x: 1173.0, ..t };
        s.run(&mut k, t);
        // The same with only the size left behind.
        s.real = Rect { w: 80.0, ..t };
        s.run(&mut k, t);
        // And one that always lands beside what is asked.
        let (mut k, mut s) = (Keeper::new(), System::at(DESKTOP));
        s.off = (0.0, -982.0);
        s.run(&mut k, t);
    }

    #[test]
    fn leaves_a_window_alone_that_is_in_place() {
        let t = target("top-right", SPOT, GAME, (340.0, 700.0));
        let mut k = Keeper::new();
        let rounded = Rect { x: t.x + 0.5, ..t };
        for _ in 0..50 {
            assert_eq!(k.next(t, rounded, Some(rounded), true), None);
            assert_eq!(k.next(t, rounded, None, true), None);
        }
        // Just asked: where it is drawn says nothing yet.
        assert_eq!(k.next(t, t, Some(DESKTOP), false), None);
    }

    #[test]
    fn does_not_fight_a_system_that_says_no() {
        let t = target("top-left", SPOT, GAME, (80.0, 24.0));
        let wide = Rect { w: 136.0, ..t };
        let mut k = Keeper::new();
        let asked = (0..200).filter(|_| k.next(t, wide, None, true).is_some()).count();
        assert!((TRIES as usize..30).contains(&asked), "{asked}");
        // A new place is asked for at once.
        let there = target("center", SPOT, GAME, (80.0, 24.0));
        assert_eq!(k.next(there, wide, None, true), Some(there));
    }
}
