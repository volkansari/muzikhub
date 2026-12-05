import 'dart:async';
import 'dart:collection';
import 'dart:convert';
import 'dart:typed_data';

import 'models.dart';
import 'transport.dart';

class MpdAckException implements Exception {
  MpdAckException(this.code, this.command, this.message);

  final int code;
  final String command;
  final String message;

  static final _re = RegExp(r'^ACK \[(\d+)@\d+\] \{([^}]*)\} ?(.*)$');

  factory MpdAckException.parse(String line) {
    final m = _re.firstMatch(line);
    if (m == null) return MpdAckException(0, '', line);
    return MpdAckException(int.parse(m.group(1)!), m.group(2)!, m.group(3)!);
  }

  static const exist = 56;
  static const noExist = 50;
  static const unknown = 5;

  @override
  String toString() => message.isEmpty ? 'Sunucu hatası ($code)' : message;
}

class ConnectionClosedException implements Exception {
  @override
  String toString() => 'Sunucu bağlantısı kesildi';
}

/// Gelen baytları satırlara bölen basit okuyucu.
class _LineReader {
  final _bytes = BytesBuilder(copy: false);
  final _lines = Queue<String>();
  final _waiters = Queue<Completer<String>>();
  Object? _error;

  void add(Uint8List chunk) {
    var start = 0;
    for (var i = 0; i < chunk.length; i++) {
      if (chunk[i] == 10) {
        _bytes.add(Uint8List.sublistView(chunk, start, i));
        var data = _bytes.takeBytes();
        if (data.isNotEmpty && data.last == 13) {
          data = Uint8List.sublistView(data, 0, data.length - 1);
        }
        _push(utf8.decode(data, allowMalformed: true));
        start = i + 1;
      }
    }
    if (start < chunk.length) {
      _bytes.add(Uint8List.sublistView(chunk, start));
    }
  }

  void _push(String line) {
    if (_waiters.isNotEmpty) {
      _waiters.removeFirst().complete(line);
    } else {
      _lines.add(line);
    }
  }

  void fail(Object error) {
    _error ??= error;
    while (_waiters.isNotEmpty) {
      _waiters.removeFirst().completeError(_error!);
    }
  }

  Future<String> readLine() {
    if (_lines.isNotEmpty) return Future.value(_lines.removeFirst());
    if (_error != null) return Future.error(_error!);
    final c = Completer<String>();
    _waiters.add(c);
    return c.future;
  }
}

String quote(String s) =>
    '"${s.replaceAll(r'\', r'\\').replaceAll('"', r'\"')}"';

/// MPD protokolü istemcisi. Komutlar sırayla (kuyrukta) çalıştırılır.
class MpdClient {
  MpdClient._(this._transport);

  final Transport _transport;
  final _reader = _LineReader();
  StreamSubscription? _sub;
  Future<void> _last = Future.value();
  bool _closed = false;
  String serverVersion = '';

  /// Bağlantı kapandığında tamamlanır.
  final Completer<void> _done = Completer<void>();
  Future<void> get done => _done.future;
  bool get isClosed => _closed;
  String get description => _transport.description;

  static Future<MpdClient> connect(Transport transport,
      {String password = ''}) async {
    final c = MpdClient._(transport);
    c._sub = transport.input.listen(
      c._reader.add,
      onError: (Object e) => c._onClosed(e),
      onDone: () => c._onClosed(ConnectionClosedException()),
      cancelOnError: true,
    );
    try {
      final greeting =
          await c._reader.readLine().timeout(const Duration(seconds: 10));
      if (!greeting.startsWith('OK MPD')) {
        throw Exception('Bu bir MüzikHub/MPD sunucusu değil: $greeting');
      }
      c.serverVersion = greeting.substring(6).trim();
      if (password.isNotEmpty) {
        await c.command('password ${quote(password)}');
      }
      return c;
    } catch (e) {
      await c.close();
      rethrow;
    }
  }

  void _onClosed(Object error) {
    if (!_closed) {
      _closed = true;
      _reader.fail(error);
      if (!_done.isCompleted) _done.complete();
    }
  }

  Future<void> close() async {
    _onClosed(ConnectionClosedException());
    await _sub?.cancel();
    await _transport.close();
  }

  Future<T> _locked<T>(Future<T> Function() f) {
    final result = _last.then((_) => f());
    _last = result.then((_) {}, onError: (_) {});
    return result;
  }

  Future<List<String>> _readResponse() async {
    final lines = <String>[];
    while (true) {
      final line = await _reader.readLine();
      if (line == 'OK') return lines;
      if (line.startsWith('ACK ')) throw MpdAckException.parse(line);
      lines.add(line);
    }
  }

  /// Tek bir komut gönderir ve `OK`'a kadar olan satırları döndürür.
  Future<List<String>> command(String cmd) => _locked(() async {
        if (_closed) throw ConnectionClosedException();
        await _transport.write(utf8.encode('$cmd\n'));
        return _readResponse();
      });

  /// Birden fazla komutu tek seferde gönderir.
  Future<List<String>> commandList(List<String> cmds) {
    if (cmds.isEmpty) return Future.value(const []);
    if (cmds.length == 1) return command(cmds.first);
    return command(
        ['command_list_begin', ...cmds, 'command_list_end'].join('\n'));
  }

  // ----------------------------------------------------------- durum

  Future<MpdStatus> status() async => MpdStatus.parse(await command('status'));

  Future<MpdEntry?> currentSong() async {
    final e = parseEntries(await command('currentsong'));
    return e.isEmpty ? null : e.first;
  }

  // --------------------------------------------------------- dosyalar

  Future<List<MpdEntry>> lsinfo(String path) async =>
      parseEntries(await command('lsinfo ${quote(path)}'))
          .where((e) => e.type != EntryType.playlist)
          .toList();

  Future<void> mkdir(String path) => command('mkdir ${quote(path)}');

  Future<void> update() => command('update');

  /// Dosyayı sunucuya yükler (MüzikHub uzantısı).
  Future<void> upload(String path, int size, Stream<List<int>> data,
          {void Function(int sent)? onProgress}) =>
      _locked(() async {
        if (_closed) throw ConnectionClosedException();
        await _transport.write(utf8.encode('upload ${quote(path)} $size\n'));
        var sent = 0;
        final pending = <int>[];
        const chunk = 64 * 1024;
        await for (final part in data) {
          pending.addAll(part);
          if (pending.length >= chunk) {
            await _transport.write(pending);
            sent += pending.length;
            pending.clear();
            onProgress?.call(sent);
          }
        }
        if (pending.isNotEmpty) {
          await _transport.write(pending);
          sent += pending.length;
          onProgress?.call(sent);
        }
        if (sent != size) {
          // Protokol senkronizasyonu bozuldu; bağlantıyı kapat.
          await close();
          throw Exception('Dosya boyutu uyuşmuyor ($sent / $size bayt)');
        }
        await _readResponse();
      });

  // ------------------------------------------------------------ kuyruk

  Future<List<MpdEntry>> queue() async =>
      parseEntries(await command('playlistinfo'));

  Future<void> add(String uri) => command('add ${quote(uri)}');

  Future<int?> addId(String uri, [int? pos]) async {
    final r = parsePairs(
        await command('addid ${quote(uri)}${pos != null ? ' $pos' : ''}'));
    return int.tryParse(r['id'] ?? '');
  }

  Future<void> clear() => command('clear');
  Future<void> deleteId(int id) => command('deleteid $id');
  Future<void> moveId(int id, int to) => command('moveid $id $to');

  // ------------------------------------------------------------ çalma

  Future<void> play([int? pos]) => command(pos == null ? 'play' : 'play $pos');
  Future<void> playId(int id) => command('playid $id');
  Future<void> pause(bool p) => command('pause ${p ? 1 : 0}');
  Future<void> stop() => command('stop');
  Future<void> next() => command('next');
  Future<void> previous() => command('previous');
  Future<void> seekCur(double sec) =>
      command('seekcur ${sec.toStringAsFixed(1)}');
  Future<void> setVolume(int v) => command('setvol ${v.clamp(0, 100)}');
  Future<void> setRandom(bool v) => command('random ${v ? 1 : 0}');
  Future<void> setRepeat(bool v) => command('repeat ${v ? 1 : 0}');
  Future<void> setSingle(bool v) => command('single ${v ? 1 : 0}');

  // ---------------------------------------------------- çalma listeleri

  Future<List<String>> listPlaylists() async =>
      parseEntries(await command('listplaylists'))
          .where((e) => e.type == EntryType.playlist)
          .map((e) => e.uri)
          .toList()
        ..sort((a, b) => a.toLowerCase().compareTo(b.toLowerCase()));

  Future<List<MpdEntry>> playlistSongs(String name) async =>
      parseEntries(await command('listplaylistinfo ${quote(name)}'));

  Future<void> load(String name) => command('load ${quote(name)}');
  Future<void> save(String name) => command('save ${quote(name)}');
  Future<void> removePlaylist(String name) => command('rm ${quote(name)}');
  Future<void> renamePlaylist(String from, String to) =>
      command('rename ${quote(from)} ${quote(to)}');
  Future<void> playlistAdd(String name, String uri) =>
      command('playlistadd ${quote(name)} ${quote(uri)}');
  Future<void> playlistDelete(String name, int pos) =>
      command('playlistdelete ${quote(name)} $pos');
  Future<void> playlistMove(String name, int from, int to) =>
      command('playlistmove ${quote(name)} $from $to');
  Future<void> playlistClear(String name) =>
      command('playlistclear ${quote(name)}');
}
