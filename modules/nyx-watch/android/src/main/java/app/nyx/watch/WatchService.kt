package app.nyx.watch

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import com.facebook.react.HeadlessJsTaskService
import com.facebook.react.bridge.Arguments
import com.facebook.react.jstasks.HeadlessJsTaskConfig

/**
 * Пока Steam качает: уведомление с ходом загрузки держит приложение живым, а само слежение идёт в JS
 * (src/steamWatch.js). Загрузка кончилась — JS-задача завершается, и служба останавливается сама.
 */
class WatchService : HeadlessJsTaskService() {
  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val first = !running
    running = true
    try {
      val n = build(this, intent?.getStringExtra("title") ?: "Steam", intent?.getStringExtra("text") ?: "", -1)
      if (Build.VERSION.SDK_INT >= 29) startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC) else startForeground(ID, n)
      if (first) super.onStartCommand(intent, flags, startId)
    } catch (e: Exception) {
      stopSelf()                       // Android не разрешил — останется обычная проверка раз в 15 минут
    }
    return START_NOT_STICKY            // систему не просим поднимать нас заново
  }

  override fun getTaskConfig(intent: Intent?) = HeadlessJsTaskConfig(TASK, Arguments.createMap(), 0, true)

  // Android 15+: такая служба живёт не больше 6 часов в сутки
  override fun onTimeout(startId: Int, fgsType: Int) = stopSelf()

  override fun onDestroy() {
    running = false
    super.onDestroy()
  }

  companion object {
    const val TASK = "NyxSteam"
    const val ID = 7301
    private const val CHANNEL = "steam-progress"

    @Volatile var running = false
      private set

    /** pct < 0 — полоска без процентов. */
    fun build(c: Context, title: String, text: String, pct: Int): Notification {
      val m = c.getSystemService(NotificationManager::class.java)
      if (Build.VERSION.SDK_INT >= 26 && m.getNotificationChannel(CHANNEL) == null) {
        m.createNotificationChannel(NotificationChannel(CHANNEL, "Steam", NotificationManager.IMPORTANCE_LOW))   // без звука
      }
      @Suppress("DEPRECATION")
      val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(c, CHANNEL) else Notification.Builder(c)
      c.packageManager.getLaunchIntentForPackage(c.packageName)?.let {
        b.setContentIntent(PendingIntent.getActivity(c, 0, it, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
      }
      return b.setSmallIcon(R.drawable.nyx_cat).setColor(0xFFA855F7.toInt()).setContentTitle(title).setContentText(text)
        .setOngoing(true).setOnlyAlertOnce(true).setShowWhen(false).setProgress(100, maxOf(pct, 0), pct < 0).build()
    }

    fun update(c: Context, title: String, text: String, pct: Int) {
      if (running) c.getSystemService(NotificationManager::class.java).notify(ID, build(c, title, text, pct))
    }
  }
}
