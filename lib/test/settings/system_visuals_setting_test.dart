import 'dart:typed_data';

import 'package:fluent_ui/fluent_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:provider/provider.dart';
import 'package:rinf/rinf.dart';
import 'package:rune/bindings/bindings.dart';
import 'package:rune/constants/configurations.dart';
import 'package:rune/l10n/app_localizations.dart';
import 'package:rune/providers/responsive_providers.dart';
import 'package:rune/screens/settings_theme/widgets/system_visuals_setting.dart';
import 'package:rune/utils/api/set_system_visuals.dart';
import 'package:rune/utils/settings_manager.dart';
import 'package:rune/widgets/settings/settings_action_block.dart';
import 'package:rune/widgets/settings/settings_box_toggle.dart';

typedef _Apply = void Function(bool enabled, VisualsSource source);

Widget _app(_Apply apply) {
  final sizes = ScreenSizeProvider.withWriter(null, (_) async {});
  return MultiProvider(
    providers: [
      ChangeNotifierProvider<ScreenSizeProvider>.value(value: sizes),
      ChangeNotifierProvider<ResponsiveProvider>(
        create: (_) => ResponsiveProvider(sizes, () async => null),
      ),
    ],
    child: FluentApp(
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: ScaffoldPage(content: SystemVisualsSetting(apply: apply)),
    ),
  );
}

/// The settings answer outside the test's own clock, one call after another.
Future<void> _settle(WidgetTester tester) async {
  for (var call = 0; call < 3; call++) {
    await tester.runAsync(() => Future<void>.delayed(Duration.zero));
    await tester.pump();
  }
}

Future<void> _show(
  WidgetTester tester, {
  required bool enabled,
  bool available = true,
  AppleMusicVisualsState? state,
  SystemPlaybackState? system,
  String? source,
  _Apply? apply,
}) async {
  await tester.runAsync(() async {
    await SettingsManager().setValue(kAppleMusicVisualsKey, enabled);
    await SettingsManager().setValue(kVisualsSourceKey, source);
  });
  if (system != null) {
    SystemPlaybackVisualsChanged.latestRustSignal = RustSignalPack(
      SystemPlaybackVisualsChanged(available: true, state: system),
      Uint8List(0),
    );
    addTearDown(() => SystemPlaybackVisualsChanged.latestRustSignal = null);
  }
  if (state != null) {
    AppleMusicVisualsChanged.latestRustSignal = RustSignalPack(
      AppleMusicVisualsChanged(available: available, state: state),
      Uint8List(0),
    );
    addTearDown(() => AppleMusicVisualsChanged.latestRustSignal = null);
  }
  await tester.pumpWidget(_app(apply ?? (_, _) {}));
  await _settle(tester);
  // Lets the screen size provider save the window size it read.
  await tester.pump(const Duration(seconds: 2));
}

void main() {
  setUpAll(() async {
    SettingsManager.useInMemoryForTesting();
    await SettingsManager().getValue<bool>(kAppleMusicVisualsKey);
  });

  final toggle = find.byType(SettingsBoxToggle);
  String subtitle(WidgetTester tester) =>
      tester.widget<SettingsBoxToggle>(toggle).subtitle;

  testWidgets('the setting is left out until it has a use', (tester) async {
    await _show(tester, enabled: false);
    expect(toggle, findsNothing);
    await tester.pumpWidget(const SizedBox());
    await _show(
      tester,
      enabled: false,
      available: false,
      state: AppleMusicVisualsState.off,
    );
    expect(toggle, findsNothing);
  });

  testWidgets('it is off at first and says that no audio is saved', (
    tester,
  ) async {
    await _show(tester, enabled: false, state: AppleMusicVisualsState.off);
    expect(tester.widget<SettingsBoxToggle>(toggle).value, isFalse);
    expect(subtitle(tester), contains("Rune doesn't save the audio"));
  });

  testWidgets('it can be turned off while Apple Music cannot play', (
    tester,
  ) async {
    await _show(
      tester,
      enabled: true,
      available: false,
      state: AppleMusicVisualsState.waiting,
    );
    expect(tester.widget<SettingsBoxToggle>(toggle).value, isTrue);
  });

  testWidgets('turning it on reaches Rust and is saved', (tester) async {
    final applied = <bool>[];
    await _show(
      tester,
      enabled: false,
      state: AppleMusicVisualsState.off,
      apply: (enabled, _) => applied.add(enabled),
    );
    tester.widget<SettingsBoxToggle>(toggle).onChanged!(true);
    await _settle(tester);
    expect(tester.widget<SettingsBoxToggle>(toggle).value, isTrue);
    expect(applied, [true]);
    final saved = await tester.runAsync(
      () => SettingsManager().getValue<bool>(kAppleMusicVisualsKey),
    );
    expect(saved, isTrue);
  });

  testWidgets('off and on again at once reach Rust as two choices', (
    tester,
  ) async {
    final applied = <bool>[];
    await _show(
      tester,
      enabled: true,
      state: AppleMusicVisualsState.noSound,
      apply: (enabled, _) => applied.add(enabled),
    );
    final onChanged = tester.widget<SettingsBoxToggle>(toggle).onChanged!;
    onChanged(false);
    onChanged(true);
    await _settle(tester);
    expect(applied, [false, true]);
    expect(tester.widget<SettingsBoxToggle>(toggle).value, isTrue);
  });

  testWidgets('it follows what Rust reports', (tester) async {
    await _show(tester, enabled: true, state: AppleMusicVisualsState.waiting);
    assignRustSignal['AppleMusicVisualsChanged']!(
      const AppleMusicVisualsChanged(
        available: true,
        state: AppleMusicVisualsState.failed,
      ).bincodeSerialize(),
      Uint8List(0),
    );
    await _settle(tester);
    expect(subtitle(tester), contains('log'));
  });

  testWidgets('silence leads to the permission', (tester) async {
    await _show(tester, enabled: true, state: AppleMusicVisualsState.noSound);
    expect(find.text('Open System Settings'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  for (final (state, text) in [
    (AppleMusicVisualsState.playsElsewhere, 'another device'),
    (AppleMusicVisualsState.anotherAppPlays, 'Another app'),
    (AppleMusicVisualsState.failed, 'log'),
  ]) {
    testWidgets('$state is explained while the setting is on', (tester) async {
      await _show(tester, enabled: true, state: state);
      expect(subtitle(tester), contains(text));
      expect(find.byType(SettingsActionBlock), findsNothing);
      await tester.pumpWidget(const SizedBox());
      await _show(tester, enabled: false, state: state);
      expect(subtitle(tester), isNot(contains(text)));
    });
  }

  final picker = find.byType(ComboBox<VisualsSource>);

  testWidgets('without other apps to follow there is nothing to choose', (
    tester,
  ) async {
    await _show(tester, enabled: true, state: AppleMusicVisualsState.waiting);
    expect(picker, findsNothing);
  });

  testWidgets('it follows all apps, or Rune alone, as the user chooses', (
    tester,
  ) async {
    final applied = <(bool, VisualsSource)>[];
    await _show(
      tester,
      enabled: false,
      system: SystemPlaybackState.off,
      apply: (enabled, source) => applied.add((enabled, source)),
    );
    expect(picker, findsNothing);
    tester.widget<SettingsBoxToggle>(toggle).onChanged!(true);
    await _settle(tester);
    expect(find.textContaining('calls and notification sounds'), findsOne);
    tester.widget<ComboBox<VisualsSource>>(picker).onChanged!(
      VisualsSource.rune,
    );
    await _settle(tester);
    expect(find.text('Visuals only follow the music that Rune plays.'), findsOne);
    expect(applied, [
      (true, VisualsSource.system),
      (true, VisualsSource.rune),
    ]);
    final saved = await tester.runAsync(readSystemVisuals);
    expect(saved, (enabled: true, source: VisualsSource.rune));
  });

  testWidgets('silence of another app leads to the permission too', (
    tester,
  ) async {
    await _show(tester, enabled: true, system: SystemPlaybackState.noSound);
    // It was turned on when it was about Rune alone.
    expect(find.byType(SettingsActionBlock), findsNothing);
    await tester.pumpWidget(const SizedBox());
    await _show(
      tester,
      enabled: true,
      system: SystemPlaybackState.noSound,
      source: kVisualsSourceSystem,
    );
    expect(find.byType(SettingsActionBlock), findsOne);
    expect(tester.takeException(), isNull);
  });

  test(
    'macOS asks for the permission only when the user turns it on',
    () async {
      final sent = <Object>[];
      void sendRune(SetAppleMusicVisuals message) =>
          sent.add((message.enabled, message.askPermission));
      void sendSystem(SetSystemPlaybackVisuals message) =>
          sent.add(message.enabled);
      void choose(bool enabled, VisualsSource source) => setSystemVisuals(
        enabled,
        source,
        sendRune: sendRune,
        sendSystem: sendSystem,
      );
      choose(true, VisualsSource.system);
      choose(true, VisualsSource.rune);
      choose(false, VisualsSource.system);
      expect(sent, [true, (true, true), false, (true, true), false, (false, false)]);

      for (final (enabled, source, expected) in [
        (true, kVisualsSourceSystem, [true, (true, false)]),
        (true, kVisualsSourceRune, [false, (true, false)]),
        (true, null, [false, (true, false)]),
        (false, kVisualsSourceSystem, [false, (false, false)]),
      ]) {
        sent.clear();
        await SettingsManager().setValue(kAppleMusicVisualsKey, enabled);
        await SettingsManager().setValue(kVisualsSourceKey, source);
        await applySavedSystemVisuals(
          sendRune: sendRune,
          sendSystem: sendSystem,
        );
        expect(sent, expected);
      }
    },
  );
}
