import 'package:flutter/material.dart';
import 'package:provider/provider.dart';

import '../core/models.dart';
import '../core/transport.dart';
import '../state/app_state.dart';
import '../widgets/dialogs.dart';

class ConnectionsScreen extends StatelessWidget {
  const ConnectionsScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final state = context.watch<AppState>();
    final connecting = state.connState == ConnState.connecting;
    return Scaffold(
      appBar: AppBar(title: const Text('MüzikHub — Sunucular')),
      body: Column(
        children: [
          if (connecting) const LinearProgressIndicator(),
          if (state.connError != null)
            MaterialBanner(
              content: Text(state.connError!),
              leading: const Icon(Icons.error_outline),
              actions: [
                TextButton(
                  onPressed: state.clearError,
                  child: const Text('Kapat'),
                ),
              ],
            ),
          Expanded(
            child: state.profiles.isEmpty
                ? const _Empty()
                : ListView(
                    children: [
                      for (final p in state.profiles)
                        ListTile(
                          leading: Icon(p.kind == ConnectionKind.wifi
                              ? Icons.wifi
                              : Icons.bluetooth),
                          title: Text(p.name),
                          subtitle: Text(p.summary),
                          enabled: !connecting,
                          onTap: () => state.connect(p),
                          trailing: PopupMenuButton<String>(
                            onSelected: (v) async {
                              if (v == 'edit') {
                                _edit(context, p);
                              } else if (v == 'delete' &&
                                  await confirm(context, 'Sunucuyu sil',
                                      '"${p.name}" silinsin mi?')) {
                                state.deleteProfile(p);
                              }
                            },
                            itemBuilder: (_) => const [
                              PopupMenuItem(
                                  value: 'edit', child: Text('Düzenle')),
                              PopupMenuItem(value: 'delete', child: Text('Sil')),
                            ],
                          ),
                        ),
                    ],
                  ),
          ),
        ],
      ),
      floatingActionButton: FloatingActionButton.extended(
        onPressed: connecting ? null : () => _edit(context, null),
        icon: const Icon(Icons.add),
        label: const Text('Sunucu ekle'),
      ),
    );
  }

  void _edit(BuildContext context, ServerProfile? p) {
    Navigator.push(context,
        MaterialPageRoute(builder: (_) => ProfileEditor(profile: p)));
  }
}

class _Empty extends StatelessWidget {
  const _Empty();

  @override
  Widget build(BuildContext context) {
    return const Center(
      child: Padding(
        padding: EdgeInsets.all(32),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(Icons.speaker_group_outlined, size: 72),
            SizedBox(height: 16),
            Text(
              'Henüz sunucu yok.\nWiFi (IP adresi) ya da eşleştirilmiş bir '
              'Bluetooth cihazı üzerinden MüzikHub sunucusu ekleyin.',
              textAlign: TextAlign.center,
            ),
          ],
        ),
      ),
    );
  }
}

class ProfileEditor extends StatefulWidget {
  const ProfileEditor({super.key, this.profile});
  final ServerProfile? profile;

  @override
  State<ProfileEditor> createState() => _ProfileEditorState();
}

class _ProfileEditorState extends State<ProfileEditor> {
  final _form = GlobalKey<FormState>();
  late final _name = TextEditingController(text: widget.profile?.name ?? '');
  late final _host = TextEditingController(text: widget.profile?.host ?? '');
  late final _port =
      TextEditingController(text: '${widget.profile?.port ?? 6600}');
  late final _password =
      TextEditingController(text: widget.profile?.password ?? '');
  late ConnectionKind _kind = widget.profile?.kind ?? ConnectionKind.wifi;
  late String _btAddress = widget.profile?.btAddress ?? '';
  late String _btName = widget.profile?.btName ?? '';

  Future<void> _pickDevice() async {
    final state = context.read<AppState>();
    try {
      final devices = await BluetoothTransport.bondedDevices();
      if (!mounted) return;
      if (devices.isEmpty) {
        state.showMessage(
            'Eşleştirilmiş cihaz yok. Önce telefon ayarlarından sunucuyla eşleştirin.');
        return;
      }
      final d = await showModalBottomSheet<BluetoothDeviceInfo>(
        context: context,
        showDragHandle: true,
        builder: (ctx) => SafeArea(
          child: ListView(
            shrinkWrap: true,
            children: [
              for (final d in devices)
                ListTile(
                  leading: const Icon(Icons.bluetooth),
                  title: Text(d.name),
                  subtitle: Text(d.address),
                  onTap: () => Navigator.pop(ctx, d),
                ),
            ],
          ),
        ),
      );
      if (d != null) {
        setState(() {
          _btAddress = d.address;
          _btName = d.name;
          if (_name.text.isEmpty) _name.text = d.name;
        });
      }
    } catch (e) {
      state.showMessage('$e');
    }
  }

  Future<void> _save() async {
    if (!_form.currentState!.validate()) return;
    if (_kind == ConnectionKind.bluetooth && _btAddress.isEmpty) {
      context.read<AppState>().showMessage('Bir Bluetooth cihazı seçin');
      return;
    }
    final p = ServerProfile(
      id: widget.profile?.id ??
          DateTime.now().microsecondsSinceEpoch.toString(),
      name: _name.text.trim().isEmpty
          ? (_kind == ConnectionKind.wifi ? _host.text.trim() : _btName)
          : _name.text.trim(),
      kind: _kind,
      host: _host.text.trim(),
      port: int.tryParse(_port.text.trim()) ?? 6600,
      btAddress: _btAddress,
      btName: _btName,
      password: _password.text,
    );
    await context.read<AppState>().upsertProfile(p);
    if (mounted) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final btSupported = BluetoothTransport.isSupported;
    return Scaffold(
      appBar: AppBar(
        title: Text(widget.profile == null ? 'Sunucu ekle' : 'Sunucuyu düzenle'),
        actions: [
          IconButton(onPressed: _save, icon: const Icon(Icons.check)),
        ],
      ),
      body: Form(
        key: _form,
        child: ListView(
          padding: const EdgeInsets.all(16),
          children: [
            SegmentedButton<ConnectionKind>(
              segments: [
                const ButtonSegment(
                    value: ConnectionKind.wifi,
                    icon: Icon(Icons.wifi),
                    label: Text('WiFi')),
                ButtonSegment(
                    value: ConnectionKind.bluetooth,
                    icon: const Icon(Icons.bluetooth),
                    label: const Text('Bluetooth'),
                    enabled: btSupported ||
                        _kind == ConnectionKind.bluetooth),
              ],
              selected: {_kind},
              onSelectionChanged: (s) => setState(() => _kind = s.first),
            ),
            const SizedBox(height: 16),
            TextFormField(
              controller: _name,
              decoration: const InputDecoration(labelText: 'Ad'),
            ),
            const SizedBox(height: 8),
            if (_kind == ConnectionKind.wifi) ...[
              TextFormField(
                controller: _host,
                decoration: const InputDecoration(
                    labelText: 'Sunucu adresi (IP / ana bilgisayar)',
                    hintText: '192.168.1.10'),
                keyboardType: TextInputType.url,
                validator: (v) =>
                    (v == null || v.trim().isEmpty) ? 'Adres gerekli' : null,
              ),
              const SizedBox(height: 8),
              TextFormField(
                controller: _port,
                decoration: const InputDecoration(labelText: 'Port'),
                keyboardType: TextInputType.number,
                validator: (v) {
                  final p = int.tryParse(v ?? '');
                  return (p == null || p < 1 || p > 65535)
                      ? 'Geçersiz port'
                      : null;
                },
              ),
            ] else ...[
              ListTile(
                contentPadding: EdgeInsets.zero,
                leading: const Icon(Icons.bluetooth_searching),
                title: Text(_btAddress.isEmpty ? 'Cihaz seçilmedi' : _btName),
                subtitle: Text(_btAddress.isEmpty
                    ? 'Sunucu bilgisayarla önceden eşleştirilmiş olmalı'
                    : _btAddress),
                trailing: FilledButton.tonal(
                  onPressed: btSupported ? _pickDevice : null,
                  child: const Text('Seç'),
                ),
              ),
              if (!btSupported)
                const Text('Bluetooth yalnızca Android sürümünde desteklenir.'),
            ],
            const SizedBox(height: 8),
            TextFormField(
              controller: _password,
              decoration:
                  const InputDecoration(labelText: 'Parola (isteğe bağlı)'),
              obscureText: true,
            ),
          ],
        ),
      ),
    );
  }
}
