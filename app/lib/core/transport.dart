import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';

/// Sunucuya giden çift yönlü bayt akışı. TCP (WiFi) ve Bluetooth RFCOMM
/// aynı protokolü taşır.
abstract class Transport {
  Stream<Uint8List> get input;
  Future<void> write(List<int> data);
  Future<void> close();
  String get description;
}

class TcpTransport implements Transport {
  TcpTransport._(this._socket, this.description);

  final Socket _socket;
  @override
  final String description;

  static Future<TcpTransport> connect(String host, int port,
      {Duration timeout = const Duration(seconds: 8)}) async {
    final socket = await Socket.connect(host, port, timeout: timeout);
    socket.setOption(SocketOption.tcpNoDelay, true);
    return TcpTransport._(socket, '$host:$port');
  }

  @override
  Stream<Uint8List> get input => _socket;

  @override
  Future<void> write(List<int> data) async {
    _socket.add(data);
    await _socket.flush();
  }

  @override
  Future<void> close() async {
    try {
      await _socket.close();
    } catch (_) {}
    _socket.destroy();
  }
}

class BluetoothDeviceInfo {
  const BluetoothDeviceInfo(this.name, this.address);
  final String name;
  final String address;
}

/// Android yerel kodu (MainActivity.kt) üzerinden Bluetooth RFCOMM/SPP.
class BluetoothTransport implements Transport {
  BluetoothTransport._(this.description);

  static const _method = MethodChannel('muzikhub/bluetooth');
  static const _events = EventChannel('muzikhub/bluetooth/data');

  @override
  final String description;

  final _controller = StreamController<Uint8List>();
  StreamSubscription? _sub;

  static bool get isSupported => Platform.isAndroid;

  static Future<bool> ensurePermissions() async {
    if (!isSupported) return false;
    return await _method.invokeMethod<bool>('ensurePermissions') ?? false;
  }

  static Future<bool> isEnabled() async {
    if (!isSupported) return false;
    return await _method.invokeMethod<bool>('isEnabled') ?? false;
  }

  /// Eşleştirilmiş (bonded) cihazlar.
  static Future<List<BluetoothDeviceInfo>> bondedDevices() async {
    if (!isSupported) return const [];
    if (!await ensurePermissions()) {
      throw Exception('Bluetooth izni verilmedi');
    }
    final list = await _method.invokeListMethod<Map>('bondedDevices') ?? [];
    return list
        .map((m) => BluetoothDeviceInfo(
            (m['name'] as String?) ?? '?', m['address'] as String))
        .toList();
  }

  static Future<BluetoothTransport> connect(String address, String name) async {
    if (!isSupported) {
      throw Exception('Bluetooth bu platformda desteklenmiyor');
    }
    if (!await ensurePermissions()) {
      throw Exception('Bluetooth izni verilmedi');
    }
    if (!await isEnabled()) {
      throw Exception('Bluetooth kapalı');
    }
    final t = BluetoothTransport._('$name ($address)');
    // Olay akışına bağlanmadan önce dinlemeye başla ki ilk baytlar kaybolmasın.
    t._sub = _events.receiveBroadcastStream().listen(
      (data) {
        if (data is Uint8List) t._controller.add(data);
      },
      onError: (Object e) {
        t._controller.addError(e);
        t._controller.close();
      },
      onDone: () => t._controller.close(),
    );
    try {
      await _method.invokeMethod('connect', {'address': address});
    } catch (e) {
      await t._sub?.cancel();
      rethrow;
    }
    return t;
  }

  @override
  Stream<Uint8List> get input => _controller.stream;

  @override
  Future<void> write(List<int> data) async {
    // Platform kanalı mesajlarını makul boyutta tut.
    const chunk = 32 * 1024;
    for (var i = 0; i < data.length; i += chunk) {
      final end = i + chunk < data.length ? i + chunk : data.length;
      await _method.invokeMethod(
          'write', Uint8List.fromList(data.sublist(i, end)));
    }
  }

  @override
  Future<void> close() async {
    try {
      await _method.invokeMethod('disconnect');
    } catch (_) {}
    await _sub?.cancel();
    if (!_controller.isClosed) await _controller.close();
  }
}
