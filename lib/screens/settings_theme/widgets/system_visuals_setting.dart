import 'dart:async';

import 'package:fluent_ui/fluent_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import '../../../bindings/bindings.dart';
import '../../../constants/configurations.dart';
import '../../../constants/settings_manager.dart';
import '../../../l10n/app_localizations.dart';
import '../../../utils/api/set_system_visuals.dart';
import '../../../utils/dialogs/information/error.dart';
import '../../../utils/l10n.dart';
import '../../../widgets/settings/settings_action_block.dart';
import '../../../widgets/settings/settings_box_combo_box.dart';
import '../../../widgets/settings/settings_box_toggle.dart';

/// Where the user allows an app to record the sound of other apps.
final _systemAudioPermissionPage = Uri.parse(
  'x-apple.systempreferences:com.apple.preference.security?Privacy_AudioCapture',
);

/// Lets the visuals follow what plays on this device, and says what stands in
/// the way. Left out where it has no use: on a system that cannot capture
/// sound, or where there is neither another app to follow nor an Apple Music
/// that can play.
class SystemVisualsSetting extends StatefulWidget {
  const SystemVisualsSetting({
    super.key,
    this.apply = setSystemVisuals,
  });

  /// Tells Rust what the user chose.
  final void Function(bool enabled, VisualsSource source) apply;

  @override
  State<SystemVisualsSetting> createState() => _SystemVisualsSettingState();
}

class _SystemVisualsSettingState extends State<SystemVisualsSetting> {
  bool _enabled = false;
  VisualsSource _source = VisualsSource.system;

  /// Counts what the user chose, also on earlier visits to the page, as only
  /// the latest choice matters.
  static int _choices = 0;
  AppleMusicVisualsChanged? _rune =
      AppleMusicVisualsChanged.latestRustSignal?.message;
  SystemPlaybackVisualsChanged? _system =
      SystemPlaybackVisualsChanged.latestRustSignal?.message;
  late final List<StreamSubscription<void>> _reports;

  @override
  void initState() {
    super.initState();
    _reports = [
      AppleMusicVisualsChanged.rustSignalStream.listen(
        (event) => setState(() => _rune = event.message),
      ),
      SystemPlaybackVisualsChanged.rustSignalStream.listen((event) {
        final (before, now) = (_system, event.message);
        _system = now;
        // It comes with each track of another app, which changes nothing here.
        if (before?.available != now.available || before?.state != now.state) {
          setState(() {});
        }
      }),
    ];
    _load();
  }

  @override
  void dispose() {
    for (final reports in _reports) {
      reports.cancel();
    }
    super.dispose();
  }

  Future<void> _load() async {
    final choices = _choices;
    final saved = await readSystemVisuals();
    if (!mounted || choices != _choices) return;
    setState(() {
      _enabled = saved.enabled;
      _source = saved.source;
    });
  }

  Future<void> _update(bool enabled, VisualsSource source) async {
    final choice = ++_choices;
    // The user may leave this page before the disk answers.
    final navigator = Navigator.of(context, rootNavigator: true);
    setState(() {
      _enabled = enabled;
      _source = source;
    });
    // Turned off means that nothing listens, also when the disk is full. Each
    // choice reaches Rust, as turning it off and on is how the user tries again.
    widget.apply(enabled, source);
    try {
      // The source first: without it, a setting that is on is about Rune alone.
      await $settingsManager.setValue(kVisualsSourceKey, source.saved);
      await $settingsManager.setValue(kAppleMusicVisualsKey, enabled);
    } on Object catch (error) {
      if (choice != _choices || !navigator.mounted) return;
      final s = S.of(navigator.context);
      await showErrorDialog(
        context: navigator.context,
        title: s.systemVisuals,
        errorMessage: s.appleMusicVisualsNotSaved,
        technicalDetails: '$error',
      );
    }
  }

  /// What is in the way, if anything is.
  String? _problem(
    AppLocalizations s,
    AppleMusicVisualsState rune,
    SystemPlaybackState system,
  ) => switch ((rune, system)) {
    (_, SystemPlaybackState.failed) => s.systemVisualsFailed,
    (AppleMusicVisualsState.playsElsewhere, _) =>
      s.appleMusicVisualsPlaysElsewhere,
    (AppleMusicVisualsState.anotherAppPlays, _) =>
      s.appleMusicVisualsAnotherAppPlays,
    (AppleMusicVisualsState.failed, _) => s.appleMusicVisualsFailed,
    _ => null,
  };

  @override
  Widget build(BuildContext context) {
    final followsApps = _system?.available ?? false;
    final hasUse = followsApps || (_rune?.available ?? false);
    final reported = _rune != null || _system != null;
    if (!reported || !(hasUse || _enabled)) return const SizedBox.shrink();

    final s = S.of(context);
    final source = followsApps ? _source : VisualsSource.rune;
    final rune = _enabled
        ? _rune?.state ?? AppleMusicVisualsState.off
        : AppleMusicVisualsState.off;
    final system = _enabled && source == VisualsSource.system
        ? _system?.state ?? SystemPlaybackState.off
        : SystemPlaybackState.off;
    // Sound that came from one of them shows that the user allowed it.
    final silent = switch ((rune, system)) {
      (AppleMusicVisualsState.following, _) => false,
      (_, SystemPlaybackState.following) => false,
      (AppleMusicVisualsState.noSound, _) => true,
      (_, SystemPlaybackState.noSound) => true,
      _ => false,
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        SettingsBoxToggle(
          title: s.systemVisuals,
          subtitle: _problem(s, rune, system) ?? s.systemVisualsSubtitle,
          value: _enabled,
          onChanged: (enabled) => _update(enabled, _source),
        ),
        // Without other apps to follow there is nothing to choose.
        if (_enabled && followsApps)
          SettingsBoxComboBox<VisualsSource>(
            title: s.systemVisualsSource,
            subtitle: switch (source) {
              VisualsSource.system => s.systemVisualsAllAppsSubtitle,
              VisualsSource.rune => s.systemVisualsRuneSubtitle,
            },
            value: source,
            items: [
              SettingsBoxComboBoxItem(
                value: VisualsSource.system,
                title: s.systemVisualsAllApps,
              ),
              const SettingsBoxComboBoxItem(
                value: VisualsSource.rune,
                title: 'Rune',
              ),
            ],
            onChanged: (source) {
              if (source != null) _update(true, source);
            },
          ),
        if (silent) ...[
          const SizedBox(height: 28),
          SettingsActionBlock(
            title: s.appleMusicVisualsNoSound,
            subtitle: s.appleMusicVisualsNoSoundSubtitle,
            buttonLabel: s.openSystemSettings,
            onPressed: () => launchUrl(_systemAudioPermissionPage),
          ),
        ],
      ],
    );
  }
}
