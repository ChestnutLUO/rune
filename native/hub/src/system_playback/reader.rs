//! Reads what other apps play from a program of its own.
//!
//! macOS tells this only to Apple's own programs, so the system's Perl loads a library of ours that
//! asks for it (`macos/NowPlayingReader`). A build without the library, as the one for the App
//! Store is, cannot read it. The program ends by itself when this process does, as its standard
//! input closes then.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread;

use anyhow::{Context, Result, bail};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use log::{debug, warn};
use serde::Deserialize;
use tokio::sync::mpsc;

use super::choice::AppReading;

const LIBRARY: &str = "libRuneNowPlaying.dylib";
/// Calls the library's only function, which does not return.
const SCRIPT: &str = "my $library = DynaLoader::dl_load_file($ARGV[0], 0) \
    or die DynaLoader::dl_error(); \
    my $run = DynaLoader::dl_find_symbol($library, 'rune_now_playing_run') \
    or die DynaLoader::dl_error(); \
    DynaLoader::dl_install_xsub('main::run', $run); \
    run();";

/// The longest line that is read. Only a cover makes a line long.
const LINE_LIMIT: u64 = 3 * 1024 * 1024;
const ARTWORK_LIMIT: usize = 2 * 1024 * 1024;
const APPS_LIMIT: usize = 32;
const TEXT_LIMIT: usize = 512;
/// How many errors of the program go to the log.
const ERRORS_LIMIT: u64 = 4 * 1024;
/// How many readings wait at most. The program waits too then.
const QUEUE: usize = 8;

/// What the program said.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Reading {
    /// The apps that play or have played since they are known.
    Apps(Vec<AppReading>),
    /// The cover with this id, which an app names.
    Artwork { id: String, data: Vec<u8> },
}

#[derive(Deserialize)]
struct Line {
    apps: Option<Vec<AppReading>>,
    artwork: Option<ArtworkLine>,
}

#[derive(Deserialize)]
struct ArtworkLine {
    id: String,
    data: String,
}

fn parse(line: &[u8]) -> Result<Reading> {
    let line: Line = serde_json::from_slice(line)?;
    if let Some(mut apps) = line.apps {
        apps.truncate(APPS_LIMIT);
        for app in &mut apps {
            app.tidy(TEXT_LIMIT);
        }
        return Ok(Reading::Apps(apps));
    }
    let Some(ArtworkLine { id, data }) = line.artwork else {
        bail!("it names neither apps nor a cover");
    };
    if id.len() > TEXT_LIMIT || data.len() / 4 * 3 > ARTWORK_LIMIT {
        bail!("a cover is too large");
    }
    let data = BASE64_STANDARD.decode(data)?;
    Ok(Reading::Artwork { id, data })
}

/// The command that reads what other apps play, if this build and this system can.
pub(super) fn command() -> Option<Command> {
    let library = library()?;
    let mut command = Command::new("/usr/bin/perl");
    command.args(["-MDynaLoader", "-e", SCRIPT]).arg(library);
    for variable in ["PERL5OPT", "PERL5LIB", "PERL5DB", "PERLLIB"] {
        command.env_remove(variable);
    }
    Some(command)
}

fn library() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let executable = std::env::current_exe().ok()?;
    let library = executable
        .parent()?
        .parent()?
        .join("Frameworks")
        .join(LIBRARY);
    library.is_file().then_some(library)
}

/// The running program. It ends when this is dropped.
pub(super) struct Reader {
    readings: mpsc::Receiver<Reading>,
    /// Open for as long as the program is to run.
    _input: ChildStdin,
}

impl Reader {
    pub fn start(mut command: Command) -> Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("Could not start the program that reads what other apps play")?;
        let input = child.stdin.take().context("It has no input")?;
        let (sender, readings) = mpsc::channel(QUEUE);
        thread::Builder::new()
            .name("rune-now-playing".to_owned())
            .spawn(move || watch(child, &sender))
            .context("Could not watch the program that reads what other apps play")?;
        Ok(Self {
            readings,
            _input: input,
        })
    }

    /// The next reading, or `None` once the program has ended.
    pub async fn next(&mut self) -> Option<Reading> {
        self.readings.recv().await
    }
}

/// Passes on what the program says until it ends, or nobody listens, or it says too much.
fn watch(mut child: Child, readings: &mpsc::Sender<Reading>) {
    if let Some(errors) = child.stderr.take() {
        // Read to the end, or the program would wait once the pipe is full.
        let _ = thread::Builder::new()
            .name("rune-now-playing-errors".to_owned())
            .spawn(move || log_errors(errors));
    }
    if let Some(output) = child.stdout.take()
        && let Err(error) = pass_on(BufReader::new(output), readings)
    {
        warn!("Could not read what other apps play: {error:#}");
    }
    // It may have ended already, and has nothing to lose if not.
    let _ = child.kill();
    match child.wait() {
        Ok(status) => debug!("The program that reads what other apps play has ended: {status}"),
        Err(error) => warn!("The program that reads what other apps play is lost: {error}"),
    }
}

fn pass_on(mut output: impl BufRead, readings: &mpsc::Sender<Reading>) -> Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = output
            .by_ref()
            .take(LINE_LIMIT + 1)
            .read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok(());
        }
        if line.len() as u64 > LINE_LIMIT {
            bail!("a line is too long");
        }
        match parse(&line) {
            Ok(reading) => {
                if readings.blocking_send(reading).is_err() {
                    return Ok(());
                }
            }
            Err(error) => warn!("Ignoring a line about other apps: {error:#}"),
        }
    }
}

fn log_errors(mut errors: impl Read) {
    let mut text = Vec::new();
    let _ = errors.by_ref().take(ERRORS_LIMIT).read_to_end(&mut text);
    if !text.is_empty() {
        warn!(
            "From the program that reads what other apps play: {}",
            String::from_utf8_lossy(&text).trim_end()
        );
    }
    let _ = std::io::copy(&mut errors, &mut std::io::sink());
}

/// Keeps the covers that were read last, as one may be read before or after the app that names it.
#[derive(Default)]
pub(super) struct Artworks(VecDeque<(String, Vec<u8>)>);

impl Artworks {
    const KEPT: usize = 4;

    pub fn keep(&mut self, id: String, data: Vec<u8>) {
        self.0.retain(|(kept, _)| *kept != id);
        self.0.push_back((id, data));
        if self.0.len() > Self::KEPT {
            self.0.pop_front();
        }
    }

    pub fn get(&self, id: &str) -> Option<&[u8]> {
        self.0
            .iter()
            .find(|(kept, _)| kept == id)
            .map(|(_, data)| data.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_read_and_cut_to_size() -> Result<()> {
        let long = "字".repeat(4_000);
        let line = serde_json::json!({"apps": [{
            "pid": 7, "playing": true, "title": long, "duration": 1e300,
            "rate": -3.0, "elapsed": -5.0, "new": "ignored",
        }]});
        let Reading::Apps(apps) = parse(line.to_string().as_bytes())? else {
            bail!("no apps");
        };
        assert_eq!(apps.len(), 1);
        assert_eq!(
            apps[0].title.as_ref().map(|title| title.chars().count()),
            Some(TEXT_LIMIT)
        );
        assert_eq!(apps[0].duration, None);
        assert_eq!(apps[0].elapsed, None);
        assert_eq!(apps[0].rate, None);

        assert_eq!(
            parse(br#"{"artwork":{"id":"a","data":"AQI="}}"#)?,
            Reading::Artwork {
                id: "a".to_owned(),
                data: vec![1, 2]
            }
        );
        assert!(parse(b"{}").is_err());
        assert!(parse(b"nonsense").is_err());
        let large = "A".repeat(ARTWORK_LIMIT * 2);
        let line = format!(r#"{{"artwork":{{"id":"a","data":"{large}"}}}}"#);
        assert!(parse(line.as_bytes()).is_err());
        Ok(())
    }

    #[test]
    fn a_line_without_an_end_is_not_read_forever() {
        let (sender, _readings) = mpsc::channel(1);
        let endless = BufReader::new(std::io::repeat(b'a'));
        assert!(pass_on(endless, &sender).is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_program_ends_when_its_reader_is_dropped() -> Result<()> {
        let mut command = Command::new("/bin/sh");
        // `cat` ends once the input closes, as the library does.
        command.args([
            "-c",
            r#"echo "{\"apps\":[{\"pid\":$$,\"playing\":true}]}"; exec cat"#,
        ]);
        let mut reader = Reader::start(command)?;
        let Some(Reading::Apps(apps)) = reader.next().await else {
            bail!("nothing was read");
        };
        let pid = apps[0].pid;
        // SAFETY: signal 0 only looks for the process.
        let runs = || unsafe { libc::kill(pid, 0) } == 0;
        assert!(runs());
        drop(reader);
        for _ in 0..500 {
            if !runs() {
                return Ok(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        bail!("the program still runs")
    }
}
