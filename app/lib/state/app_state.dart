import 'dart:async';

import 'package:flutter/material.dart';
import 'package:shared_preferences/shared_preferences.dart';

import '../core/models.dart';
import '../core/mpd_client.dart';
import '../core/transport.dart';

enum ConnState { disconnected, connecting, connected }

/// Uygulamanın tüm durumu: kayıtlı sunucular, bağlantı, çalma durumu, kuyruk.
class AppState extends ChangeNotifier {
  static const _prefsKey = 'servers';

  final messengerKey = GlobalKey<ScaffoldMessengerState>();

  List<ServerProfile> profiles = [];
  ServerProfile? activeProfile;
  ConnState connState = ConnState.disconnected;
  String? connError;

  MpdClient? _client;
  MpdClient? get client => _client;

  MpdStatus? status;
  MpdEntry? currentSong;
  List<MpdEntry> queue = [];
  int _queueVersion = -1;
  int? _currentSongId;
  Timer? _poll;
  bool _polling = false;

  /// Klasörler değiştiğinde (yükleme, yeni klasör) dosya ekranının yenilenmesi için.
  int filesRevision = 0;
  int playlistsRevision = 0;

  bool get isConnected => connState == ConnState.connected && _client != null;

  // ------------------------------------------------------------ profiller

  Future<void> loadProfiles() async {
    final prefs = await SharedPreferences.getInstance();
    final s = prefs.getString(_prefsKey);
    if (s != null) {
      try {
        profiles = ServerProfile.decodeList(s);
      } catch (_) {}
    }
    notifyListeners();
  }

  Future<void> _saveProfiles() async {
    final prefs = await SharedPreferences.getInstance();
    await prefs.setString(_prefsKey, ServerProfile.encodeList(profiles));
  }

  Future<void> upsertProfile(ServerProfile p) async {
    final i = profiles.indexWhere((e) => e.id == p.id);
    if (i >= 0) {
      profiles[i] = p;
    } else {
      profiles.add(p);
    }
    await _saveProfiles();
    notifyListeners();
  }

  Future<void> deleteProfile(ServerProfile p) async {
    profiles.removeWhere((e) => e.id == p.id);
    await _saveProfiles();
    notifyListeners();
  }

  // ------------------------------------------------------------ bağlantı

  Future<void> connect(ServerProfile p) async {
    await disconnect(silent: true);
    activeProfile = p;
    connState = ConnState.connecting;
    connError = null;
    notifyListeners();
    try {
      final Transport t = p.kind == ConnectionKind.wifi
          ? await TcpTransport.connect(p.host, p.port)
          : await BluetoothTransport.connect(p.btAddress, p.btName);
      final c = await MpdClient.connect(t, password: p.password);
      _client = c;
      connState = ConnState.connected;
      _queueVersion = -1;
      _currentSongId = null;
      queue = [];
      c.done.then((_) {
        if (identical(_client, c)) {
          _handleLost('Sunucu bağlantısı kesildi');
        }
      });
      await refreshStatus();
      _poll = Timer.periodic(const Duration(seconds: 1), (_) => refreshStatus());
    } catch (e) {
      connState = ConnState.disconnected;
      connError = 'Bağlanılamadı: ${_describe(e)}';
      activeProfile = null;
    }
    notifyListeners();
  }

  void _handleLost(String msg) {
    _poll?.cancel();
    _poll = null;
    _client = null;
    connState = ConnState.disconnected;
    connError = msg;
    status = null;
    currentSong = null;
    queue = [];
    notifyListeners();
  }

  Future<void> disconnect({bool silent = false}) async {
    _poll?.cancel();
    _poll = null;
    final c = _client;
    _client = null;
    await c?.close();
    connState = ConnState.disconnected;
    status = null;
    currentSong = null;
    queue = [];
    activeProfile = null;
    if (!silent) notifyListeners();
  }

  Future<void> refreshStatus() async {
    final c = _client;
    if (c == null || _polling) return;
    _polling = true;
    try {
      final st = await c.status();
      status = st;
      if (st.playlistVersion != _queueVersion) {
        queue = await c.queue();
        _queueVersion = st.playlistVersion;
      }
      if (st.songId != _currentSongId) {
        _currentSongId = st.songId;
        currentSong = st.songId == null ? null : await c.currentSong();
      }
      notifyListeners();
    } catch (e) {
      if (c.isClosed) {
        _handleLost('Sunucu bağlantısı kesildi');
      }
    } finally {
      _polling = false;
    }
  }

  // -------------------------------------------------------------- eylemler

  String _describe(Object e) {
    final s = e.toString();
    return s.startsWith('Exception: ') ? s.substring(11) : s;
  }

  void showMessage(String msg) {
    messengerKey.currentState
      ?..hideCurrentSnackBar()
      ..showSnackBar(SnackBar(content: Text(msg)));
  }

  /// Bir sunucu işlemini çalıştırır; hatayı kullanıcıya gösterir.
  Future<T?> run<T>(Future<T> Function(MpdClient c) action,
      {String? success, bool refresh = true}) async {
    final c = _client;
    if (c == null) {
      showMessage('Sunucuya bağlı değil');
      return null;
    }
    try {
      final r = await action(c);
      if (success != null) showMessage(success);
      if (refresh) await refreshStatus();
      return r;
    } catch (e) {
      showMessage(_describe(e));
      return null;
    }
  }

  Future<void> togglePlay() async {
    final st = status?.state ?? PlayerState.stop;
    await run((c) => switch (st) {
          PlayerState.play => c.pause(true),
          PlayerState.pause => c.pause(false),
          PlayerState.stop => c.play(),
        });
  }

  /// Dosyayı kuyruğa ekleyip hemen çalar.
  Future<void> playNow(String uri) async {
    await run((c) async {
      final id = await c.addId(uri);
      if (id != null) await c.playId(id);
    });
  }

  /// Klasörün tüm içeriğiyle kuyruğu değiştirip çalar; isteğe bağlı olarak
  /// belirli bir dosyadan başlar.
  Future<void> replaceAndPlay(String dirUri, {String? startUri}) async {
    await run((c) async {
      await c.clear();
      await c.add(dirUri);
      var start = 0;
      if (startUri != null) {
        final q = await c.queue();
        final i = q.indexWhere((e) => e.uri == startUri);
        if (i >= 0) start = i;
      }
      await c.play(start);
    });
  }

  void clearError() {
    connError = null;
    notifyListeners();
  }

  void bumpFiles() {
    filesRevision++;
    notifyListeners();
  }

  void bumpPlaylists() {
    playlistsRevision++;
    notifyListeners();
  }

  @override
  void dispose() {
    _poll?.cancel();
    _client?.close();
    super.dispose();
  }
}
