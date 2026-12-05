import 'package:flutter/material.dart';
import 'package:provider/provider.dart';

import 'screens/connections_screen.dart';
import 'screens/home_screen.dart';
import 'state/app_state.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  final state = AppState()..loadProfiles();
  runApp(ChangeNotifierProvider.value(value: state, child: const MuzikHubApp()));
}

class MuzikHubApp extends StatelessWidget {
  const MuzikHubApp({super.key});

  @override
  Widget build(BuildContext context) {
    final state = context.read<AppState>();
    const seed = Colors.deepOrange;
    return MaterialApp(
      title: 'MüzikHub',
      debugShowCheckedModeBanner: false,
      scaffoldMessengerKey: state.messengerKey,
      theme: ThemeData(colorSchemeSeed: seed, useMaterial3: true),
      darkTheme: ThemeData(
          colorSchemeSeed: seed,
          brightness: Brightness.dark,
          useMaterial3: true),
      home: const _Root(),
    );
  }
}

class _Root extends StatelessWidget {
  const _Root();

  @override
  Widget build(BuildContext context) {
    final connected =
        context.select<AppState, bool>((s) => s.connState == ConnState.connected);
    return connected ? const HomeScreen() : const ConnectionsScreen();
  }
}
