package io.github.kiramei.baas_tauri

import android.app.Application
import android.content.Context
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import java.util.UUID

class BaasApplication : Application() {
  companion object {
    private var launchStarted = false

    // Publish before Tauri and the foreground service race to start. Only the
    // UI process calls this, once even when Android recreates its Activity.
    @Synchronized fun beginLaunch(context: Context) {
      if (launchStarted) return
      runCatching {
        val root = File(context.filesDir, "logs")
        val logs = File(root, "launches")
        logs.mkdirs()
        val format = SimpleDateFormat("yyyyMMdd-HHmmss-SSS", Locale.US)
        format.timeZone = TimeZone.getTimeZone("UTC")
        val name = "baas-${format.format(Date())}-${UUID.randomUUID().toString().take(8)}.log"
        File(logs, name).writeText("+00:00:00.000 [android] Client launch ${BuildConfig.VERSION_NAME}\n")
        val marker = File(root, ".active-launch.tmp")
        marker.writeText(name)
        check(marker.renameTo(File(root, ".active-launch")))
        launchStarted = true
      }.onFailure { android.util.Log.w("BAAS", "Could not open launch log", it) }
    }
  }
}
