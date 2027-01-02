use super::*;
use crate::lyrics::{LyricStyle, LyricWord};

const WIDE: (f32, f32) = (480.0, 270.0);
/// How fast the camera goes, in art pixels a second.
const CAM: f64 = 14.0;
/// From a wide screen to the smallest picture and a phone held upright.
const SIZES: [(f32, f32); 5] = [
    WIDE,
    (320.0, 180.0),
    (213.4, 120.0),
    (95.0, 63.0),
    (120.0, 260.0),
];

fn line(start: f32, end: f32, text: &str) -> LyricLine {
    let text = text.into();
    LyricLine {
        start,
        end,
        words: vec![LyricWord { start, end, text }],
    }
}

/// A line whose letters are each sung for `each` seconds.
fn worded(start: f32, each: f32, text: &str) -> LyricLine {
    let words: Vec<LyricWord> = (text.chars().enumerate())
        .map(|(n, c)| LyricWord {
            start: start + each * n as f32,
            end: start + each * (n + 1) as f32,
            text: c.into(),
        })
        .collect();
    LyricLine {
        start,
        end: start + each * words.len() as f32,
        words,
    }
}

fn song(lines: Vec<LyricLine>) -> Arc<SongLyrics> {
    let style = LyricStyle::default();
    Arc::new(SongLyrics { style, lines })
}

/// Songs at different paces, with breaks, long lines and lines without a pause between them.
fn songs() -> Vec<Arc<SongLyrics>> {
    let even = (0..8).map(|n| worded(3.0 + 4.0 * n as f32, 0.4, "月光落在水面上"));
    let close = (0..12).map(|n| worded(1.0 + 2.1 * n as f32, 0.3, "游向更深的海"));
    let quick = (0..20).map(|n| line(2.0 + 0.5 * n as f32, 2.5 + 0.5 * n as f32, "la la"));
    let long = "And all the little lights that I have left behind are swimming home tonight, \
                across the dark and silent water to the morning";
    let long = (0..4).map(|n| line(2.0 + 9.0 * n as f32, 10.5 + 9.0 * n as f32, long));
    let mixed = vec![
        worded(0.0, 0.25, "灯"),
        worded(0.4, 0.5, "一盏一盏地亮起"),
        line(4.0, 4.3, "Oh"),
        line(4.3, 30.0, "慢慢地"),
        worded(45.0, 0.12, "又一次很快地唱过这一行很长的歌词"),
        worded(47.0, 0.9, "等你"),
    ];
    [
        even.collect(),
        close.collect(),
        quick.collect(),
        long.collect(),
        mixed,
    ]
    .map(song)
    .into()
}

fn each_song(mut check: impl FnMut(&AquariumLyrics, &str)) {
    for (n, song) in songs().iter().enumerate() {
        for seen in SIZES {
            let lyrics = AquariumLyrics::new(Arc::clone(song), seen);
            assert!(!lyrics.lines.is_empty());
            check(&lyrics, &format!("song {n} at {seen:?}"));
        }
    }
}

fn times(lyrics: &AquariumLyrics, step: f64) -> impl Iterator<Item = f64> {
    let last = lyrics.lines.last().unwrap().scatters.1 + 1.0;
    (0..(last / step) as usize).map(move |n| n as f64 * step)
}

#[test]
fn two_lines_are_never_in_one_place() {
    each_song(|lyrics, name| {
        for t in times(lyrics, 0.01) {
            for place in 0..PLACES {
                let there = lyrics.lines.iter();
                let there = there.filter(|l| l.place == place && l.is_there(t)).count();
                assert!(there <= 1, "{name}: {there} lines in place {place} at {t}");
            }
        }
        for pair in lyrics.lines.windows(PLACES + 1) {
            let (old, new) = (&pair[0], &pair[PLACES]);
            assert_eq!(old.place, new.place);
            assert!(new.gathers.0 >= old.scatters.1, "{name}");
        }
    });
}

#[test]
fn the_places_do_not_touch_even_while_lines_scatter() {
    each_song(|lyrics, name| {
        // How low the upper lines get, and how high the lower ones.
        let (mut low, mut high) = (f64::MIN, f64::MAX);
        for t in times(lyrics, 0.05) {
            for line in lyrics.lines.iter().filter(|l| l.is_there(t)) {
                let mut motes = Vec::new();
                gather_motes(line, t, None, &mut motes);
                // The last of a mote is too faint to see.
                for m in motes.iter().filter(|m| m.there > 0.1) {
                    if line.place == 0 {
                        low = low.max(m.y + 1.0);
                    } else {
                        high = high.min(m.y);
                    }
                }
            }
        }
        assert!(low <= high, "{name}: {low} is below {high}");
    });
}

#[test]
fn a_line_is_whole_while_it_is_sung_and_scatters_right_after() {
    each_song(|lyrics, name| {
        for line in &lyrics.lines {
            assert!(line.gathers.0 < line.gathers.1, "{name}");
            assert!(line.gathers.1 <= line.start, "{name}");
            assert!(line.start < line.end, "{name}");
            assert!(line.scatters.1 > line.scatters.0, "{name}");
            if line.way == Way::Motes {
                assert_eq!(line.scatters.0, line.end, "{name}");
            } else {
                assert!(line.scatters.0 >= line.start + SHORTEST - 1e-3, "{name}");
            }
        }
    });
}

/// The speed of the light just before and just after `t`, in art pixels a second.
fn speeds(runs: &[Run], t: f64) -> Option<[(f64, f64); 2]> {
    const STEP: f64 = 1e-6;
    let at = [-STEP, 0.0, STEP].map(|d| spot(runs, t + d, CAM * (t + d)));
    let [Some(a), Some(b), Some(c)] = at else {
        return None;
    };
    let speed = |a: Spot, b: Spot| ((b.x - a.x) / STEP, (b.y - a.y) / STEP);
    Some([speed(a, b), speed(b, c)])
}

#[test]
fn the_light_never_jumps_nor_changes_its_speed_at_once() {
    each_song(|lyrics, name| {
        let runs = &lyrics.runs;
        let knots = runs.iter().flat_map(|r| r.knots.iter().map(|k| k.0));
        let flights = runs.iter().filter_map(|r| r.next);
        let turns = flights.flat_map(|f| {
            let at = move |u: f64| f.from + (f.to - f.from) * u;
            [0.0, 0.12, 0.4, 0.5, 0.6, 0.88, 1.0].map(at)
        });
        let between = times(lyrics, 0.013);
        for t in knots.chain(turns).chain(between) {
            let Some([(x0, y0), (x1, y1)]) = speeds(runs, t) else {
                continue;
            };
            let change = (x1 - x0).hypot(y1 - y0);
            // What is left is what the time between the two allows.
            let most = 0.5 + 0.002 * x0.hypot(y0);
            assert!(change < most, "{name}: {x0},{y0} to {x1},{y1} at {t}");
        }
    });
}

#[test]
fn the_light_comes_and_goes_only_while_it_cannot_be_seen() {
    each_song(|lyrics, name| {
        let mut before: Option<Spot> = None;
        for t in times(lyrics, 0.001) {
            let now = spot(&lyrics.runs, t, 0.0);
            let bright = |s: Option<Spot>| s.map_or(0.0, |s| s.bright);
            if t > 0.0 {
                let change = (bright(now) - bright(before)).abs();
                assert!(change < 0.01, "{name}: {before:?} to {now:?} at {t}");
            }
            before = now;
        }
    });
}

#[test]
fn the_light_is_beside_the_letter_that_is_sung() {
    each_song(|lyrics, name| {
        for line in &lyrics.lines {
            let scale = f64::from(line.scale);
            let em = f64::from(EM) * scale;
            for (r, row) in line.rows.iter().enumerate() {
                for (n, l) in row.letters.iter().enumerate() {
                    let from = f64::from(l.sung);
                    let to = match (row.letters.get(n + 1), line.rows.get(r + 1)) {
                        (Some(next), _) => f64::from(next.sung),
                        (None, Some(next)) => f64::from(next.letters[0].sung),
                        (None, None) => line.end,
                    };
                    if to - from < 2.0 * NONE {
                        continue;
                    }
                    // The light may still be on its way, or have left, for part of the first and
                    // the last letter.
                    let t = (from + to) / 2.0;
                    let light = spot(&lyrics.runs, t, 0.0).expect("a light");
                    assert!(light.bright > 0.99, "{name} at {t}");
                    let left = line.left[r] + f64::from(l.x) * scale;
                    let right = left + f64::from(l.glyph.advance) * scale;
                    let reach = ROUND_X * em + 1e-6;
                    assert!(
                        (left - reach..=right + reach).contains(&light.x),
                        "{name}: {} is not by {left}..{right} at {t}",
                        light.x
                    );
                    let middle = line.row_top(r) + em / 2.0;
                    assert!(
                        (light.y - middle).abs() <= ROUND_Y * em + 1e-6,
                        "{name} {t}"
                    );
                }
            }
        }
    });
}

#[test]
fn the_light_goes_in_front_of_the_letters_and_behind_them() {
    each_song(|lyrics, name| {
        for line in lyrics.lines.iter().filter(|l| l.end - l.start >= ROUND) {
            let steps = ((line.end - line.start) / 0.02) as usize;
            let near = (0..steps).filter_map(|n| {
                let t = line.start + 0.02 * n as f64;
                spot(&lyrics.runs, t, 0.0).map(|s| s.near)
            });
            let (low, high) = near.fold((1.0f64, -1.0f64), |(l, h), n| (l.min(n), h.max(n)));
            assert!(low < -0.95 && high > 0.95, "{name}: only {low} to {high}");
        }
    });
}

#[test]
fn the_light_flies_back_between_the_two_lines() {
    let lyrics = AquariumLyrics::new(Arc::clone(&songs()[0]), WIDE);
    assert!(lyrics.lines.iter().all(|l| l.scale == 2));
    for (n, pair) in lyrics.runs.windows(2).enumerate() {
        let flight = pair[0].next.expect("a flight");
        // It leaves as the last letter is over and is there before the first is sung.
        assert_eq!(flight.from, lyrics.lines[n].end);
        assert!(flight.to <= lyrics.lines[n + 1].start);
        let at = |u: f64| {
            spot(
                &lyrics.runs,
                flight.from + (flight.to - flight.from) * u,
                0.0,
            )
            .unwrap()
        };
        let (a, b) = (&lyrics.lines[n], &lyrics.lines[n + 1]);
        let (upper, lower) = if a.place == 0 { (a, b) } else { (b, a) };
        let between = upper.top + 24.0..lower.top;
        for u in [0.4, 0.45, 0.5, 0.55, 0.6] {
            let y = at(u).y;
            assert!(between.contains(&y), "{y} is not in {between:?}");
        }
        let (from, to) = (pair[0].last().1, pair[1].first().1);
        let middle = at(0.5).x;
        assert!(to < middle && middle < from, "{from} to {middle} to {to}");
    }
}

/// How bright the picture of `lyrics` is in the box of line `n`, and how much is covered.
fn seen(lyrics: &AquariumLyrics, n: usize, t: f64) -> (f64, f64) {
    let Some(tile) = lyrics.tile(t, 0.0, (0.0, WIDE.1), &[]) else {
        return (0.0, 0.0);
    };
    let line = &lyrics.lines[n];
    let (mut light, mut solid) = (0.0, 0.0);
    for (at, texel) in tile.rgba.as_chunks::<4>().0.iter().enumerate() {
        let x = f64::from(tile.at[0]) + (at % tile.width) as f64 / FINE as f64;
        let up = f64::from(tile.at[1]) + (at / tile.width) as f64 / FINE as f64;
        let y = f64::from(WIDE.1) - up;
        let wide = f64::from(line.rows[0].width * line.scale);
        if (line.left[0]..line.left[0] + wide).contains(&x)
            && (line.top..line.top + 24.0).contains(&y)
        {
            light += f64::from(texel[0]);
            solid += f64::from(texel[3]);
        }
    }
    (light, solid)
}

#[test]
fn a_line_waits_dimly_lights_up_and_is_gone() {
    let lyrics = AquariumLyrics::new(Arc::clone(&songs()[0]), WIDE);
    let line = &lyrics.lines[2];
    let waiting = seen(&lyrics, 2, line.start - 1.5);
    let sung = seen(&lyrics, 2, line.end - 0.05);
    assert!(waiting.1 > 0.0);
    assert!(sung.0 > 1.3 * waiting.0, "{waiting:?} to {sung:?}");
    // Nothing of it is left when the light has landed, nor has the next one begun to gather.
    let gone = line.scatters.1;
    assert!(
        !lyrics
            .lines
            .iter()
            .any(|l| l.place == 0 && l.is_there(gone))
    );
}

#[test]
fn the_lyrics_stand_still_while_the_art_scrolls() {
    let lyrics = AquariumLyrics::new(Arc::clone(&songs()[0]), WIDE);
    let [a, b] = [0.0, 0.75].map(|by| lyrics.tile(5.0, 0.0, (by, 271.0), &[]).unwrap());
    assert_eq!(a.at[0] + 0.75, b.at[0]);
    assert_eq!(a.at[1], b.at[1]);
    assert!(a.rgba == b.rgba);
}

#[test]
fn lyrics_that_make_no_sense_do_no_harm() {
    let odd = [
        Vec::new(),
        vec![line(0.0, 0.0, "a"), line(0.0, 0.0, "b")],
        vec![line(1.0, 1.0, ""), line(2.0, 1.0, "  ")],
        vec![line(f32::NAN, 1.0, "a"), line(1.0, f32::INFINITY, "b")],
        vec![line(3.0, 2.0, "back"), line(3.0, 3.0, "again")],
        vec![line(1.0, 1e30, "for ever"), line(1.01, 1.02, "x")],
        (0..50)
            .map(|n| line(1.0 + 0.01 * n as f32, 2.0, "x"))
            .collect(),
    ];
    for lines in odd {
        for seen in SIZES {
            let lyrics = AquariumLyrics::new(song(lines.clone()), seen);
            for n in 0..80 {
                let t = 0.1 * f64::from(n);
                let _ = lyrics.tile(t, 0.0, (0.0, seen.1), &[]);
                if let Some(s) = spot(&lyrics.runs, t, 0.0) {
                    assert!(s.x.is_finite() && s.y.is_finite(), "{lines:?} at {t}");
                }
            }
        }
    }
}

/// A song that repeats some of its lines, short ones and ones of the same words.
fn repeats() -> Arc<SongLyrics> {
    let verse = [
        (0.0, 0.3, "海面上有风吹过来"),
        (4.0, 0.8, "看星"),
        (9.0, 0.3, "我们沿着岸边走"),
        (14.0, 0.4, "慢慢 慢慢"),
        (19.0, 0.3, "把灯留给夜里的船"),
        (24.0, 0.8, "看星"),
    ];
    let verses =
        (0..5).flat_map(|n| verse.map(|(at, each, t)| (5.0 + 30.0 * n as f32 + at, each, t)));
    song(
        verses
            .map(|(at, each, text)| worded(at, each, text))
            .collect(),
    )
}

/// Go through `song` from `from` on, 30 frames a second, in the sea that grows from `seed`, which is
/// as wide as [`WIDE`]. Nothing is drawn.
fn go_along(
    song: &Arc<SongLyrics>,
    (seed, from): (u32, f64),
    mut check: impl FnMut(&AquariumLyrics, f64, f64),
) -> (AquariumLyrics, Aquarium) {
    let mut water = Aquarium::new(seed);
    water.resize(481, 271);
    let mut lyrics = AquariumLyrics::new(Arc::clone(song), WIDE);
    let (dt, end) = (1.0 / 30.0, lyrics.lines.last().unwrap().scatters.1 + 1.0);
    for n in 0..((end - from) / dt) as usize {
        let t = from + dt * n as f64;
        lyrics.look_ahead(t, dt, &mut water);
        check(&lyrics, t, water.cam_x);
        water.step_sim(dt, super::super::world::TodWeights::default());
    }
    (lyrics, water)
}

#[test]
fn only_some_lines_that_are_repeated_come_another_way() {
    for song in songs() {
        let lyrics = AquariumLyrics::new(song, WIDE);
        for egg in &lyrics.eggs {
            let text = letters_of(&lyrics.pieces[egg.piece].0);
            let same = lyrics.pieces.iter().filter(|p| letters_of(&p.0) == text);
            assert!(same.count() > 1, "{text}");
        }
    }
    let lyrics = AquariumLyrics::new(repeats(), WIDE);
    assert!(lyrics.eggs.len() >= 4);
    for pair in lyrics.eggs.windows(2) {
        assert!(pair[1].start - pair[0].start >= EVERY);
    }
    for egg in &lyrics.eggs {
        assert!(egg.stay - egg.start >= SHORTEST);
        if egg.ways[0] == Way::Fish {
            assert!(letters_of(&lyrics.pieces[egg.piece].0).chars().count() <= 3);
        }
    }
    // There is no room for them in a small picture.
    assert!(AquariumLyrics::new(repeats(), SIZES[1]).eggs.is_empty());
}

#[test]
fn a_line_comes_one_way_and_the_light_goes_to_it() {
    let song = repeats();
    let mut ways = Vec::new();
    for seed in [1, 7, 1337] {
        let mut known: Vec<(Way, u64)> = Vec::new();
        let mut before: Option<Spot> = None;
        go_along(&song, (seed, 0.0), |lyrics, t, cam| {
            let finds = lyrics.finds(t);
            for line in lyrics
                .lines
                .iter()
                .filter(|l| (l.start..l.end).contains(&t))
            {
                let found = |f: &&Arc<Find>| f.start == line.start && !f.letters.is_empty();
                let found = finds.iter().filter(found).count();
                assert_eq!(found + usize::from(line.is_there(t)), 1, "{seed} at {t}");
                if let Some(x) = line.world {
                    let left = x - cam;
                    assert!(
                        left > 0.0 && left < f64::from(WIDE.0),
                        "{seed}: {left} at {t}"
                    );
                }
            }
            for find in &finds {
                let id = (find.way, find.x.to_bits());
                if !known.contains(&id) {
                    // A dune is there before it comes into the picture.
                    let left = find.x - FOOT - cam;
                    assert!(
                        find.way != Way::Dune || left > f64::from(WIDE.0),
                        "{seed}: {left}"
                    );
                    known.push(id);
                }
            }
            let now = spot(&lyrics.runs, t, cam);
            if let (Some(a), Some(b)) = (before, now) {
                // It is not seen when it is somewhere else at once, after a break.
                let far = (a.x - b.x).hypot(a.y - b.y) * a.bright.min(b.bright);
                assert!(far < 40.0, "{seed}: {a:?} to {b:?} at {t}");
            }
            before = now;
        });
        ways.extend(known.iter().map(|k| k.0));
    }
    assert!(
        ways.contains(&Way::Dune) && ways.contains(&Way::Anchor),
        "{ways:?}"
    );
}

#[test]
fn nothing_in_the_world_is_left_after_a_seek() {
    let mut most = 0;
    let (mut lyrics, mut water) = go_along(&repeats(), (7, 0.0), |lyrics, t, _| {
        most = most.max(lyrics.finds(t).len());
    });
    assert!(most > 0 && !lyrics.world.is_empty());
    lyrics.look_ahead(6.0, 1.0 / 30.0, &mut water);
    assert!(lyrics.finds(6.0).is_empty());
    assert!(lyrics.lines.iter().all(|l| l.world.is_none()));
}

#[test]
fn a_long_line_parts_between_its_phrases() {
    let rows = |text: &str| -> Vec<String> {
        let lyrics = AquariumLyrics::new(song(vec![line(1.0, 9.0, text)]), WIDE);
        let pieces = lyrics.pieces.iter();
        pieces.map(|p| letters_of(&p.0)).collect()
    };
    assert_eq!(rows("灯火 慢慢"), ["灯火慢慢"]);
    assert_eq!(
        rows("灯火 把灯留给夜里的船 我们沿着岸边走"),
        ["灯火把灯留给夜里的船", "我们沿着岸边走"]
    );
    assert_eq!(
        rows("波が静かに光ってのぼる朝を待っている").concat().len(),
        54
    );
    let broken = rows("波が静かに光ってのぼる朝を待っている");
    assert!(broken.iter().all(|r| !r.ends_with('っ')), "{broken:?}");
}

#[test]
fn a_line_with_a_long_pause_comes_in_two() {
    let word = |start: f32, text: &str| LyricWord {
        start,
        end: start + 0.5,
        text: text.into(),
    };
    let words = |second: f32| LyricLine {
        start: 2.0,
        end: 20.0,
        words: vec![word(2.0, "等你 "), word(second, "等你")],
    };
    for (second, parts) in [(3.5, 1), (9.0, 2)] {
        let lyrics = AquariumLyrics::new(song(vec![words(second)]), WIDE);
        assert_eq!(lyrics.pieces.len(), parts);
        let over = if parts == 1 { second + 0.5 } else { 2.5 };
        assert!((lyrics.pieces[0].1 - f64::from(over)).abs() < 1e-3);
    }
}
