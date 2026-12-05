import 'dart:async';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:provider/provider.dart';

import '../core/models.dart';
import '../state/app_state.dart';
import '../widgets/dialogs.dart';

/// Sunucudaki müzik klasörünün doğrudan dosya/klasör görünümü.
class FilesPage extends StatefulWidget {
  const FilesPage({super.key});

  @override
  State<FilesPage> createState() => FilesPageState();
}

class FilesPageState extends State<FilesPage> {
  String _path = '';
  List<MpdEntry>? _entries;
  String? _error;
  bool _loading = false;
  int _seenRevision = -1;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final rev = context.watch<AppState>().filesRevision;
    if (rev != _seenRevision) {
      _seenRevision = rev;
      _load();
    }
  }

  Future<void> _load() async {
    final state = context.read<AppState>();
    final c = state.client;
    if (c == null) return;
    setState(() => _loading = true);
    try {
      final e = await c.lsinfo(_path);
      if (!mounted) return;
      setState(() {
        _entries = e;
        _error = null;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() => _error = '$e');
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  void _open(String path) {
    setState(() {
      _path = path;
      _entries = null;
    });
    _load();
  }

  /// Bir üst klasöre çıkar; kökteyse false döner.
  bool goUp() {
    if (_path.isEmpty) return false;
    final i = _path.lastIndexOf('/');
    _open(i < 0 ? '' : _path.substring(0, i));
    return true;
  }

  String _join(String name) => _path.isEmpty ? name : '$_path/$name';

  // ------------------------------------------------------------ yükleme

  Future<void> _upload() async {
    final state = context.read<AppState>();
    final result = await FilePicker.platform.pickFiles(
      allowMultiple: true,
      type: FileType.audio,
      withReadStream: true,
    );
    if (result == null || result.files.isEmpty || !mounted) return;
    final progress = ValueNotifier<(String, int, int, int, int)>(
        ('', 0, 0, 0, result.files.length));
    var cancelled = false;
    showDialog(
      context: context,
      barrierDismissible: false,
      builder: (ctx) => PopScope(
        canPop: false,
        child: AlertDialog(
          title: const Text('Sunucuya kopyalanıyor'),
          content: ValueListenableBuilder(
            valueListenable: progress,
            builder: (_, p, __) {
              final (name, sent, size, index, total) = p;
              return Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text('${index + 1} / $total: $name',
                      maxLines: 2, overflow: TextOverflow.ellipsis),
                  const SizedBox(height: 12),
                  LinearProgressIndicator(
                      value: size == 0 ? null : sent / size),
                  const SizedBox(height: 4),
                  Text('${_fmtBytes(sent)} / ${_fmtBytes(size)}'),
                ],
              );
            },
          ),
          actions: [
            TextButton(
              onPressed: () {
                cancelled = true;
                Navigator.pop(ctx);
              },
              child: const Text('Kalanları iptal et'),
            ),
          ],
        ),
      ),
    );

    var ok = 0;
    final errors = <String>[];
    for (var i = 0; i < result.files.length && !cancelled; i++) {
      final f = result.files[i];
      final stream = f.readStream;
      if (stream == null) {
        errors.add('${f.name}: okunamadı');
        continue;
      }
      progress.value = (f.name, 0, f.size, i, result.files.length);
      final c = state.client;
      if (c == null) break;
      try {
        await c.upload(_join(f.name), f.size, stream,
            onProgress: (sent) =>
                progress.value = (f.name, sent, f.size, i, result.files.length));
        ok++;
      } catch (e) {
        errors.add('${f.name}: $e');
        if (c.isClosed) break;
      }
    }
    if (mounted && !cancelled) Navigator.of(context, rootNavigator: true).pop();
    state.showMessage(errors.isEmpty
        ? '$ok dosya kopyalandı'
        : '$ok dosya kopyalandı, ${errors.length} hata: ${errors.first}');
    state.bumpFiles();
  }

  Future<void> _mkdir() async {
    final state = context.read<AppState>();
    final name = await askText(context,
        title: 'Yeni klasör', label: 'Klasör adı', ok: 'Oluştur');
    if (name == null) return;
    if (name.contains('/')) {
      state.showMessage('Klasör adı "/" içeremez');
      return;
    }
    await state.run((c) => c.mkdir(_join(name)),
        success: 'Klasör oluşturuldu', refresh: false);
    state.bumpFiles();
  }

  // ------------------------------------------------------------- menü

  void _entryMenu(MpdEntry e) {
    final state = context.read<AppState>();
    final isDir = e.type == EntryType.directory;
    showModalBottomSheet(
      context: context,
      showDragHandle: true,
      builder: (ctx) {
        void act(VoidCallback f) {
          Navigator.pop(ctx);
          f();
        }

        return SafeArea(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              ListTile(
                title: Text(isDir ? e.name : e.displayTitle,
                    style: const TextStyle(fontWeight: FontWeight.bold)),
                subtitle: Text(e.uri),
              ),
              ListTile(
                leading: const Icon(Icons.play_arrow),
                title: Text(isDir ? 'Klasörü çal' : 'Şimdi çal'),
                onTap: () => act(() => isDir
                    ? state.replaceAndPlay(e.uri)
                    : state.playNow(e.uri)),
              ),
              ListTile(
                leading: const Icon(Icons.add_to_queue),
                title: const Text('Kuyruğa ekle'),
                onTap: () => act(() =>
                    state.run((c) => c.add(e.uri), success: 'Kuyruğa eklendi')),
              ),
              ListTile(
                leading: const Icon(Icons.playlist_add),
                title: const Text('Çalma listesine ekle'),
                onTap: () => act(() => addToPlaylist(context, state, e.uri)),
              ),
            ],
          ),
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final state = context.read<AppState>();
    final currentUri =
        context.select<AppState, String?>((s) => s.currentSong?.uri);
    final crumbs = _path.isEmpty ? <String>[] : _path.split('/');
    final entries = _entries;

    return Scaffold(
      body: Column(
        children: [
          // Konum çubuğu
          SizedBox(
            height: 44,
            child: ListView(
              scrollDirection: Axis.horizontal,
              padding: const EdgeInsets.symmetric(horizontal: 8),
              children: [
                TextButton.icon(
                  onPressed: () => _open(''),
                  icon: const Icon(Icons.home_outlined, size: 18),
                  label: const Text('Müzik'),
                ),
                for (var i = 0; i < crumbs.length; i++) ...[
                  const Icon(Icons.chevron_right, size: 18),
                  TextButton(
                    onPressed: () => _open(crumbs.sublist(0, i + 1).join('/')),
                    child: Text(crumbs[i]),
                  ),
                ],
              ],
            ),
          ),
          if (_loading) const LinearProgressIndicator(minHeight: 2),
          Expanded(
            child: RefreshIndicator(
              onRefresh: _load,
              child: _error != null
                  ? ListView(children: [
                      Padding(
                        padding: const EdgeInsets.all(24),
                        child: Text(_error!, textAlign: TextAlign.center),
                      )
                    ])
                  : entries == null
                      ? const SizedBox()
                      : entries.isEmpty
                          ? ListView(children: const [
                              Padding(
                                padding: EdgeInsets.all(32),
                                child: Text('Bu klasör boş',
                                    textAlign: TextAlign.center),
                              )
                            ])
                          : ListView.builder(
                              itemCount: entries.length + 1,
                              itemBuilder: (ctx, i) {
                                if (i == 0) {
                                  return _header(state, entries);
                                }
                                final e = entries[i - 1];
                                if (e.type == EntryType.directory) {
                                  return ListTile(
                                    leading: const Icon(Icons.folder),
                                    title: Text(e.name),
                                    onTap: () => _open(e.uri),
                                    onLongPress: () => _entryMenu(e),
                                    trailing: IconButton(
                                      icon: const Icon(Icons.more_vert),
                                      onPressed: () => _entryMenu(e),
                                    ),
                                  );
                                }
                                final playing = e.uri == currentUri;
                                return ListTile(
                                  leading: Icon(playing
                                      ? Icons.volume_up
                                      : Icons.music_note),
                                  iconColor: playing
                                      ? Theme.of(context).colorScheme.primary
                                      : null,
                                  title: Text(e.displayTitle,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis),
                                  subtitle: Text(e.subtitle,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis),
                                  onTap: () => state.replaceAndPlay(_path,
                                      startUri: e.uri),
                                  onLongPress: () => _entryMenu(e),
                                  trailing: Row(
                                    mainAxisSize: MainAxisSize.min,
                                    children: [
                                      if (e.duration != null)
                                        Text(formatDuration(e.duration!)),
                                      IconButton(
                                        icon: const Icon(Icons.more_vert),
                                        onPressed: () => _entryMenu(e),
                                      ),
                                    ],
                                  ),
                                );
                              },
                            ),
            ),
          ),
        ],
      ),
      floatingActionButton: PopupMenuButton<String>(
        tooltip: 'Sunucuya ekle',
        onSelected: (v) => v == 'upload' ? _upload() : _mkdir(),
        itemBuilder: (_) => const [
          PopupMenuItem(
            value: 'upload',
            child: ListTile(
                leading: Icon(Icons.upload_file),
                title: Text('Dosya kopyala')),
          ),
          PopupMenuItem(
            value: 'mkdir',
            child: ListTile(
                leading: Icon(Icons.create_new_folder),
                title: Text('Yeni klasör')),
          ),
        ],
        child: const FloatingActionButton(
          onPressed: null,
          child: Icon(Icons.add),
        ),
      ),
    );
  }

  Widget _header(AppState state, List<MpdEntry> entries) {
    final songs = entries.where((e) => e.type == EntryType.file).length;
    final dirs = entries.length - songs;
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 4, 8, 4),
      child: Row(
        children: [
          Expanded(
            child: Text('$dirs klasör, $songs dosya',
                style: Theme.of(context).textTheme.bodySmall),
          ),
          TextButton.icon(
            onPressed: () => state.replaceAndPlay(_path),
            icon: const Icon(Icons.play_arrow),
            label: const Text('Tümünü çal'),
          ),
          IconButton(
            tooltip: 'Tümünü kuyruğa ekle',
            onPressed: () => state.run((c) => c.add(_path),
                success: 'Klasör kuyruğa eklendi'),
            icon: const Icon(Icons.add_to_queue),
          ),
        ],
      ),
    );
  }
}

String _fmtBytes(int b) {
  if (b < 1024) return '$b B';
  if (b < 1024 * 1024) return '${(b / 1024).toStringAsFixed(1)} KB';
  return '${(b / 1024 / 1024).toStringAsFixed(1)} MB';
}
