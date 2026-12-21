//! Software drawing for the app's own windows (the control bar, the pointer
//! ring, the Settings and welcome backgrounds): anti-aliased rounded
//! rectangles, circles, rings and soft shadows into a premultiplied BGRA
//! buffer, the layout a 32-bit top-down DIB section has. GDI draws aliased
//! shapes only, so the shapes are drawn here and the text by GDI on top.
//! OS-neutral and tested on any OS.

/// A straight (not premultiplied) color with alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
        Rgba(r, g, b, 255)
    }

    pub const fn with_alpha(self, a: u8) -> Rgba {
        Rgba(self.0, self.1, self.2, a)
    }

    /// `0x00BBGGRR`, as GDI's COLORREF holds it.
    pub const fn colorref(self) -> u32 {
        self.0 as u32 | (self.1 as u32) << 8 | (self.2 as u32) << 16
    }

    /// Mixed with `other`: `t` = 0 is self, 1 is other (alpha kept).
    pub fn mix(self, other: Rgba, t: f32) -> Rgba {
        let t = t.clamp(0.0, 1.0);
        let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Rgba(m(self.0, other.0), m(self.1, other.1), m(self.2, other.2), self.3)
    }
}

/// Premultiplied BGRA pixels, row by row from the top (`0xAARRGGBB`).
#[derive(Debug, Clone, PartialEq)]
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

/// How much of the pixel centered at distance `d` from an edge is inside
/// (negative `d` is inside): a one-pixel ramp, so edges are smooth.
fn coverage(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

/// Signed distance from (`x`, `y`) to the rounded rectangle at (`l`, `t`)
/// of size `w`×`h` with corner radius `r` (negative inside).
pub fn round_rect_distance(x: f32, y: f32, l: f32, t: f32, w: f32, h: f32, r: f32) -> f32 {
    let r = r.clamp(0.0, w.min(h) / 2.0);
    let (cx, cy) = (l + w / 2.0, t + h / 2.0);
    let qx = (x - cx).abs() - (w / 2.0 - r);
    let qy = (y - cy).abs() - (h / 2.0 - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Canvas {
        let (w, h) = (w.max(1), h.max(1));
        Canvas {
            w,
            h,
            px: vec![0; (w * h) as usize],
        }
    }

    /// Every pixel `c`, replacing what was there.
    pub fn fill(&mut self, c: Rgba) {
        let p = premultiplied(c, 1.0);
        self.px.fill(p);
    }

    pub fn get(&self, x: i32, y: i32) -> u32 {
        self.px[(y * self.w + x) as usize]
    }

    /// `c` over the pixel at (`x`, `y`) with `cover` (0..1) of it covered.
    fn blend(&mut self, x: i32, y: i32, c: Rgba, cover: f32) {
        if cover <= 0.0 || x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let i = (y * self.w + x) as usize;
        self.px[i] = over(premultiplied(c, cover), self.px[i]);
    }

    /// Calls `cover(x, y)` for every pixel center in the box (clipped) and
    /// blends `c` with what it answers.
    fn shape(&mut self, l: f32, t: f32, r: f32, b: f32, c: Rgba, cover: impl Fn(f32, f32) -> f32) {
        let x0 = (l.floor() as i32).max(0);
        let y0 = (t.floor() as i32).max(0);
        let x1 = (r.ceil() as i32).min(self.w);
        let y1 = (b.ceil() as i32).min(self.h);
        for y in y0..y1 {
            for x in x0..x1 {
                let k = cover(x as f32 + 0.5, y as f32 + 0.5);
                self.blend(x, y, c, k);
            }
        }
    }

    /// A filled rounded rectangle.
    pub fn round_rect(&mut self, l: f32, t: f32, w: f32, h: f32, r: f32, c: Rgba) {
        self.shape(l - 1.0, t - 1.0, l + w + 1.0, t + h + 1.0, c, |x, y| {
            coverage(round_rect_distance(x, y, l, t, w, h, r))
        });
    }

    /// The outline of a rounded rectangle, `width` thick, inside its edge.
    #[allow(clippy::too_many_arguments)] // a box, a radius, a width and a color
    pub fn round_rect_line(&mut self, l: f32, t: f32, w: f32, h: f32, r: f32, width: f32, c: Rgba) {
        self.shape(l - 1.0, t - 1.0, l + w + 1.0, t + h + 1.0, c, |x, y| {
            let d = round_rect_distance(x, y, l, t, w, h, r);
            (coverage(d) - coverage(d + width)).max(0.0)
        });
    }

    /// A soft shadow under a rounded rectangle, fading over `blur` pixels.
    #[allow(clippy::too_many_arguments)] // a box, a radius, a width and a color
    pub fn shadow(&mut self, l: f32, t: f32, w: f32, h: f32, r: f32, blur: f32, c: Rgba) {
        let blur = blur.max(1.0);
        self.shape(l - blur, t - blur, l + w + blur, t + h + blur, c, |x, y| {
            let d = round_rect_distance(x, y, l, t, w, h, r);
            let k = (1.0 - (d + blur) / (2.0 * blur)).clamp(0.0, 1.0);
            k * k * (3.0 - 2.0 * k)
        });
    }

    /// A straight stroke with round ends.
    pub fn line(&mut self, (x1, y1): (f32, f32), (x2, y2): (f32, f32), width: f32, c: Rgba) {
        let half = width / 2.0;
        let (dx, dy) = (x2 - x1, y2 - y1);
        let long = (dx * dx + dy * dy).max(f32::EPSILON);
        let e = half + 1.0;
        self.shape(
            x1.min(x2) - e,
            y1.min(y2) - e,
            x1.max(x2) + e,
            y1.max(y2) + e,
            c,
            |x, y| {
                let t = (((x - x1) * dx + (y - y1) * dy) / long).clamp(0.0, 1.0);
                coverage((x - x1 - t * dx).hypot(y - y1 - t * dy) - half)
            },
        );
    }

    /// A filled circle.
    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        self.shape(cx - r - 1.0, cy - r - 1.0, cx + r + 1.0, cy + r + 1.0, c, |x, y| {
            coverage(((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r)
        });
    }

    /// A ring of outer radius `r`, `width` thick.
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, c: Rgba) {
        self.shape(cx - r - 1.0, cy - r - 1.0, cx + r + 1.0, cy + r + 1.0, c, |x, y| {
            let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r;
            (coverage(d) - coverage(d + width)).max(0.0)
        });
    }

    /// A soft glow around a circle: strongest at its edge, gone `blur` out.
    pub fn glow(&mut self, cx: f32, cy: f32, r: f32, blur: f32, c: Rgba) {
        let blur = blur.max(1.0);
        self.shape(cx - r - blur, cy - r - blur, cx + r + blur, cy + r + blur, c, |x, y| {
            let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r;
            if d < 0.0 {
                return 0.0;
            }
            let k = (1.0 - d / blur).clamp(0.0, 1.0);
            k * k
        });
    }

    /// A horizontal gradient from `a` (left) to `b` (right) over the box.
    pub fn gradient(&mut self, l: i32, t: i32, w: i32, h: i32, a: Rgba, b: Rgba) {
        for x in l.max(0)..(l + w).min(self.w) {
            let c = a.mix(b, (x - l) as f32 / (w.max(2) - 1) as f32);
            let p = premultiplied(c, 1.0);
            for y in t.max(0)..(t + h).min(self.h) {
                let i = (y * self.w + x) as usize;
                self.px[i] = over(p, self.px[i]);
            }
        }
    }

    /// The same picture flipped left to right (an Arabic layout of a
    /// picture drawn for English).
    pub fn mirrored(&self) -> Canvas {
        let mut out = self.clone();
        for y in 0..self.h {
            let row = (y * self.w) as usize;
            out.px[row..row + self.w as usize].reverse();
        }
        out
    }

    /// The alpha of every pixel (0..=255).
    pub fn alphas(&self) -> Vec<u8> {
        self.px.iter().map(|p| (p >> 24) as u8).collect()
    }

    /// GDI clears the alpha byte of every pixel it draws text on. Puts back
    /// the alpha each pixel had (`saved`, from [`Canvas::alphas`]) wherever
    /// it was cleared; text is only drawn on opaque parts, so the color GDI
    /// wrote stands as it is.
    pub fn restore_alpha(&mut self, saved: &[u8]) {
        for (p, a) in self.px.iter_mut().zip(saved) {
            if *p >> 24 == 0 && *a != 0 {
                *p = (*p & 0x00ff_ffff) | (*a as u32) << 24;
            }
        }
    }
}

/// `c` premultiplied, with `cover` of its alpha.
pub fn premultiplied(c: Rgba, cover: f32) -> u32 {
    let a = (c.3 as f32 * cover.clamp(0.0, 1.0)).round();
    let m = |v: u8| ((v as f32 * a / 255.0).round() as u32).min(255);
    (a as u32) << 24 | m(c.0) << 16 | m(c.1) << 8 | m(c.2)
}

/// Premultiplied `src` over `dst`.
pub fn over(src: u32, dst: u32) -> u32 {
    let sa = src >> 24;
    if sa == 255 {
        return src;
    }
    if sa == 0 {
        return dst;
    }
    let inv = 255 - sa;
    let ch = |shift: u32| {
        let s = (src >> shift) & 0xff;
        let d = (dst >> shift) & 0xff;
        (s + (d * inv + 127) / 255).min(255) << shift
    };
    ch(24) | ch(16) | ch(8) | ch(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Rgba = Rgba::rgb(255, 255, 255);

    #[test]
    fn premultiply_and_over() {
        assert_eq!(premultiplied(Rgba(255, 0, 0, 255), 1.0), 0xffff_0000);
        assert_eq!(premultiplied(Rgba(255, 0, 0, 255), 0.0), 0);
        assert_eq!(premultiplied(Rgba(200, 100, 50, 128), 1.0), 0x8064_3219);
        // Opaque over anything is itself; clear over anything changes nothing.
        assert_eq!(over(0xff10_2030, 0xff00_0000), 0xff10_2030);
        assert_eq!(over(0, 0xff10_2030), 0xff10_2030);
        // Half white over opaque black: opaque mid gray.
        let half = premultiplied(WHITE, 0.5);
        let p = over(half, 0xff00_0000);
        assert_eq!(p >> 24, 255);
        assert!(((p >> 16) & 0xff).abs_diff(128) <= 1, "{p:#x}");
    }

    #[test]
    fn rounded_rect_distance_signs() {
        // Center inside, far outside, edge midpoint on the edge.
        assert!(round_rect_distance(50.0, 25.0, 0.0, 0.0, 100.0, 50.0, 10.0) < -20.0);
        assert!(round_rect_distance(200.0, 25.0, 0.0, 0.0, 100.0, 50.0, 10.0) > 90.0);
        assert!(round_rect_distance(100.0, 25.0, 0.0, 0.0, 100.0, 50.0, 10.0).abs() < 1e-4);
        // The very corner is outside a rounded corner.
        assert!(round_rect_distance(0.5, 0.5, 0.0, 0.0, 100.0, 50.0, 10.0) > 2.0);
        // A radius larger than half the height is clamped (a pill).
        let pill = round_rect_distance(50.0, 0.0, 0.0, 0.0, 100.0, 20.0, 99.0);
        assert!(pill.abs() < 1e-4, "{pill}");
    }

    #[test]
    fn rounded_rect_is_solid_inside_clear_outside_soft_at_corners() {
        let mut c = Canvas::new(40, 20);
        c.round_rect(0.0, 0.0, 40.0, 20.0, 8.0, WHITE);
        assert_eq!(c.get(20, 10) >> 24, 255, "middle");
        assert_eq!(c.get(0, 0) >> 24, 0, "the cut-off corner");
        let edge = c.get(1, 3) >> 24;
        assert!(edge > 0 && edge < 255, "anti-aliased corner pixel: {edge}");
        // Mirrored: the same picture, flipped.
        let mut half = Canvas::new(4, 1);
        half.round_rect(0.0, 0.0, 2.0, 1.0, 0.0, WHITE);
        assert_eq!(half.mirrored().px, vec![0, 0, half.px[1], half.px[0]]);
    }

    #[test]
    fn circles_rings_and_glow() {
        let mut c = Canvas::new(30, 30);
        c.circle(15.0, 15.0, 10.0, WHITE);
        assert_eq!(c.get(15, 15) >> 24, 255);
        assert_eq!(c.get(1, 1) >> 24, 0);
        let mut r = Canvas::new(30, 30);
        r.ring(15.0, 15.0, 10.0, 3.0, WHITE);
        assert_eq!(r.get(15, 15) >> 24, 0, "a ring is hollow");
        assert_eq!(r.get(15, 6) >> 24, 255, "on the ring");
        let mut g = Canvas::new(40, 40);
        g.glow(20.0, 20.0, 5.0, 10.0, WHITE);
        assert_eq!(g.get(20, 20) >> 24, 0, "no glow inside the circle");
        assert!(g.get(20, 26) >> 24 > g.get(20, 32) >> 24, "fades outward");
    }

    #[test]
    fn shadow_fades_and_line_is_hollow() {
        let mut c = Canvas::new(60, 60);
        c.shadow(10.0, 10.0, 40.0, 40.0, 8.0, 8.0, Rgba(0, 0, 0, 200));
        assert!(c.get(30, 30) >> 24 >= 190);
        assert!(c.get(30, 52) >> 24 < c.get(30, 49) >> 24);
        assert_eq!(c.get(0, 0) >> 24, 0);
        let mut l = Canvas::new(60, 60);
        l.round_rect_line(10.0, 10.0, 40.0, 40.0, 8.0, 1.0, WHITE);
        assert_eq!(l.get(30, 30) >> 24, 0);
        assert_eq!(l.get(30, 10) >> 24, 255);
    }

    #[test]
    fn gradient_and_alpha_restore() {
        let mut c = Canvas::new(10, 2);
        c.gradient(0, 0, 10, 2, Rgba::rgb(0, 0, 0), Rgba::rgb(255, 0, 0));
        assert_eq!(c.get(0, 0), 0xff00_0000);
        assert_eq!(c.get(9, 1), 0xffff_0000);
        let saved = c.alphas();
        // GDI drew text: color changed, alpha cleared.
        c.px[3] = 0x0012_3456;
        c.restore_alpha(&saved);
        assert_eq!(c.px[3], 0xff12_3456);
        assert_eq!(Rgba::rgb(1, 2, 3).colorref(), 0x0003_0201);
        assert_eq!(
            Rgba::rgb(0, 0, 0).mix(Rgba::rgb(200, 100, 0), 0.5),
            Rgba::rgb(100, 50, 0)
        );
    }
}
