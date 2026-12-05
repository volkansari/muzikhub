import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:muzikhub/core/models.dart';
import 'package:muzikhub/core/mpd_client.dart';
import 'package:muzikhub/core/transport.dart';

/// Basit sahte sunucu: komutları kaydeder, hazır yanıtlar döner, upload'u okur.
class FakeServer {
  late ServerSocket server;
  final commands = <String>[];
  final uploads = <String, List<int>>{};

  Future<void> start() async {
    server = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    server.listen(_handle);
  }

  void _handle(Socket s) {
    s.write('OK MPD 0.23.5\n');
    final buf = <int>[];
    String? uploadPath;
    var uploadLeft = 0;
    s.listen((data) {
      buf.addAll(data);
      while (true) {
        if (uploadPath != null) {
          final take = buf.length < uploadLeft ? buf.length : uploadLeft;
          uploads.putIfAbsent(uploadPath!, () => []).addAll(buf.sublist(0, take));
          buf.removeRange(0, take);
          uploadLeft -= take;
          if (uploadLeft > 0) return;
          uploadPath = null;
          s.write('OK\n');
          continue;
        }
        final nl = buf.indexOf(10);
        if (nl < 0) return;
        final line = utf8.decode(buf.sublist(0, nl));
        buf.removeRange(0, nl + 1);
        commands.add(line);
        if (line.startsWith('upload ')) {
          final m = RegExp(r'^upload "(.*)" (\d+)$').firstMatch(line)!;
          uploadPath = m.group(1);
          uploadLeft = int.parse(m.group(2)!);
          if (uploadLeft == 0) {
            uploadPath = null;
            s.write('OK\n');
          }
          continue;
        }
        s.write(_reply(line));
      }
    });
  }

  String _reply(String line) {
    if (line == 'status') {
      return 'volume: 70\nrepeat: 1\nrandom: 0\nplaylist: 5\n'
          'playlistlength: 2\nstate: play\nsong: 1\nsongid: 9\n'
          'elapsed: 12.500\nduration: 200.000\nOK\n';
    }
    if (line.startsWith('lsinfo')) {
      return 'directory: Rock\nLast-Modified: 2026-01-01T00:00:00Z\n'
          'file: a "b".mp3\nTime: 61\nduration: 61.2\nTitle: Şarkı\nArtist: X\n'
          'OK\n';
    }
    if (line.startsWith('save "var"')) {
      return 'ACK [56@0] {save} Bu adla bir çalma listesi zaten var\n';
    }
    return 'OK\n';
  }
}

void main() {
  late FakeServer fake;
  late MpdClient client;

  setUp(() async {
    fake = FakeServer();
    await fake.start();
    final t = await TcpTransport.connect('127.0.0.1', fake.server.port);
    client = await MpdClient.connect(t);
  });

  tearDown(() async {
    await client.close();
    await fake.server.close();
  });

  test('karşılama ve status ayrıştırma', () async {
    expect(client.serverVersion, '0.23.5');
    final st = await client.status();
    expect(st.state, PlayerState.play);
    expect(st.volume, 70);
    expect(st.repeat, isTrue);
    expect(st.songId, 9);
    expect(st.elapsed, 12.5);
    expect(st.duration, 200);
  });

  test('lsinfo dosya ve klasörleri ayrıştırır', () async {
    final e = await client.lsinfo('');
    expect(e.length, 2);
    expect(e[0].type, EntryType.directory);
    expect(e[0].name, 'Rock');
    expect(e[1].type, EntryType.file);
    expect(e[1].displayTitle, 'Şarkı');
    expect(e[1].duration, closeTo(61.2, 0.01));
    expect(fake.commands.last, 'lsinfo ""');
  });

  test('argümanlar tırnaklanır ve kaçış uygulanır', () async {
    await client.add(r'Klasör/a "b" \c.mp3');
    expect(fake.commands.last, r'add "Klasör/a \"b\" \\c.mp3"');
  });

  test('ACK hatası istisna olarak gelir', () async {
    await expectLater(
      client.save('var'),
      throwsA(isA<MpdAckException>()
          .having((e) => e.code, 'code', MpdAckException.exist)),
    );
    // Bağlantı hâlâ kullanılabilir
    expect((await client.status()).volume, 70);
  });

  test('upload ham veriyi gönderir ve ardından komutlar çalışır', () async {
    final data = List<int>.generate(200000, (i) => i % 251);
    final progress = <int>[];
    await client.upload(
      'Yeni/şarkı.mp3',
      data.length,
      Stream.fromIterable([data.sublist(0, 70000), data.sublist(70000)]),
      onProgress: progress.add,
    );
    expect(fake.uploads['Yeni/şarkı.mp3'], data);
    expect(progress.last, data.length);
    expect((await client.status()).state, PlayerState.play);
  });

  test('eşzamanlı komutlar sırayla işlenir', () async {
    final results = await Future.wait([
      client.status(),
      client.lsinfo('Rock'),
      client.status(),
    ]);
    expect(results[0], isA<MpdStatus>());
    expect(results[1], isA<List<MpdEntry>>());
    expect(results[2], isA<MpdStatus>());
  });
}
