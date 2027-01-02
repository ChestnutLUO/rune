import 'dart:typed_data';

import 'package:fluent_ui/fluent_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:provider/provider.dart';
import 'package:rune/bindings/bindings.dart';
import 'package:rune/providers/status.dart';
import 'package:rune/providers/system_playback.dart';
import 'package:rune/screens/cover_wall/widgets/system_playing_track.dart';

const _song = SystemNowPlaying(
  app: 'Safari',
  title: 'A song',
  artist: 'Somebody',
  duration: 224,
  position: 65,
  rate: 0,
  playing: true,
);

SystemNowPlaying _with({
  bool playing = true,
  String? artwork,
  double? duration = 224,
}) => SystemNowPlaying(
  app: _song.app,
  title: _song.title,
  artist: _song.artist,
  duration: duration,
  position: _song.position,
  rate: 0,
  playing: playing,
  artwork: artwork,
);

void _report(SystemNowPlaying? playing) {
  assignRustSignal['SystemPlaybackVisualsChanged']!(
    SystemPlaybackVisualsChanged(
      available: true,
      state: SystemPlaybackState.following,
      nowPlaying: playing,
    ).bincodeSerialize(),
    Uint8List(0),
  );
}

void main() {
  late PlaybackStatusProvider status;

  Future<void> show(WidgetTester tester, {bool compact = false}) async {
    status = PlaybackStatusProvider();
    addTearDown(() {
      SystemPlaybackVisualsChanged.latestRustSignal = null;
      SystemPlaybackArtwork.latestRustSignal = null;
    });
    await tester.pumpWidget(
      MultiProvider(
        providers: [
          ChangeNotifierProvider<PlaybackStatusProvider>.value(value: status),
          ChangeNotifierProvider(
            lazy: false,
            create: (_) => SystemPlaybackProvider(status),
          ),
        ],
        child: FluentApp(
          home: SystemPlayingTrack(
            compact: compact,
            child: const Text("Rune's track"),
          ),
        ),
      ),
    );
  }

  double opacity(WidgetTester tester) => tester
      .widget<AnimatedOpacity>(
        find.byKey(const ValueKey('system-playing-track')),
      )
      .opacity;

  testWidgets('another app takes the place of the track of Rune', (
    tester,
  ) async {
    await show(tester);
    expect(find.text("Rune's track"), findsOne);
    _report(_song);
    await tester.pump();
    await tester.pump();
    expect(find.text("Rune's track"), findsNothing);
    for (final text in ['Safari', 'A song', 'Somebody', '01:05', '03:44']) {
      expect(find.text(text), findsOne);
    }
    expect(find.byType(Image), findsNothing);
    expect(opacity(tester), 1);
  });

  testWidgets('what paused is dimmed, and gone for readers as it fades out', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await show(tester);
    _report(_song);
    await tester.pump();
    await tester.pump();
    expect(find.semantics.byLabel(RegExp('A song')), findsOne);
    _report(_with(playing: false));
    await tester.pump();
    await tester.pump();
    expect(opacity(tester), 0.5);
    _report(null);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('A song'), findsOne);
    expect(find.semantics.byLabel(RegExp('A song')), findsNothing);
    await tester.pumpAndSettle();
    expect(find.text('A song'), findsNothing);
    expect(find.text("Rune's track"), findsOne);
    semantics.dispose();
  });

  testWidgets('the track of Rune is back at once when Rune plays', (
    tester,
  ) async {
    await show(tester);
    _report(_song);
    await tester.pump();
    await tester.pump();
    status.playbackStatus.state = PlaybackState.playing;
    // ignore: invalid_use_of_protected_member, invalid_use_of_visible_for_testing_member
    status.notifyListeners();
    await tester.pump();
    expect(find.text("Rune's track"), findsOne);
    expect(find.text('A song'), findsNothing);
  });

  testWidgets('a broadcast shows its time alone', (tester) async {
    await show(tester, compact: true);
    _report(_with(duration: null));
    await tester.pump();
    await tester.pump();
    expect(find.text('01:05'), findsOne);
    expect(find.text('03:44'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the cover shows once it is there, but not that of another track', (
    tester,
  ) async {
    await show(tester);
    assignRustSignal['SystemPlaybackArtwork']!(
      SystemPlaybackArtwork(id: 'a', data: _pixel).bincodeSerialize(),
      Uint8List(0),
    );
    _report(_with(artwork: 'b'));
    await tester.pump();
    await tester.pump();
    expect(find.byType(Image), findsNothing);
    _report(_with(artwork: 'a'));
    await tester.pump();
    await tester.pump();
    expect(find.byType(Image), findsOne);
  });
}

/// A PNG of one pixel.
final _pixel = Uint8List.fromList(const [
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, //
  0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, //
  0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0d, 0x49, 0x44, 0x41, 0x54, //
  0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0, 5, 0, 1, 0xff, //
  0x56, 0xc7, 0x2f, 0x0d, 0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, //
  0x42, 0x60, 0x82,
]);
