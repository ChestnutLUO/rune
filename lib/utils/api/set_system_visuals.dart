import '../../bindings/bindings.dart';
import '../../constants/configurations.dart';

import '../settings_manager.dart';

/// Whose sound the visuals follow.
enum VisualsSource {
  /// Rune's, and another app's while Rune plays nothing.
  system(kVisualsSourceSystem),

  /// Rune's alone.
  rune(kVisualsSourceRune);

  const VisualsSource(this.saved);

  /// How the settings name it.
  final String saved;
}

/// The setting as it was saved.
typedef SavedSystemVisuals = ({bool enabled, VisualsSource source});

/// Reads whether the visuals follow what plays, and whose sound. Who turned it
/// on when it was about Rune alone keeps that until they choose another source.
Future<SavedSystemVisuals> readSystemVisuals() async {
  final settings = SettingsManager();
  final enabled =
      await settings.getValue<bool>(kAppleMusicVisualsKey) ?? false;
  final saved = await settings.getValue<String>(kVisualsSourceKey);
  final source = VisualsSource.values.where((source) => source.saved == saved);
  return (
    enabled: enabled,
    source:
        source.firstOrNull ??
        (enabled ? VisualsSource.rune : VisualsSource.system),
  );
}

void _sendRune(SetAppleMusicVisuals message) => message.sendSignalToRust();
void _sendSystem(SetSystemPlaybackVisuals message) =>
    message.sendSignalToRust();

/// Tells Rust that the user chose whether the visuals follow what plays here,
/// and whose sound. Turned on, macOS asks for its permission now.
void setSystemVisuals(
  bool enabled,
  VisualsSource source, {
  bool askPermission = true,
  void Function(SetAppleMusicVisuals message) sendRune = _sendRune,
  void Function(SetSystemPlaybackVisuals message) sendSystem = _sendSystem,
}) {
  // The sound of other apps goes first when it is turned off.
  sendSystem(
    SetSystemPlaybackVisuals(
      enabled: enabled && source == VisualsSource.system,
    ),
  );
  sendRune(
    SetAppleMusicVisuals(
      enabled: enabled,
      askPermission: enabled && askPermission,
    ),
  );
}

/// Tells Rust what was saved in the settings, without a question to the user.
Future<void> applySavedSystemVisuals({
  void Function(SetAppleMusicVisuals message) sendRune = _sendRune,
  void Function(SetSystemPlaybackVisuals message) sendSystem = _sendSystem,
}) async {
  final saved = await readSystemVisuals();
  setSystemVisuals(
    saved.enabled,
    saved.source,
    askPermission: false,
    sendRune: sendRune,
    sendSystem: sendSystem,
  );
}
