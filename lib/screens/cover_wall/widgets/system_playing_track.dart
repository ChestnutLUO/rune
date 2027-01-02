import 'dart:async';
import 'dart:typed_data';

import 'package:fluent_ui/fluent_ui.dart';
import 'package:provider/provider.dart';

import '../../../bindings/bindings.dart';
import '../../../providers/system_playback.dart';
import '../../../utils/ax_shadow.dart';
import '../../../utils/format_time.dart';
import '../../../widgets/playback_controller/constants/playback_controller_height.dart';

/// Shows what another app plays while the visuals follow it, and Rune's own
/// track, [child], otherwise.
///
/// What the app paused is dimmed, and fades out once Rust no longer names it.
/// Rune's track takes its place only then, as both stand in the same corner,
/// but at once when Rune plays.
class SystemPlayingTrack extends StatefulWidget {
  const SystemPlayingTrack({
    super.key,
    required this.compact,
    required this.child,
  });

  /// Whether the window is narrow, where Rune's own track is centered.
  final bool compact;
  final Widget child;

  @override
  State<SystemPlayingTrack> createState() => _SystemPlayingTrackState();
}

class _SystemPlayingTrackState extends State<SystemPlayingTrack> {
  /// What is on screen, also while it fades out.
  SystemNowPlaying? _shown;
  Uint8List? _artwork;

  @override
  Widget build(BuildContext context) {
    final (playing, artwork, ownPlays) = context
        .select<
          SystemPlaybackProvider?,
          (SystemNowPlaying?, Uint8List?, bool)
        >((p) => (p?.nowPlaying, p?.artwork, p?.ownPlays ?? false));
    if (playing != null) {
      _shown = playing;
      _artwork = artwork;
    } else if (ownPlays) {
      _shown = null;
    }
    final shown = _shown;
    if (shown == null) return widget.child;

    final present = playing != null;
    return IgnorePointer(
      child: AnimatedOpacity(
        key: const ValueKey('system-playing-track'),
        opacity: !present
            ? 0
            : shown.playing
            ? 1
            : 0.5,
        duration: const Duration(milliseconds: 500),
        onEnd: () {
          if (!present && mounted) setState(() => _shown = null);
        },
        // What fades out is gone for those who do not see it.
        child: ExcludeSemantics(
          excluding: !present,
          child: _Track(
            playing: shown,
            artwork: _artwork,
            compact: widget.compact,
          ),
        ),
      ),
    );
  }
}

class _Track extends StatelessWidget {
  const _Track({
    required this.playing,
    required this.artwork,
    required this.compact,
  });

  final SystemNowPlaying playing;
  final Uint8List? artwork;
  final bool compact;

  /// A compact window lower than this has no room for the cover.
  static const double _roomForCover = 480;

  @override
  Widget build(BuildContext context) {
    final theme = FluentTheme.of(context);
    final shadowColor = theme.brightness.isDark
        ? Colors.black
        : theme.accentColor.lightest;
    final shadows = <Shadow>[
      Shadow(color: shadowColor, blurRadius: 12),
      Shadow(color: shadowColor, blurRadius: 24),
    ];
    final typography = theme.typography;
    final artwork = this.artwork;

    Widget line(String text, TextStyle? style) => Text(
      text,
      style: style?.apply(shadows: shadows),
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
    );

    final cover = artwork == null
        ? null
        : Container(
            decoration: BoxDecoration(
              border: Border.all(color: Colors.white, width: 4),
              boxShadow: axShadow(9),
            ),
            child: Image.memory(
              artwork,
              width: 120,
              height: 120,
              cacheWidth: (120 * MediaQuery.devicePixelRatioOf(context))
                  .round(),
              fit: BoxFit.cover,
              gaplessPlayback: true,
              excludeFromSemantics: true,
              errorBuilder: (_, _, _) => const SizedBox.square(dimension: 120),
            ),
          );

    // Some apps tell no title. Their name stands in for it then.
    final title = playing.title.isEmpty ? playing.app : playing.title;
    final text = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: compact
          ? CrossAxisAlignment.center
          : CrossAxisAlignment.start,
      children: [
        if (playing.app.isNotEmpty && title != playing.app)
          line(playing.app, typography.bodyLarge),
        line(title, typography.subtitle),
        if (playing.artist.isNotEmpty) ...[
          const SizedBox(height: 12),
          line(playing.artist, typography.body),
        ],
        const SizedBox(height: 8),
        SystemPlayingTrackProgress(playing: playing, shadows: shadows),
      ],
    );

    if (compact) {
      return LayoutBuilder(
        builder: (context, constraints) => Container(
          padding: const EdgeInsets.fromLTRB(
            24,
            12,
            24,
            playbackControllerHeight + 12,
          ),
          alignment: Alignment.center,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              if (cover != null && constraints.maxHeight >= _roomForCover) ...[
                cover,
                const SizedBox(height: 24),
              ],
              Flexible(child: SingleChildScrollView(child: text)),
            ],
          ),
        ),
      );
    }
    return Container(
      padding: const EdgeInsets.fromLTRB(
        48,
        48,
        48,
        playbackControllerHeight + 48,
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          if (cover != null) ...[cover, const SizedBox(width: 24)],
          Expanded(child: text),
        ],
      ),
    );
  }
}

/// The time of another app's track, a thin line that nobody can drag, and how
/// long the track is. A broadcast, which has no end, shows its time alone, and
/// nothing shows where the app tells neither.
class SystemPlayingTrackProgress extends StatefulWidget {
  const SystemPlayingTrackProgress({
    super.key,
    required this.playing,
    required this.shadows,
  });

  final SystemNowPlaying playing;
  final List<Shadow> shadows;

  @override
  State<SystemPlayingTrackProgress> createState() =>
      _SystemPlayingTrackProgressState();
}

class _SystemPlayingTrackProgressState
    extends State<SystemPlayingTrackProgress> {
  static const double _width = 145;
  static const double _thickness = 3;

  Timer? _timer;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _schedule();
  }

  @override
  void didUpdateWidget(SystemPlayingTrackProgress oldWidget) {
    super.didUpdateWidget(oldWidget);
    _schedule();
  }

  /// Moves the line only while the track moves and somebody can see it.
  void _schedule() {
    final moves =
        widget.playing.rate > 0 && TickerMode.valuesOf(context).enabled;
    if (!moves) {
      _timer?.cancel();
      _timer = null;
    } else {
      _timer ??= Timer.periodic(
        const Duration(milliseconds: 250),
        (_) => setState(() {}),
      );
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final position = context.read<SystemPlaybackProvider>().position;
    final duration = widget.playing.duration;
    if (duration == null && position <= 0) return const SizedBox.shrink();

    final style = FluentTheme.of(
      context,
    ).typography.caption?.apply(shadows: widget.shadows);
    final time = Text(formatTime(position), style: style);
    if (duration == null) return time;
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        time,
        const SizedBox(width: 8),
        ClipRRect(
          borderRadius: BorderRadius.circular(_thickness / 2),
          child: SizedBox(
            width: _width,
            height: _thickness,
            child: ColoredBox(
              color: Colors.white.withValues(alpha: 0.35),
              child: FractionallySizedBox(
                alignment: AlignmentDirectional.centerStart,
                widthFactor: (position / duration).clamp(0.0, 1.0),
                child: const ColoredBox(color: Colors.white),
              ),
            ),
          ),
        ),
        const SizedBox(width: 8),
        Text(formatTime(duration), style: style),
      ],
    );
  }
}
