import 'dart:convert';

enum EntryType { directory, file, playlist }

/// `lsinfo`, `playlistinfo`, `listplaylistinfo` vb. yanıtlarındaki bir öğe.
class MpdEntry {
  MpdEntry(this.type, this.uri);

  final EntryType type;
  final String uri;
  final Map<String, String> tags = {};

  String get name {
    final i = uri.lastIndexOf('/');
    return i < 0 ? uri : uri.substring(i + 1);
  }

  String? get title => tags['title'];
  String? get artist => tags['artist'];
  String? get album => tags['album'];
  int? get id => int.tryParse(tags['id'] ?? '');
  int? get pos => int.tryParse(tags['pos'] ?? '');

  double? get duration =>
      double.tryParse(tags['duration'] ?? '') ??
      double.tryParse(tags['time'] ?? '');

  /// Etiket başlığı yoksa uzantısız dosya adı.
  String get displayTitle {
    final t = title;
    if (t != null && t.isNotEmpty) return t;
    final n = name;
    final dot = n.lastIndexOf('.');
    return dot > 0 ? n.substring(0, dot) : n;
  }

  String get subtitle {
    final parts = <String>[
      if (artist != null && artist!.isNotEmpty) artist!,
      if (album != null && album!.isNotEmpty) album!,
    ];
    return parts.isEmpty ? name : parts.join(' • ');
  }

  /// Bir klasörün URI'si: dosyalar için üst klasör.
  String get parentDir {
    final i = uri.lastIndexOf('/');
    return i < 0 ? '' : uri.substring(0, i);
  }
}

List<MpdEntry> parseEntries(List<String> lines) {
  final out = <MpdEntry>[];
  MpdEntry? cur;
  for (final line in lines) {
    final i = line.indexOf(': ');
    if (i < 0) continue;
    final key = line.substring(0, i);
    final value = line.substring(i + 2);
    switch (key) {
      case 'directory':
        cur = MpdEntry(EntryType.directory, value);
        out.add(cur);
      case 'file':
        cur = MpdEntry(EntryType.file, value);
        out.add(cur);
      case 'playlist':
        cur = MpdEntry(EntryType.playlist, value);
        out.add(cur);
      default:
        cur?.tags[key.toLowerCase()] = value;
    }
  }
  return out;
}

Map<String, String> parsePairs(List<String> lines) {
  final m = <String, String>{};
  for (final line in lines) {
    final i = line.indexOf(': ');
    if (i > 0) m[line.substring(0, i).toLowerCase()] = line.substring(i + 2);
  }
  return m;
}

enum PlayerState { play, pause, stop }

class MpdStatus {
  MpdStatus(this.raw);

  factory MpdStatus.parse(List<String> lines) => MpdStatus(parsePairs(lines));

  final Map<String, String> raw;

  int _int(String k, [int def = 0]) => int.tryParse(raw[k] ?? '') ?? def;
  bool _bool(String k) => raw[k] == '1';

  int get volume => _int('volume', -1);
  bool get repeat => _bool('repeat');
  bool get random => _bool('random');
  bool get single => _bool('single');
  bool get consume => _bool('consume');
  int get playlistVersion => _int('playlist');
  int get playlistLength => _int('playlistlength');
  int? get song => int.tryParse(raw['song'] ?? '');
  int? get songId => int.tryParse(raw['songid'] ?? '');
  String? get error => raw['error'];

  PlayerState get state => switch (raw['state']) {
        'play' => PlayerState.play,
        'pause' => PlayerState.pause,
        _ => PlayerState.stop,
      };

  double get elapsed {
    final e = double.tryParse(raw['elapsed'] ?? '');
    if (e != null) return e;
    final t = raw['time']?.split(':');
    return t != null && t.isNotEmpty ? double.tryParse(t[0]) ?? 0 : 0;
  }

  double get duration {
    final d = double.tryParse(raw['duration'] ?? '');
    if (d != null) return d;
    final t = raw['time']?.split(':');
    return t != null && t.length > 1 ? double.tryParse(t[1]) ?? 0 : 0;
  }
}

enum ConnectionKind { wifi, bluetooth }

/// Kayıtlı sunucu bağlantısı.
class ServerProfile {
  ServerProfile({
    required this.id,
    required this.name,
    required this.kind,
    this.host = '',
    this.port = 6600,
    this.btAddress = '',
    this.btName = '',
    this.password = '',
  });

  final String id;
  String name;
  ConnectionKind kind;
  String host;
  int port;
  String btAddress;
  String btName;
  String password;

  String get summary => kind == ConnectionKind.wifi
      ? '$host:$port'
      : (btName.isNotEmpty ? '$btName ($btAddress)' : btAddress);

  Map<String, dynamic> toJson() => {
        'id': id,
        'name': name,
        'kind': kind.name,
        'host': host,
        'port': port,
        'btAddress': btAddress,
        'btName': btName,
        'password': password,
      };

  factory ServerProfile.fromJson(Map<String, dynamic> j) => ServerProfile(
        id: j['id'] as String,
        name: j['name'] as String? ?? '',
        kind: ConnectionKind.values.firstWhere((k) => k.name == j['kind'],
            orElse: () => ConnectionKind.wifi),
        host: j['host'] as String? ?? '',
        port: j['port'] as int? ?? 6600,
        btAddress: j['btAddress'] as String? ?? '',
        btName: j['btName'] as String? ?? '',
        password: j['password'] as String? ?? '',
      );

  static String encodeList(List<ServerProfile> l) =>
      jsonEncode(l.map((p) => p.toJson()).toList());

  static List<ServerProfile> decodeList(String s) =>
      (jsonDecode(s) as List)
          .map((e) => ServerProfile.fromJson(e as Map<String, dynamic>))
          .toList();
}

String formatDuration(double seconds) {
  if (seconds.isNaN || seconds < 0) seconds = 0;
  final s = seconds.floor();
  final h = s ~/ 3600;
  final m = (s % 3600) ~/ 60;
  final sec = (s % 60).toString().padLeft(2, '0');
  return h > 0 ? '$h:${m.toString().padLeft(2, '0')}:$sec' : '$m:$sec';
}
