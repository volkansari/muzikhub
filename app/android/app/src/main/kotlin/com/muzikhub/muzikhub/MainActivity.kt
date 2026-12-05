package com.muzikhub.muzikhub

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothSocket
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.EventChannel
import io.flutter.plugin.common.MethodChannel
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.util.UUID
import java.util.concurrent.Executors

/**
 * Bluetooth Seri Port Profili (RFCOMM) köprüsü.
 *
 * MethodChannel "muzikhub/bluetooth": ensurePermissions, isEnabled, bondedDevices,
 * connect(address), write(bytes), disconnect.
 * EventChannel "muzikhub/bluetooth/data": gelen baytlar (ByteArray).
 */
class MainActivity : FlutterActivity() {
    companion object {
        private val SPP_UUID: UUID = UUID.fromString("00001101-0000-1000-8000-00805F9B34FB")
        private const val PERMISSION_REQUEST = 4711
    }

    private val main = Handler(Looper.getMainLooper())
    private val ioExecutor = Executors.newSingleThreadExecutor()
    private val writeExecutor = Executors.newSingleThreadExecutor()

    @Volatile private var socket: BluetoothSocket? = null
    @Volatile private var output: OutputStream? = null
    private var eventSink: EventChannel.EventSink? = null
    private var pendingPermission: MethodChannel.Result? = null

    private val adapter: BluetoothAdapter?
        get() = (getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager)?.adapter

    private fun requiredPermissions(): Array<String> =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            arrayOf(Manifest.permission.BLUETOOTH_CONNECT)
        } else {
            emptyArray()
        }

    private fun hasPermissions(): Boolean = requiredPermissions().all {
        checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        val messenger = flutterEngine.dartExecutor.binaryMessenger

        EventChannel(messenger, "muzikhub/bluetooth/data").setStreamHandler(
            object : EventChannel.StreamHandler {
                override fun onListen(arguments: Any?, events: EventChannel.EventSink?) {
                    eventSink = events
                }

                override fun onCancel(arguments: Any?) {
                    eventSink = null
                }
            })

        MethodChannel(messenger, "muzikhub/bluetooth").setMethodCallHandler { call, result ->
            when (call.method) {
                "ensurePermissions" -> {
                    if (hasPermissions()) {
                        result.success(true)
                    } else if (pendingPermission != null) {
                        result.error("busy", "İzin isteği zaten bekliyor", null)
                    } else {
                        pendingPermission = result
                        requestPermissions(requiredPermissions(), PERMISSION_REQUEST)
                    }
                }
                "isEnabled" -> result.success(adapter?.isEnabled == true)
                "bondedDevices" -> bondedDevices(result)
                "connect" -> connect(call.argument<String>("address"), result)
                "write" -> write(call.arguments as? ByteArray, result)
                "disconnect" -> {
                    closeSocket()
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        }
    }

    override fun onRequestPermissionsResult(
        requestCode: Int, permissions: Array<out String>, grantResults: IntArray
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == PERMISSION_REQUEST) {
            val granted = grantResults.isNotEmpty() &&
                grantResults.all { it == PackageManager.PERMISSION_GRANTED }
            pendingPermission?.success(granted)
            pendingPermission = null
        }
    }

    @SuppressLint("MissingPermission")
    private fun bondedDevices(result: MethodChannel.Result) {
        val a = adapter
        if (a == null) {
            result.error("no_adapter", "Bu cihazda Bluetooth yok", null)
            return
        }
        if (!hasPermissions()) {
            result.error("permission", "Bluetooth izni yok", null)
            return
        }
        val list = a.bondedDevices.map {
            mapOf("name" to (it.name ?: it.address), "address" to it.address)
        }
        result.success(list)
    }

    @SuppressLint("MissingPermission")
    private fun connect(address: String?, result: MethodChannel.Result) {
        val a = adapter
        if (a == null || address == null) {
            result.error("no_adapter", "Bluetooth kullanılamıyor", null)
            return
        }
        closeSocket()
        ioExecutor.execute {
            try {
                val device = a.getRemoteDevice(address)
                a.cancelDiscovery()
                val s = openSocket(device)
                socket = s
                output = s.outputStream
                main.post { result.success(null) }
                readLoop(s, s.inputStream)
            } catch (e: Exception) {
                closeSocket()
                main.post { result.error("connect", "Bağlanılamadı: ${e.message}", null) }
            }
        }
    }

    /** Önce SDP (SPP UUID) ile, olmazsa kanal 1'e doğrudan bağlanmayı dener. */
    @SuppressLint("MissingPermission")
    private fun openSocket(device: android.bluetooth.BluetoothDevice): BluetoothSocket {
        val attempts = listOf<() -> BluetoothSocket>(
            { device.createRfcommSocketToServiceRecord(SPP_UUID) },
            { device.createInsecureRfcommSocketToServiceRecord(SPP_UUID) },
            {
                device.javaClass.getMethod("createRfcommSocket", Int::class.javaPrimitiveType)
                    .invoke(device, 1) as BluetoothSocket
            },
        )
        var last: Exception? = null
        for (make in attempts) {
            try {
                val s = make()
                s.connect()
                return s
            } catch (e: Exception) {
                last = e
            }
        }
        throw last ?: IOException("Bağlantı kurulamadı")
    }

    private fun readLoop(s: BluetoothSocket, input: InputStream) {
        val buf = ByteArray(8192)
        try {
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                val chunk = buf.copyOf(n)
                main.post { eventSink?.success(chunk) }
            }
        } catch (_: IOException) {
        }
        if (socket === s) {
            closeSocket()
            main.post { eventSink?.endOfStream() }
        }
    }

    private fun write(data: ByteArray?, result: MethodChannel.Result) {
        val out = output
        if (out == null || data == null) {
            result.error("not_connected", "Bluetooth bağlı değil", null)
            return
        }
        writeExecutor.execute {
            try {
                out.write(data)
                out.flush()
                main.post { result.success(null) }
            } catch (e: IOException) {
                main.post { result.error("write", e.message, null) }
            }
        }
    }

    private fun closeSocket() {
        val s = socket
        socket = null
        output = null
        try {
            s?.close()
        } catch (_: IOException) {
        }
    }

    override fun onDestroy() {
        closeSocket()
        ioExecutor.shutdownNow()
        writeExecutor.shutdownNow()
        super.onDestroy()
    }
}
