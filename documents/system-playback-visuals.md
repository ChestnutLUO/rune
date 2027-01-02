# Visuals that follow other apps on macOS

Status: written, and **not yet run on a Mac**. The Rust and Dart code has automated tests with stand-ins for macOS, and the macOS code compiles against Apple's SDK. See [To check on a Mac](#to-check-on-a-mac). This builds on [Live visuals for Apple Music](apple-music-visualizer-design.md).

## What it does

"Visualize system playback" is one setting with a choice of whose sound the visuals follow:

- **All apps:** Rune, and another app that plays while Rune plays nothing.
- **Rune:** only what Rune plays. This is what the setting was before, and whoever had it on keeps it.

The visuals follow, in this order:

1. Rune, whenever it plays or is about to play the next track, even if another app plays too.
2. The app that the system reports as playing media. Of several, the one that started last. When it stops, the one that still plays.
3. Nothing.

An app counts only if it tells the system that it plays media, so the sound of a message in a chat app does not count. Once an app is followed, all of its sound is heard, including its calls and notifications. The setting, the permission text and the privacy policy say so.

On the cover wall, what the other app plays stands at the lower left in place of Rune's track, and Rune's track leaves the playback bar. The bar's buttons stay Rune's, and its spectrum follows the current sound. What the other app paused is dimmed for 10 s, then fades out.

## Parts

```
MediaRemote -> libRuneNowPlaying.dylib in /usr/bin/perl -> lines of JSON
  -> hub::system_playback (reader, choice) -> player: which app to capture
                                           -> UI: what it plays
process tap of that app -> gate -> PcmTap ring -> visualizer
                                -> RealTimeFFT -> playback bar spectrum
```

| Part | Where |
|---|---|
| What other apps play | `macos/NowPlayingReader/` |
| Running that, and which app to follow | `native/hub/src/system_playback/` |
| The capture, and that Rune comes first | `playback/src/hosted_capture/system.rs`, `PlayerInternal::sync_captures` |
| The setting | `lib/screens/settings_theme/widgets/system_visuals_setting.dart` |
| The track at the lower left | `lib/screens/cover_wall/widgets/system_playing_track.dart` |

### Reading what other apps play

Only MediaRemote, a private framework, tells this, and since macOS 15.4 only to Apple's own programs. Rune therefore has the system's Perl load a small library, as [mediaremote-adapter](https://github.com/ungive/mediaremote-adapter) does. Its signatures are used under its BSD 3-Clause licence, which ships with the app in `assets/licenses/`.

The system names one "now playing" app and keeps naming it after it paused, even while another one plays. The library therefore asks each app by itself, every 400 ms, and prints a line only when something changed.

- The program runs only while "All apps" is chosen. It ends when its standard input closes, which also happens when Rune crashes.
- If it ends by itself, it is started again after 1 s, then later each time, up to 60 s.
- Lines, texts, covers, numbers of apps, durations and playback rates are all limited. What cannot be meant is dropped.

**To remove it,** delete `macos/NowPlayingReader/` and its build phase in the Xcode project. Rune looks for the library when it starts, and without it offers no other apps. This is how the build for the Mac App Store works: the build phase skips it for a bundle id that ends in `.appstore`, as the store accepts no private frameworks.

### Capturing one app

The tap covers the process that told the system what it plays, its children, and helpers named after it, as browsers play sound in helpers. Several apps share WebKit's helper by name, so there only the one process counts.

The player has one ring for samples. Before a source of its own plays, it closes the gate of this capture, so no late sample gets in, and gives the ring back to that source.

### Staying on this device

Spectrum frames of another app are marked in the player and go to the UI of this device only. Devices that control this player get none of it, and no titles or covers either.

## To check on a Mac

1. The sandboxed, signed app may start `/usr/bin/perl`, and MediaRemote answers it. Check macOS 14, 15.4 or later, and 26 or later.
2. The library is built, signed and accepted by notarization, and is absent from the App Store build.
3. Safari, Chrome, Music, Spotify and a chat app: each is heard, and only it.
4. Two apps play and one pauses. Rune plays, skips and pauses beside them.
5. The program is gone after Rune quits, and after Rune is killed.
6. A paused local track of Rune goes on with moving visuals after another app was followed, also at another sample rate.
7. The permission question, and what the setting shows when it is denied.

## Open decisions

- Whether the private framework is acceptable in the builds outside the store.
- Whether the choice of a source is needed at all.
- The order above, and the 10 s that a paused track stays in view.
