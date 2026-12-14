package io.github.kiramei.baas_tauri

import android.content.Context
import android.os.ParcelFileDescriptor
import android.os.Handler
import android.os.Looper
import android.util.Base64
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.io.BufferedInputStream
import java.io.BufferedOutputStream
import java.io.File
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.URLDecoder
import java.nio.charset.StandardCharsets
import java.security.SecureRandom
import java.util.concurrent.Executors

/** Authenticated loopback adapter used by the embedded Python automation runtime. */
object BaasLocalDeviceServer {
  private const val TAG = "BaasLocalDeviceServer"
  private const val PORT_FILE = "android-local-device-port"
  private const val TOKEN_HEADER = "x-baas-token"
  private const val TOKEN_FILE = "android-local-device-token"
  private val lock = Any()

  @Volatile private var serverSocket: ServerSocket? = null
  @Volatile private var authToken = ""
  @Volatile private var preparedVideoStream: ParcelFileDescriptor? = null
  private val clients = Executors.newCachedThreadPool { runnable ->
    Thread(runnable, "baas-local-device-client").apply { isDaemon = true }
  }

  fun start(context: Context): Int {
    serverSocket?.let { return it.localPort }
    synchronized(lock) {
      serverSocket?.let { return it.localPort }
      val appContext = context.applicationContext
      authToken = loadOrCreateToken(appContext)
      // Do not compete with the desktop atx-agent on 7912. The Python service
      // can outlive the UI process, so publish each new binding atomically.
      val socket = ServerSocket()
      try {
        socket.bind(InetSocketAddress(InetAddress.getByName("127.0.0.1"), 0))
        val pending = File(appContext.filesDir, "$PORT_FILE.tmp")
        pending.writeText(socket.localPort.toString())
        if (!pending.renameTo(File(appContext.filesDir, PORT_FILE))) {
          throw java.io.IOException("Could not publish the local device port")
        }
      } catch (error: Exception) {
        socket.close()
        throw error
      }
      serverSocket = socket
      Thread({ acceptLoop(appContext, socket) }, "baas-local-device-server").apply {
        isDaemon = true
        start()
      }
      return socket.localPort
    }
  }

  fun videoStreamAccess(context: Context): Pair<String, String> {
    val port = start(context)
    return "http://127.0.0.1:$port/game-stream" to authToken
  }

  /** Establishes the Binder stream on the caller thread; HTTP workers only forward its bytes. */
  fun prepareVideoStream(context: Context, fps: Int, bitrate: Int): Pair<String, String> {
    start(context)
    synchronized(lock) {
      runCatching { preparedVideoStream?.close() }
      preparedVideoStream = ShizukuController.openVideoStream(context, fps, bitrate)
    }
    return videoStreamAccess(context)
  }

  private fun loadOrCreateToken(context: Context): String {
    val tokenFile = File(context.filesDir, TOKEN_FILE)
    tokenFile.takeIf { it.isFile }?.readText()?.trim()?.takeIf { it.length >= 32 }?.let { return it }
    val bytes = ByteArray(32).also { SecureRandom().nextBytes(it) }
    val token = Base64.encodeToString(bytes, Base64.NO_WRAP or Base64.URL_SAFE)
    tokenFile.writeText(token)
    tokenFile.setReadable(false, false)
    tokenFile.setWritable(false, false)
    tokenFile.setReadable(true, true)
    tokenFile.setWritable(true, true)
    return token
  }

  private fun acceptLoop(context: Context, socket: ServerSocket) {
    while (!socket.isClosed) {
      try {
        val client = socket.accept()
        clients.execute { handleClient(context, client) }
      } catch (error: Exception) {
        if (!socket.isClosed) Log.e(TAG, "Loopback accept failed", error)
      }
    }
  }

  private fun handleClient(context: Context, client: Socket) {
    client.use { socket ->
      socket.soTimeout = 75_000
      val input = BufferedInputStream(socket.getInputStream())
      val output = BufferedOutputStream(socket.getOutputStream())
      try {
        val requestLine = readLine(input) ?: return
        val requestParts = requestLine.split(' ', limit = 3)
        if (requestParts.size < 2) return
        val method = requestParts[0]
        val requestTarget = requestParts[1]
        val path = requestTarget.substringBefore('?')
        val headers = linkedMapOf<String, String>()
        while (true) {
          val line = readLine(input) ?: break
          if (line.isEmpty()) break
          val separator = line.indexOf(':')
          if (separator > 0) {
            headers[line.substring(0, separator).trim().lowercase()] = line.substring(separator + 1).trim()
          }
        }
        val length = headers["content-length"]?.toIntOrNull()?.coerceIn(0, 16 * 1024 * 1024) ?: 0
        val body = ByteArray(length)
        var offset = 0
        while (offset < length) {
          val count = input.read(body, offset, length - offset)
          if (count < 0) break
          offset += count
        }

        when {
          method == "OPTIONS" -> writeEmptyResponse(output, 204)
          method == "GET" && path == "/version" -> writeResponse(output, 200, "text/plain", "baas-shizuku-display-1")
          headers[TOKEN_HEADER] != authToken -> writeJson(output, 403, JSONObject().put("error", "forbidden"))
          method == "GET" && path == "/game-stream" -> streamVideo(context, output)
          method == "GET" && path == "/info" -> writeJson(output, 200, deviceInfo(context))
          method == "POST" && path == "/jsonrpc/0" -> writeJson(
            output,
            200,
            handleJsonRpc(context, JSONObject(String(body, 0, offset, StandardCharsets.UTF_8))),
          )
          method == "POST" && path == "/shell" -> writeJson(
            output,
            200,
            handleShell(context, String(body, 0, offset, StandardCharsets.UTF_8)),
          )
          else -> writeJson(output, 404, JSONObject().put("error", "not found"))
        }
      } catch (error: Exception) {
        Log.e(TAG, "Loopback request failed", error)
        runCatching { writeJson(output, 500, JSONObject().put("error", error.message ?: "request failed")) }
      }
    }
  }

  private fun streamVideo(context: Context, output: BufferedOutputStream) {
    val descriptor = synchronized(lock) {
      preparedVideoStream?.also { preparedVideoStream = null }
        ?: throw IllegalStateException("The Android video stream has not been prepared")
    }
    try {
      output.write(
        ("HTTP/1.1 200 OK\r\n" +
          "Content-Type: application/x-baas-h264\r\n" +
          "Cache-Control: no-store\r\n" +
          "Access-Control-Allow-Origin: *\r\n" +
          "Connection: close\r\n\r\n")
          .toByteArray(StandardCharsets.US_ASCII)
      )
      output.flush()
      ParcelFileDescriptor.AutoCloseInputStream(descriptor).use { input ->
        val buffer = ByteArray(64 * 1024)
        while (true) {
          val count = input.read(buffer)
          if (count < 0) break
          output.write(buffer, 0, count)
          output.flush()
        }
      }
    } finally {
      runCatching { descriptor.close() }
      Handler(Looper.getMainLooper()).post {
        runCatching { ShizukuController.closeVideoStream(context) }
      }
    }
  }

  private fun handleJsonRpc(context: Context, request: JSONObject): JSONObject {
    val response = JSONObject().put("jsonrpc", "2.0").put("id", request.opt("id"))
    return try {
      val params = request.optJSONArray("params") ?: JSONArray()
      val result: Any = when (val method = request.getString("method")) {
        "deviceInfo" -> deviceInfo(context)
        "takeScreenshot" -> ShizukuController.captureVirtualDisplay(context).ifBlank {
          throw IllegalStateException("The Shizuku virtual display has not produced a frame yet")
        }
        "click" -> requireGesture(
          ShizukuController.gesture(context, params.getInt(0), params.getInt(1), params.getInt(0), params.getInt(1), 50)
        )
        "swipe" -> requireGesture(
          ShizukuController.gesture(
            context,
            params.getInt(0),
            params.getInt(1),
            params.getInt(2),
            params.getInt(3),
            (params.optInt(4, 20) * 5).coerceIn(1, 10_000),
          )
        )
        "pressKey" -> executeKey(context, keyCodeFor(params.optString(0)))
        "pinchIn", "pinchOut" -> requireGesture(
          ShizukuController.pinch(context, method == "pinchIn", params.optInt(0, 50), (params.optInt(1, 30) * 5).coerceIn(1, 10_000))
        )
        "pressKeyCode" -> executeKey(context, params.getInt(0))
        "wakeUp" -> executeKey(context, 224)
        "sleep" -> executeKey(context, 223)
        "appStart" -> ShizukuController.launchPackageOnDisplay(context, params.getString(0), ShizukuController.virtualDisplayId(context))
        "dumpWindowHierarchy" -> "<?xml version=\"1.0\" encoding=\"UTF-8\"?><hierarchy rotation=\"0\"/>"
        else -> throw IllegalArgumentException("Unsupported local-device method: $method")
      }
      response.put("result", result)
    } catch (error: Exception) {
      response.put(
        "error",
        JSONObject().put("code", -32000).put("message", error.message ?: "local-device request failed"),
      )
    }
  }

  private fun deviceInfo(context: Context): JSONObject {
    val displayId = ShizukuController.virtualDisplayId(context)
    if (displayId < 0) throw IllegalStateException("The Shizuku virtual display is not running")
    val size = ShizukuController.virtualDisplaySize(context)
    val (captured, presented) = ShizukuController.nativeFrameCounts(context)
    return JSONObject()
      .put("currentPackageName", ShizukuController.topGamePackage(context))
      .put("displayWidth", size[0])
      .put("displayHeight", size[1])
      .put("display", JSONObject().put("width", size[0]).put("height", size[1]))
      .put("screenOn", true)
      .put("capturedFrames", captured)
      .put("presentedFrames", presented)
  }

  private fun handleShell(context: Context, encodedBody: String): JSONObject {
    val args = encodedBody.split('&').associate { entry ->
      val separator = entry.indexOf('=')
      val key = if (separator >= 0) entry.substring(0, separator) else entry
      val value = if (separator >= 0) entry.substring(separator + 1) else ""
      URLDecoder.decode(key, "UTF-8") to URLDecoder.decode(value, "UTF-8")
    }
    val command = args["command"]?.trim().orEmpty()
    if (command.isEmpty()) return JSONObject().put("output", "").put("exitCode", 0)
    return try {
      JSONObject().put("output", ShizukuController.execute(context, command)).put("exitCode", 0)
    } catch (error: Exception) {
      JSONObject().put("output", error.message ?: "command failed").put("exitCode", 1)
    }
  }

  private fun executeKey(context: Context, keyCode: Int): Boolean {
    return ShizukuController.keyEvent(context, keyCode.coerceIn(0, 300))
  }

  private fun keyCodeFor(name: String): Int = when (name.lowercase()) {
    "home" -> 3
    "back" -> 4
    "menu" -> 82
    "power" -> 26
    "enter" -> 66
    "recent", "recent_apps" -> 187
    "volume_up" -> 24
    "volume_down" -> 25
    else -> throw IllegalArgumentException("Unsupported Android key: $name")
  }

  private fun requireGesture(success: Boolean): Boolean {
    if (!success) throw IllegalStateException("Shizuku could not control the game display")
    return true
  }

  private fun readLine(input: BufferedInputStream): String? {
    val bytes = ArrayList<Byte>()
    while (bytes.size < 16_384) {
      val value = input.read()
      if (value < 0) return if (bytes.isEmpty()) null else bytes.toByteArray().toString(StandardCharsets.UTF_8)
      if (value == '\n'.code) break
      if (value != '\r'.code) bytes.add(value.toByte())
    }
    return bytes.toByteArray().toString(StandardCharsets.UTF_8)
  }

  private fun writeJson(output: BufferedOutputStream, status: Int, value: JSONObject) {
    writeResponse(output, status, "application/json", value.toString())
  }

  private fun writeResponse(output: BufferedOutputStream, status: Int, contentType: String, body: String) {
    val payload = body.toByteArray(StandardCharsets.UTF_8)
    val reason = when (status) {
      200 -> "OK"
      403 -> "Forbidden"
      404 -> "Not Found"
      else -> "Internal Server Error"
    }
    output.write(
      ("HTTP/1.1 $status $reason\r\nContent-Type: $contentType\r\nContent-Length: ${payload.size}\r\n" +
        "Access-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n"
      )
        .toByteArray(StandardCharsets.US_ASCII)
    )
    output.write(payload)
    output.flush()
  }

  private fun writeEmptyResponse(output: BufferedOutputStream, status: Int) {
    output.write(
      ("HTTP/1.1 $status No Content\r\nContent-Length: 0\r\n" +
        "Access-Control-Allow-Origin: *\r\n" +
        "Access-Control-Allow-Headers: $TOKEN_HEADER\r\n" +
        "Access-Control-Allow-Methods: GET, OPTIONS\r\nConnection: close\r\n\r\n"
      )
        .toByteArray(StandardCharsets.US_ASCII)
    )
    output.flush()
  }
}
