//! The visuals follow what other apps play on this device, while Rune plays nothing.
//!
//! [`reader`] tells what they play, [`choice`] picks the app to follow, and the player captures
//! its sound, unless it plays itself. What they play goes to the UI of this device only, and
//! nothing of it is kept.

mod choice;
mod reader;

use std::future::pending;
use std::process::Command;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime};

use log::{info, warn};
use playback::hosted::CaptureProblem;
use playback::system_sound::{SystemSound, SystemSoundState};
use rinf::DartSignal;
use tokio::task::JoinHandle;
use tokio::time::{sleep, sleep_until};
use tokio_util::sync::CancellationToken;

use crate::messages::{
    SetSystemPlaybackVisuals, SystemNowPlaying, SystemPlaybackArtwork, SystemPlaybackState,
    SystemPlaybackVisualsChanged,
};
use crate::node::{NodeContext, NodeSlot};
use choice::{Choice, Chosen};
use reader::{Artworks, Reader, Reading};

const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(60);
/// A program that ran this long had no trouble to start.
const SETTLED: Duration = Duration::from_secs(60);

/// Whether this build can read on this system what other apps play.
pub(crate) fn can_read() -> bool {
    reader::command().is_some()
}

/// The setting, and what other apps play.
#[derive(Default)]
pub(crate) struct SystemPlayback {
    enabled: bool,
    /// Whether this device can both read what other apps play and capture it.
    available: bool,
    /// Whether another device or a service plays for the UI, which the visuals follow then.
    plays_elsewhere: bool,
    chosen: Option<Chosen>,
    capture: Option<SystemSoundState>,
    /// Whether any sound came since the setting was turned on.
    heard: bool,
    /// Why nothing was heard since.
    problem: Option<SystemPlaybackState>,
}

/// What the UI was last told, and of which moment. Positions are told of the moment they are sent,
/// so they do not count as a change.
#[derive(Clone, PartialEq)]
pub(crate) struct Told {
    available: bool,
    state: SystemPlaybackState,
    shown: Option<Chosen>,
}

impl SystemPlayback {
    pub fn enable(&mut self, enabled: bool) {
        if self.enabled != enabled {
            self.enabled = enabled;
            self.chosen = None;
            self.heard = false;
            self.problem = None;
        }
    }

    pub fn available(&mut self, available: bool) {
        self.available = available;
    }

    pub fn plays_elsewhere(&mut self, elsewhere: bool) {
        self.plays_elsewhere = elsewhere;
    }

    fn chosen(&mut self, chosen: Option<Chosen>) {
        self.chosen = chosen;
    }

    /// What the player last said of the capture.
    pub fn captured(&mut self, state: SystemSoundState) {
        match &state {
            SystemSoundState::Capturing => {
                self.heard = true;
                self.problem = None;
            }
            // Silence is common once something was heard.
            SystemSoundState::Silent if !self.heard => {
                self.problem = Some(SystemPlaybackState::NoSound);
            }
            SystemSoundState::Unavailable(CaptureProblem::Failed(_)) => {
                self.problem = Some(SystemPlaybackState::Failed);
            }
            _ => {}
        }
        self.capture = Some(state);
    }

    fn active(&self) -> bool {
        self.enabled && self.available && !self.plays_elsewhere
    }

    /// What the player is to capture. It decides by itself when it does.
    pub fn sound(&self) -> Option<SystemSound> {
        self.chosen
            .as_ref()
            .filter(|chosen| self.active() && chosen.app.playing)
            .map(Chosen::sound)
    }

    /// Whether the player says that it follows itself.
    fn yields(&self) -> bool {
        self.capture == Some(SystemSoundState::Yields)
    }

    /// Where the track is that the visualizer follows in place of the player's own.
    pub fn followed(&self) -> Option<Duration> {
        let chosen = self.chosen.as_ref()?;
        // Until the player has said that it follows the app, it may play itself.
        let follows = !matches!(
            self.capture,
            None | Some(SystemSoundState::Off | SystemSoundState::Yields)
        );
        (self.active() && chosen.app.playing && follows).then(|| chosen.position(SystemTime::now()))
    }

    pub(crate) fn told(&self) -> Told {
        let state = match (self.enabled && self.available, &self.problem, &self.capture) {
            (false, ..) => SystemPlaybackState::Off,
            (true, Some(problem), _) => *problem,
            (true, None, Some(SystemSoundState::Capturing | SystemSoundState::Silent)) => {
                SystemPlaybackState::Following
            }
            (true, None, _) => SystemPlaybackState::Waiting,
        };
        Told {
            available: self.available,
            state,
            shown: self
                .chosen
                .clone()
                .filter(|_| self.active() && !self.yields()),
        }
    }
}

impl Told {
    pub(crate) fn message(&self) -> SystemPlaybackVisualsChanged {
        SystemPlaybackVisualsChanged {
            available: self.available,
            state: self.state,
            now_playing: self.shown.as_ref().map(|shown| {
                let app = &shown.app;
                SystemNowPlaying {
                    app: app.name.clone().unwrap_or_default(),
                    title: app.title.clone().unwrap_or_default(),
                    artist: app.artist.clone().unwrap_or_default(),
                    duration: app.duration,
                    position: shown.position(SystemTime::now()).as_secs_f64(),
                    rate: shown.rate(),
                    playing: app.playing,
                    artwork: app.artwork.clone(),
                }
            }),
        }
    }
}

/// Follows the setting: reads what other apps play only while it is on.
pub async fn receive_system_playback_visuals(node: &'static NodeSlot) {
    let receiver = SetSystemPlaybackVisuals::get_dart_signal_receiver();
    let mut following: Option<(CancellationToken, JoinHandle<()>)> = None;
    while let Some(signal) = receiver.recv().await {
        let node = node.initialized().await;
        let enabled = signal.message.enabled;
        // Turning it on again starts anew, in case the node or the program is gone.
        if let Some((cancel, task)) = following.take() {
            cancel.cancel();
            let _ = task.await;
        }
        if let Err(error) = node.update_system_playback(|playback| playback.enable(enabled)) {
            warn!("Could not set the visuals for other apps: {error:#}");
        }
        if enabled && can_read() {
            let cancel = node.token.child_token();
            let task = tokio::spawn(follow(
                Arc::downgrade(&node),
                cancel.clone(),
                reader::command,
            ));
            following = Some((cancel, task));
        }
    }
}

/// Reads what other apps play until it is cancelled, and starts the program again if it ends.
pub(crate) async fn follow(
    node: Weak<NodeContext>,
    cancel: CancellationToken,
    command: impl Fn() -> Option<Command>,
) {
    let mut retry = FIRST_RETRY;
    loop {
        let Some(command) = command() else { return };
        let started = Instant::now();
        let ended = match Reader::start(command) {
            Ok(reader) => cancel
                .run_until_cancelled(pass_on(&node, reader))
                .await
                .is_some(),
            Err(error) => {
                warn!("{error:#}");
                true
            }
        };
        // Nothing tells any more what plays.
        if let Some(node) = node.upgrade() {
            choose(&node, None).await;
        }
        if !ended {
            return;
        }
        if started.elapsed() >= SETTLED {
            retry = FIRST_RETRY;
        }
        info!("What other apps play is read again in {retry:?}");
        if cancel.run_until_cancelled(sleep(retry)).await.is_none() {
            return;
        }
        retry = (retry * 2).min(LAST_RETRY);
    }
}

/// Passes what the program reads on to the node until the program ends.
async fn pass_on(node: &Weak<NodeContext>, mut reader: Reader) {
    let mut choice = Choice::default();
    let mut artworks = Artworks::default();
    let mut shown_artwork: Option<String> = None;
    let Some(changed) = node
        .upgrade()
        .map(|node| Arc::clone(&node.system_sound_changed))
    else {
        return;
    };
    loop {
        let leaves_at = choice.leaves_at();
        tokio::select! {
            reading = reader.next() => match reading {
                Some(Reading::Apps(apps)) => choice.read(apps, Instant::now()),
                Some(Reading::Artwork { id, data }) => artworks.keep(id, data),
                None => return,
            },
            () = async {
                match leaves_at {
                    Some(leaves_at) => sleep_until(leaves_at.into()).await,
                    None => pending().await,
                }
            } => choice.pass(Instant::now()),
            // Another player became current, or this device's own is a new one.
            () = changed.notified() => {}
        }
        let Some(node) = node.upgrade() else { return };
        let artwork = choice
            .chosen()
            .and_then(|chosen| chosen.app.artwork.as_ref());
        if artwork != shown_artwork.as_ref()
            && let Some(id) = artwork
            && let Some(data) = artworks.get(id)
        {
            node.gui_broadcaster.broadcast(&SystemPlaybackArtwork {
                id: id.clone(),
                data: data.to_vec(),
            });
            shown_artwork = Some(id.clone());
        }
        choose(&node, choice.chosen().cloned()).await;
    }
}

/// Lets the visuals follow `chosen`, and has the player capture it.
async fn choose(node: &NodeContext, chosen: Option<Chosen>) {
    let mut sound = None;
    if let Err(error) = node.update_system_playback(|playback| {
        playback.chosen(chosen);
        sound = playback.sound();
    }) {
        warn!("Could not follow another app: {error:#}");
    }
    if let Ok(session) = node.session() {
        session.player.lock().await.set_system_sound(sound);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(apps: &str) -> SystemPlayback {
        let mut choice = Choice::default();
        choice.read(
            serde_json::from_str(apps).unwrap_or_default(),
            Instant::now(),
        );
        let mut playback = SystemPlayback::default();
        playback.available(true);
        playback.enable(true);
        playback.chosen(choice.chosen().cloned());
        playback
    }

    const SAFARI: &str = r#"[{"pid":900000001,"name":"Safari","playing":true,"title":"Song",
        "elapsed":65,"duration":224}]"#;

    #[test]
    fn another_app_is_followed_only_while_the_player_says_so() {
        let mut playback = playing(SAFARI);
        assert!(playback.sound().is_some());
        assert_eq!(playback.followed(), None);
        playback.captured(SystemSoundState::Waiting);
        assert_eq!(playback.followed(), Some(Duration::from_secs(65)));
        let shown = playback.told().message().now_playing;
        assert!(shown.is_some_and(|shown| shown.app == "Safari" && shown.position == 65.0));

        playback.captured(SystemSoundState::Yields);
        assert_eq!(playback.followed(), None);
        assert!(playback.told().message().now_playing.is_none());
        // The player still has to know of it, to follow it once it has nothing to play itself.
        assert!(playback.sound().is_some());
    }

    #[test]
    fn nothing_is_followed_while_the_setting_is_off_or_another_device_plays() {
        let mut playback = playing(SAFARI);
        playback.captured(SystemSoundState::Capturing);
        playback.plays_elsewhere(true);
        assert_eq!(playback.followed(), None);
        assert!(playback.sound().is_none());
        assert!(playback.told().message().now_playing.is_none());
        playback.plays_elsewhere(false);
        assert!(playback.followed().is_some());
        playback.enable(false);
        assert_eq!(playback.followed(), None);
        assert!(playback.sound().is_none());
        assert_eq!(playback.told().state, SystemPlaybackState::Off);
    }

    #[test]
    fn what_paused_is_shown_but_not_followed() {
        let mut playback = playing(SAFARI);
        playback.captured(SystemSoundState::Capturing);
        if let Some(chosen) = &mut playback.chosen {
            chosen.app.playing = false;
        }
        assert!(playback.sound().is_none());
        assert_eq!(playback.followed(), None);
        let shown = playback.told().message().now_playing;
        assert!(shown.is_some_and(|shown| !shown.playing && shown.rate == 0.0));
    }

    #[test]
    fn silence_is_a_problem_only_until_something_was_heard() {
        let mut playback = playing(SAFARI);
        playback.captured(SystemSoundState::Silent);
        assert_eq!(playback.told().state, SystemPlaybackState::NoSound);
        playback.captured(SystemSoundState::Waiting);
        assert_eq!(playback.told().state, SystemPlaybackState::NoSound);
        playback.captured(SystemSoundState::Capturing);
        playback.captured(SystemSoundState::Silent);
        assert_eq!(playback.told().state, SystemPlaybackState::Following);
    }
}
