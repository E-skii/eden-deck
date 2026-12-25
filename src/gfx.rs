//! A tiny software canvas: anti-aliased rounded shapes, gradients, glows, pictures and text.
//! Coordinates are in "Deck pixels" (1280x800) and scaled to the real window.

use fontdue::{Font, FontSettings, Metrics};
use std::{collections::HashMap, path::Path};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Color(pub u8, pub u8, pub u8, pub u8);

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Color(r, g, b, 255)
    }
    pub fn alpha(self, a: f32) -> Self {
        Color(self.0, self.1, self.2, (f32::from(self.3) * a.clamp(0.0, 1.0)) as u8)
    }
    pub fn mix(self, other: Color, t: f32) -> Self {
        let m = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t.clamp(0.0, 1.0)) as u8;
        Color(m(self.0, other.0), m(self.1, other.1), m(self.2, other.2), m(self.3, other.3))
    }
}

#[derive(Clone, Copy)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Rect { x, y, w, h }
    }
    pub fn grow(self, by: f32) -> Self {
        Rect::new(self.x - by, self.y - by, self.w + by * 2.0, self.h + by * 2.0)
    }
    pub fn center(self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

/// A decoded image.
pub struct Picture {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

impl Picture {
    pub fn load(path: &Path) -> Option<Self> {
        let image = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
        let small = image.thumbnail(384, 384).to_rgba8();
        Some(Self { w: small.width() as usize, h: small.height() as usize, rgba: small.into_raw() })
    }

    /// Bilinear sample at `u`, `v` in 0..1.
    fn sample(&self, u: f32, v: f32) -> Color {
        let x = (u * self.w as f32 - 0.5).clamp(0.0, (self.w - 1) as f32);
        let y = (v * self.h as f32 - 0.5).clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let at = |x: usize, y: usize| {
            let p = &self.rgba[(y * self.w + x) * 4..];
            Color(p[0], p[1], p[2], p[3])
        };
        let tx = x - x0 as f32;
        at(x0, y0).mix(at(x1, y0), tx).mix(at(x0, y1).mix(at(x1, y1), tx), y - y0 as f32)
    }

    /// A very soft, small version used to tint the whole screen.
    pub fn blurred(&self) -> Picture {
        const N: usize = 6;
        let mut rgba = Vec::with_capacity(N * N * 4);
        for row in 0..N {
            for col in 0..N {
                let mut sum = [0u32; 3];
                for i in 0..64 {
                    let u = (col as f32 + (i % 8) as f32 / 8.0) / N as f32;
                    let v = (row as f32 + (i / 8) as f32 / 8.0) / N as f32;
                    let c = self.sample(u, v);
                    sum = [sum[0] + u32::from(c.0), sum[1] + u32::from(c.1), sum[2] + u32::from(c.2)];
                }
                rgba.extend([(sum[0] / 64) as u8, (sum[1] / 64) as u8, (sum[2] / 64) as u8, 255]);
            }
        }
        Picture { w: N, h: N, rgba }
    }

    pub fn solid(c: Color) -> Picture {
        Picture { w: 1, h: 1, rgba: vec![c.0, c.1, c.2, 255] }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Medium,
    Bold,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Play,
    Home,
    Gear,
    Close,
    Restart,
    Power,
    Camera,
    Dock,
    Filter,
    Chip,
    Gauge,
    Mute,
    VolumeDown,
    VolumeUp,
    Refresh,
    Pad,
    Grid,
    Window,
    Folder,
    Up,
}

pub struct Fonts {
    faces: [Font; 3],
    cache: HashMap<(char, u32, Weight), (Metrics, Vec<u8>)>,
}

impl Fonts {
    pub fn new() -> Self {
        let load = |bytes: &[u8]| Font::from_bytes(bytes, FontSettings::default()).expect("embedded font is valid");
        Self {
            faces: [
                load(include_bytes!("../assets/Inter-Regular.ttf")),
                load(include_bytes!("../assets/Inter-SemiBold.ttf")),
                load(include_bytes!("../assets/InterDisplay-Bold.ttf")),
            ],
            cache: HashMap::new(),
        }
    }

    fn glyph(&mut self, c: char, px: f32, weight: Weight) -> &(Metrics, Vec<u8>) {
        let face = &self.faces[weight as usize];
        self.cache.entry((c, (px * 4.0) as u32, weight)).or_insert_with(|| face.rasterize(c, px))
    }
}

pub struct Frame {
    pub width: usize,
    pub height: usize,
    /// 0xAARRGGBB, row by row.
    pub pixels: Vec<u32>,
    pub scale: f32,
    /// Offset in Deck pixels that centres the layout on other aspect ratios.
    origin: (f32, f32),
}

impl Frame {
    pub fn new(width: usize, height: usize) -> Self {
        let scale = (width as f32 / 1280.0).min(height as f32 / 800.0);
        let origin = ((width as f32 / scale - 1280.0) / 2.0, (height as f32 / scale - 800.0) / 2.0);
        Self { width, height, pixels: vec![0xff00_0000; width * height], scale, origin }
    }

    /// Scale and offset from Deck pixels to the window.
    pub fn transform(&self) -> (f32, f32, f32) {
        (self.scale, self.origin.0, self.origin.1)
    }

    /// Device pixel columns and rows covered by `area`, clipped to the window.
    fn span(&self, area: Rect, inside: bool) -> (usize, usize, usize, usize) {
        let s = self.scale;
        let (ox, oy) = self.origin;
        // A hole is rounded inwards and an area outwards.
        let low = |v: f32| if inside { (v * s).ceil() } else { (v * s).floor() };
        let high = |v: f32| if inside { (v * s).floor() } else { (v * s).ceil() };
        let clamp = |v: f32, max: usize| (v.max(0.0) as usize).min(max);
        (
            clamp(low(area.x + ox), self.width),
            clamp(low(area.y + oy), self.height),
            clamp(high(area.x + area.w + ox), self.width),
            clamp(high(area.y + area.h + oy), self.height),
        )
    }

    /// Calls `shade(x, y)` (Deck pixels) for every device pixel inside `area`, except those
    /// in `hole`: the middle of a shape, where edge maths would be wasted.
    fn paint(&mut self, area: Rect, hole: Option<Rect>, shade: impl Fn(f32, f32) -> (Color, f32)) {
        let s = self.scale;
        let (ox, oy) = self.origin;
        let (x0, y0, x1, y1) = self.span(area, false);
        let (hx0, hy0, hx1, hy1) = hole.map_or((0, 0, 0, 0), |h| self.span(h, true));
        for y in y0..y1 {
            let line = y * self.width;
            let skip = if (hy0..hy1).contains(&y) && hx0 < hx1 { hx0..hx1 } else { x1..x1 };
            for x in (x0..skip.start.min(x1)).chain(skip.end.max(x0)..x1) {
                let (color, coverage) = shade((x as f32 + 0.5) / s - ox, (y as f32 + 0.5) / s - oy);
                if coverage > 0.0 {
                    blend(&mut self.pixels[line + x], color, coverage.min(1.0));
                }
            }
        }
    }

    /// The whole window, including any margin outside the 1280x800 layout.
    pub fn everything(&self) -> Rect {
        Rect::new(-self.origin.0, -self.origin.1, self.width as f32 / self.scale, self.height as f32 / self.scale)
    }

    pub fn fill(&mut self, r: Rect, radius: f32, color: Color) {
        self.gradient(r, radius, color, color);
    }

    /// Rounded rectangle shading from `top` to `bottom`.
    pub fn gradient(&mut self, r: Rect, radius: f32, top: Color, bottom: Color) {
        let scale = self.scale;
        let origin = self.origin.1;
        let color_at = |y: f32| if top == bottom { top } else { top.mix(bottom, (y - r.y) / r.h) };
        let hole = r.grow(-radius.max(1.0));
        let hole = (hole.w > 0.0 && hole.h > 0.0).then_some(hole);
        self.paint(r.grow(1.0), hole, |x, y| {
            (color_at(y), (0.5 - distance(r, radius, x, y) * scale).clamp(0.0, 1.0))
        });
        let Some(hole) = hole else { return };
        let (x0, y0, x1, y1) = self.span(hole, true);
        for y in y0..y1 {
            let color = color_at((y as f32 + 0.5) / scale - origin);
            let line = &mut self.pixels[y * self.width..][..self.width];
            if x0 >= x1 {
                continue;
            }
            if color.3 == 255 {
                line[x0..x1].fill(0xff00_0000 | u32::from(color.0) << 16 | u32::from(color.1) << 8 | u32::from(color.2));
            } else {
                line[x0..x1].iter_mut().for_each(|pixel| blend(pixel, color, 1.0));
            }
        }
    }

    /// An outline `width` thick, just inside `r`.
    pub fn ring(&mut self, r: Rect, radius: f32, width: f32, color: Color) {
        let scale = self.scale;
        self.paint(r.grow(1.0), Some(r.grow(-radius.max(width + 1.0))), |x, y| {
            let d = distance(r, radius, x, y);
            let outer = (0.5 - d * scale).clamp(0.0, 1.0);
            let inner = (0.5 - (d + width) * scale).clamp(0.0, 1.0);
            (color, outer - inner)
        });
    }

    /// Soft light (or shadow) falling off around a rounded rectangle.
    pub fn glow(&mut self, r: Rect, radius: f32, spread: f32, color: Color) {
        // Nothing is drawn inside the shape, so skip its middle.
        self.paint(r.grow(spread), Some(r.grow(-radius.max(1.0))), |x, y| {
            let d = distance(r, radius, x, y);
            let t = (1.0 - d / spread).clamp(0.0, 1.0);
            (color, if d > 0.0 { t * t } else { 0.0 })
        });
    }

    /// Covers `r` with the picture (cropping the longer side), clipped to rounded corners.
    pub fn picture(&mut self, p: &Picture, r: Rect, radius: f32, opacity: f32) {
        let scale = self.scale;
        let fit = (r.w / p.w as f32).max(r.h / p.h as f32);
        let (w, h) = (p.w as f32 * fit, p.h as f32 * fit);
        let (left, top) = (r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0);
        self.paint(r, None, |x, y| {
            let color = p.sample((x - left) / w, (y - top) / h);
            (color, (0.5 - distance(r, radius, x, y) * scale).clamp(0.0, 1.0) * opacity)
        });
    }

    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, color: Color) {
        let scale = self.scale;
        let area = Rect::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs()).grow(width);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = (dx * dx + dy * dy).max(1e-6);
        self.paint(area, None, |x, y| {
            let t = (((x - a.0) * dx + (y - a.1) * dy) / length).clamp(0.0, 1.0);
            let d = length_of(x - a.0 - dx * t, y - a.1 - dy * t) - width / 2.0;
            (color, (0.5 - d * scale).clamp(0.0, 1.0))
        });
    }

    /// A stroked arc; angles are in turns, clockwise from 12 o'clock.
    fn arc(&mut self, c: (f32, f32), radius: f32, from: f32, to: f32, width: f32, color: Color) {
        let steps = ((to - from) * 40.0).ceil().max(2.0) as usize;
        let point = |i: usize| {
            let angle = (from + (to - from) * i as f32 / steps as f32) * std::f32::consts::TAU;
            (c.0 + radius * angle.sin(), c.1 - radius * angle.cos())
        };
        for i in 0..steps {
            self.line(point(i), point(i + 1), width, color);
        }
    }

    pub fn circle(&mut self, c: (f32, f32), radius: f32, color: Color) {
        self.fill(Rect::new(c.0 - radius, c.1 - radius, radius * 2.0, radius * 2.0), radius, color);
    }

    fn triangle(&mut self, points: [(f32, f32); 3], color: Color) {
        // Fill with closely spaced lines; plenty for icon-sized shapes.
        let [a, b, c] = points;
        for i in 0..=24 {
            let t = i as f32 / 24.0;
            let p = (b.0 + (c.0 - b.0) * t, b.1 + (c.1 - b.1) * t);
            self.line(a, p, 1.6, color);
        }
    }

    /// Draws an icon centred on `c`, roughly `size` across.
    pub fn icon(&mut self, icon: Icon, c: (f32, f32), size: f32, color: Color) {
        let u = size / 24.0;
        let w = 2.2 * u;
        let p = |x: f32, y: f32| (c.0 + (x - 12.0) * u, c.1 + (y - 12.0) * u);
        let r = |x: f32, y: f32, width: f32, height: f32| {
            let (x, y) = p(x, y);
            Rect::new(x, y, width * u, height * u)
        };
        let path = |f: &mut Frame, points: &[(f32, f32)]| {
            for pair in points.windows(2) {
                f.line(p(pair[0].0, pair[0].1), p(pair[1].0, pair[1].1), w, color);
            }
        };
        match icon {
            Icon::Play => self.triangle([p(7.0, 4.0), p(20.0, 12.0), p(7.0, 20.0)], color),
            Icon::Home => {
                path(self, &[(3.0, 11.0), (12.0, 3.0), (21.0, 11.0)]);
                path(self, &[(5.5, 10.0), (5.5, 20.0), (18.5, 20.0), (18.5, 10.0)]);
            }
            Icon::Gear => {
                self.arc(c, 6.0 * u, 0.0, 1.0, w * 1.3, color);
                for i in 0..8 {
                    let a = i as f32 / 8.0 * std::f32::consts::TAU;
                    let at = |d: f32| (c.0 + a.cos() * d * u, c.1 + a.sin() * d * u);
                    self.line(at(7.0), at(10.0), w * 1.4, color);
                }
            }
            Icon::Close => {
                path(self, &[(6.0, 6.0), (18.0, 18.0)]);
                path(self, &[(18.0, 6.0), (6.0, 18.0)]);
            }
            Icon::Restart | Icon::Refresh => {
                self.arc(c, 8.0 * u, 0.12, 0.9, w, color);
                path(self, &[(12.5, 1.5), (16.5, 5.0), (12.0, 7.5)]);
            }
            Icon::Power => {
                self.arc(c, 8.5 * u, 0.11, 0.89, w, color);
                path(self, &[(12.0, 2.0), (12.0, 11.0)]);
            }
            Icon::Camera => {
                self.ring(r(2.0, 6.0, 20.0, 14.0), 3.0 * u, w, color);
                self.arc(p(12.0, 13.0), 3.5 * u, 0.0, 1.0, w, color);
                path(self, &[(8.0, 6.0), (10.0, 3.5), (14.0, 3.5), (16.0, 6.0)]);
            }
            Icon::Dock => {
                self.ring(r(2.0, 4.0, 20.0, 13.0), 2.0 * u, w, color);
                path(self, &[(7.0, 21.0), (17.0, 21.0)]);
                path(self, &[(12.0, 17.0), (12.0, 21.0)]);
            }
            Icon::Filter => {
                for (x, y) in [(5.0, 8.0), (12.0, 15.0), (19.0, 10.0)] {
                    path(self, &[(x, 3.0), (x, 21.0)]);
                    self.circle(p(x, y), 3.2 * u, color);
                }
            }
            Icon::Chip => {
                self.ring(r(6.0, 6.0, 12.0, 12.0), 2.0 * u, w, color);
                for i in [9.0, 15.0] {
                    path(self, &[(i, 2.0), (i, 5.0)]);
                    path(self, &[(i, 19.0), (i, 22.0)]);
                    path(self, &[(2.0, i), (5.0, i)]);
                    path(self, &[(19.0, i), (22.0, i)]);
                }
            }
            Icon::Gauge => {
                self.arc(p(12.0, 14.0), 9.0 * u, -0.3, 0.3, w, color);
                path(self, &[(12.0, 14.0), (16.0, 9.0)]);
                self.circle(p(12.0, 14.0), 2.0 * u, color);
            }
            Icon::Mute | Icon::VolumeDown | Icon::VolumeUp => {
                path(self, &[(3.0, 9.0), (7.0, 9.0), (12.0, 4.5), (12.0, 19.5), (7.0, 15.0), (3.0, 15.0), (3.0, 9.0)]);
                if matches!(icon, Icon::Mute) {
                    path(self, &[(16.0, 9.0), (22.0, 15.0)]);
                    path(self, &[(22.0, 9.0), (16.0, 15.0)]);
                } else {
                    path(self, &[(16.0, 12.0), (22.0, 12.0)]);
                    if matches!(icon, Icon::VolumeUp) {
                        path(self, &[(19.0, 9.0), (19.0, 15.0)]);
                    }
                }
            }
            Icon::Grid => {
                for (x, y) in [(3.0, 3.0), (13.5, 3.0), (3.0, 13.5), (13.5, 13.5)] {
                    self.ring(r(x, y, 7.5, 7.5), 1.5 * u, w, color);
                }
            }
            Icon::Folder => path(self, &[(3.0, 19.0), (3.0, 5.0), (9.0, 5.0), (12.0, 8.0), (21.0, 8.0), (21.0, 19.0), (3.0, 19.0)]),
            Icon::Pad => {
                let (cx, cy) = c;
                // A pill-shaped pad with a D-pad and two buttons.
                self.ring(Rect::new(cx - size * 0.55, cy - size * 0.33, size * 1.1, size * 0.66), size * 0.3, 2.2, color);
                self.line((cx - size * 0.35, cy), (cx - size * 0.13, cy), 2.2, color);
                self.line((cx - size * 0.24, cy - size * 0.11), (cx - size * 0.24, cy + size * 0.11), 2.2, color);
                self.circle((cx + size * 0.18, cy + size * 0.06), size * 0.07, color);
                self.circle((cx + size * 0.34, cy - size * 0.08), size * 0.07, color);
            }
            Icon::Up => {
                path(self, &[(12.0, 20.0), (12.0, 5.0)]);
                path(self, &[(5.0, 11.0), (12.0, 4.0), (19.0, 11.0)]);
            }
            Icon::Window => {
                self.ring(r(3.0, 4.0, 18.0, 16.0), 3.0 * u, w, color);
                path(self, &[(3.0, 9.0), (21.0, 9.0)]);
            }
        }
    }

    pub fn measure(fonts: &mut Fonts, text: &str, size: f32, weight: Weight) -> f32 {
        text.chars().map(|c| fonts.glyph(c, size, weight).0.advance_width).sum()
    }

    /// Draws one line with its cap height starting near `y`, ending in "…" if too wide.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, fonts: &mut Fonts, text: &str, x: f32, y: f32, size: f32, weight: Weight,
                color: Color, max_width: f32) {
        let px = size * self.scale;
        let limit = max_width * self.scale;
        let mut chars: Vec<char> = text.chars().collect();
        if Frame::measure(fonts, text, px, weight) > limit + 1.0 {
            let mut width = fonts.glyph('…', px, weight).0.advance_width;
            let keep = chars
                .iter()
                .take_while(|&&c| {
                    width += fonts.glyph(c, px, weight).0.advance_width;
                    width <= limit
                })
                .count();
            chars.truncate(keep);
            chars.push('…');
        }
        let mut pen = (x + self.origin.0) * self.scale;
        let baseline = ((y + self.origin.1) * self.scale + px * 0.86).round() as i32;
        for c in chars {
            let (m, coverage) = fonts.glyph(c, px, weight);
            let left = pen.round() as i32 + m.xmin;
            let top = baseline - m.height as i32 - m.ymin;
            pen += m.advance_width;
            let (glyph_width, coverage) = (m.width, coverage.clone());
            for (i, &alpha) in coverage.iter().enumerate() {
                let (gx, gy) = (left + (i % glyph_width) as i32, top + (i / glyph_width) as i32);
                if (0..self.width as i32).contains(&gx) && (0..self.height as i32).contains(&gy) {
                    blend(&mut self.pixels[gy as usize * self.width + gx as usize], color, f32::from(alpha) / 255.0);
                }
            }
        }
    }
}

/// Unlike `hypot`, cheap enough to call for every pixel.
fn length_of(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

fn blend(pixel: &mut u32, c: Color, coverage: f32) {
    let a = (f32::from(c.3) * coverage) as u32;
    if a == 0 {
        return;
    }
    let under = *pixel;
    let mix = |top: u8, shift: u32| ((u32::from(top) * a + ((under >> shift) & 255) * (255 - a)) / 255) << shift;
    *pixel = 0xff00_0000 | mix(c.0, 16) | mix(c.1, 8) | mix(c.2, 0);
}

/// Signed distance from a point to a rounded rectangle (negative inside).
fn distance(r: Rect, radius: f32, x: f32, y: f32) -> f32 {
    let (cx, cy) = r.center();
    let radius = radius.min(r.w / 2.0).min(r.h / 2.0);
    let qx = (x - cx).abs() - (r.w / 2.0 - radius);
    let qy = (y - cy).abs() - (r.h / 2.0 - radius);
    // Only pixels near a corner need the square root.
    let outside = if qx > 0.0 && qy > 0.0 { length_of(qx, qy) } else { qx.max(qy).max(0.0) };
    outside + qx.max(qy).min(0.0) - radius
}
