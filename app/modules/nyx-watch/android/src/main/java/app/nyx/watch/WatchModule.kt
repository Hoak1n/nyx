package app.nyx.watch

import android.content.Intent
import android.os.Build
import android.view.WindowManager
import expo.modules.kotlin.exception.Exceptions
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

class WatchModule : Module() {
  private val context get() = appContext.reactContext ?: throw Exceptions.ReactContextLost()

  override fun definition() = ModuleDefinition {
    Name("NyxWatch")

    Function("running") { WatchService.running }

    /** Только пока приложение на экране: из фона Android такую службу запустить не даёт. */
    Function("start") { title: String, text: String ->
      val i = Intent(context, WatchService::class.java).putExtra("title", title).putExtra("text", text)
      try {
        if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(i) else context.startService(i)
        true
      } catch (e: Exception) {
        false
      }
    }

    Function("update") { title: String, text: String, pct: Int -> WatchService.update(context, title, text, pct) }

    /** Миллисекунды с включения телефона, вместе со сном: их, в отличие от часов, не переведёшь. */
    Function("uptime") { android.os.SystemClock.elapsedRealtime().toDouble() }

    /** Прятать содержимое в списке недавних. До Android 13 так умеет только полный запрет снимков окна. */
    Function("hidePreview") { on: Boolean ->
      val a = appContext.currentActivity
      a?.runOnUiThread {
        if (Build.VERSION.SDK_INT >= 33) a.setRecentsScreenshotEnabled(!on)
        else if (on) a.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        else a.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
      }
      a != null
    }

    Function("stop") { context.stopService(Intent(context, WatchService::class.java)) }
  }
}
