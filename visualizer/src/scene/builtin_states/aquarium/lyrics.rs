//! The song's lyrics in the water: motes of light gather into the letters of a line, wait there
//! dimly until it is sung, and scatter once it was. One light goes along with the singer, round the
//! letter that is sung, and flies from the end of a line to the beginning of the next.
//!
//! Lines take turns in two places, one above the other. That is a function of the time of the song
//! alone, so it is right at once after a seek.
//!
//! Now and then a line that the song repeats comes another way instead: small fish form its
//! letters, they lie under a dune, or they fall from the chain of an anchor (see `finds`). A dune
//! has to be there long before its line is sung, and the ground has to be even. If that fails, the
//! line comes as the others do.

use std::collections::HashMap;
use std::f64::consts::{PI, TAU};
use std::mem;
use std::sync::Arc;

use super::super::pixel_city::lyrics::{
    EM, Letter, Row, Tile, Timed, break_rows, is_whole, pace_of, shown_words, sung_lines, timed,
    trim, width,
};
use super::finds::{FOOT, Find, FindLetter, Way};
use super::world::Aquarium;
use crate::lyrics::{LyricLine, SongLyrics};

/// Texels of the lyrics per art pixel: what moves slowly would jump from one art pixel to the next.
pub const FINE: usize = 2;
/// Places that lines take turns in.
const PLACES: usize = 2;
/// From one row of a line to the next, in font pixels.
const PITCH: i32 = EM + 2;
/// Height of a place, in art pixels: two rows of small letters or one of big ones.
const PLACE: f64 = (EM + PITCH) as f64;
/// Lower pictures than these have small letters only, or one row of them.
const BIG_FROM: f32 = 220.0;
const TWO_ROWS_FROM: f32 = 120.0;
/// Art pixels that the motes of a line go astray at most.
const ASTRAY: f64 = 34.0;

/// A line can be read this long before it is sung, if its place is free.
const AHEAD: f64 = 4.5;
/// How long a line takes to gather and to scatter, if there is time.
const GATHER: f64 = 1.1;
const SCATTER: f64 = 1.1;
/// Longest a last word is held that does not say when it is over.
const HELD: f64 = 5.0;
/// A line that comes another way is there at least this long, and not sooner than this after the
/// last one.
const SHORTEST: f64 = 2.5;
const EVERY: f64 = 20.0;
/// How long before its line is sung a dune is looked for a place at most, and when it is settled
/// which way a line comes: before the line could be read.
const DUNE_AHEAD: f64 = 60.0;
const SETTLED: f64 = AHEAD + 0.5;
/// From one word to the next in this long a line comes in two.
const WAITS: f32 = 3.0;
/// Less time than this is none.
const NONE: f64 = 0.03;

/// How long the light takes for one round.
const ROUND: f64 = 1.5;
/// The reach of its round, in heights of the letters.
const ROUND_X: f64 = 0.7;
const ROUND_Y: f64 = 0.34;
/// How far it flies past the end of a row before it turns, in heights of the letters.
const OUT: f64 = 0.55;
/// How long it flies to the next line: at least, if the letters it leaves and comes to leave time
/// for that, and at most. To the next row of the same line it is less far.
const FLIGHT: (f64, f64) = (0.95, 1.7);
const HOP: f64 = 0.55;
/// Most of the time of a letter that a flight may take.
const TAKEN: f64 = 0.4;
/// In a longer break than this it goes out and comes back before the next line.
const BREAK: f64 = 4.0;
const FADE: f64 = 0.7;

/// Art pixels per font pixel of the letters in the world, and how far apart the fish are.
const LARGE: i32 = 3;
const FISH: i32 = 4;
/// How long fish take to come.
const COMES: f64 = 2.4;
/// How uneven the ground under a dune or the letters of an anchor may be, in art pixels.
const DUNE_RISE: i32 = 18;
const ANCHOR_RISE: i32 = 24;

const UNSUNG: [f32; 3] = [0.44, 0.82, 0.88];
const SUNG: [f32; 3] = [0.97, 1.0, 1.0];
const LIGHT: [f32; 3] = [1.0, 0.86, 0.52];
/// What keeps the letters apart from bright water.
const SHADE: [f32; 3] = [0.01, 0.07, 0.16];

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// How far `t` is from `from` to `to`.
fn part(t: f64, from: f64, to: f64) -> f64 {
    ((t - from) / (to - from).max(1e-9)).clamp(0.0, 1.0)
}

/// From 0 to 1 at an even pace, but for a soft start and end.
fn glide(x: f64) -> f64 {
    const SOFT: f64 = 0.3;
    let x = x.clamp(0.0, 1.0);
    let ramp = |x: f64| x * x / (2.0 * SOFT * (1.0 - SOFT));
    if x < SOFT {
        ramp(x)
    } else if x > 1.0 - SOFT {
        1.0 - ramp(1.0 - x)
    } else {
        (x - SOFT / 2.0) / (1.0 - SOFT)
    }
}

/// From 0 to 1 and back.
fn swing(x: f64) -> f64 {
    (PI * x.clamp(0.0, 1.0)).sin().powi(2)
}

// ---- The light ----

/// A row of letters as the light goes along it.
#[derive(Debug)]
struct Run {
    /// When the light is where, and how fast it goes there: at the left of each letter as it begins
    /// to be sung, and at the right of the last one when that is over. It rests at both ends.
    knots: Vec<(f64, f64, f64)>,
    /// The middle of the row, and the height of its letters.
    y: f64,
    em: f64,
    /// Which line it is of.
    line: usize,
    /// Where its left is in the world, if it moves with the ground.
    world: Option<f64>,
    /// How the light leaves for the next row; otherwise it goes out.
    next: Option<Flight>,
}

/// From the end of a row to the beginning of the next.
#[derive(Clone, Copy, Debug)]
struct Flight {
    from: f64,
    to: f64,
    /// The height at which it goes back, between the two rows.
    y: f64,
}

/// The light at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    x: f64,
    y: f64,
    /// How far it is in front of the letters, or behind them: -1 to 1.
    near: f64,
    bright: f64,
}

impl Run {
    fn new(mut at: Vec<(f64, f64)>, (y, em): (f64, f64), line: usize, world: Option<f64>) -> Self {
        // Letters without time of their own are passed on the way to the next one.
        let end = at.pop().unwrap_or_default();
        at.dedup_by(|b, a| b.0 - a.0 < NONE);
        while at.len() > 1 && at.last().is_some_and(|l| end.0 - l.0 < NONE) {
            at.pop();
        }
        at.push(end);
        let knots = at.into_iter().map(|(t, x)| (t, x, 0.0)).collect();
        Self {
            knots,
            y,
            em,
            line,
            world,
            next: None,
        }
    }

    /// How far what is in the world is from its place in the picture.
    fn shift(&self, cam: f64) -> f64 {
        self.world.map_or(0.0, |x| x - cam)
    }

    fn first(&self) -> (f64, f64, f64) {
        self.knots[0]
    }

    fn last(&self) -> (f64, f64, f64) {
        self.knots[self.knots.len() - 1]
    }

    /// Choose the speed at each letter so that the way through them is smooth and never goes back
    /// (Fritsch and Carlson).
    fn pace(&mut self) {
        for n in 1..self.knots.len() - 1 {
            let [a, b, c] = [self.knots[n - 1], self.knots[n], self.knots[n + 1]];
            let (before, after) = (b.0 - a.0, c.0 - b.0);
            let (into, out) = ((b.1 - a.1) / before, (c.1 - b.1) / after);
            self.knots[n].2 = if into <= 0.0 || out <= 0.0 {
                0.0
            } else {
                let (v, w) = (2.0 * after + before, after + 2.0 * before);
                (v + w) / (v / into + w / out)
            };
        }
    }

    fn x(&self, t: f64) -> f64 {
        let n = self.knots.partition_point(|k| k.0 <= t);
        if n == 0 {
            return self.first().1;
        }
        let Some(&(t1, x1, v1)) = self.knots.get(n) else {
            return self.last().1;
        };
        let (t0, x0, v0) = self.knots[n - 1];
        let long = t1 - t0;
        let u = (t - t0) / long;
        let (u2, u3) = (u * u, u * u * u);
        x0 * (2.0 * u3 - 3.0 * u2 + 1.0)
            + x1 * (3.0 * u2 - 2.0 * u3)
            + long * (v0 * (u3 - 2.0 * u2 + u) + v1 * (u3 - u2))
    }
}

/// Let the light fly from each row to the next, but for long breaks.
fn connect(runs: &mut [Run]) {
    for n in 1..runs.len() {
        let (before, after) = runs.split_at_mut(n);
        let (a, b) = (&mut before[n - 1], &mut after[0]);
        let gap = b.first().0 - a.last().0;
        if gap > BREAK {
            continue;
        }
        let same = a.line == b.line;
        let least = if same { HOP } else { FLIGHT.0 };
        let (from, to) = if gap >= least {
            (a.last().0, a.last().0 + gap.min(FLIGHT.1))
        } else {
            // It leaves the last letter early and comes late to the first.
            let lacks = (least - gap) / 2.0;
            let last = a.last().0 - a.knots[a.knots.len() - 2].0;
            let first = b.knots[1].0 - b.first().0;
            (
                a.last().0 - lacks.min(TAKEN * last),
                b.first().0 + lacks.min(TAKEN * first),
            )
        };
        let end = a.knots.len() - 1;
        a.knots[end].0 = from;
        if gap < least {
            b.knots[0].0 = to;
        }
        a.next = Some(Flight {
            from,
            to,
            y: (a.y + b.y) / 2.0,
        });
    }
    for run in runs {
        run.pace();
    }
}

/// Where the light is at `t`, with the left of the picture at `cam`.
fn spot(runs: &[Run], t: f64, cam: f64) -> Option<Spot> {
    // The row whose letters are sung, or were last; before the first of a song or after a break,
    // the one that comes.
    let mut n = runs.partition_point(|r| r.first().0 <= t).saturating_sub(1);
    let run = runs.get(n)?;
    let over = run.next.is_none() && t >= run.last().0 + FADE;
    if over && n + 1 < runs.len() {
        n += 1;
    } else if n > 0
        && let Some(flight) = runs[n - 1].next
        && t < flight.to
    {
        n -= 1;
    }
    let run = &runs[n];
    let arrives = n == 0 || runs[n - 1].next.is_none();
    let mut bright = 1.0;
    if arrives {
        bright *= smooth(part(t, run.first().0 - 2.0 * FADE, run.first().0 - FADE));
    }
    if run.next.is_none() {
        bright *= 1.0 - smooth(part(t, run.last().0, run.last().0 + FADE));
    }
    if bright <= 0.0 {
        return None;
    }
    let (mut x, mut y, mut em, mut wide) = (run.x(t) + run.shift(cam), run.y, run.em, 1.0);
    if let (Some(flight), Some(to)) = (run.next, runs.get(n + 1))
        && t >= flight.from
    {
        let u = part(t, flight.from, flight.to);
        x += (to.first().1 + to.shift(cam) - x) * glide(part(u, 0.12, 0.88));
        y += (flight.y - run.y) * glide(part(u, 0.0, 0.4))
            + (to.y - flight.y) * glide(part(u, 0.6, 1.0));
        em += (to.em - run.em) * glide(u);
        // Out at the end of the row, and in from before the next one.
        x += OUT * em * (swing(part(u, 0.0, 0.5)) - swing(part(u, 0.5, 1.0)));
        wide = 1.0 - 0.65 * swing(u);
    }
    let (near, side) = (TAU * t / ROUND).sin_cos();
    Some(Spot {
        x: x + ROUND_X * em * wide * side,
        y: y + ROUND_Y * em * wide * near,
        near,
        bright,
    })
}

// ---- The lines ----

/// A line, or as much of it as its place holds, in its place.
struct Line {
    rows: Arc<[Row]>,
    /// The left of each row and the top of the first, in art pixels from the top left.
    left: Vec<f64>,
    top: f64,
    /// Art pixels per font pixel.
    scale: i32,
    way: Way,
    /// Where its left is in the world, if it is a find there.
    world: Option<f64>,
    /// Not of a find in the world.
    place: usize,
    /// When its first letter is sung, and when its last one is over.
    start: f64,
    end: f64,
    /// When it gathers and when it scatters, from and to. Nothing of it is there outside of these.
    gathers: (f64, f64),
    scatters: (f64, f64),
}

impl Line {
    /// Whether its motes, or fish, are in the picture.
    fn is_there(&self, t: f64) -> bool {
        self.world.is_none() && t > self.gathers.0 && t < self.scatters.1
    }

    fn row_top(&self, row: usize) -> f64 {
        self.top + f64::from(PITCH * self.scale * row as i32)
    }

    fn runs(&self, n: usize) -> Vec<Run> {
        let scale = f64::from(self.scale);
        let begins = |row: &Row| row.letters.first().map(|l| f64::from(l.sung));
        let mut runs = Vec::new();
        for (r, row) in self.rows.iter().enumerate() {
            let over = self.rows.get(r + 1).and_then(begins).unwrap_or(self.end);
            let mut at: Vec<(f64, f64)> = (row.letters.iter())
                .map(|l| {
                    (
                        f64::from(l.sung).clamp(self.start, self.end),
                        self.left[r] + f64::from(l.x) * scale,
                    )
                })
                .collect();
            let Some(&(from, _)) = at.first() else {
                continue;
            };
            at.push((
                over.max(from + NONE),
                self.left[r] + f64::from(row.width) * scale,
            ));
            let em = f64::from(EM) * scale;
            runs.push(Run::new(
                at,
                (self.row_top(r) + em / 2.0, em),
                n,
                self.world,
            ));
        }
        runs
    }
}

/// The characters of each line that is sung, and when the last of them is over.
fn sung_texts(song: &SongLyrics) -> Vec<(Vec<Timed>, f64)> {
    let lines = sung_lines(song);
    let end_of = |n: usize, line: &LyricLine| -> f32 {
        let next = lines.get(n + 1).map_or(f32::MAX, |l| l.start);
        let end = Some(line.end.min(next)).filter(|&end| end > line.start);
        let end = end.unwrap_or(next);
        match shown_words(line).last().filter(|_| !is_whole(line)) {
            Some(last) if last.end > last.start => last.end.min(end.max(last.start)),
            Some(last) => end.min(last.start + HELD as f32),
            None => end.min(line.start + 2.0 * HELD as f32),
        }
    };
    let ends: Vec<f32> = (lines.iter().enumerate())
        .map(|(n, l)| end_of(n, l))
        .collect();
    let pace = pace_of(lines.iter().copied().zip(ends.iter().copied()));
    (lines.iter().zip(ends))
        .filter_map(|(line, end)| {
            let text = trim(&timed(line, end, pace)?).to_vec();
            let (first, last) = (text.first()?.2, text.last()?.2);
            let over = if is_whole(line) {
                // The last letter takes as long as the others.
                let each = (last - first) / (text.len() - 1).max(1) as f32;
                (last + each.max(0.1)).min(end)
            } else {
                end
            };
            Some((text, f64::from(over)))
        })
        .collect()
}

/// The longest row of a line, in font pixels: as much as the eye takes in at once.
const ROW: i32 = 12 * EM;

/// How the letters fit in a picture: how big they are, how long a row is and how many a line has.
struct Fit {
    scale: i32,
    longest: i32,
    rows: usize,
}

/// Beside a row there is room for the light.
fn beside(scale: i32) -> f64 {
    (ROUND_X + OUT) * f64::from(EM * scale) + 3.0
}

impl Fit {
    fn of((width, height): (f32, f32)) -> Self {
        let wide = f64::from(width);
        let big = height >= BIG_FROM && width >= BIG_FROM;
        let scale = if big { 2 } else { 1 };
        let room = (wide * 0.84).min(wide - 2.0 * beside(scale)) / f64::from(scale);
        Self {
            scale,
            longest: (room as i32).clamp(EM, ROW),
            rows: if big || height < TWO_ROWS_FROM { 1 } else { 2 },
        }
    }
}

/// Cut a line that is over at `end` at blanks where the singer waits for long: what is sung after
/// that comes by itself.
fn phrases(text: &[Timed], end: f64) -> Vec<(&[Timed], f64)> {
    let mut phrases = Vec::new();
    let mut from = 0;
    for n in 1..text.len().saturating_sub(1) {
        let [last, blank, next] = [&text[n - 1], &text[n], &text[n + 1]];
        if blank.0 != ' ' || next.2 - last.2 < WAITS {
            continue;
        }
        let over = next.2 - next.3.unwrap_or(0.0);
        phrases.push((&text[from..n], f64::from(over.max(last.2))));
        from = n + 1;
    }
    phrases.push((&text[from..], end));
    phrases
}

/// Cut a line that is longer than a row at the blanks that its writer set between phrases, as in
/// `光の中 影が`. Scripts that set a blank after each word tell nothing by it.
fn parts(text: &[Timed], longest: i32) -> Vec<&[Timed]> {
    let wide = |t: &Timed| matches!(t.0, '々' | '\u{3041}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}');
    let mut parts = Vec::new();
    let (mut from, mut last) = (0, None);
    for n in 1..text.len() {
        let end = n + 1 == text.len();
        let blank = !end && text[n].0 == ' ' && (wide(&text[n - 1]) || wide(&text[n + 1]));
        if !blank && !end {
            continue;
        }
        let to = if end { text.len() } else { n };
        if let Some(at) = last.filter(|_| width(trim(&text[from..to])) > longest) {
            parts.push(&text[from..at]);
            from = at;
        }
        last = Some(n);
    }
    parts.push(&text[from..]);
    parts
}

/// As much of a line of the song as is shown at a time, and when it is over.
type Piece = (Arc<[Row]>, f64);

/// The lines of `song`, cut where they read best into what has room in a picture.
fn pieces(song: &SongLyrics, fit: &Fit) -> Vec<Piece> {
    let begins = |rows: &[Row]| f64::from(rows[0].letters[0].sung);
    let mut pieces: Vec<Piece> = Vec::new();
    let texts = sung_texts(song);
    for (text, over) in texts.iter().flat_map(|(text, over)| phrases(text, *over)) {
        let parts = parts(text, fit.longest).into_iter();
        let mut rows: Vec<Row> = parts
            .flat_map(|part| break_rows(part, fit.longest))
            .map(|(row, _)| row)
            .filter(|row| !row.letters.is_empty())
            .collect();
        while !rows.is_empty() {
            let rest = rows.split_off(fit.rows.min(rows.len()));
            let rows = mem::replace(&mut rows, rest);
            pieces.push((rows.into(), over));
        }
    }
    // Each has some time of its own, until the next one begins.
    pieces.dedup_by(|b, a| begins(&b.0) - begins(&a.0) < 2.0 * NONE);
    for n in 0..pieces.len() {
        let next = pieces.get(n + 1).map_or(f64::MAX, |p| begins(&p.0));
        let (rows, over) = &mut pieces[n];
        *over = over.max(begins(rows) + 0.1).min(next);
    }
    pieces
}

/// A piece that may come another way than the others.
struct Egg {
    piece: usize,
    /// The ways it can come, the first that works.
    ways: Vec<Way>,
    start: f64,
    /// Until when it stays at least.
    stay: f64,
}

/// What repeats in a song is its letters alone.
fn letters_of(rows: &[Row]) -> String {
    let text = rows.iter().flat_map(|r| &r.text).map(|t| t.0);
    text.filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether a row is the same words again and again.
fn is_refrain(row: &Row) -> bool {
    let words = trim(&row.text).split(|t| t.0 == ' ');
    let words: Vec<String> = words.map(|w| w.iter().map(|t| t.0).collect()).collect();
    words.len() > 1 && words.iter().all(|w| *w == words[0])
}

/// The pieces that come another way: some of those the song repeats, far from each other.
fn choose(pieces: &[Piece], seen: (f32, f32)) -> Vec<Egg> {
    if Fit::of(seen).scale < 2 {
        return Vec::new();
    }
    let wide = f64::from(seen.0);
    let mut times: HashMap<String, usize> = HashMap::new();
    for (rows, _) in pieces {
        *times.entry(letters_of(rows)).or_default() += 1;
    }
    let mut eggs: Vec<Egg> = Vec::new();
    // The ways in the order they were last used.
    let mut ways = vec![Way::Fish, Way::Dune, Way::Anchor];
    for (n, (rows, over)) in pieces.iter().enumerate() {
        let start = f64::from(rows[0].letters[0].sung);
        let letters = letters_of(rows);
        let last = eggs.last().map_or(f64::MIN, |e| e.start);
        if times[&letters] < 2 && !is_refrain(&rows[0])
            || letters.chars().count() < 2
            || over - start < SHORTEST / 2.0
            || start - last < EVERY
        {
            continue;
        }
        let long = f64::from(rows[0].width);
        let fits = |way: &Way| match way {
            Way::Motes => false,
            Way::Fish => letters.chars().count() <= 3 && long * f64::from(FISH) < 0.5 * wide,
            Way::Dune => long * f64::from(LARGE) < 0.4 * wide,
            Way::Anchor => long * f64::from(LARGE) < 0.6 * wide,
        };
        let fitting: Vec<Way> = ways.iter().copied().filter(fits).collect();
        let Some(&first) = fitting.first() else {
            continue;
        };
        ways.retain(|&w| w != first);
        ways.push(first);
        eggs.push(Egg {
            piece: n,
            ways: if first == Way::Fish {
                vec![first]
            } else {
                fitting
            },
            start,
            stay: over.max(start + SHORTEST),
        });
    }
    eggs
}

/// The pieces as lines in a picture of `(width, height)` art pixels. Those of `eggs` come another
/// way if they are fish, or among the finds of `world`.
fn set_lines(
    pieces: &[Piece],
    (width, height): (f32, f32),
    eggs: &[Egg],
    world: &HashMap<usize, Arc<Find>>,
) -> Vec<Line> {
    let high = f64::from(height);
    let wide = f64::from(width);
    let fit = Fit::of((width, height));
    let gap = (0.13 * high).clamp(14.0, 36.0);
    let upper = (0.185 * high).max(PLACE / 2.0 + 2.0);

    let line = |(n, (rows, over)): (usize, &Piece)| {
        let find = world.get(&n);
        let egg = eggs.iter().find(|e| e.piece == n);
        let fish = egg.filter(|e| e.ways[0] == Way::Fish);
        let (way, scale) = match (find, fish) {
            (Some(find), _) => (find.way, LARGE),
            (_, Some(_)) => (Way::Fish, FISH),
            _ => (Way::Motes, fit.scale),
        };
        let start = f64::from(rows[0].letters[0].sung);
        let stay = fish.map_or(*over, |e| e.stay);
        let row = f64::from(rows[0].width * scale);
        // Fish have a place of their own below the others.
        let below = upper + PLACE * 1.5 + gap + 10.0;
        Line {
            rows: Arc::clone(rows),
            left: vec![find.map_or(((wide - row) / 2.0).round(), |_| 0.0)],
            top: find.map_or(below.round(), |f| f.top),
            scale,
            way,
            world: find.map(|f| f.x),
            place: 0,
            start,
            end: *over,
            gathers: (start - COMES, start),
            scatters: (stay, stay + SCATTER),
        }
    };
    let mut lines: Vec<Line> = pieces.iter().enumerate().map(line).collect();
    // The others take no place.
    let seated: Vec<usize> = (0..lines.len())
        .filter(|&n| lines[n].way == Way::Motes)
        .collect();
    for (nth, &n) in seated.iter().enumerate() {
        let mut free =
            (nth.checked_sub(PLACES)).map_or(f64::MIN, |before| lines[seated[before]].scatters.1);
        // The light flies through the places on its way to the ground and back.
        for from in (n.saturating_sub(2)..n).filter(|&m| lines[m].way != Way::Motes) {
            free = free.max(lines[from].start).max(lines[n - 1].start);
        }
        // The line after the next takes the same place.
        let next = (seated.get(nth + PLACES)).map_or(f64::MAX, |&l| lines[l].start);
        let line = &mut lines[n];
        line.place = nth % PLACES;
        let middle = upper + line.place as f64 * (PLACE + gap);
        let tall = EM * line.scale + PITCH * line.scale * (line.rows.len() as i32 - 1);
        line.top = (middle - f64::from(tall) / 2.0).round();
        let lean = if line.place == 0 { -1.0 } else { 1.0 };
        line.left = (line.rows.iter())
            .map(|row| {
                let row = f64::from(row.width * line.scale);
                let free = ((wide - row) / 2.0 - beside(line.scale)).max(0.0);
                ((wide - row) / 2.0 + lean * free.min(0.05 * wide)).round()
            })
            .collect();
        let from = (line.start - AHEAD).max(free).min(line.start - 1e-3);
        line.gathers = (from, (from + GATHER).min(line.start));
        line.scatters.1 = line.end + SCATTER.min(0.55 * (next - line.end));
    }
    lines
}

/// The lyrics of a song in the water.
pub struct AquariumLyrics {
    song: Arc<SongLyrics>,
    seen: (f32, f32),
    pieces: Vec<Piece>,
    eggs: Vec<Egg>,
    /// For each of the eggs, how many of its ways have failed.
    failed: Vec<usize>,
    /// What lies in the world, by the piece it shows.
    world: HashMap<usize, Arc<Find>>,
    /// Dunes whose line comes another way after all: they stay until they are out of the picture.
    bare: Vec<Arc<Find>>,
    lines: Vec<Line>,
    runs: Vec<Run>,
    /// The time and the camera of the last frame, and how fast the camera goes.
    last: Option<(f64, f64)>,
    pace: Option<f64>,
}

impl AquariumLyrics {
    /// For a picture of which `seen` art pixels are seen, across and up.
    pub fn new(song: Arc<SongLyrics>, seen: (f32, f32)) -> Self {
        let pieces = pieces(&song, &Fit::of(seen));
        let eggs = choose(&pieces, seen);
        let mut lyrics = Self {
            song,
            seen,
            failed: vec![0; eggs.len()],
            pieces,
            eggs,
            world: HashMap::new(),
            bare: Vec::new(),
            lines: Vec::new(),
            runs: Vec::new(),
            last: None,
            pace: None,
        };
        lyrics.set();
        lyrics
    }

    fn set(&mut self) {
        self.lines = set_lines(&self.pieces, self.seen, &self.eggs, &self.world);
        self.runs = (self.lines.iter().enumerate())
            .flat_map(|(n, line)| line.runs(n))
            .collect();
        connect(&mut self.runs);
    }

    /// Find places in the world for what comes up to `t`, `dt` seconds after the last frame.
    pub fn look_ahead(&mut self, t: f64, dt: f64, water: &mut Aquarium) {
        let cam = water.cam_x;
        let goes_on = self
            .last
            .is_some_and(|(at, from)| (-0.3..1.0).contains(&(t - at)) && cam >= from);
        if let (Some((_, from)), true) = (self.last, goes_on && dt > 0.0) {
            let now = (cam - from) / dt;
            let pace = self.pace.unwrap_or(water.cam_v);
            self.pace = Some(pace + (now - pace) * (1.0 - (-dt / 6.0).exp()));
        }
        if !goes_on {
            // What was there belongs to another time.
            self.failed.fill(0);
            self.bare.clear();
            if !self.world.is_empty() {
                self.world.clear();
                self.set();
            }
        }
        self.last = Some((t, cam));
        let gone = |f: &Arc<Find>| f.x + f.width + 80.0 < cam;
        self.bare.retain(|f| !gone(f));
        let pace = self.pace.unwrap_or(water.cam_v);
        let wide = f64::from(self.seen.0);
        let mut changed = false;
        for (n, egg) in self.eggs.iter().enumerate() {
            let ahead = egg.start - t;
            if ahead > DUNE_AHEAD || ahead < SETTLED - 1.0 {
                continue;
            }
            // Where its left is when it is sung, and that it is in the picture all the while.
            let stays = |x: f64, width: f64| {
                let at = |time: f64| x - cam - pace * (time - t);
                at(egg.start) + width < wide - 14.0 && at(egg.stay) > 14.0
            };
            if let Some(find) = self.world.get(&egg.piece) {
                let fails = find.way == Way::Dune
                    && ahead <= SETTLED
                    && !(stays(find.x, find.width)
                        && water.is_even(find.x, find.width, 2 * DUNE_RISE));
                if fails {
                    self.failed[n] += 1;
                    let bare = self.world.remove(&egg.piece).map(|f| Arc::new(f.bare()));
                    self.bare.extend(bare);
                    changed = true;
                }
            }
            if self.world.contains_key(&egg.piece) {
                continue;
            }
            let Some(&way) = egg.ways.get(self.failed[n]) else {
                continue;
            };
            let (rows, over) = &self.pieces[egg.piece];
            let long = f64::from(rows[0].width * LARGE);
            let drifts = pace * (egg.stay - egg.start);
            let x = (cam + pace * ahead + (wide - long + drifts) / 2.0).round();
            let rise = match way {
                Way::Dune => {
                    // Its foot is wider than its letters.
                    let beyond = x - FOOT - cam - wide;
                    if beyond > 24.0 {
                        continue;
                    }
                    if beyond < 4.0 {
                        self.failed[n] += 1;
                        continue;
                    }
                    DUNE_RISE
                }
                Way::Anchor if ahead > SETTLED => continue,
                Way::Anchor => ANCHOR_RISE,
                Way::Motes | Way::Fish => continue,
            };
            if !stays(x, long) || !water.is_even(x, long, rise) {
                self.failed[n] += 1;
                continue;
            }
            let ground = f64::from(water.ground_ahead(x + long / 2.0));
            let letter = |l: &Letter| FindLetter {
                x: f64::from(l.x * LARGE),
                glyph: l.glyph,
                sung: f64::from(l.sung),
            };
            let find = Find {
                way,
                x,
                width: long,
                top: ground - f64::from(LARGE * EM),
                scale: LARGE,
                letters: rows[0].letters.iter().map(letter).collect(),
                start: egg.start,
                over: *over,
            };
            self.world.insert(egg.piece, Arc::new(find));
            changed = true;
        }
        if changed {
            self.set();
        }
    }

    /// What of the lyrics lies in the world, to be drawn with it.
    pub fn finds(&self, t: f64) -> Vec<Arc<Find>> {
        let there = self.world.values().filter(|f| f.is_there(t));
        let mut finds: Vec<Arc<Find>> = there.chain(&self.bare).map(Arc::clone).collect();
        finds.sort_by(|a, b| a.start.total_cmp(&b.start));
        finds
    }

    pub fn is_of(&self, song: &Arc<SongLyrics>, seen: (f32, f32)) -> bool {
        Arc::ptr_eq(&self.song, song) && self.seen == seen
    }

    /// Where the light shines on what is around it, and how bright.
    pub fn lamp(&self, t: f64, cam: f64) -> Option<(f64, f64, f64)> {
        spot(&self.runs, t, cam).map(|s| (s.x, s.y, s.bright * (0.8 + 0.2 * s.near)))
    }

    /// The lyrics at `t`, to be laid over art of `art_h` rows that is scrolled by `scrolled` pixels,
    /// with its left at `cam`. `solid` are the pixels of the art where letters hide the light when
    /// it is behind them.
    pub fn tile(
        &self,
        t: f64,
        cam: f64,
        (scrolled, art_h): (f32, f32),
        solid: &[(i32, i32)],
    ) -> Option<Tile> {
        let light = spot(&self.runs, t, cam);
        let there: Vec<&Line> = self.lines.iter().filter(|l| l.is_there(t)).collect();
        // From the top left to the bottom right of what there is.
        let mut area = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        let mut cover = |x0: f64, y0: f64, x1: f64, y1: f64| {
            area = [
                area[0].min(x0),
                area[1].min(y0),
                area[2].max(x1),
                area[3].max(y1),
            ];
        };
        for line in &there {
            let whole = t >= line.gathers.1 && t <= line.scatters.0;
            let reach = match line.way {
                // They come from beside the picture.
                Way::Fish => f64::from(self.seen.0),
                _ if whole => 3.0,
                _ => ASTRAY,
            };
            for (r, row) in line.rows.iter().enumerate() {
                let (x, y) = (line.left[r], line.row_top(r));
                let (w, h) = (row.width * line.scale, EM * line.scale);
                cover(
                    x - reach,
                    y - reach,
                    x + f64::from(w) + reach,
                    y + f64::from(h) + reach,
                );
            }
        }
        if let Some(s) = light {
            cover(s.x - HALO, s.y - HALO, s.x + HALO, s.y + HALO);
        }
        let x0 = area[0].floor().max(0.0);
        let y0 = area[1].floor().max(0.0);
        let x1 = area[2].ceil().min(f64::from(self.seen.0.ceil()));
        let y1 = area[3].ceil().min(f64::from(self.seen.1.ceil()));
        if x1 <= x0 || y1 <= y0 {
            return None;
        }

        let mut motes = Vec::new();
        for line in there.iter().filter(|l| l.way != Way::Fish) {
            gather_motes(line, t, light, &mut motes);
        }
        let mut fish = Vec::new();
        for line in there.iter().filter(|l| l.way == Way::Fish) {
            gather_fish(line, t, f64::from(self.seen.0), &mut fish);
        }
        let mut water = Water::new((x0, y0), ((x1 - x0) as usize, (y1 - y0) as usize));
        water.shade(&motes);
        let bodies: Vec<Mote> = fish.iter().flat_map(Fish::shade).collect();
        water.shade(&bodies);
        let trail: Vec<Spot> = (1..=TRAIL)
            .filter_map(|n| spot(&self.runs, t - 0.008 * f64::from(n), cam))
            .collect();
        water.shine(light, &trail, false);
        for &(x, y) in solid {
            water.clear(f64::from(x) - f64::from(scrolled), f64::from(y));
        }
        for mote in &motes {
            water.put(mote);
        }
        for fish in &fish {
            water.swim(fish);
        }
        water.shine(light, &trail, true);
        Some(Tile {
            // Font pixels are art pixels here. The first row is the lowest.
            at: [x0 as f32 + scrolled, art_h - y1 as f32],
            into: [1.0, 0.0, 0.0, 1.0],
            width: water.width,
            height: water.height,
            rgba: water.bytes(),
        })
    }
}

// ---- The picture ----

/// How far the glow of the light reaches, in art pixels, and how many spots its tail has.
const HALO: f64 = 16.0;
const TRAIL: u32 = 24;

/// A bit of a letter, an art pixel in size.
struct Mote {
    x: f64,
    y: f64,
    rgb: [f32; 3],
    there: f32,
    /// How much it glows.
    glow: f32,
}

/// Three numbers from 0 to 1 that only depend on `n`.
fn chance(n: u32) -> [f64; 3] {
    let mut x = n.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
    [0; 3].map(|_| {
        x ^= x >> 15;
        x = x.wrapping_mul(0x2c1b_3c6d);
        x ^= x >> 12;
        x = x.wrapping_mul(0x297a_2d39);
        x ^= x >> 15;
        f64::from(x) / f64::from(u32::MAX)
    })
}

/// How far a mote is from its place in the letter, and how much of it is there. `along` is where
/// its letter is in the line, from 0 to 1.
fn astray(line: &Line, t: f64, along: f64, [a, b, c]: [f64; 3]) -> (f64, f64, f64) {
    // Away from the other line.
    let away = if line.place == 0 { -1.0 } else { 1.0 };
    if t < line.gathers.1 {
        let g = part(t, line.gathers.0, line.gathers.1);
        let g = part(g, 0.3 * along + 0.25 * c, 0.3 * along + 0.25 * c + 0.45);
        let far = (1.0 - g).powi(3);
        let curl = (TAU * (b + 0.6 * g)).sin() * 5.0 * far;
        let x = (a - 0.5) * 2.0 * 24.0 * far + curl;
        (x, away * (4.0 + 24.0 * b) * far, g * g)
    } else if t > line.scatters.0 {
        let g = part(t, line.scatters.0, line.scatters.1);
        let g = part(g, 0.3 * along + 0.2 * c, 0.3 * along + 0.2 * c + 0.5);
        let far = 1.0 - (1.0 - g) * (1.0 - g);
        let (up, side) = (TAU * a).sin_cos();
        let reach = (8.0 + 20.0 * b) * far;
        let y = up * reach;
        // It spreads less towards the other line.
        let y = if y * away < 0.0 { 0.3 * y } else { y };
        let curl = (TAU * (c + 0.5 * g)).sin() * 3.0 * far;
        (
            side * reach + curl,
            y + away * 3.0 * far,
            (1.0 - g).powf(1.4),
        )
    } else {
        (0.0, 0.0, 1.0)
    }
}

fn gather_motes(line: &Line, t: f64, light: Option<Spot>, out: &mut Vec<Mote>) {
    let letters: usize = line.rows.iter().map(|r| r.letters.len()).sum();
    let mut nth = 0;
    let mut seed = (line.start * 1000.0) as u32;
    for (r, row) in line.rows.iter().enumerate() {
        let (left, top) = (line.left[r], line.row_top(r));
        for letter in &row.letters {
            let along = nth as f64 / letters.max(1) as f64;
            nth += 1;
            let since = t - f64::from(letter.sung).clamp(line.start, line.end);
            let sung = smooth(since / 0.2) as f32;
            let flash = sung * (-since.max(0.0) * 2.2).exp() as f32;
            for (gx, up) in letter.glyph.pixels() {
                for n in 0..line.scale * line.scale {
                    let (dx, dy) = (n % line.scale, n / line.scale);
                    seed = seed.wrapping_add(1);
                    let luck = chance(seed);
                    let (ax, ay, there) = astray(line, t, along, luck);
                    if there <= 0.0 {
                        continue;
                    }
                    let x = left + f64::from((letter.x + gx) * line.scale + dx) + ax;
                    let y = top + f64::from((EM - 1 - up) * line.scale + dy) + ay;
                    // The light falls on the letters around it.
                    let lit = light.map_or(0.0, |s| {
                        let far = (x - s.x).powi(2) + (y - s.y).powi(2);
                        (s.bright * (-far / 120.0).exp()) as f32
                    });
                    let twinkle = (t * 1.7 + TAU * luck[2]).sin() as f32;
                    let dim = (0.88 + 0.05 * twinkle + 0.3 * lit).min(1.0);
                    let strong = dim + (1.0 - dim) * sung;
                    let rgb = [0, 1, 2].map(|c| {
                        let plain = UNSUNG[c] * (0.92 + 0.06 * twinkle);
                        let warm = SUNG[c] + (LIGHT[c] - SUNG[c]) * 0.45 * flash;
                        plain + (warm - plain) * sung.max(0.5 * lit)
                    });
                    out.push(Mote {
                        x,
                        y,
                        rgb,
                        there: strong * there as f32,
                        glow: (0.35 + 0.65 * flash) * sung * there as f32,
                    });
                }
            }
        }
    }
}

/// A small fish that is a font pixel of a letter.
struct Fish {
    /// The middle of it.
    x: f64,
    y: f64,
    /// Where its tail is, -1 to 1.
    tail: f64,
    rgb: [f32; 3],
    /// How near it is to its place, from 0 to 1.
    set: f32,
}

impl Fish {
    /// What makes the dark behind the letters.
    fn shade(&self) -> [Mote; 4] {
        [(-1.0, -1.0), (0.5, -1.0), (-1.0, 0.5), (0.5, 0.5)].map(|(x, y)| Mote {
            x: self.x + x,
            y: self.y + y,
            rgb: [0.0; 3],
            there: 1.6 * self.set,
            glow: 0.0,
        })
    }
}

/// The fish of a line: each letter's are in their places as it is sung, and all leave together.
fn gather_fish(line: &Line, t: f64, wide: f64, out: &mut Vec<Fish>) {
    let scale = f64::from(line.scale);
    let mut seed = (line.start * 1000.0) as u32;
    for (r, row) in line.rows.iter().enumerate() {
        for letter in &row.letters {
            let sung = f64::from(letter.sung).clamp(line.start, line.end);
            for (gx, up) in letter.glyph.pixels() {
                seed = seed.wrapping_add(1);
                let [a, b, c] = chance(seed);
                let home = line.left[r] + (f64::from(letter.x + gx) + 0.5) * scale;
                let y = line.row_top(r) + (f64::from(EM - 1 - up) + 0.5) * scale;
                // In from the right, out to the left.
                let come = part(t, sung - 2.1 + 0.5 * a, sung + 0.05 + 0.1 * a);
                let go = part(
                    t,
                    line.scatters.0 + 0.35 * b,
                    line.scatters.1.max(line.scatters.0 + 0.8),
                );
                let left = (1.0 - come).powi(2);
                let far =
                    left * (wide - home + 20.0 + 60.0 * b) - go * go * (home + 20.0 + 60.0 * b);
                let astray = left.sqrt().max(go);
                let bob = (TAU * (t * 0.9 + c)).sin();
                let lit = smooth((t - sung) / 0.25) as f32 * (1.0 - go) as f32;
                let gold = [0.96, 0.5 + 0.14 * c as f32, 0.17];
                out.push(Fish {
                    x: home + far + 0.25 * bob,
                    y: y + astray * (10.0 * (TAU * (b + far / 90.0)).sin()) * (1.0 - go * 0.5),
                    tail: (TAU * (t * (2.0 + 4.0 * astray) + a)).sin(),
                    rgb: [0, 1, 2].map(|n| gold[n] + ([1.0, 0.95, 0.82][n] - gold[n]) * lit),
                    set: (1.0 - 2.5 * astray as f32).max(0.0),
                });
            }
        }
    }
}

/// A piece of the picture, in premultiplied colour from the top left.
struct Water {
    from: (f64, f64),
    width: usize,
    height: usize,
    texels: Vec<[f32; 4]>,
}

impl Water {
    fn new(from: (f64, f64), (w, h): (usize, usize)) -> Self {
        let (width, height) = (w * FINE, h * FINE);
        Self {
            from,
            width,
            height,
            texels: vec![[0.0; 4]; width * height],
        }
    }

    /// The dark around the letters, and their glow on it, in whole art pixels.
    fn shade(&mut self, motes: &[Mote]) {
        const REACH: i32 = 2;
        const FALL: [[f32; 3]; 3] = [[1.0, 0.8, 0.35], [0.8, 0.55, 0.2], [0.35, 0.2, 0.0]];
        let (w, h) = (self.width / FINE, self.height / FINE);
        let mut around = vec![(0.0f32, 0.0f32); w * h];
        for m in motes {
            let x = (m.x - self.from.0).round() as i32;
            let y = (m.y - self.from.1).round() as i32;
            for dy in -REACH..=REACH {
                for dx in -REACH..=REACH {
                    let (x, y) = (x + dx, y + dy);
                    if (0..w as i32).contains(&x) && (0..h as i32).contains(&y) {
                        let fall = FALL[dy.unsigned_abs() as usize][dx.unsigned_abs() as usize];
                        let (dark, glow) = &mut around[y as usize * w + x as usize];
                        *dark = dark.max(fall * m.there);
                        *glow = glow.max(fall * m.glow);
                    }
                }
            }
        }
        for (n, texel) in self.texels.iter_mut().enumerate() {
            let (dark, glow) = around[n / self.width / FINE * w + n % self.width / FINE];
            if dark > 0.0 {
                let dark = 0.82 * dark;
                for (c, t) in texel.iter_mut().take(3).enumerate() {
                    *t = *t * (1.0 - dark) + SHADE[c] * dark + LIGHT[c] * 0.22 * glow;
                }
                texel[3] = texel[3] * (1.0 - dark) + dark;
            }
        }
    }

    /// Show the art alone where its pixel `(x, y)` is.
    fn clear(&mut self, x: f64, y: f64) {
        let fine = FINE as f64;
        let x = ((x - self.from.0) * fine).round() as i32;
        let y = ((y - self.from.1) * fine).round() as i32;
        for ty in y.max(0)..(y + FINE as i32).min(self.height as i32) {
            for tx in x.max(0)..(x + FINE as i32).min(self.width as i32) {
                self.texels[ty as usize * self.width + tx as usize] = [0.0; 4];
            }
        }
    }

    fn put(&mut self, m: &Mote) {
        let fine = FINE as f64;
        let x = ((m.x - self.from.0) * fine).round() as i32;
        let y = ((m.y - self.from.1) * fine).round() as i32;
        for ty in y.max(0)..(y + FINE as i32).min(self.height as i32) {
            for tx in x.max(0)..(x + FINE as i32).min(self.width as i32) {
                let under = &mut self.texels[ty as usize * self.width + tx as usize];
                for (u, c) in under.iter_mut().zip([m.rgb[0], m.rgb[1], m.rgb[2], 1.0]) {
                    *u = *u * (1.0 - m.there) + c * m.there;
                }
            }
        }
    }

    /// Draw a fish, in texels: as long as its font pixel is wide.
    fn swim(&mut self, f: &Fish) {
        const BODY: [&str; 6] = [
            "....##..", ".#######", "#o#####.", "########", ".#####.#", "...#....",
        ];
        let fine = FINE as f64;
        let x0 = ((f.x - self.from.0) * fine).round() as i32 - 4;
        let y0 = ((f.y - self.from.1) * fine).round() as i32 - 3;
        for (row, line) in (0..).zip(BODY) {
            for (at, c) in (0..).zip(line.chars()) {
                let bend = if at == 7 { f.tail.round() as i32 } else { 0 };
                let x = x0 + at;
                let y = y0 + row + bend;
                let inside =
                    (0..self.width as i32).contains(&x) && (0..self.height as i32).contains(&y);
                if c == '.' || !inside {
                    continue;
                }
                // A dark eye, and light from above.
                let k = if c == 'o' {
                    0.25
                } else {
                    1.08 - 0.09 * row as f32
                };
                let texel = &mut self.texels[y as usize * self.width + x as usize];
                *texel = [f.rgb[0] * k, f.rgb[1] * k, f.rgb[2] * k, 1.0].map(|v| v.min(1.0));
            }
        }
    }

    /// Draw as much of the light and its tail as is in front of the letters, or behind them.
    fn shine(&mut self, light: Option<Spot>, trail: &[Spot], front: bool) {
        let share = |s: &Spot| {
            let share = smooth((s.near + 0.25) / 0.5);
            s.bright * if front { share } else { 1.0 - share }
        };
        for (n, s) in trail.iter().enumerate() {
            let left = 1.0 - (n + 1) as f64 / (trail.len() + 1) as f64;
            self.glow(s, 2.2 * left + 0.5, 0.2 * left * share(s), 0.0);
        }
        if let Some(s) = light {
            // A little smaller and dimmer when it is far.
            let size = 1.0 + 0.18 * s.near;
            self.glow(&s, 6.0 * size, 0.3 * share(&s), 0.0);
            self.glow(&s, 2.4 * size, 0.9 * share(&s), 1.7 * size);
        }
    }

    /// A glow that falls off over `size` art pixels, with a white core of radius `core`.
    fn glow(&mut self, s: &Spot, size: f64, bright: f64, core: f64) {
        if bright <= 0.003 {
            return;
        }
        let fine = FINE as f64;
        let (cx, cy) = ((s.x - self.from.0) * fine, (s.y - self.from.1) * fine);
        let reach = (size * 2.6).min(HALO) * fine;
        let span = |c: f64, most: usize| {
            let from = (c - reach).floor().max(0.0) as usize;
            from..((c + reach).ceil().max(0.0) as usize).min(most)
        };
        for y in span(cy, self.height) {
            for x in span(cx, self.width) {
                let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
                let far = (dx * dx + dy * dy).sqrt() / fine;
                let soft = bright * (-(far / size).powi(2)).exp();
                let solid = (bright * (core + 0.5 - far).clamp(0.0, 1.0)) as f32;
                let texel = &mut self.texels[y * self.width + x];
                for (t, c) in texel.iter_mut().zip(LIGHT) {
                    *t = (*t + c * soft as f32) * (1.0 - solid) + solid;
                }
                texel[3] = texel[3] * (1.0 - solid) + solid;
            }
        }
    }

    /// From the lowest row up, as the art is.
    fn bytes(&self) -> Vec<u8> {
        let rows = self.texels.chunks_exact(self.width).rev();
        rows.flatten()
            .flatten()
            .map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
            .collect()
    }
}

#[cfg(test)]
#[path = "lyrics_tests.rs"]
mod tests;
