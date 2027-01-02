//! Lyrics that lie in the world of the aquarium: letters under a dune that a shoal uncovers as they
//! are sung, and letters that fall from the chain of an anchor.

use std::f64::consts::TAU;
use std::sync::{Arc, OnceLock};

use super::super::pixel_city::lyrics::{EM, Glyph};
use super::core::{Spr, fbm1, hash2, lerp, mixc, pk, sstep};
use super::world::Aquarium;

/// The foot of a dune beyond its letters, in art pixels.
pub const FOOT: f64 = 48.0;
/// How high it is, and what the shoal leaves of it.
const HIGH: f64 = 42.0;
const LEFT: f64 = 2.0;
/// How long the sand over a letter takes to blow away, and from when on before it is sung.
const BLOWS: (f64, f64) = (0.25, 0.4);
/// The anchor sinks for this long until its line begins.
const SINKS: f64 = 1.6;
/// The anchor stands this far before its letters.
pub const BEFORE: f64 = 32.0;
/// How steep the chain is above the ground, and along how much of it that comes about.
const STEEP: f64 = 0.95;
const BENDS: f64 = 60.0;

/// How a line comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// As motes that gather, as most lines do.
    Motes,
    /// As small fish that form its letters.
    Fish,
    Dune,
    Anchor,
}

/// A letter of a find.
pub struct FindLetter {
    /// Art pixels from the left of the line.
    pub x: f64,
    pub glyph: Glyph,
    pub sung: f64,
}

/// A line that lies in the world.
pub struct Find {
    pub way: Way,
    /// Where its left is in the world, and how wide it is.
    pub x: f64,
    pub width: f64,
    /// The top of its letters in the picture, about.
    pub top: f64,
    /// Art pixels per font pixel.
    pub scale: i32,
    pub letters: Vec<FindLetter>,
    /// When it begins to be sung, and when that is over.
    pub start: f64,
    pub over: f64,
}

impl Find {
    /// The same dune without letters, which nothing uncovers.
    pub fn bare(&self) -> Self {
        Self {
            letters: Vec::new(),
            ..*self
        }
    }

    /// It stays where it is when its line is over. A dune was there before as well.
    pub fn is_there(&self, t: f64) -> bool {
        self.way == Way::Dune || t > self.start - SINKS
    }

    /// The columns of the picture that a dune covers.
    fn span(&self, cam: i32) -> (i32, i32) {
        let to = (self.x + self.width + FOOT) as i32 - cam;
        ((self.x - FOOT) as i32 - cam, to)
    }

    /// How much of the sand over `x` from its left is blown away at `t`.
    fn blown(&self, x: f64, t: f64) -> f64 {
        let of = |l: &FindLetter| sstep(0.0, BLOWS.1, t - l.sung + BLOWS.0);
        if x > self.width {
            // What is behind the last letter slides down after it.
            return (self.letters.last()).map_or(0.0, |l| {
                lerp(of(l), 0.75, sstep(0.0, 30.0, x - self.width)) * of(l)
            });
        }
        let n = self.letters.partition_point(|l| l.x <= x).saturating_sub(1);
        let Some(here) = self.letters.get(n) else {
            return 0.0;
        };
        // The sand slides after it at the sides.
        let next = self.letters.get(n + 1).map_or_else(|| of(here), of);
        let end = self.letters.get(n + 1).map_or(self.width, |l| l.x);
        lerp(of(here), next, sstep(end - 5.0, end + 1.0, x))
    }

    /// How much of the chain lies on the ground at `t`, from the anchor on: a letter is down as it
    /// is sung.
    fn laid(&self, t: f64) -> f64 {
        let n = self.letters.partition_point(|l| l.sung <= t);
        let middle = |l: &FindLetter| BEFORE + l.x + f64::from(l.glyph.advance * self.scale) * 0.5;
        let before = n.checked_sub(1).map(|n| &self.letters[n]);
        let (from, at) = before.map_or((self.start - 0.5, 0.0), |l| (l.sung, middle(l)));
        let (to, next) = match self.letters.get(n) {
            Some(l) => (l.sung, middle(l)),
            // What is left of it falls behind the last one.
            None => (from + 1.2, at + 90.0),
        };
        lerp(at, next, sstep(from, to.max(from + 1e-3), t))
    }

    /// Where the chain is, `along` art pixels from the anchor: how far right and up, and how steep.
    fn hangs(along: f64, laid: f64) -> (f64, f64, f64) {
        let free = along - laid;
        if free <= 0.0 {
            return (along, 0.0, 0.0);
        }
        // It bends up evenly and goes straight on.
        let bend = free.min(BENDS);
        let angle = STEEP * bend / BENDS;
        let r = BENDS / STEEP;
        let (sin, cos) = angle.sin_cos();
        let rest = free - bend;
        (
            laid + r * sin + rest * cos,
            r * (1.0 - cos) + rest * sin,
            angle,
        )
    }
}

/// A big bright anchor.
fn anchor() -> &'static Spr {
    static ANCHOR: OnceLock<Spr> = OnceLock::new();
    ANCHOR.get_or_init(|| {
        const W: usize = 41;
        const H: usize = 50;
        let middle = W as f64 / 2.0;
        let solid = |x: f64, y: f64| {
            let side = (x - middle).abs();
            let ring = (side.hypot(y - 5.0) - 3.6).abs() < 1.3;
            let shank = side < 2.3 && (9.0..46.0).contains(&y);
            let stock = side < 11.0 && (14.0..17.5).contains(&y)
                || side > 9.5 && side < 12.0 && (13.0..18.5).contains(&y);
            // A crescent, and a barb at either end of it.
            let arms = y > 30.0 && side.hypot(y - 27.0) < 20.5 && side.hypot(y - 21.0) > 21.5;
            let barbs =
                (29.0..39.0).contains(&y) && (side - 17.0).abs() < (y - 28.0) * 0.45 && side < 20.5;
            u8::from(ring || shank || stock || arms || barbs)
        };
        let has = |x: i32, y: i32| {
            (0..W as i32).contains(&x)
                && (0..H as i32).contains(&y)
                && solid(f64::from(x) + 0.5, f64::from(y) + 0.5) == 1
        };
        let mut spr = Spr::new(W, H);
        for (at, px) in spr.px.iter_mut().enumerate() {
            let (x, y) = ((at % W) as i32, (at / W) as i32);
            let beside = [(0, -1), (-1, 0), (1, 0), (0, 1)].map(|(a, b)| has(x + a, y + b));
            *px = if has(x, y) {
                if !beside[0] || !beside[1] {
                    pk(226, 230, 240)
                } else if !beside[2] || !beside[3] {
                    pk(98, 102, 124)
                } else {
                    pk(158, 164, 184)
                }
            } else if beside.contains(&true) {
                pk(30, 30, 46)
            } else {
                0
            };
        }
        spr
    })
}

impl Aquarium {
    /// The height of the ground at `x`, which may be ahead of what is generated.
    pub fn ground_ahead(&mut self, x: f64) -> i32 {
        let y = self.ground_y(x);
        if x >= self.frontier() {
            // Another biome may begin there yet.
            let xi = x.round() as i32;
            self.g_key[(xi as usize) & 8191] = i32::MIN;
        }
        y
    }

    /// Whether the ground from `x` on rises and falls by no more than `rise`.
    pub fn is_even(&mut self, x: f64, width: f64, rise: i32) -> bool {
        let steps = (width / 6.0) as i32;
        let ys = (0..=steps).map(|n| self.ground_ahead(x + 6.0 * f64::from(n)));
        let (low, high) = ys.fold((i32::MAX, i32::MIN), |(l, h), y| (l.min(y), h.max(y)));
        // Nor is it so low that the letters would be cut off.
        high - low <= rise && high < self.h as i32 - 8
    }

    /// Keep the ground where dunes are as it is before anything stands on it.
    pub fn keep_sand(&mut self) {
        self.sand.clear();
        let (w, h) = (self.w as i32, self.h as i32);
        for find in self.finds.iter().filter(|f| f.way == Way::Dune) {
            let (from, to) = find.span(self.cam_x as i32);
            for x in from.max(0)..to.min(w) {
                let column = (0..h).map(|y| (y * w + x) as usize);
                let column = column.map(|at| (self.col[at], self.lit[at]));
                self.sand.insert(x, column.collect());
            }
        }
    }

    /// Draw the lyrics that lie in the world.
    pub fn draw_finds(&mut self) {
        self.find_px.clear();
        let t = self.find_t;
        for find in std::mem::take(&mut self.finds) {
            let left = find.x - self.cam_x;
            if left > self.w as f64 + FOOT || left + find.width + FOOT < 0.0 {
                continue;
            }
            match find.way {
                Way::Dune => {
                    if t > find.start - 1.0 {
                        self.draw_find_letters(&find, t);
                    }
                    self.draw_dune(&find, t);
                    self.draw_shoal(&find, t);
                }
                Way::Anchor => {
                    self.draw_anchor(&find, t);
                    self.draw_find_letters(&find, t);
                }
                Way::Motes | Way::Fish => {}
            }
        }
    }

    /// The letters stand on the ground. Those of an anchor hang on its chain until they are sung.
    fn draw_find_letters(&mut self, find: &Arc<Find>, t: f64) {
        let left = find.x - self.cam_x;
        let scale = f64::from(find.scale);
        let (dark, mid, bright) = match find.way {
            Way::Anchor => (pk(132, 74, 30), pk(206, 138, 62), pk(250, 196, 112)),
            _ => (pk(156, 118, 100), pk(222, 190, 168), pk(255, 236, 216)),
        };
        let laid = find.laid(t);
        for l in &find.letters {
            let wide = f64::from(l.glyph.advance) * scale;
            let high = f64::from(EM) * scale;
            let (mut x, mut up, mut angle) = (left + l.x + wide / 2.0, 0.0, 0.0);
            if find.way == Way::Anchor {
                let hangs = Find::hangs(BEFORE + l.x + wide / 2.0, laid);
                (x, up, angle) = (left - BEFORE + hangs.0, hangs.1, hangs.2);
                up += self.sinking(find, t);
            }
            let ground = f64::from(self.ground_y(find.x + l.x + wide / 2.0)) + 2.0;
            let middle = ground - up - high / 2.0;
            if x < -high || x > self.w as f64 + high || middle < -high {
                continue;
            }
            let mut has = [0u32; 32];
            for (gx, gy) in l.glyph.pixels() {
                if let (0..32, 0..32) = (gx, gy) {
                    has[gy as usize] |= 1 << gx;
                }
            }
            let sung = sstep(-0.05, 0.15, t - l.sung);
            let flash = sung * (-(t - l.sung).max(0.0) * 1.1).exp();
            let (sin, cos) = angle.sin_cos();
            // Whether there is some of it, in art pixels from its middle as it stands.
            let solid = |dx: f64, dy: f64| {
                let (a, b) = (dx * cos - dy * sin, dx * sin + dy * cos);
                let gx = ((a + wide / 2.0) / scale).floor();
                let gy = ((high / 2.0 - b) / scale).floor();
                (0.0..32.0).contains(&gx)
                    && (0.0..32.0).contains(&gy)
                    && has[gy as usize] >> gx as u32 & 1 == 1
            };
            let (cx, cy) = (x.round() as i32, middle.round() as i32);
            let reach = (wide.max(high) * 0.75) as i32 + 2;
            for py in -reach..=reach {
                for px in -reach..=reach {
                    let at =
                        |x: i32, y: i32| solid(f64::from(px + x) + 0.5, f64::from(py + y) + 0.5);
                    let (x, y) = (cx + px, cy + py);
                    if at(0, 0) {
                        // Lit from above.
                        let side = if !at(0, -1) {
                            bright
                        } else if !at(0, 1) {
                            dark
                        } else {
                            mid
                        };
                        let color = mixc(side, pk(255, 244, 206), 0.22 * sung + 0.6 * flash);
                        self.dot(x, y, color, (50.0 * sung + 170.0 * flash) as u8);
                        self.find_px.push((x, y));
                    } else if [(0, -1), (0, 1), (-1, 0), (1, 0), (-1, -1)]
                        .iter()
                        .any(|&(a, b)| at(a, b))
                    {
                        self.dot(x, y, pk(34, 24, 26), 0);
                    }
                }
            }
        }
    }

    fn dot(&mut self, x: i32, y: i32, color: u32, glow: u8) {
        if x >= 0 && y >= 0 {
            self.px(f64::from(x), f64::from(y), color, 0, glow);
        }
    }

    /// Raise the ground over the letters. What is blown away shows them.
    fn draw_dune(&mut self, find: &Arc<Find>, t: f64) {
        let (w, h) = (self.w as i32, self.h as i32);
        let cam = self.cam_x as i32;
        let (from, to) = find.span(cam);
        let seed = (find.x as u32).wrapping_mul(31);
        for x in from.max(0)..to.min(w) {
            let wx = f64::from(x + cam);
            let at = wx - find.x;
            let side =
                sstep(-FOOT, -2.0, at) * (1.0 - sstep(find.width + 2.0, find.width + FOOT, at));
            let rough = (fbm1(wx / 19.0, seed, 2) - 0.5) * 5.0;
            let whole = (HIGH + rough) * side;
            let high = lerp(whole, LEFT * side, find.blown(at, t)).round() as i32;
            let ground = self.ground_y(wx);
            let Some(column) = self.sand.get(&x).filter(|_| (0..h).contains(&ground)) else {
                continue;
            };
            // The sand of the column, moved up.
            for n in 0..high.min(ground) {
                let y = ground - high + n;
                if y < 0 {
                    continue;
                }
                let (color, lit) = column[(ground + n % (h - ground)) as usize];
                let at = (y * w + x) as usize;
                self.col[at] = mixc(color, pk(255, 244, 214), if n < 2 { 0.12 } else { 0.0 });
                self.fog[at] = 0;
                self.lit[at] = lit;
            }
        }
        // The sand in the water.
        for (n, l) in find.letters.iter().enumerate() {
            for k in 0..46i32 {
                let luck = [3, 17, 29].map(|s| hash2(k, n as i32, s + seed));
                let age = t - l.sung + BLOWS.0 - 0.3 * luck[0];
                let long = 0.5 + 0.7 * luck[1];
                if age <= 0.0 || age >= long || luck[2] < (age / long).powi(2) {
                    continue;
                }
                let wide = f64::from(l.glyph.advance * find.scale);
                let x = find.x + l.x + luck[1] * wide;
                let ground = f64::from(self.ground_y(x));
                let y = ground - HIGH * luck[2] - 26.0 * age * luck[0] + 14.0 * age * age;
                let x = x - self.cam_x + age * (14.0 + 40.0 * luck[2]);
                let color = mixc(pk(214, 184, 128), pk(150, 120, 78), luck[1]);
                self.dot(x as i32, y as i32, color, 0);
            }
        }
    }

    /// Small fish that come along with the singer and sweep the sand away.
    fn draw_shoal(&mut self, find: &Arc<Find>, t: f64) {
        const FAST: f64 = 120.0;
        let (Some(first), Some(last)) = (find.letters.first(), find.letters.last()) else {
            return;
        };
        let begins = first.sung - BLOWS.0;
        let ends = find.over - BLOWS.0;
        let at = if t < begins {
            first.x - FAST * (begins - t)
        } else if t > ends {
            find.width + FAST * (t - ends)
        } else {
            // With the letters, one after the other.
            let n = find
                .letters
                .partition_point(|l| l.sung - BLOWS.0 <= t)
                .max(1);
            let here = &find.letters[n - 1];
            let (to, until) =
                (find.letters.get(n)).map_or((find.width, ends), |l| (l.x, l.sung - BLOWS.0));
            let from = here.sung - BLOWS.0;
            lerp(
                here.x,
                to,
                ((t - from) / (until - from).max(1e-6)).clamp(0.0, 1.0),
            )
        };
        let middle = find.x - self.cam_x + at;
        if middle < -60.0 || middle > self.w as f64 + 90.0 || last.sung < first.sung {
            return;
        }
        for n in 0..15i32 {
            let luck = [1, 2, 3].map(|s| hash2(n, 77, s));
            let sway = (t * (2.0 + luck[0]) + TAU * luck[1]).sin();
            let x = middle - 46.0 * luck[0] + 6.0 + 3.0 * sway;
            let y = find.top - 16.0 + 34.0 * luck[1] + 3.0 * (t * 3.1 + TAU * luck[2]).sin();
            let flap = ((t * 9.0 + TAU * luck[2]).sin()).round() as i32;
            let back = mixc(pk(60, 110, 150), pk(40, 84, 128), luck[2]);
            let (x, y) = (x.round() as i32, y.round() as i32);
            for d in -3..=2 {
                self.dot(x + d, y, pk(206, 226, 236), 30);
            }
            for d in -2..=1 {
                self.dot(x + d, y - 1, back, 0);
            }
            self.dot(x, y + 1, pk(232, 240, 240), 30);
            self.dot(x + 2, y, pk(20, 24, 34), 0);
            self.dot(x - 4, y - flap, back, 0);
            self.dot(x - 4, y + 1 - flap, back, 0);
        }
    }

    /// How far above its place an anchor and all of its chain are as it sinks.
    fn sinking(&self, find: &Find, t: f64) -> f64 {
        let sinks = ((t - find.start + SINKS) / (SINKS - 0.45)).clamp(0.0, 1.0);
        self.h as f64 * 0.95 * (1.0 - sinks).powf(1.4)
    }

    fn draw_anchor(&mut self, find: &Arc<Find>, t: f64) {
        let spr = anchor();
        let x = find.x - BEFORE;
        let ground = f64::from(self.ground_y(x)) + 3.0;
        let over = self.sinking(find, t);
        let sx = x - self.cam_x;
        let laid = find.laid(t);
        // From the ring of the anchor down to the ground and along it, then up to the surface.
        let (dark, bright) = (pk(58, 54, 66), pk(206, 206, 214));
        // It is let go once the last letter is down, and comes down itself.
        let last = find.letters.last().map_or(find.over, |l| l.sung);
        let falls = ((t - last - 0.8) / 1.6).clamp(0.0, 1.0);
        let long = laid + 420.0 * (1.0 - falls * falls);
        for n in 0..360i32 {
            let along = f64::from(n) * 2.0;
            if along > long {
                break;
            }
            let (right, up, _) = Find::hangs(along, laid);
            let px = sx + right;
            if px > self.w as f64 + 4.0 {
                break;
            }
            let base = f64::from(self.ground_y(x + right)) - 1.0;
            let ring = (ground - spr.h as f64 + 4.0 - base) * (1.0 - along / 22.0).max(0.0).powi(2);
            // The chain holds the letters by their middle.
            let hold = 0.5 * f64::from(EM * find.scale) * (up / 20.0).min(1.0);
            let y = (base + ring - up - hold - over).round() as i32;
            if y < 0 {
                continue;
            }
            let px = px.round() as i32;
            self.dot(px, y, if n % 2 == 0 { bright } else { dark }, 0);
            self.dot(px + 1, y, dark, 0);
        }
        let foot = (ground - over).round() as i32;
        self.blit(
            spr,
            sx.round() as i32 - spr.ax,
            foot - spr.ay,
            0,
            1.0,
            0.0,
            0.0,
            false,
        );
        // Sand where it lands.
        let since = t - find.start + 0.5;
        if (0.0..0.9).contains(&since) {
            for n in 0..50i32 {
                let luck = [1, 2, 3].map(|s| hash2(n, 5, s));
                if luck[2] < since / 0.9 {
                    continue;
                }
                let dx = (luck[0] - 0.5) * (20.0 + 80.0 * since);
                let dy = 20.0 * luck[1] * (since * 3.0).min(1.0);
                self.dot(
                    (sx + dx) as i32,
                    (ground - 2.0 - dy) as i32,
                    pk(206, 178, 126),
                    0,
                );
            }
        }
    }
}
