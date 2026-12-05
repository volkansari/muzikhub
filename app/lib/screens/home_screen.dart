import 'package:flutter/material.dart';
import 'package:provider/provider.dart';

import '../core/models.dart';
import '../state/app_state.dart';
import '../widgets/mini_player.dart';
import 'files_page.dart';
import 'playlists_page.dart';
import 'queue_page.dart';

class HomeScreen extends StatefulWidget {
  const HomeScreen({super.key});

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  int _tab = 0;
  final _filesKey = GlobalKey<FilesPageState>();

  @override
  Widget build(BuildContext context) {
    final state = context.read<AppState>();
    final profile = context.select<AppState, ServerProfile?>((s) => s.activeProfile);
    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (didPop, _) {
        if (didPop) return;
        if (_tab == 0 && (_filesKey.currentState?.goUp() ?? false)) return;
        if (_tab != 0) {
          setState(() => _tab = 0);
          return;
        }
        state.disconnect();
      },
      child: Scaffold(
        appBar: AppBar(
          title: Row(
            children: [
              Icon(profile?.kind == ConnectionKind.bluetooth
                  ? Icons.bluetooth_connected
                  : Icons.wifi),
              const SizedBox(width: 8),
              Expanded(
                child: Text(profile?.name ?? 'MüzikHub',
                    overflow: TextOverflow.ellipsis),
              ),
            ],
          ),
          actions: [
            IconButton(
              tooltip: 'Bağlantıyı kes',
              icon: const Icon(Icons.link_off),
              onPressed: state.disconnect,
            ),
          ],
        ),
        body: IndexedStack(
          index: _tab,
          children: [
            FilesPage(key: _filesKey),
            const QueuePage(),
            const PlaylistsPage(),
          ],
        ),
        bottomNavigationBar: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            const MiniPlayer(),
            NavigationBar(
              selectedIndex: _tab,
              onDestinationSelected: (i) => setState(() => _tab = i),
              destinations: const [
                NavigationDestination(
                    icon: Icon(Icons.folder_outlined),
                    selectedIcon: Icon(Icons.folder),
                    label: 'Dosyalar'),
                NavigationDestination(
                    icon: Icon(Icons.queue_music_outlined),
                    selectedIcon: Icon(Icons.queue_music),
                    label: 'Kuyruk'),
                NavigationDestination(
                    icon: Icon(Icons.playlist_play_outlined),
                    selectedIcon: Icon(Icons.playlist_play),
                    label: 'Listeler'),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
