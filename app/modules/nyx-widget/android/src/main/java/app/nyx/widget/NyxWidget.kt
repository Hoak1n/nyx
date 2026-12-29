package app.nyx.widget

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.net.ConnectivityManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.format.DateFormat
import android.util.SizeF
import android.util.TypedValue
import android.view.View
import android.widget.RemoteViews
import android.widget.Toast
import java.util.Date

/** Виджет главного экрана: температура ПК, «Обновить» и «Заблокировать». */
open class NyxWidget : AppWidgetProvider() {
  override fun onUpdate(c: Context, m: AppWidgetManager, ids: IntArray) {
    draw(c)
    AskJob.run(c, AskJob.QUIET)
  }

  /** Поставили первый виджет: один раз говорим, что на температуру можно нажать. */
  override fun onEnabled(c: Context) {
    val text = Store.load(c)?.optJSONObject("texts")?.optString("hint")?.ifEmpty { null } ?: c.getString(R.string.nyx_hint)
    if (Store.firstTime(c)) Toast.makeText(c.applicationContext, text, Toast.LENGTH_LONG).show()
  }

  override fun onAppWidgetOptionsChanged(c: Context, m: AppWidgetManager, id: Int, o: Bundle) {
    if (Build.VERSION.SDK_INT < 31) draw(c)       // дальше вид под размер выбирает сам Android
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
    private const val TALL = 160        // с такой высоты, dp, помещается высокий вид
    private const val WIDE = 296            // с такой ширины рядом с котом помещается «Обновлено»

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

    fun ids(c: Context): IntArray {
      val m = AppWidgetManager.getInstance(c) ?: return IntArray(0)
      return m.getAppWidgetIds(ComponentName(c, NyxWidget::class.java)) + m.getAppWidgetIds(ComponentName(c, NyxWidgetBig::class.java))
    }

    private fun color(t: Int?, hot: Int, crit: Int, s: Skin) = when {
      t == null -> if (s.tint == 0) 0xFF6E6390 else 0x90000000 or (s.label.toLong() and 0xFFFFFF)
      t >= crit -> 0xFFFF8A7A
      t >= hot -> 0xFFF5C451
      else -> 0xFFF7F2FF
    }.toInt()

    /** Полоска: от 20 до 100°, цвет — по тем же порогам. */
    private fun bar(v: RemoteViews, id: Int, t: Int?, hot: Int, crit: Int, s: Skin) {
      v.setImageViewResource(id, if (t != null && t >= crit) R.drawable.nyx_bar_crit else if (t != null && t >= hot) R.drawable.nyx_bar_hot else s.bar)
      v.setInt(id, "setBackgroundResource", s.track)
      v.setInt(id, "setImageLevel", if (t == null) 0 else ((t - 20) * 125).coerceIn(600, 10000))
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

    /** Что сказать словами; пусто — всё в порядке, и температура говорит сама за себя. */
    private fun words(c: Context, f: Store.Face): String {
      val conn = Store.load(c) ?: return c.getString(R.string.nyx_open)
      if (stuck(f)) return conn.getJSONObject("texts").getString("silent")
      return if (f.line == conn.optString("name", "Nyx")) "" else f.line
    }

    /** narrow — «Обновлено» целиком не поместится. */
    private fun build(c: Context, layout: Int, f: Store.Face, s: Skin, face: Bitmap, narrow: Boolean = false): RemoteViews {
      val tap = { action: String ->
        PendingIntent.getBroadcast(c, 0, Intent(c, NyxWidget::class.java).setAction(action), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
      }
      val v = RemoteViews(c.packageName, layout)
      val cpu = f.cpu?.let { "$it°" } ?: "—"
      val gpu = f.gpu?.let { "$it°" } ?: "—"
      val words = words(c, f)
      val time = if (f.at == 0L) "" else DateFormat.format(if (DateFormat.is24HourFormat(c)) "HH:mm" else "h:mm", Date(f.at)).toString()
      v.setTextViewText(R.id.nyx_cpu, cpu)
      v.setTextViewText(R.id.nyx_gpu, gpu)
      v.setTextColor(R.id.nyx_cpu, color(f.cpu, 88, 94, s))       // те же пороги, что в src/theme.js
      v.setTextColor(R.id.nyx_gpu, color(f.gpu, 80, 86, s))
      bar(v, R.id.nyx_cpu_bar, f.cpu, 88, 94, s)
      bar(v, R.id.nyx_gpu_bar, f.gpu, 80, 86, s)
      v.setInt(R.id.nyx_root, "setBackgroundResource", s.bg)
      v.setInt(R.id.nyx_lock, "setBackgroundResource", s.btn)
      v.setInt(R.id.nyx_stars, "setColorFilter", s.tint)
      for (id in intArrayOf(R.id.nyx_cpu_name, R.id.nyx_gpu_name)) v.setTextColor(id, s.label)
      v.setTextColor(R.id.nyx_time, s.time)
      v.setImageViewBitmap(R.id.nyx_face, face)
      val texts = Store.load(c)?.optJSONObject("texts")
      val say = { key: String, res: Int -> (texts?.optString(key)?.ifEmpty { null } ?: c.getString(res)).replace("{0}", time) }
      if (layout == R.layout.nyx_widget) {
        v.setTextViewText(R.id.nyx_time, if (time.isEmpty()) "" else say("short", R.string.nyx_short))
        // в низкой клетке полоски и слова вместе не помещаются
        val bars = if (words.isEmpty()) View.VISIBLE else View.GONE
        v.setViewVisibility(R.id.nyx_cpu_bar, bars)
        v.setViewVisibility(R.id.nyx_gpu_bar, bars)
        v.setTextViewTextSize(R.id.nyx_cpu, TypedValue.COMPLEX_UNIT_DIP, if ((f.cpu ?: 0) > 99) 19f else 25f)
        v.setTextViewTextSize(R.id.nyx_gpu, TypedValue.COMPLEX_UNIT_DIP, if ((f.gpu ?: 0) > 99) 19f else 25f)
      }
      if (layout == R.layout.nyx_widget_big) {
        v.setImageViewResource(R.id.nyx_paws, s.paws)
        v.setInt(R.id.nyx_arrow, "setColorFilter", s.tint)
        v.setTextViewText(R.id.nyx_time, if (time.isEmpty()) "" else if (narrow) say("short", R.string.nyx_short).replace(" ", "\n") else say("fresh", R.string.nyx_fresh) + "\n" + say("at", R.string.nyx_at))
        // говорит сама кнопка: «Блокирую…», «Нажми ещё раз», «ПК не отвечает»
        val lock = Store.load(c)?.optJSONObject("texts")?.optString("lockShort")?.ifEmpty { null } ?: c.getString(R.string.nyx_lock_short)
        v.setTextViewText(R.id.nyx_lock_text, words.ifEmpty { lock })
        v.setTextViewTextSize(R.id.nyx_lock_text, TypedValue.COMPLEX_UNIT_DIP, if (words.length > 18) 13.5f else 16f)
        v.setContentDescription(R.id.nyx_lock, if (words.isEmpty()) c.getString(R.string.nyx_lock) else "$words. ${c.getString(R.string.nyx_lock)}")
        v.setTextViewTextSize(R.id.nyx_cpu, TypedValue.COMPLEX_UNIT_DIP, if ((f.cpu ?: 0) > 99) 20f else 26f)
        v.setTextViewTextSize(R.id.nyx_gpu, TypedValue.COMPLEX_UNIT_DIP, if ((f.gpu ?: 0) > 99) 20f else 26f)
      } else {
        v.setTextViewText(R.id.nyx_line, words)
        v.setTextColor(R.id.nyx_line, s.line)
        v.setViewVisibility(R.id.nyx_line, if (words.isEmpty()) View.GONE else View.VISIBLE)
      }
      // для тех, кому экран читает телефон: иначе прочтёт только «Обновить»
      v.setContentDescription(R.id.nyx_refresh, "CPU $cpu, GPU $gpu, $words $time. ${c.getString(R.string.nyx_refresh)}")
      v.setOnClickPendingIntent(R.id.nyx_refresh, tap(REFRESH))
      v.setOnClickPendingIntent(R.id.nyx_time, tap(REFRESH))
      v.setOnClickPendingIntent(R.id.nyx_lock, tap(LOCK))
      c.packageManager.getLaunchIntentForPackage(c.packageName)?.let {
        val app = PendingIntent.getActivity(c, 0, it, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        v.setOnClickPendingIntent(R.id.nyx_root, app)
        v.setOnClickPendingIntent(R.id.nyx_face, app)
      }
      return v
    }

    /** Вид зависит от высоты, а не от того, какой из двух поставили: растянули узкий — стал высоким. */
    fun draw(c: Context) {
      LockTile.redraw()
      val ids = ids(c)
      if (ids.isEmpty()) return
      val f = Store.face(c)
      val mood = mood(c, f)
      val s = Store.skin(c)
      val peek = Art.peek(c, mood, s)
      val slim = build(c, R.layout.nyx_widget, f, s, Art.cat(c, mood, s))
      val big = build(c, R.layout.nyx_widget_big, f, s, peek)
      val m = AppWidgetManager.getInstance(c)
      if (Build.VERSION.SDK_INT >= 31) {
        // узкая клетка — кот и цифры мельче
        val tight = build(c, R.layout.nyx_widget_big, f, s, peek, true).apply {
          setViewLayoutWidth(R.id.nyx_center, 98f, TypedValue.COMPLEX_UNIT_DIP)
          setViewLayoutWidth(R.id.nyx_paws, 113f, TypedValue.COMPLEX_UNIT_DIP)       // на столько же, иначе лапы лягут на полоски
          for ((id, t) in listOf(R.id.nyx_cpu to f.cpu, R.id.nyx_gpu to f.gpu)) setTextViewTextSize(id, TypedValue.COMPLEX_UNIT_DIP, if ((t ?: 0) > 99) 18f else 23f)
        }
        // места много — кот крупнее
        val huge = build(c, R.layout.nyx_widget_big, f, s, peek).apply { setViewLayoutWidth(R.id.nyx_center, 158f, TypedValue.COMPLEX_UNIT_DIP) }
        m.updateAppWidget(ids, RemoteViews(mapOf(SizeF(180f, 50f) to slim, SizeF(220f, TALL.toFloat()) to tight, SizeF(WIDE.toFloat(), TALL.toFloat()) to big, SizeF(320f, 215f) to huge)))
        return
      }
      for (id in ids) {
        // сам телефон выберет по повороту экрана: первый — лёжа, второй — стоя
        val o = m.getAppWidgetOptions(id)
        val tall = if (o.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH) >= WIDE) big else build(c, R.layout.nyx_widget_big, f, s, peek, true)
        val pick = { key: String -> if (o.getInt(key) >= TALL) tall else slim }
        m.updateAppWidget(id, RemoteViews(pick(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT), pick(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT)))
      }
    }
  }
}

/** Тот же виджет, но в списке виджетов — сразу высокий. */
class NyxWidgetBig : NyxWidget()
