//! The sound of another app, which the visualizer and the spectrum follow while this player has
//! nothing to play.

use crate::hosted::CaptureProblem;

/// An app that plays media.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundApp {
    /// The process that told the system what it plays.
    pub pid: i32,
    /// The bundle id of that process, which its helpers' begin with. `None` when they have to be
    /// told by their processes alone, as when several apps share a helper of this name.
    pub bundle_id: Option<String>,
}

/// What another app plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemSound {
    pub app: SoundApp,
    /// Differs for each track, so that the visualizer does not take two for one.
    pub track: u64,
}

/// What the capture of another app's sound is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemSoundState {
    /// No app is to be followed, or this system cannot capture.
    Off,
    /// This player plays or is about to, and is followed instead.
    Yields,
    /// Nothing uses the sound, or none has arrived yet.
    Waiting,
    /// Sound arrives.
    Capturing,
    /// Only zeros arrive though the app plays. The user may have denied the permission, which the
    /// system does not tell, or what plays is silent.
    Silent,
    /// The app plays, but its sound cannot be captured.
    Unavailable(CaptureProblem),
}
