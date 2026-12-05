import 'package:flutter/material.dart';
import 'package:provider/provider.dart';

import '../core/models.dart';
import '../core/mpd_client.dart';
import '../state/app_state.dart';
import '../widgets/dialogs.dart';

/// Çalma kuyruğu: sürükle-bırak sıralama, kaydırarak silme, liste olarak kaydetme.
class QueuePage extends StatelessWidget {
  const QueuePage({super.key});

  Future<void> _save(BuildContext context, AppState state) async {
    final name = await askText(context,
        title: 'Kuyruğu çalma listesi olarak kaydet',
        label: 'Liste adı',
        ok: 'Kaydet');
    if (name == null || !context.mounted) return;
    final c = state.client;
    if (c == null) return;
    try {
      await c.save(name);
    } on MpdAckException catch (e) {
      if (e.code != MpdAckException.exist || !context.mounted) {
        state.showMessage('$e');
        return;
      }
      if (!await confirm(context, 'Liste zaten var',
          '"$name" listesinin üzerine yazılsın mı?',
          ok: 'Üzerine yaz')) {
        return;
      }
      await state.run((c) async {
        await c.removePlaylist(name);
        await c.save(name);
      }, refresh: false);
    } catch (e) {
      state.showMessage('$e');
      return;
    }
    state.showMessage('"$name" kaydedildi');
    state.bumpPlaylists();
  }

  @override
  Widget build(BuildContext context) {
    final state = context.watch<AppState>();
    final queue = state.queue;
    final currentId = state.status?.songId;
    final scheme = Theme.of(context).colorScheme;

    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 4, 8, 0),
          child: Row(
            children: [
              Expanded(
                child: Text('${queue.length} şarkı',
                    style: Theme.of(context).textTheme.bodySmall),
              ),
              IconButton(
                tooltip: 'Liste olarak kaydet',
                onPressed: () => _save(context, state),
                icon: const Icon(Icons.save_alt),
              ),
              IconButton(
                tooltip: 'Kuyruğu temizle',
                onPressed: queue.isEmpty
                    ? null
                    : () async {
                        if (await confirm(context, 'Kuyruğu temizle',
                            'Tüm şarkılar kuyruktan kaldırılsın mı?',
                            ok: 'Temizle')) {
                          state.run((c) => c.clear());
                        }
                      },
                icon: const Icon(Icons.clear_all),
              ),
            ],
          ),
        ),
        Expanded(
          child: queue.isEmpty
              ? const Center(
                  child: Padding(
                    padding: EdgeInsets.all(32),
                    child: Text(
                        'Kuyruk boş.\nDosyalar sekmesinden şarkı ekleyin.',
                        textAlign: TextAlign.center),
                  ),
                )
              : ReorderableListView.builder(
                  itemCount: queue.length,
                  onReorder: (from, to) {
                    if (to > from) to--;
                    final id = queue[from].id;
                    if (id == null || from == to) return;
                    final item = queue.removeAt(from);
                    queue.insert(to, item);
                    state.run((c) => c.moveId(id, to));
                  },
                  itemBuilder: (ctx, i) {
                    final e = queue[i];
                    final playing = e.id != null && e.id == currentId;
                    return Dismissible(
                      key: ValueKey('q${e.id}'),
                      direction: DismissDirection.endToStart,
                      background: Container(
                        color: scheme.errorContainer,
                        alignment: Alignment.centerRight,
                        padding: const EdgeInsets.only(right: 24),
                        child: Icon(Icons.delete, color: scheme.onErrorContainer),
                      ),
                      onDismissed: (_) {
                        final id = e.id;
                        queue.removeAt(i);
                        if (id != null) state.run((c) => c.deleteId(id));
                      },
                      child: ListTile(
                        leading: playing
                            ? Icon(Icons.volume_up, color: scheme.primary)
                            : SizedBox(
                                width: 24,
                                child: Text('${i + 1}',
                                    textAlign: TextAlign.center)),
                        title: Text(e.displayTitle,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: playing
                                ? TextStyle(
                                    color: scheme.primary,
                                    fontWeight: FontWeight.bold)
                                : null),
                        subtitle: Text(e.subtitle,
                            maxLines: 1, overflow: TextOverflow.ellipsis),
                        trailing: Padding(
                          padding: const EdgeInsets.only(right: 24),
                          child: Text(e.duration != null
                              ? formatDuration(e.duration!)
                              : ''),
                        ),
                        onTap: () {
                          final id = e.id;
                          if (id != null) state.run((c) => c.playId(id));
                        },
                        onLongPress: () =>
                            addToPlaylist(context, state, e.uri),
                      ),
                    );
                  },
                ),
        ),
      ],
    );
  }
}
