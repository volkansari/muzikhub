import 'package:flutter/material.dart';
import 'package:provider/provider.dart';

import '../core/models.dart';
import '../state/app_state.dart';
import '../widgets/dialogs.dart';

class NowPlayingScreen extends StatefulWidget {
  const NowPlayingScreen({super.key});

  @override
  State<NowPlayingScreen> createState() => _NowPlayingScreenState();
}

class _NowPlayingScreenState extends State<NowPlayingScreen> {
  double? _dragSeek;
  double? _dragVolume;

  @override
  Widget build(BuildContext context) {
    final state = context.watch<AppState>();
    final st = state.status;
    final song = state.currentSong;
    final scheme = Theme.of(context).colorScheme;
    final duration = st?.duration ?? 0;
    final elapsed = (_dragSeek ?? st?.elapsed ?? 0).clamp(0.0, duration > 0 ? duration : 0.0);
    final volume = st?.volume ?? -1;

    return Scaffold(
      appBar: AppBar(
        title: const Text('Şimdi çalıyor'),
        actions: [
          if (song != null)
            IconButton(
              tooltip: 'Çalma listesine ekle',
              icon: const Icon(Icons.playlist_add),
              onPressed: () => addToPlaylist(context, state, song.uri),
            ),
        ],
      ),
      body: SafeArea(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(
            children: [
              Expanded(
                child: Center(
                  child: AspectRatio(
                    aspectRatio: 1,
                    child: Container(
                      decoration: BoxDecoration(
                        color: scheme.primaryContainer,
                        borderRadius: BorderRadius.circular(24),
                      ),
                      child: Icon(Icons.music_note,
                          size: 120, color: scheme.onPrimaryContainer),
                    ),
                  ),
                ),
              ),
              const SizedBox(height: 24),
              Text(song?.displayTitle ?? 'Çalan şarkı yok',
                  textAlign: TextAlign.center,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.headlineSmall),
              const SizedBox(height: 4),
              Text(song?.subtitle ?? '',
                  textAlign: TextAlign.center,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis),
              if (song != null)
                Text(song.parentDir.isEmpty ? '/' : song.parentDir,
                    textAlign: TextAlign.center,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.bodySmall),
              if (st?.error != null)
                Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: Text(st!.error!,
                      style: TextStyle(color: scheme.error),
                      textAlign: TextAlign.center),
                ),
              const SizedBox(height: 16),
              Slider(
                value: duration > 0 ? elapsed : 0,
                max: duration > 0 ? duration : 1,
                onChanged: duration > 0
                    ? (v) => setState(() => _dragSeek = v)
                    : null,
                onChangeEnd: (v) async {
                  await state.run((c) => c.seekCur(v));
                  if (mounted) setState(() => _dragSeek = null);
                },
              ),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 24),
                child: Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    Text(formatDuration(elapsed)),
                    Text(formatDuration(duration)),
                  ],
                ),
              ),
              const SizedBox(height: 8),
              Row(
                mainAxisAlignment: MainAxisAlignment.spaceEvenly,
                children: [
                  IconButton(
                    tooltip: 'Karışık',
                    isSelected: st?.random ?? false,
                    icon: const Icon(Icons.shuffle),
                    onPressed: () =>
                        state.run((c) => c.setRandom(!(st?.random ?? false))),
                  ),
                  IconButton(
                    iconSize: 40,
                    icon: const Icon(Icons.skip_previous),
                    onPressed: () => state.run((c) => c.previous()),
                  ),
                  IconButton.filled(
                    iconSize: 48,
                    icon: Icon(st?.state == PlayerState.play
                        ? Icons.pause
                        : Icons.play_arrow),
                    onPressed: state.togglePlay,
                  ),
                  IconButton(
                    iconSize: 40,
                    icon: const Icon(Icons.skip_next),
                    onPressed: () => state.run((c) => c.next()),
                  ),
                  IconButton(
                    tooltip: 'Tekrar',
                    isSelected: (st?.repeat ?? false),
                    icon: Icon(st?.single == true
                        ? Icons.repeat_one
                        : Icons.repeat),
                    onPressed: () => state.run((c) async {
                      // kapalı -> tümünü tekrarla -> tek şarkıyı tekrarla -> kapalı
                      final repeat = st?.repeat ?? false;
                      final single = st?.single ?? false;
                      if (!repeat) {
                        await c.setRepeat(true);
                        await c.setSingle(false);
                      } else if (!single) {
                        await c.setSingle(true);
                      } else {
                        await c.setRepeat(false);
                        await c.setSingle(false);
                      }
                    }),
                  ),
                ],
              ),
              IconButton(
                tooltip: 'Durdur',
                icon: const Icon(Icons.stop),
                onPressed: () => state.run((c) => c.stop()),
              ),
              if (volume >= 0)
                Row(
                  children: [
                    const Icon(Icons.volume_down),
                    Expanded(
                      child: Slider(
                        value: (_dragVolume ?? volume.toDouble()).clamp(0, 100),
                        max: 100,
                        divisions: 100,
                        label: '${(_dragVolume ?? volume).round()}',
                        onChanged: (v) => setState(() => _dragVolume = v),
                        onChangeEnd: (v) async {
                          await state.run((c) => c.setVolume(v.round()));
                          if (mounted) setState(() => _dragVolume = null);
                        },
                      ),
                    ),
                    const Icon(Icons.volume_up),
                  ],
                ),
            ],
          ),
        ),
      ),
    );
  }
}
