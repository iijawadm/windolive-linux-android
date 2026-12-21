//! Where the marks on the screen go, and how they look: circles, arrows,
//! outlines with a few words, and numbers on an app's controls. Everything
//! here is arithmetic and pixels, tested on any system; `win::marks` puts
//! the picture on the screen.

use windolive_client_core::marks::Mark;

use crate::paint::{Canvas, Rgba};

/// How long a drawing stays on the screen.
pub const SHAPES_MS: u32 = 10_000;
/// How long the numbers stay: the time to read them and say one. (The brain
/// takes a number a little longer, `fast_session.py` NUMBERS_S.)
pub const NUMBERS_MS: u32 = 60_000;
/// More marks than this are not drawn: the oldest go.
pub const MAX_MARKS: usize = 200;

/// Warm orange: seen on light and dark apps, and not the bar's blue.
pub const INK: Rgba = Rgba::rgb(255, 138, 0);
const HALO: Rgba = Rgba(20, 12, 0, 130);
pub const BADGE: Rgba = Rgba::rgb(255, 204, 0);
pub const BADGE_TEXT: Rgba = Rgba::rgb(24, 18, 0);
pub const LABEL: Rgba = Rgba::rgb(28, 24, 20);
pub const LABEL_TEXT: Rgba = Rgba::rgb(255, 246, 232);

/// A box in screen pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    fn of(r: [f64; 4]) -> Rect {
        Rect::new(r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32)
    }
    fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }
    fn union(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect::new(
            x,
            y,
            (self.x + self.w).max(o.x + o.w) - x,
            (self.y + self.h).max(o.y + o.h) - y,
        )
    }
    fn grown(&self, by: f32) -> Rect {
        Rect::new(self.x - by, self.y - by, self.w + 2.0 * by, self.h + 2.0 * by)
    }
    /// Moved as little as possible to lie inside `screen`.
    fn inside(&self, screen: &Rect) -> Rect {
        let x = self.x.min(screen.x + screen.w - self.w).max(screen.x);
        let y = self.y.min(screen.y + screen.h - self.h).max(screen.y);
        Rect::new(x, y, self.w, self.h)
    }
}

/// Words on an opaque pill.
#[derive(Debug, Clone, PartialEq)]
pub struct Pill {
    pub rect: Rect,
    pub text: String,
    /// A control's number (else a drawing's label).
    pub number: bool,
}

/// One picture for the whole layer.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// Where it goes on the screen.
    pub rect: Rect,
    pub pills: Vec<Pill>,
    marks: Vec<Mark>,
    k: f32,
}

/// Lays `marks` out. `k`: the screen's scale; `screen`: the desktop, all
/// monitors; `measure(text, number)`: how wide the words are drawn. None:
/// nothing to draw.
pub fn lay_out(marks: &[Mark], k: f32, screen: Rect, measure: impl Fn(&str, bool) -> f32) -> Option<Picture> {
    let marks = &marks[marks.len().saturating_sub(MAX_MARKS)..];
    let mut pills: Vec<Pill> = Vec::new();
    let mut all: Option<Rect> = None;
    let mut cover = |r: Rect| all = Some(all.map_or(r, |a| a.union(&r)));
    let label = |text: &str, target: Rect| -> Option<Pill> {
        if text.trim().is_empty() {
            return None;
        }
        let (w, h) = (measure(text, false) + 20.0 * k, 30.0 * k);
        // Above the target; below it when the top of the screen is too near.
        let above = target.y - h - 10.0 * k;
        let y = if above >= screen.y {
            above
        } else {
            target.y + target.h + 10.0 * k
        };
        Some(Pill {
            rect: Rect::new(target.x + target.w / 2.0 - w / 2.0, y, w, h).inside(&screen),
            text: text.trim().to_string(),
            number: false,
        })
    };
    for m in marks {
        match m {
            Mark::Point { x, y, label: l } => {
                let r = 16.0 * k;
                let spot = Rect::new(*x as f32 - r, *y as f32 - r, 2.0 * r, 2.0 * r);
                cover(spot.grown(14.0 * k));
                pills.extend(label(l, spot));
            }
            Mark::Circle { x, y, r } => {
                let r = *r as f32;
                cover(Rect::new(*x as f32 - r, *y as f32 - r, 2.0 * r, 2.0 * r).grown(6.0 * k));
            }
            Mark::Arrow { x1, y1, x2, y2 } => {
                let (x1, y1, x2, y2) = (*x1 as f32, *y1 as f32, *x2 as f32, *y2 as f32);
                cover(Rect::new(x1.min(x2), y1.min(y2), (x2 - x1).abs(), (y2 - y1).abs()).grown(24.0 * k));
            }
            Mark::Outline { rect, label: l } => {
                let r = Rect::of(*rect);
                cover(r.grown(8.0 * k));
                pills.extend(label(l, r));
            }
            Mark::Number { n, rect } => {
                let text = n.to_string();
                let (w, h) = ((measure(&text, true) + 10.0 * k).max(20.0 * k), 20.0 * k);
                let r = Rect::of(*rect);
                // The control's corner, or the next corner (or just under or over
                // it) that no other number is on already.
                let (l, t) = (r.x - 4.0 * k, r.y - 4.0 * k);
                let (rr, b) = (r.x + r.w - w + 4.0 * k, r.y + r.h - h + 4.0 * k);
                let spots = [(l, t), (rr, t), (l, b), (rr, b), (l, r.y + r.h), (l, r.y - h)]
                    .map(|(x, y)| Rect::new(x, y, w, h).inside(&screen));
                let free = spots.iter().find(|s| !pills.iter().any(|p| p.rect.overlaps(s)));
                pills.push(Pill {
                    rect: *free.unwrap_or(&spots[0]),
                    text,
                    number: true,
                });
            }
        }
    }
    for p in &pills {
        cover(p.rect.grown(3.0 * k));
    }
    let all = all?;
    // Whole pixels, and never more than the desktop.
    let x = all.x.max(screen.x).floor();
    let y = all.y.max(screen.y).floor();
    let w = ((all.x + all.w).min(screen.x + screen.w) - x).ceil();
    let h = ((all.y + all.h).min(screen.y + screen.h) - y).ceil();
    (w >= 1.0 && h >= 1.0).then(|| Picture {
        rect: Rect::new(x, y, w, h),
        pills,
        marks: marks.to_vec(),
        k,
    })
}

impl Picture {
    /// Everything but the words.
    pub fn draw(&self) -> Canvas {
        let k = self.k;
        let mut c = Canvas::new(self.rect.w as i32, self.rect.h as i32);
        let (ox, oy) = (self.rect.x, self.rect.y);
        let wide = 4.0 * k;
        for m in &self.marks {
            match m {
                Mark::Point { x, y, .. } => {
                    let (x, y) = (*x as f32 - ox, *y as f32 - oy);
                    c.glow(x, y, 16.0 * k, 12.0 * k, INK.with_alpha(130));
                    c.ring(x, y, 16.0 * k, wide, INK);
                    c.circle(x, y, 4.0 * k, INK);
                }
                Mark::Circle { x, y, r } => {
                    let (x, y, r) = (*x as f32 - ox, *y as f32 - oy, *r as f32);
                    c.ring(x, y, r + 1.5 * k, wide + 3.0 * k, HALO);
                    c.ring(x, y, r, wide, INK);
                }
                Mark::Arrow { x1, y1, x2, y2 } => {
                    let from = (*x1 as f32 - ox, *y1 as f32 - oy);
                    let to = (*x2 as f32 - ox, *y2 as f32 - oy);
                    let back = (from.1 - to.1).atan2(from.0 - to.0);
                    let long = (from.0 - to.0).hypot(from.1 - to.1);
                    let head = (20.0 * k).min(long / 2.0);
                    let side = |turn: f32| (to.0 + head * (back + turn).cos(), to.1 + head * (back + turn).sin());
                    for (width, ink) in [(wide + 3.0 * k, HALO), (wide, INK)] {
                        for end in [from, side(0.5), side(-0.5)] {
                            c.line(end, to, width, ink);
                        }
                    }
                }
                Mark::Outline { rect, .. } => {
                    let r = Rect::of(*rect).grown(4.0 * k);
                    let (x, y) = (r.x - ox, r.y - oy);
                    let e = 1.5 * k;
                    c.round_rect_line(
                        x - e,
                        y - e,
                        r.w + 2.0 * e,
                        r.h + 2.0 * e,
                        9.0 * k,
                        wide + 2.0 * e,
                        HALO,
                    );
                    c.round_rect_line(x, y, r.w, r.h, 8.0 * k, wide, INK);
                }
                Mark::Number { .. } => {}
            }
        }
        for p in &self.pills {
            let (x, y, w, h) = (p.rect.x - ox, p.rect.y - oy, p.rect.w, p.rect.h);
            let (round, fill, edge) = if p.number {
                (5.0 * k, BADGE, BADGE_TEXT)
            } else {
                (h / 2.0, LABEL, INK)
            };
            c.round_rect(x, y, w, h, round, fill);
            c.round_rect_line(x, y, w, h, round, 1.5 * k, edge);
        }
        c
    }

    /// How long this picture stays.
    pub fn stays_ms(&self) -> u32 {
        if self.marks.iter().any(|m| matches!(m, Mark::Number { .. })) {
            NUMBERS_MS
        } else {
            SHAPES_MS
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 1920.0,
        h: 1080.0,
    };

    fn wide(s: &str, _: bool) -> f32 {
        s.chars().count() as f32 * 8.0
    }

    fn number(n: u32, rect: [f64; 4]) -> Mark {
        Mark::Number { n, rect }
    }

    #[test]
    fn numbers_on_neighbours_do_not_cover_each_other() {
        // A toolbar of small buttons, touching.
        let marks: Vec<Mark> = (0..12)
            .map(|i| number(i + 1, [100.0 + 24.0 * i as f64, 50.0, 24.0, 24.0]))
            .collect();
        let p = lay_out(&marks, 1.0, SCREEN, wide).unwrap();
        assert_eq!(p.pills.len(), 12);
        for (i, a) in p.pills.iter().enumerate() {
            for b in &p.pills[i + 1..] {
                assert!(!a.rect.overlaps(&b.rect), "{} over {}", a.text, b.text);
            }
        }
        assert_eq!(p.stays_ms(), NUMBERS_MS);
    }

    #[test]
    fn everything_stays_on_the_screen() {
        let marks = [
            number(1, [0.0, 0.0, 30.0, 30.0]),
            number(150, [1900.0, 1060.0, 20.0, 20.0]),
            Mark::Outline {
                rect: [1800.0, 2.0, 100.0, 30.0],
                label: "اضغط هنا عشان تحفظ الملف".into(),
            },
        ];
        let p = lay_out(&marks, 1.5, SCREEN, wide).unwrap();
        for pill in &p.pills {
            let r = pill.rect;
            assert!(r.x >= 0.0 && r.y >= 0.0, "{pill:?}");
            assert!(r.x + r.w <= 1920.0 && r.y + r.h <= 1080.0, "{pill:?}");
        }
        // No room above: the words go under the control they are about.
        assert!(p.pills[2].rect.y > 32.0);
        assert!(p.rect.w <= 1920.0 && p.rect.h <= 1080.0);
    }

    #[test]
    fn a_monitor_left_of_the_first_has_negative_places() {
        let desk = Rect::new(-1920.0, 0.0, 3840.0, 1080.0);
        let p = lay_out(&[number(3, [-1000.0, 500.0, 80.0, 30.0])], 1.0, desk, wide).unwrap();
        assert!(p.rect.x < -990.0 && p.rect.x > -1020.0, "{:?}", p.rect);
    }

    #[test]
    fn the_picture_is_only_as_big_as_what_is_drawn() {
        let circle = Mark::Circle {
            x: 500.0,
            y: 400.0,
            r: 40.0,
        };
        let p = lay_out(&[circle], 1.0, SCREEN, wide).unwrap();
        assert!(p.rect.w < 110.0 && p.rect.h < 110.0);
        assert_eq!(p.stays_ms(), SHAPES_MS);
        let c = p.draw();
        let mid = (500.0 - p.rect.x) as i32;
        assert_eq!(c.get(mid, (400.0 - p.rect.y) as i32) >> 24, 0, "the middle stays clear");
        assert!(c.get(mid, (400.0 - 38.0 - p.rect.y) as i32) >> 24 > 200, "the ring");
    }

    #[test]
    fn an_arrow_ends_where_it_points() {
        let arrow = Mark::Arrow {
            x1: 100.0,
            y1: 100.0,
            x2: 300.0,
            y2: 200.0,
        };
        let p = lay_out(&[arrow], 1.0, SCREEN, wide).unwrap();
        let c = p.draw();
        let at = |x: f32, y: f32| c.get((x - p.rect.x) as i32, (y - p.rect.y) as i32) >> 24;
        assert!(at(299.0, 199.5) > 200 && at(200.0, 150.0) > 200);
        assert_eq!(at(290.0, 110.0), 0);
    }

    #[test]
    fn nothing_makes_no_picture() {
        assert!(lay_out(&[], 1.0, SCREEN, wide).is_none());
        // On a screen that is not there any more.
        assert!(
            lay_out(
                &[number(1, [9000.0, 10.0, 20.0, 20.0])],
                1.0,
                Rect::new(0.0, 0.0, 0.0, 0.0),
                wide
            )
            .is_none()
        );
    }
}
