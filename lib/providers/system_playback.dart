import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/foundation.dart' show ChangeNotifier;

import '../bindings/bindings.dart';
import 'status.dart';

/// What another app plays on this device, while the visuals follow it in place
/// of Rune's own track.
class SystemPlaybackProvider extends ChangeNotifier {
  SystemPlaybackProvider(this._status) {
    _take(SystemPlaybackVisualsChanged.latestRustSignal?.message);
    _takeArtwork(SystemPlaybackArtwork.latestRustSignal?.message);
    _status.addListener(_statusChanged);
    _ownPlays = _status.playbackStatus.state == PlaybackState.playing;
    _subscriptions = [
      SystemPlaybackVisualsChanged.rustSignalStream.listen((event) {
        _take(event.message);
        notifyListeners();
      }),
      SystemPlaybackArtwork.rustSignalStream.listen((event) {
        _takeArtwork(event.message);
        notifyListeners();
      }),
    ];
  }

  final PlaybackStatusProvider _status;
  late final List<StreamSubscription<void>> _subscriptions;

  SystemNowPlaying? _reported;
  final _since = Stopwatch();
  bool _ownPlays = false;
  String? _artworkId;
  Uint8List? _artwork;

  /// What is shown in place of Rune's own track, if anything is. Rune's track
  /// always comes first while it plays.
  SystemNowPlaying? get nowPlaying => _ownPlays ? null : _reported;

  /// Whether Rune plays itself.
  bool get ownPlays => _ownPlays;

  /// The cover of [nowPlaying], once it is there.
  Uint8List? get artwork {
    final id = nowPlaying?.artwork;
    return id != null && id == _artworkId ? _artwork : null;
  }

  /// Where the track is now, in seconds.
  double get position {
    final playing = _reported;
    if (playing == null) return 0;
    final moved =
        _since.elapsedMicroseconds /
        Duration.microsecondsPerSecond *
        playing.rate;
    final position = playing.position + moved;
    final duration = playing.duration;
    return duration == null ? position : position.clamp(0, duration);
  }

  void _take(SystemPlaybackVisualsChanged? message) {
    _reported = message?.nowPlaying;
    _since
      ..reset()
      ..start();
  }

  void _takeArtwork(SystemPlaybackArtwork? message) {
    if (message == null) return;
    _artworkId = message.id;
    _artwork = Uint8List.fromList(message.data);
  }

  void _statusChanged() {
    final plays = _status.playbackStatus.state == PlaybackState.playing;
    if (plays == _ownPlays) return;
    _ownPlays = plays;
    if (_reported != null) notifyListeners();
  }

  @override
  void dispose() {
    _status.removeListener(_statusChanged);
    for (final subscription in _subscriptions) {
      subscription.cancel();
    }
    super.dispose();
  }
}
