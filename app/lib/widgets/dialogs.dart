import 'package:flutter/material.dart';

import '../state/app_state.dart';

Future<String?> askText(BuildContext context,
    {required String title,
    String label = '',
    String initial = '',
    String ok = 'Tamam'}) {
  final ctrl = TextEditingController(text: initial);
  return showDialog<String>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: Text(title),
      content: TextField(
        controller: ctrl,
        autofocus: true,
        decoration: InputDecoration(labelText: label),
        onSubmitted: (v) => Navigator.pop(ctx, v.trim()),
      ),
      actions: [
        TextButton(
            onPressed: () => Navigator.pop(ctx), child: const Text('İptal')),
        FilledButton(
            onPressed: () => Navigator.pop(ctx, ctrl.text.trim()),
            child: Text(ok)),
      ],
    ),
  ).then((v) => (v == null || v.isEmpty) ? null : v);
}

Future<bool> confirm(BuildContext context, String title, String message,
    {String ok = 'Sil'}) async {
  final r = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: Text(title),
      content: Text(message),
      actions: [
        TextButton(
            onPressed: () => Navigator.pop(ctx, false),
            child: const Text('İptal')),
        FilledButton(
            onPressed: () => Navigator.pop(ctx, true), child: Text(ok)),
      ],
    ),
  );
  return r ?? false;
}

/// Bir dosyayı ya da klasörü seçilen (veya yeni) çalma listesine ekler.
Future<void> addToPlaylist(
    BuildContext context, AppState state, String uri) async {
  final lists = await state.run((c) => c.listPlaylists(), refresh: false);
  if (lists == null || !context.mounted) return;
  const newKey = '\u0000new';
  final choice = await showModalBottomSheet<String>(
    context: context,
    showDragHandle: true,
    builder: (ctx) => SafeArea(
      child: ListView(
        shrinkWrap: true,
        children: [
          const ListTile(
              title: Text('Çalma listesine ekle',
                  style: TextStyle(fontWeight: FontWeight.bold))),
          ListTile(
            leading: const Icon(Icons.add),
            title: const Text('Yeni çalma listesi…'),
            onTap: () => Navigator.pop(ctx, newKey),
          ),
          for (final l in lists)
            ListTile(
              leading: const Icon(Icons.queue_music),
              title: Text(l),
              onTap: () => Navigator.pop(ctx, l),
            ),
        ],
      ),
    ),
  );
  if (choice == null || !context.mounted) return;
  var name = choice;
  if (choice == newKey) {
    final n = await askText(context,
        title: 'Yeni çalma listesi', label: 'Liste adı', ok: 'Oluştur');
    if (n == null) return;
    name = n;
  }
  await state.run((c) => c.playlistAdd(name, uri),
      success: '"$name" listesine eklendi', refresh: false);
  state.bumpPlaylists();
}
