import 'package:flutter/material.dart';
import 'package:provider/provider.dart';

import '../core/models.dart';
import '../core/mpd_client.dart';
import '../state/app_state.dart';
import '../widgets/dialogs.dart';
import '../widgets/mini_player.dart';

/// Sunucuda kayıtlı çalma listeleri.
class PlaylistsPage extends StatefulWidget {
  const PlaylistsPage({super.key});

  @override
  State<PlaylistsPage> createState() => _PlaylistsPageState();
}

class _PlaylistsPageState extends State<PlaylistsPage> {
  List<String>? _lists;
  int _seenRevision = -1;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final rev = context.watch<AppState>().playlistsRevision;
    if (rev != _seenRevision) {
      _seenRevision = rev;
      _load();
    }
  }

  Future<void> _load() async {
    final l = await context
        .read<AppState>()
        .run((c) => c.listPlaylists(), refresh: false);
    if (mounted && l != null) setState(() => _lists = l);
  }

  Future<void> _create() async {
    final state = context.read<AppState>();
    final name = await askText(context,
        title: 'Yeni çalma listesi', label: 'Liste adı', ok: 'Oluştur');
    if (name == null || !mounted) return;
    // MPD protokolünde "boş liste oluştur" komutu yok: kuyruk bu adla
    // kaydedilip hemen boşaltılır (kuyruğun kendisi değişmez).
    final c = state.client;
    if (c == null) return;
    try {
      await c.save(name);
      await c.playlistClear(name);
      state.showMessage(
          '"$name" oluşturuldu. Dosyalar sekmesinden şarkı ekleyebilirsiniz.');
    } on MpdAckException catch (e) {
      state.showMessage(e.code == MpdAckException.exist
          ? 'Bu adla bir liste zaten var'
          : '$e');
    } catch (e) {
      state.showMessage('$e');
    }
    _load();
  }

  void _menu(String name) {
    final state = context.read<AppState>();
    showModalBottomSheet(
      context: context,
      showDragHandle: true,
      builder: (ctx) {
        void act(Future<void> Function() f) {
          Navigator.pop(ctx);
          f();
        }

        return SafeArea(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              ListTile(
                  title: Text(name,
                      style: const TextStyle(fontWeight: FontWeight.bold))),
              ListTile(
                leading: const Icon(Icons.play_arrow),
                title: const Text('Çal (kuyruğu değiştir)'),
                onTap: () => act(() => state.run((c) async {
                      await c.clear();
                      await c.load(name);
                      await c.play(0);
                    })),
              ),
              ListTile(
                leading: const Icon(Icons.add_to_queue),
                title: const Text('Kuyruğa ekle'),
                onTap: () => act(() => state.run((c) => c.load(name),
                    success: 'Kuyruğa eklendi')),
              ),
              ListTile(
                leading: const Icon(Icons.edit),
                title: const Text('Yeniden adlandır'),
                onTap: () => act(() async {
                  final n = await askText(context,
                      title: 'Yeniden adlandır', initial: name, ok: 'Kaydet');
                  if (n == null || n == name) return;
                  await state.run((c) => c.renamePlaylist(name, n),
                      refresh: false);
                  _load();
                }),
              ),
              ListTile(
                leading: const Icon(Icons.delete_outline),
                title: const Text('Sil'),
                onTap: () => act(() async {
                  if (!await confirm(
                      context, 'Listeyi sil', '"$name" silinsin mi?')) {
                    return;
                  }
                  await state.run((c) => c.removePlaylist(name),
                      refresh: false);
                  _load();
                }),
              ),
            ],
          ),
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final lists = _lists;
    return Scaffold(
      body: RefreshIndicator(
        onRefresh: _load,
        child: lists == null
            ? ListView()
            : lists.isEmpty
                ? ListView(children: const [
                    Padding(
                      padding: EdgeInsets.all(32),
                      child: Text(
                          'Kayıtlı çalma listesi yok.\n'
                          '+ ile yeni liste oluşturun ya da kuyruğu kaydedin.',
                          textAlign: TextAlign.center),
                    )
                  ])
                : ListView.builder(
                    itemCount: lists.length,
                    itemBuilder: (ctx, i) => ListTile(
                      leading: const Icon(Icons.queue_music),
                      title: Text(lists[i]),
                      onTap: () => Navigator.push(
                        context,
                        MaterialPageRoute(
                            builder: (_) =>
                                PlaylistDetailPage(name: lists[i])),
                      ).then((_) => _load()),
                      onLongPress: () => _menu(lists[i]),
                      trailing: IconButton(
                        icon: const Icon(Icons.more_vert),
                        onPressed: () => _menu(lists[i]),
                      ),
                    ),
                  ),
      ),
      floatingActionButton: FloatingActionButton(
        tooltip: 'Yeni çalma listesi',
        onPressed: _create,
        child: const Icon(Icons.playlist_add),
      ),
    );
  }
}

class PlaylistDetailPage extends StatefulWidget {
  const PlaylistDetailPage({super.key, required this.name});
  final String name;

  @override
  State<PlaylistDetailPage> createState() => _PlaylistDetailPageState();
}

class _PlaylistDetailPageState extends State<PlaylistDetailPage> {
  List<MpdEntry>? _songs;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    final s = await context
        .read<AppState>()
        .run((c) => c.playlistSongs(widget.name), refresh: false);
    if (mounted && s != null) setState(() => _songs = s);
  }

  Future<void> _playFrom(int index) async {
    await context.read<AppState>().run((c) async {
      await c.clear();
      await c.load(widget.name);
      await c.play(index);
    });
  }

  @override
  Widget build(BuildContext context) {
    final state = context.read<AppState>();
    final songs = _songs;
    final scheme = Theme.of(context).colorScheme;
    return Scaffold(
      appBar: AppBar(
        title: Text(widget.name),
        actions: [
          IconButton(
            tooltip: 'Kuyruğa ekle',
            icon: const Icon(Icons.add_to_queue),
            onPressed: () => state.run((c) => c.load(widget.name),
                success: 'Kuyruğa eklendi'),
          ),
          IconButton(
            tooltip: 'Çal',
            icon: const Icon(Icons.play_arrow),
            onPressed: songs == null || songs.isEmpty ? null : () => _playFrom(0),
          ),
        ],
      ),
      body: songs == null
          ? const Center(child: CircularProgressIndicator())
          : songs.isEmpty
              ? const Center(
                  child: Padding(
                  padding: EdgeInsets.all(32),
                  child: Text(
                      'Liste boş.\nDosyalar sekmesinde bir dosyaya uzun basıp '
                      '"Çalma listesine ekle" seçin.',
                      textAlign: TextAlign.center),
                ))
              : ReorderableListView.builder(
                  itemCount: songs.length,
                  onReorder: (from, to) async {
                    if (to > from) to--;
                    if (from == to) return;
                    setState(() => songs.insert(to, songs.removeAt(from)));
                    await state.run(
                        (c) => c.playlistMove(widget.name, from, to),
                        refresh: false);
                    _load();
                  },
                  itemBuilder: (ctx, i) {
                    final e = songs[i];
                    return Dismissible(
                      key: ValueKey('p$i${e.uri}'),
                      direction: DismissDirection.endToStart,
                      background: Container(
                        color: scheme.errorContainer,
                        alignment: Alignment.centerRight,
                        padding: const EdgeInsets.only(right: 24),
                        child:
                            Icon(Icons.delete, color: scheme.onErrorContainer),
                      ),
                      onDismissed: (_) async {
                        setState(() => songs.removeAt(i));
                        await state.run(
                            (c) => c.playlistDelete(widget.name, i),
                            refresh: false);
                        _load();
                      },
                      child: ListTile(
                        leading: const Icon(Icons.music_note),
                        title: Text(e.displayTitle,
                            maxLines: 1, overflow: TextOverflow.ellipsis),
                        subtitle: Text(e.subtitle,
                            maxLines: 1, overflow: TextOverflow.ellipsis),
                        trailing: Padding(
                          padding: const EdgeInsets.only(right: 24),
                          child: Text(e.duration != null
                              ? formatDuration(e.duration!)
                              : ''),
                        ),
                        onTap: () => _playFrom(i),
                      ),
                    );
                  },
                ),
      bottomNavigationBar: const MiniPlayer(),
    );
  }
}
