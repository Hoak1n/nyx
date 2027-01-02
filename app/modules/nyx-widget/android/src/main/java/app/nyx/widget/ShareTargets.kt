package app.nyx.widget

import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.drawable.Icon
import android.os.Build
import org.json.JSONArray

/** ПК в верхнем ряду «Поделиться». Показывать ли их и где, решает Android. */
object ShareTargets {
  private const val KIND = "app.nyx.PC"        // то же, что в res/xml/nyx_share.xml

  /** json: [{ id, name, color }], первым — выбранный ПК. */
  fun set(c: Context, json: String) {
    if (Build.VERSION.SDK_INT < 29) return
    val m = c.getSystemService(ShortcutManager::class.java) ?: return
    val open = c.packageManager.getLaunchIntentForPackage(c.packageName) ?: return
    val list = JSONArray(json)
    val now = (0 until minOf(list.length(), m.maxShortcutCountPerActivity, 4)).map { i ->
      val pc = list.getJSONObject(i)
      val name = pc.getString("name").ifBlank { "Nyx" }
      ShortcutInfo.Builder(c, pc.getString("id")).apply {
        setShortLabel(name)
        setIcon(Icon.createWithAdaptiveBitmap(face(c, pc.getString("color"))))
        setCategories(setOf(KIND))
        setIntent(Intent(open).setAction(Intent.ACTION_MAIN))
        setLongLived(true)
        setRank(i)
      }.build()
    }
    m.dynamicShortcuts = now
    if (Build.VERSION.SDK_INT >= 30) {
      // отключённый ПК Android мог запомнить сам
      val old = m.getShortcuts(ShortcutManager.FLAG_MATCH_CACHED).map { it.id } - now.map { it.id }.toSet()
      if (old.isNotEmpty()) m.removeLongLivedShortcuts(old)
    }
  }

  /** Котик цвета этого ПК; край картинки Android срежет по форме значка. */
  private fun face(c: Context, color: String): Bitmap {
    val k = c.resources.displayMetrics.density.coerceIn(1.5f, 3f)
    val paint = try { Color.parseColor(color) } catch (e: Exception) { 0xFFF17BFF.toInt() }
    val s = Skins.of("night")
    val cat = Art.cat(c, Mood.CALM, Skin(s.id, s.fur, paint, s.glow, paint, s.ear, s.eye, s.light, s.mark, s.ink, s.ink2, s.label, s.time, s.line, s.zzz, s.tint, s.bg, s.btn, s.bar, s.paws, s.track))
    val b = Bitmap.createBitmap((108 * k).toInt(), (108 * k).toInt(), Bitmap.Config.ARGB_8888)
    val w = 46 * k; val h = w * cat.height / cat.width; val mid = 54 * k
    Canvas(b).apply {
      drawColor(0xFF231538.toInt())
      drawBitmap(cat, null, RectF(mid - w / 2, mid - h / 2, mid + w / 2, mid + h / 2), Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG))
    }
    return b
  }
}
