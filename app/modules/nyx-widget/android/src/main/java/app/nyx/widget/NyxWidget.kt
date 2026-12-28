package app.nyx.widget

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.format.DateFormat
import android.widget.RemoteViews
import android.widget.Toast
import java.util.Date

/** Виджет главного экрана: температура ПК, «Обновить» и «Заблокировать». */
class NyxWidget : AppWidgetProvider() {
  override fun onUpdate(c: Context, m: AppWidgetManager, ids: IntArray) {
    draw(c)
    AskJob.run(c, AskJob.QUIET)
  }

  override fun onReceive(c: Context, i: Intent) {
    when (i.action) {
      REFRESH -> refresh(c)
      LOCK -> lock(c, false)
      else -> super.onReceive(c, i)
    }
  }

  companion object {
    private const val REFRESH = "app.nyx.widget.REFRESH"
    private const val LOCK = "app.nyx.widget.LOCK"
    private const val ARM_MS = 6_000L
    private const val STUCK_MS = 60_000L

    private fun refresh(c: Context) {
      val conn = Store.load(c) ?: return open(c)
      val t = conn.getJSONObject("texts")
      if (offline(c)) { Store.temps(c, null, null, t.getString("silent")); draw(c); return }
      Store.say(c, t.getString("asking"), true)
      draw(c)
      AskJob.run(c, AskJob.STATUS)
    }

    /** Сети нет вовсе: задача ждала бы её, а кнопка висела бы на «Блокирую…». */
    private fun offline(c: Context) = (c.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager).activeNetwork == null

    /** Общее для виджета и кнопки в шторке. */
    fun lock(c: Context, toast: Boolean) {
      val conn = Store.load(c) ?: return open(c)
      val t = conn.getJSONObject("texts")
      val now = SystemClock.elapsedRealtime()
      if (conn.optBoolean("ask") && now - Store.armed > ARM_MS) {
        val before = Store.face(c)
        Store.armed = now
        Store.say(c, t.getString("again"), true)
        val shown = Store.face(c).at
        draw(c)
        if (toast) Toast.makeText(c, t.getString("again"), Toast.LENGTH_SHORT).show()     // на кнопке в шторке подпись видна не везде
        Handler(Looper.getMainLooper()).postDelayed({
          if (Store.armed == now) {                             // второго нажатия не было
            Store.armed = 0
            if (Store.face(c).at == shown) { Store.back(c, before); draw(c) }      // а свежий ответ ПК не затираем
          }
        }, ARM_MS)
        return
      }
      Store.armed = 0
      if (offline(c)) {
        Store.temps(c, null, null, t.getString("silent"))
        draw(c)
        if (toast) Toast.makeText(c, t.getString("silent"), Toast.LENGTH_LONG).show()
        return
      }
      Store.say(c, t.getString("locking"), true)
      draw(c)
      AskJob.run(c, AskJob.LOCK, toast)
    }

    private fun open(c: Context) {
      draw(c)
      c.packageManager.getLaunchIntentForPackage(c.packageName)?.let {
        try { c.startActivity(it.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) } catch (e: Exception) { /* из фона не дали — подсказка есть на виджете */ }
      }
    }

    fun ids(c: Context): IntArray = AppWidgetManager.getInstance(c)?.getAppWidgetIds(ComponentName(c, NyxWidget::class.java)) ?: IntArray(0)

    private fun color(t: Int?, hot: Int, crit: Int) = when {
      t == null -> 0xFF6E6390
      t >= crit -> 0xFFFF8A7A
      t >= hot -> 0xFFF5C451
      else -> 0xFFF7F2FF
    }.toInt()

    /** Цвета кольца — те же пороги. */
    private fun ring(c: Context, t: Int?, hot: Int, crit: Int) = when {
      t != null && t >= crit -> Art.ring(c, t, 0xFFFF5C8A.toInt(), 0xFFFF8A7A.toInt())
      t != null && t >= hot -> Art.ring(c, t, 0xFFFF9F43.toInt(), 0xFFF5C451.toInt())
      else -> Art.ring(c, t, 0xFF8B3DF5.toInt(), 0xFFF07AFB.toInt())
    }

    private fun mood(c: Context, f: Store.Face): Mood {
      val t = Store.load(c)?.optJSONObject("texts") ?: return Mood.SLEEP
      val cpu = f.cpu ?: 0
      val gpu = f.gpu ?: 0
      return when {
        f.busy -> if (stuck(f)) Mood.SLEEP else Mood.LOOK
        f.line == t.optString("locked") -> Mood.HAPPY
        f.line == t.optString("denied") || f.line == t.optString("failed") || f.line == t.optString("unpaired") -> Mood.CROSS
        f.line == t.optString("silent") -> Mood.SLEEP
        cpu >= 94 || gpu >= 86 -> Mood.WOW
        cpu >= 88 || gpu >= 80 -> Mood.CROSS
        else -> Mood.CALM
      }
    }

    /** Систему прервали на полуслове. */
    private fun stuck(f: Store.Face) = f.busy && Math.abs(System.currentTimeMillis() - f.at) > STUCK_MS

    /** Строка под температурой: «Ноутбук · 12:41». */
    fun line(c: Context): String {
      val conn = Store.load(c) ?: return c.getString(R.string.nyx_open)
      val f = Store.face(c)
      if (f.at == 0L) return conn.optString("name", "Nyx")
      val stuck = stuck(f)
      if (f.busy && !stuck) return f.line
      val text = if (stuck) conn.getJSONObject("texts").getString("silent") else f.line
      return "$text · ${DateFormat.getTimeFormat(c).format(Date(f.at))}"
    }

    fun draw(c: Context) {
      LockTile.redraw()
      val ids = ids(c)
      if (ids.isEmpty()) return
      val f = Store.face(c)
      val tap = { action: String ->
        PendingIntent.getBroadcast(c, 0, Intent(c, NyxWidget::class.java).setAction(action), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
      }
      val v = RemoteViews(c.packageName, R.layout.nyx_widget)
      v.setTextViewText(R.id.nyx_cpu, f.cpu?.let { "$it°" } ?: "—")
      v.setTextViewText(R.id.nyx_gpu, f.gpu?.let { "$it°" } ?: "—")
      v.setTextColor(R.id.nyx_cpu, color(f.cpu, 88, 94))       // те же пороги, что в src/theme.js
      v.setTextColor(R.id.nyx_gpu, color(f.gpu, 80, 86))
      v.setImageViewBitmap(R.id.nyx_cpu_ring, ring(c, f.cpu, 88, 94))
      v.setImageViewBitmap(R.id.nyx_gpu_ring, ring(c, f.gpu, 80, 86))
      v.setImageViewBitmap(R.id.nyx_face, Art.cat(c, mood(c, f)))
      v.setTextViewText(R.id.nyx_line, line(c))
      // для тех, кому экран читает телефон: иначе прочтёт только «Обновить»
      v.setContentDescription(R.id.nyx_refresh, "CPU ${f.cpu?.let { "$it°" } ?: "—"}, GPU ${f.gpu?.let { "$it°" } ?: "—"}, ${line(c)}. ${c.getString(R.string.nyx_refresh)}")
      v.setOnClickPendingIntent(R.id.nyx_refresh, tap(REFRESH))
      v.setOnClickPendingIntent(R.id.nyx_lock, tap(LOCK))
      c.packageManager.getLaunchIntentForPackage(c.packageName)?.let {
        v.setOnClickPendingIntent(R.id.nyx_root, PendingIntent.getActivity(c, 0, it, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
      }
      AppWidgetManager.getInstance(c).updateAppWidget(ids, v)
    }
  }
}
