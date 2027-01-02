use rinf::{DartSignal, RustSignal, SignalPiece};
use serde::{Deserialize, Serialize};

/// A command for the platform host on this device, as the JSON of a `HostCommand`. Never sent to
/// other devices.
#[derive(Clone, Deserialize, Serialize, RustSignal)]
pub struct HostedPlayerCommand {
    pub payload: String,
}

/// What the platform host on this device reports, as the JSON of a `HostEvent`.
#[derive(Clone, Serialize, Deserialize, DartSignal)]
pub struct HostedPlayerEvent {
    pub payload: String,
}

/// Whether the current track of this device's own player is played by a platform host, for the UI
/// here: the volume control stands for the system volume then, unless the host has a volume of
/// its own. It says how this device plays, so it goes to the UI of this device only. It is not
/// part of `PlayingItemCapabilities`, which tells every reader what may be done with the item. It
/// is `false` as soon as another player is current, as with a renderer or a service's own player,
/// whatever this device's player holds, and while this device's player has no track.
#[derive(Clone, Deserialize, Serialize, RustSignal)]
pub struct PlayerHostChanged {
    pub hosted: bool,
    /// Whether that host has a volume of its own, which the player's volume sets, as its
    /// `hostReady` said. The volume control stays Rune's own volume then. Never `true` without
    /// `hosted`.
    pub own_volume: bool,
}

crate::implement_rinf_rust_signal_trait!(PlayerHostChanged);

/// Whether the visuals follow the tracks that Apple Music plays on this device. It is about this
/// device only, so it is no request that another device could make.
#[derive(Clone, Serialize, Deserialize, DartSignal)]
pub struct SetAppleMusicVisuals {
    pub enabled: bool,
    /// Whether the user just turned it on, so that the system asks for its permission now. What
    /// was saved must not bring up a question when Rune starts.
    pub ask_permission: bool,
}

/// How the visuals follow what Apple Music plays on this device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, SignalPiece)]
pub enum AppleMusicVisualsState {
    /// The setting is off, or this device cannot do it.
    Off,
    /// No track of Apple Music plays, or its sound has not arrived yet.
    Waiting,
    Following,
    /// Nothing but silence came. The user may have denied the permission, which the system does
    /// not tell.
    NoSound,
    /// Apple Music plays, but not on this device.
    PlaysElsewhere,
    /// Another app plays Apple Music too, and nothing tells which sound is Rune's.
    AnotherAppPlays,
    /// The system refused. The log says why.
    Failed,
}

/// What became of [`SetAppleMusicVisuals`], for the settings here. Sent when it changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, RustSignal)]
pub struct AppleMusicVisualsChanged {
    /// Whether the setting has a use here: this system can do it, and Apple Music can play.
    pub available: bool,
    pub state: AppleMusicVisualsState,
}

crate::implement_rinf_rust_signal_trait!(AppleMusicVisualsChanged);

/// Whether the visuals also follow what other apps play on this device, while Rune plays nothing.
/// About this device only, as [`SetAppleMusicVisuals`] is.
#[derive(Clone, Serialize, Deserialize, DartSignal)]
pub struct SetSystemPlaybackVisuals {
    pub enabled: bool,
}

/// How the visuals follow what other apps play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, SignalPiece)]
pub enum SystemPlaybackState {
    /// The setting is off, or this device cannot do it.
    Off,
    /// No other app plays, or its sound has not arrived yet.
    Waiting,
    Following,
    /// Nothing but silence came. The user may have denied the permission, which the system does
    /// not tell.
    NoSound,
    /// The system refused. The log says why.
    Failed,
}

/// What another app plays. It is for the UI of this device only.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, SignalPiece)]
pub struct SystemNowPlaying {
    /// The name of the app, as the user knows it. Empty where the system does not tell, as with
    /// the texts below.
    pub app: String,
    pub title: String,
    pub artist: String,
    /// In seconds. A broadcast has none.
    pub duration: Option<f64>,
    /// Where the track is as this is sent, in seconds.
    pub position: f64,
    /// How fast it moves on from there.
    pub rate: f64,
    /// Whether it plays. What paused stays for a moment.
    pub playing: bool,
    /// The cover that [`SystemPlaybackArtwork`] brought before, if there is one.
    pub artwork: Option<String>,
}

/// What became of [`SetSystemPlaybackVisuals`], and what other apps play. Sent when it changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, RustSignal)]
pub struct SystemPlaybackVisualsChanged {
    /// Whether this device can do it.
    pub available: bool,
    pub state: SystemPlaybackState,
    /// What the visuals follow in place of Rune's own track.
    pub now_playing: Option<SystemNowPlaying>,
}

crate::implement_rinf_rust_signal_trait!(SystemPlaybackVisualsChanged);

/// The cover of what another app plays, as a JPEG.
#[derive(Clone, Serialize, Deserialize, RustSignal)]
pub struct SystemPlaybackArtwork {
    pub id: String,
    pub data: Vec<u8>,
}

crate::implement_rinf_rust_signal_trait!(SystemPlaybackArtwork);
