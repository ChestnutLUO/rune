//! Captures the sound of another app that plays media, while the player itself plays nothing.
//!
//! Which app that is, the player is told. Here only its processes are looked for, as a browser
//! plays sound in a helper. They are captured together, and no process of any other app is.
//!
//! As with the hosted tracks, the samples pass a gate that the player closes itself, and a thread
//! of its own does what may take long.

use std::any::Any;
use std::mem;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use log::{error, info, warn};
use rodio::{ChannelCount, SampleRate};

use super::{
    CapturePlatform, CaptureSink, FIND_LIMIT, Gate, POLL, PlayerProcess, SILENCE_LIMIT, lock,
};
use crate::hosted::CaptureProblem;
use crate::pcm_tap::PcmTap;
use crate::realtime_fft::FftFeed;
use crate::system_sound::{SoundApp, SystemSound, SystemSoundState};

type Report = Arc<dyn Fn(SystemSoundState) + Send + Sync>;

/// What the thread captures, and for which stretch of the gate.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    app: SoundApp,
    stretch: u64,
}

/// The player's side of the capture. Nothing here waits for the system.
pub(crate) struct SystemCapture {
    /// Until the thread takes it over.
    platform: Option<Box<dyn CapturePlatform>>,
    thread: Option<Sender<Option<Target>>>,
    report: Report,
    pcm_tap: Arc<PcmTap>,
    gate: Arc<Mutex<Gate>>,
    /// Whether the system asks the user for the permission right now.
    asking: Arc<AtomicBool>,
    sound: Option<SystemSound>,
    /// Counts the times the gate opened.
    stretch: u64,
    open: bool,
    /// What was last reported from here, unless the thread reports.
    told: SystemSoundState,
    /// Whether the gate was open since the player's own source last had the ring.
    took_ring: bool,
}

impl SystemCapture {
    pub fn new(
        platform: Option<Box<dyn CapturePlatform>>,
        pcm_tap: Arc<PcmTap>,
        asking: Arc<AtomicBool>,
        report: Report,
    ) -> Self {
        Self {
            platform,
            thread: None,
            report,
            pcm_tap,
            gate: Arc::default(),
            asking,
            sound: None,
            stretch: 0,
            open: false,
            told: SystemSoundState::Off,
            took_ring: false,
        }
    }

    /// Follows `sound` from now on, or nothing. The capture itself starts with [`Self::update`].
    /// Does nothing on a system that cannot capture.
    pub fn follow(&mut self, sound: Option<SystemSound>, fft: impl FnOnce() -> FftFeed) {
        if self.sound == sound {
            return;
        }
        if sound.is_some() && self.thread.is_none() {
            let Some(platform) = self.platform.take() else {
                return;
            };
            let (sender, targets) = mpsc::channel();
            let worker = Worker {
                platform,
                report: Arc::clone(&self.report),
                gate: Arc::clone(&self.gate),
                asking: Arc::clone(&self.asking),
                pcm_tap: Arc::clone(&self.pcm_tap),
                fft: fft(),
                target: None,
                since: Instant::now(),
                zeros_since: None,
                running: None,
                failed: None,
                state: SystemSoundState::Waiting,
            };
            // Not joined: it may be waiting for the user, and it ends once the sender is gone.
            if let Err(error) = thread::Builder::new()
                .name("rune-system-capture".to_owned())
                .spawn(move || worker.run(&targets))
            {
                error!("Failed to start the capture of other apps: {error}");
                self.tell(SystemSoundState::Unavailable(CaptureProblem::Failed(
                    error.to_string(),
                )));
                return;
            }
            self.thread = Some(sender);
        }
        let same_app =
            self.sound.as_ref().map(|sound| &sound.app) == sound.as_ref().map(|sound| &sound.app);
        self.sound = sound;
        if same_app {
            lock(&self.gate).track += 1;
        } else {
            self.shut();
        }
    }

    /// Follows the player: `plays` says whether it plays itself or is about to, and `wanted`
    /// whether anything uses the samples. Returns whether the gate is open.
    pub fn update(&mut self, plays: bool, wanted: bool) -> bool {
        match (&self.sound, plays) {
            (None, _) => {
                self.shut();
                self.tell(SystemSoundState::Off);
            }
            (Some(_), true) => {
                self.shut();
                self.tell(SystemSoundState::Yields);
            }
            (Some(_), false) if !wanted => {
                self.shut();
                self.tell(SystemSoundState::Waiting);
            }
            (Some(sound), false) if !self.open => {
                self.stretch += 1;
                let target = Target {
                    app: sound.app.clone(),
                    stretch: self.stretch,
                };
                // Told before the gate opens, as the thread tells what follows from then on.
                self.tell(SystemSoundState::Waiting);
                let mut gate = lock(&self.gate);
                gate.open = Some(self.stretch);
                gate.track += 1;
                drop(gate);
                self.open = true;
                self.took_ring = true;
                self.send(Some(target));
            }
            (Some(_), false) => {}
        }
        self.open
    }

    /// Lets no more samples through. Once this returns, a source of the player's own can start.
    /// Returns whether that source has to take the ring and the analyzer back.
    pub fn close(&mut self) -> bool {
        self.shut();
        mem::take(&mut self.took_ring)
    }

    fn shut(&mut self) {
        if !self.open {
            return;
        }
        // The thread reports only while it holds the gate and finds it open, so nothing that it
        // says comes after what is told from here next.
        lock(&self.gate).open = None;
        self.open = false;
        self.told = SystemSoundState::Capturing;
        self.send(None);
    }

    fn tell(&mut self, state: SystemSoundState) {
        if self.told != state {
            self.told = state.clone();
            (self.report)(state);
        }
    }

    fn send(&self, target: Option<Target>) {
        if let Some(thread) = &self.thread
            && thread.send(target).is_err()
        {
            warn!("The capture of other apps has ended");
        }
    }
}

impl Drop for SystemCapture {
    fn drop(&mut self) {
        lock(&self.gate).open = None;
    }
}

/// The capture's thread.
struct Worker {
    platform: Box<dyn CapturePlatform>,
    report: Report,
    gate: Arc<Mutex<Gate>>,
    asking: Arc<AtomicBool>,
    pcm_tap: Arc<PcmTap>,
    fft: FftFeed,
    target: Option<Target>,
    /// Since when a process of the app is looked for.
    since: Instant,
    zeros_since: Option<Instant>,
    running: Option<(Vec<PlayerProcess>, Box<dyn Any + Send>)>,
    /// The processes whose capture the system refused, and why. They are not tried again in the
    /// same stretch.
    failed: Option<(Vec<PlayerProcess>, String)>,
    state: SystemSoundState,
}

impl Worker {
    fn run(mut self, targets: &Receiver<Option<Target>>) {
        loop {
            let target = if self.target.is_some() {
                match targets.recv_timeout(POLL) {
                    Ok(target) => Some(target),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match targets.recv() {
                    Ok(target) => Some(target),
                    Err(_) => return,
                }
            };
            // A system call may have taken long: only what is wanted now is started.
            if let Some(target) = target.into_iter().chain(targets.try_iter()).last() {
                self.turn_to(target);
            }
            if let Some(target) = self.target.clone() {
                let state = self.capture(&target, Instant::now());
                self.enter(state, target.stretch);
            }
        }
    }

    fn turn_to(&mut self, target: Option<Target>) {
        self.running = None;
        self.failed = None;
        self.zeros_since = None;
        self.since = Instant::now();
        self.state = SystemSoundState::Waiting;
        self.target = target;
    }

    fn capture(&mut self, target: &Target, now: Instant) -> SystemSoundState {
        let unavailable = SystemSoundState::Unavailable;
        let playing = match self.platform.playing_of(&target.app) {
            Ok(playing) => playing,
            Err(error) => {
                self.running = None;
                return unavailable(CaptureProblem::Failed(format!("{error:#}")));
            }
        };
        if let Some((captured, _)) = &self.running {
            // A helper that only stopped plays nothing that is missed.
            if !playing.is_empty() && playing.iter().all(|process| captured.contains(process)) {
                return self.sound(now);
            }
            self.running = None;
            self.zeros_since = None;
            self.since = now;
        }
        if playing.is_empty() {
            return if now.duration_since(self.since) < FIND_LIMIT {
                // Between two tracks an app may end its output for a moment.
                self.state.clone()
            } else {
                unavailable(CaptureProblem::NoProcess)
            };
        }
        if let Some((failed, reason)) = &self.failed
            && *failed == playing
        {
            return unavailable(CaptureProblem::Failed(reason.clone()));
        }
        // The same question must not come up twice.
        if self.asking.load(Ordering::Acquire) {
            return SystemSoundState::Waiting;
        }
        lock(&self.gate).sounded = false;
        let sink = CaptureSink {
            gate: Arc::clone(&self.gate),
            stretch: target.stretch,
            pcm_tap: Arc::clone(&self.pcm_tap),
            fft: self.fft.clone(),
            channels: ChannelCount::MIN,
            sample_rate: SampleRate::MIN,
            writers: None,
            scaled: Vec::new(),
        };
        match self.platform.capture(&playing, sink) {
            Ok(session) => self.running = Some((playing, session)),
            Err(error) => {
                let reason = format!("{error:#}");
                self.failed = Some((playing, reason.clone()));
                return unavailable(CaptureProblem::Failed(reason));
            }
        }
        match &self.state {
            SystemSoundState::Capturing => SystemSoundState::Capturing,
            _ => SystemSoundState::Waiting,
        }
    }

    /// Tells sound from a capture that only gives zeros.
    fn sound(&mut self, now: Instant) -> SystemSoundState {
        if mem::take(&mut lock(&self.gate).sounded) {
            self.zeros_since = None;
            return SystemSoundState::Capturing;
        }
        if now.duration_since(*self.zeros_since.get_or_insert(now)) >= SILENCE_LIMIT {
            return SystemSoundState::Silent;
        }
        match &self.state {
            state @ (SystemSoundState::Capturing | SystemSoundState::Silent) => state.clone(),
            _ => SystemSoundState::Waiting,
        }
    }

    fn enter(&mut self, state: SystemSoundState, stretch: u64) {
        if self.state == state {
            return;
        }
        // Held while it is told, so that it does not come after the player has closed the gate.
        let gate = lock(&self.gate);
        if gate.open != Some(stretch) {
            return;
        }
        match &state {
            SystemSoundState::Unavailable(problem) => {
                warn!("The sound of another app cannot be captured: {problem:?}");
            }
            state => info!("Capture of another app: {state:?}"),
        }
        self.state = state.clone();
        (self.report)(state);
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::{FakePlatform, process};
    use super::*;
    use crate::realtime_fft::RealTimeFFT;
    use std::time::Duration;

    fn sound(pid: i32, track: u64) -> SystemSound {
        SystemSound {
            app: SoundApp {
                pid,
                bundle_id: Some("com.example.player".to_owned()),
            },
            track,
        }
    }

    struct Fixture {
        platform: FakePlatform,
        capture: SystemCapture,
        fft: RealTimeFFT,
        told: Arc<Mutex<Vec<SystemSoundState>>>,
        asking: Arc<AtomicBool>,
        pcm_tap: Arc<PcmTap>,
    }

    impl Fixture {
        fn new() -> Self {
            let platform = FakePlatform::default();
            let told = Arc::new(Mutex::new(Vec::new()));
            let report = Arc::clone(&told);
            let asking = Arc::<AtomicBool>::default();
            let pcm_tap = PcmTap::new();
            pcm_tap.set_enabled(true);
            Self {
                capture: SystemCapture::new(
                    Some(Box::new(platform.clone())),
                    Arc::clone(&pcm_tap),
                    Arc::clone(&asking),
                    Arc::new(move |state| lock(&report).push(state)),
                ),
                platform,
                fft: RealTimeFFT::new(),
                told,
                asking,
                pcm_tap,
            }
        }

        fn follow(&mut self, sound: Option<SystemSound>) {
            let feed = self.fft.feed();
            self.capture.follow(sound, || feed);
        }

        fn wait_told(&self, state: &SystemSoundState) {
            let deadline = Instant::now() + Duration::from_secs(10);
            while lock(&self.told).last() != Some(state) {
                assert!(Instant::now() < deadline, "{:?}", lock(&self.told));
                thread::sleep(Duration::from_millis(5));
            }
        }
    }

    #[test]
    fn an_app_is_captured_with_all_its_processes_only_while_the_player_rests() {
        let mut f = Fixture::new();
        let mut consumer = f.pcm_tap.take_consumer().unwrap();
        f.platform.play(&[process(1), process(2)]);
        f.follow(Some(sound(1, 1)));
        assert!(!f.capture.update(true, true));
        assert_eq!(*lock(&f.told), [SystemSoundState::Yields]);

        assert!(f.capture.update(false, true));
        f.platform.wait_until(|system| system.sink.is_some());
        assert_eq!(lock(&f.platform.0).started, [process(1), process(2)]);
        f.platform.write(&[0.5; 4]);
        assert_eq!(consumer.slots(), 4);
        f.wait_told(&SystemSoundState::Capturing);
        while consumer.pop().is_ok() {}

        // The player starts: nothing comes through, however late the system ends the capture.
        assert!(f.capture.close());
        f.platform.write(&[0.5; 4]);
        assert_eq!(consumer.slots(), 0);
        assert!(!f.capture.close(), "the ring is given back once");
        f.capture.update(true, true);
        assert_eq!(lock(&f.told).last(), Some(&SystemSoundState::Yields));
        f.platform.wait_until(|system| system.ended.len() == 2);

        f.follow(None);
        f.capture.update(false, true);
        assert_eq!(lock(&f.told).last(), Some(&SystemSoundState::Off));
    }

    #[test]
    fn a_new_track_keeps_the_capture_and_a_new_app_replaces_it() {
        let mut f = Fixture::new();
        f.platform.play(&[process(1)]);
        f.follow(Some(sound(1, 1)));
        f.capture.update(false, true);
        f.platform.wait_until(|system| system.started.len() == 1);
        f.follow(Some(sound(1, 2)));
        assert!(f.capture.update(false, true));
        assert!(lock(&f.platform.0).ended.is_empty());

        f.platform.play(&[process(3)]);
        f.follow(Some(sound(3, 3)));
        assert!(f.capture.update(false, true));
        f.platform.wait_until(|system| system.started.len() == 2);
        assert_eq!(lock(&f.platform.0).ended, [process(1)]);
        assert_eq!(lock(&f.platform.0).started, [process(1), process(3)]);
    }

    #[test]
    fn a_helper_that_comes_later_is_captured_too() {
        let mut f = Fixture::new();
        f.platform.play(&[process(1)]);
        f.follow(Some(sound(1, 1)));
        f.capture.update(false, true);
        f.platform.wait_until(|system| system.started.len() == 1);
        f.platform.play(&[process(1), process(2)]);
        f.platform.wait_until(|system| system.started.len() == 3);
        // One that ends needs no new capture.
        f.platform.play(&[process(2)]);
        let looks = lock(&f.platform.0).looks;
        f.platform.wait_until(|system| system.looks > looks + 1);
        assert_eq!(lock(&f.platform.0).started.len(), 3);
    }

    #[test]
    fn nothing_is_captured_while_nothing_uses_it_or_the_user_is_asked() {
        let mut f = Fixture::new();
        f.platform.play(&[process(1)]);
        f.follow(Some(sound(1, 1)));
        assert!(!f.capture.update(false, false));
        assert_eq!(*lock(&f.told), [SystemSoundState::Waiting]);
        f.asking.store(true, Ordering::Release);
        f.capture.update(false, true);
        f.platform.wait_until(|system| system.looks > 1);
        assert!(lock(&f.platform.0).started.is_empty());
        f.asking.store(false, Ordering::Release);
        f.platform.wait_until(|system| system.started.len() == 1);
    }

    #[test]
    fn a_refusal_is_told_and_tried_once() {
        let mut f = Fixture::new();
        f.platform.play(&[process(1)]);
        lock(&f.platform.0).refusal = Some("refused".to_owned());
        f.follow(Some(sound(1, 1)));
        f.capture.update(false, true);
        f.wait_told(&SystemSoundState::Unavailable(CaptureProblem::Failed(
            "refused".to_owned(),
        )));
        let looks = lock(&f.platform.0).looks;
        f.platform.wait_until(|system| system.looks > looks + 1);
        assert_eq!(lock(&f.platform.0).started, [process(1)]);
    }
}
