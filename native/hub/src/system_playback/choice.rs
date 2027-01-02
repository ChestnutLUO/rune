//! Which of the other apps the visuals follow.

use std::collections::HashMap;
use std::process;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use playback::system_sound::{SoundApp, SystemSound};
use serde::Deserialize;

/// How long what an app paused stays in view.
pub(super) const PAUSED_IN_VIEW: Duration = Duration::from_secs(10);

/// Apps share this process of WebKit by name, so only its pid tells whose it is.
const WEBKIT: &str = "com.apple.WebKit";

/// No track is this long. What claims to be is a broadcast, which has no end.
const DURATION_LIMIT: f64 = 7.0 * 24.0 * 3600.0;
/// No app plays faster than this, in either direction.
const RATE_LIMIT: f64 = 16.0;

/// What an app plays, as it was read.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(super) struct AppReading {
    pub pid: i32,
    /// The process that told the system, and the app that the user knows, which differ for a helper.
    pub bundle: Option<String>,
    pub parent: Option<String>,
    pub name: Option<String>,
    pub playing: bool,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// In seconds, as all times here.
    pub duration: Option<f64>,
    /// Where the track was at the time `at`, which counts from the Unix epoch.
    pub elapsed: Option<f64>,
    pub at: Option<f64>,
    pub rate: Option<f64>,
    pub artwork: Option<String>,
}

impl AppReading {
    /// Cuts long text and drops numbers that cannot be meant.
    pub fn tidy(&mut self, text_limit: usize) {
        for text in [
            &mut self.bundle,
            &mut self.parent,
            &mut self.name,
            &mut self.title,
            &mut self.artist,
            &mut self.album,
            &mut self.artwork,
        ] {
            if let Some(value) = text {
                if let Some((end, _)) = value.char_indices().nth(text_limit) {
                    value.truncate(end);
                }
                if value.trim().is_empty() {
                    *text = None;
                }
            }
        }
        self.duration = self
            .duration
            .filter(|duration| *duration > 0.0 && *duration <= DURATION_LIMIT);
        self.elapsed = self
            .elapsed
            .filter(|elapsed| (0.0..=DURATION_LIMIT).contains(elapsed));
        self.at = self.at.filter(|at| at.is_finite() && *at > 0.0);
        self.rate = self.rate.filter(|rate| (0.0..=RATE_LIMIT).contains(rate));
    }

    fn key(&self) -> AppKey {
        (self.pid, self.bundle.clone())
    }

    fn is_same_track(&self, other: &Self) -> bool {
        self.key() == other.key()
            && self.title == other.title
            && self.artist == other.artist
            && self.album == other.album
    }
}

type AppKey = (i32, Option<String>);

/// What is followed, or was until it paused a moment ago.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Chosen {
    pub app: AppReading,
    /// Differs for each track.
    pub track: u64,
    /// Where it paused, for an app that does not tell: what it last told is from while it played.
    paused_at: Option<Duration>,
}

impl Chosen {
    /// How fast the track moves on. An app that plays and does not say how fast plays as usual,
    /// and one that says 0 waits for its data.
    pub fn rate(&self) -> f64 {
        if self.app.playing {
            self.app.rate.unwrap_or(1.0)
        } else {
            0.0
        }
    }

    /// Where the track is now.
    pub fn position(&self, now: SystemTime) -> Duration {
        if let Some(paused_at) = self.paused_at {
            return paused_at;
        }
        let elapsed = self.app.elapsed.unwrap_or(0.0);
        let since = now
            .duration_since(UNIX_EPOCH)
            .ok()
            .zip(self.app.at)
            .map_or(0.0, |(now, at)| (now.as_secs_f64() - at).max(0.0));
        let end = self.app.duration.unwrap_or(DURATION_LIMIT);
        let position = (elapsed + since * self.rate()).clamp(0.0, end);
        Duration::try_from_secs_f64(position).unwrap_or_default()
    }

    pub fn sound(&self) -> SystemSound {
        SystemSound {
            app: SoundApp {
                pid: self.app.pid,
                bundle_id: self
                    .app
                    .bundle
                    .clone()
                    .filter(|bundle| !bundle.starts_with(WEBKIT)),
            },
            track: self.track,
        }
    }
}

/// Follows the app that started to play last, until it stops. What goes on beside it is next then.
#[derive(Default)]
pub(super) struct Choice {
    /// The apps that play, and in which order they started.
    started: HashMap<AppKey, u64>,
    count: u64,
    tracks: u64,
    chosen: Option<Chosen>,
    paused_since: Option<Instant>,
}

impl Choice {
    pub fn chosen(&self) -> Option<&Chosen> {
        self.chosen.as_ref()
    }

    /// Until when what paused stays in view.
    pub fn leaves_at(&self) -> Option<Instant> {
        self.paused_since.map(|since| since + PAUSED_IN_VIEW)
    }

    pub fn read(&mut self, apps: Vec<AppReading>, now: Instant) {
        let own = i32::try_from(process::id()).ok();
        let mut playing: Vec<_> = apps
            .iter()
            .filter(|app| app.playing && Some(app.pid) != own)
            .collect();
        // Of those that are new together, the one that told of its track last is taken.
        playing.sort_by(|a, b| a.at.unwrap_or(0.0).total_cmp(&b.at.unwrap_or(0.0)));
        self.started
            .retain(|key, _| playing.iter().any(|app| app.key() == *key));
        for app in &playing {
            let count = &mut self.count;
            self.started.entry(app.key()).or_insert_with(|| {
                *count += 1;
                *count
            });
        }
        let latest = playing
            .into_iter()
            .max_by_key(|app| self.started.get(&app.key()));
        if let Some(app) = latest {
            self.paused_since = None;
            self.choose(app.clone());
            return;
        }
        // Nothing plays any more: what did is shown as paused for a while, if its app is there.
        let paused = self
            .chosen
            .as_ref()
            .and_then(|chosen| apps.iter().find(|app| app.key() == chosen.app.key()));
        match paused {
            Some(app) => {
                let since = *self.paused_since.get_or_insert(now);
                if now.duration_since(since) < PAUSED_IN_VIEW {
                    self.choose(app.clone());
                } else {
                    self.clear();
                }
            }
            None => self.clear(),
        }
    }

    /// Lets go of what paused long ago.
    pub fn pass(&mut self, now: Instant) {
        if self.leaves_at().is_some_and(|leaves| now >= leaves) {
            self.chosen = None;
            self.paused_since = None;
        }
    }

    pub fn clear(&mut self) {
        self.started.clear();
        self.chosen = None;
        self.paused_since = None;
    }

    fn choose(&mut self, app: AppReading) {
        let before = self
            .chosen
            .as_ref()
            .filter(|chosen| chosen.app.is_same_track(&app));
        let paused_at = before
            .filter(|before| {
                !app.playing && before.app.elapsed == app.elapsed && before.app.at == app.at
            })
            .map(|before| before.position(SystemTime::now()));
        if before.is_none() {
            self.tracks += 1;
        }
        self.chosen = Some(Chosen {
            app,
            track: self.tracks,
            paused_at,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(pid: i32, playing: bool) -> AppReading {
        AppReading {
            pid: 1_000_000_000 + pid,
            bundle: Some(format!("com.example.app{pid}")),
            playing,
            title: Some(format!("Title {pid}")),
            ..AppReading::default()
        }
    }

    fn pid(choice: &Choice) -> Option<(i32, bool)> {
        choice
            .chosen()
            .map(|chosen| (chosen.app.pid - 1_000_000_000, chosen.app.playing))
    }

    #[test]
    fn the_app_that_started_last_is_followed_and_the_other_one_when_it_pauses() {
        let mut choice = Choice::default();
        let now = Instant::now();
        choice.read(vec![app(1, true), app(2, false)], now);
        assert_eq!(pid(&choice), Some((1, true)));
        choice.read(vec![app(1, true), app(2, true)], now);
        assert_eq!(pid(&choice), Some((2, true)));
        // The order in which the system names them does not matter.
        choice.read(vec![app(2, true), app(1, true)], now);
        assert_eq!(pid(&choice), Some((2, true)));
        choice.read(vec![app(1, true), app(2, false)], now);
        assert_eq!(pid(&choice), Some((1, true)));
    }

    #[test]
    fn what_paused_stays_for_a_while_and_what_ended_does_not() {
        let mut choice = Choice::default();
        let start = Instant::now();
        choice.read(vec![app(1, true)], start);
        assert_eq!(choice.leaves_at(), None);
        choice.read(vec![app(1, false)], start);
        assert_eq!(pid(&choice), Some((1, false)));
        let track = choice.chosen().map(|chosen| chosen.track);
        // It goes on from there.
        choice.read(vec![app(1, true)], start + PAUSED_IN_VIEW / 2);
        assert_eq!(choice.chosen().map(|chosen| chosen.track), track);
        assert_eq!(choice.leaves_at(), None);
        let paused = start + PAUSED_IN_VIEW;
        choice.read(vec![app(1, false)], paused);
        choice.pass(paused + PAUSED_IN_VIEW / 2);
        assert_eq!(pid(&choice), Some((1, false)));
        choice.pass(paused + PAUSED_IN_VIEW);
        assert_eq!(pid(&choice), None);
        // A paused app that did not play meanwhile does not come back.
        choice.read(vec![app(1, false)], paused + PAUSED_IN_VIEW);
        assert_eq!(pid(&choice), None);

        choice.read(vec![app(1, true)], paused);
        choice.read(Vec::new(), paused);
        assert_eq!(pid(&choice), None);
    }

    #[test]
    fn this_process_is_never_another_app() {
        let mut choice = Choice::default();
        let own = AppReading {
            pid: i32::try_from(process::id()).unwrap_or_default(),
            playing: true,
            ..AppReading::default()
        };
        choice.read(vec![own], Instant::now());
        assert_eq!(pid(&choice), None);
    }

    #[test]
    fn a_track_is_new_when_its_names_change_only() {
        let mut choice = Choice::default();
        let now = Instant::now();
        choice.read(vec![app(1, true)], now);
        let first = choice.chosen().map(|chosen| chosen.track);
        let mut later = app(1, true);
        later.elapsed = Some(10.0);
        later.artwork = Some("cover".to_owned());
        choice.read(vec![later.clone()], now);
        assert_eq!(choice.chosen().map(|chosen| chosen.track), first);
        later.title = Some("Next".to_owned());
        choice.read(vec![later], now);
        assert_ne!(choice.chosen().map(|chosen| chosen.track), first);
    }

    #[test]
    fn the_position_follows_the_clock_and_stays_within_the_track() {
        let at = |seconds: u64| UNIX_EPOCH + Duration::from_secs(seconds);
        let mut chosen = Chosen {
            app: AppReading {
                elapsed: Some(10.0),
                at: Some(1_000.0),
                duration: Some(60.0),
                ..app(1, true)
            },
            track: 1,
            paused_at: None,
        };
        assert_eq!(chosen.position(at(1_005)), Duration::from_secs(15));
        // The system's clock was set back.
        assert_eq!(chosen.position(at(900)), Duration::from_secs(10));
        assert_eq!(chosen.position(at(9_000)), Duration::from_secs(60));
        chosen.app.rate = Some(2.0);
        assert_eq!(chosen.position(at(1_005)), Duration::from_secs(20));
        chosen.app.rate = Some(0.0);
        assert_eq!(chosen.position(at(1_005)), Duration::from_secs(10));
        chosen.app.rate = None;
        chosen.app.playing = false;
        assert_eq!(chosen.position(at(1_005)), Duration::from_secs(10));
    }

    #[test]
    fn a_track_stays_where_it_paused_though_its_app_does_not_tell() {
        let mut choice = Choice::default();
        let now = Instant::now();
        let told = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let app = |playing| AppReading {
            elapsed: Some(0.0),
            at: Some(told.as_secs_f64() - 30.0),
            ..app(1, playing)
        };
        let position = |choice: &Choice, later: u64| {
            choice
                .chosen()
                .map(|chosen| chosen.position(SystemTime::now() + Duration::from_secs(later)))
                .unwrap_or_default()
                .as_secs()
        };
        choice.read(vec![app(true)], now);
        assert!((30..40).contains(&position(&choice, 0)));
        choice.read(vec![app(false)], now);
        choice.read(vec![app(false)], now);
        assert!((30..40).contains(&position(&choice, 500)));
    }

    #[test]
    fn a_helper_that_apps_share_is_told_by_its_process_alone() {
        let chosen = |bundle: &str| Chosen {
            app: AppReading {
                bundle: Some(bundle.to_owned()),
                ..app(1, true)
            },
            track: 1,
            paused_at: None,
        };
        assert_eq!(chosen("com.apple.WebKit.GPU").sound().app.bundle_id, None);
        assert_eq!(
            chosen("com.apple.podcasts").sound().app.bundle_id,
            Some("com.apple.podcasts".to_owned())
        );
    }
}
