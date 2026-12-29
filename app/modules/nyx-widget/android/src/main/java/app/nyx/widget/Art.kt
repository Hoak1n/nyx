package app.nyx.widget

import android.content.Context
import android.graphics.BlurMaskFilter
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader

/** Настроение котика; числа — те же позы, что в src/NyxCat.js. */
enum class Mood(val o: Float, val p: Float, val e: Float, val h: Float, val x: Float) {
  CALM(1f, 1f, 0f, 0f, 0f),
  SLEEP(0f, 1f, 1.35f, 0f, 0f),        // ПК не отвечает
  HAPPY(0f, 1f, .15f, 1f, 0f),         // ПК заблокирован
  LOOK(1f, 1f, .1f, 0f, 50f),          // ждёт ответа, косится на кнопку
  CROSS(.5f, .8f, 1f, 0f, 0f),         // отказ или жарко
  WOW(1.3f, 1.6f, 0f, 0f, 0f),         // перегрев
}

/** Рисунки для виджета: анимаций и своих видов там нельзя, поэтому котик — картинкой. */
object Art {
  private const val DARK = 0xFF1A0F14.toInt()
  private fun scale(c: Context) = c.resources.displayMetrics.density.coerceIn(1.5f, 3f)     // крупнее не нужно: картинки летят в чужой процесс
  private fun brush(f: Paint.() -> Unit) = Paint(Paint.ANTI_ALIAS_FLAG).apply(f)
  private fun mix(a: Float, b: Float, k: Float) = a + (b - a) * k

  /** Кот целиком. */
  fun cat(c: Context, m: Mood, s: Skin): Bitmap {
    val k = scale(c)
    return paint(m, s, (84 * k).toInt(), (102 * k).toInt(), 98 * k / 1090f) { z -> translate((84 * k - 880 * z) / 2 - 185 * z, 2 * k - 80 * z) }
  }

  /** Кот выглядывает: до носа, ниже его закрывает кнопка. */
  fun peek(c: Context, m: Mood, s: Skin): Bitmap {
    val z = 150 * scale(c).coerceAtMost(2.3f) / 1020f
    return paint(m, s, (1020 * z).toInt(), (875 * z).toInt(), z) { translate(-115 * z, -60 * z) }
  }

  /** Числа — из src/catShape.js, меняем вместе. */
  private fun paint(m: Mood, s: Skin, w: Int, h: Int, z: Float, place: Canvas.(Float) -> Unit): Bitmap {
    val b = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
    val g = Canvas(b)
    g.place(z)
    g.scale(z, z)
    val ear = m.e
    val tipX = 270 - 76 * ear; val tipY = 120 + 62 * ear
    val c1x = 205 + 10 * ear; val c1y = 330 + 34 * ear
    val c2x = 205 + 10 * ear; val c2y = 490 + 16 * ear
    val head = Path().apply {
      moveTo(tipX, tipY); lineTo(546f, 516f); quadTo(625f, 498f, 704f, 516f); lineTo(1250 - tipX, tipY)
      cubicTo(1250 - c1x, c1y, 1250 - c2x, c2y, 976f, 678f); quadTo(988f, 712f, 1030f, 715f)
      cubicTo(975f, 880f, 750f, 965f, 625f, 1136f); cubicTo(500f, 965f, 275f, 880f, 220f, 715f)
      quadTo(262f, 712f, 274f, 678f); cubicTo(c2x, c2y, c1x, c1y, tipX, tipY); close()
    }
    val inX = 282 - 62 * ear; val inY = 183 + 54 * ear
    val inner = Path().apply {
      moveTo(inX, inY); quadTo(345 - 24 * ear, 370 + 18 * ear, 425f, 547f); quadTo(360f, 575f, 312f, 645f)
      cubicTo(240f, 520f, 235 - 14 * ear, 330 + 34 * ear, inX, inY); close()
    }
    val shut = floatArrayOf(357f, 808f, 420f, 868f, 505f, 872f, 565f, 835f, 505f, 902f, 415f, 895f)
    val glad = floatArrayOf(345f, 832f, 385f, 742f, 500f, 732f, 556f, 847f, 505f, 782f, 395f, 782f)
    val wide = floatArrayOf(316f, 741f, 430f, 738f, 550f, 790f, 570f, 885f, 455f, 888f, 355f, 885f)
    val q = FloatArray(12) { mix(mix(shut[it], glad[it], m.h), wide[it], m.o) }
    val eye = Path().apply {
      moveTo(q[0], q[1]); cubicTo(q[2], q[3], q[4], q[5], q[6], q[7]); cubicTo(q[8], q[9], q[10], q[11], q[0], q[1]); close()
    }
    val whiskers = Path().apply {
      moveTo(222f, 932f); quadTo(300f, 900f, 383f, 943f); quadTo(300f, 920f, 222f, 932f); close()
      moveTo(248f, 995f); quadTo(310f, 945f, 405f, 972f); quadTo(320f, 965f, 248f, 995f); close()
    }
    val flip = Matrix().apply { setScale(-1f, 1f); postTranslate(1250f, 0f) }
    val both = { p: Path, paint: Paint -> g.drawPath(p, paint); g.drawPath(Path(p).apply { transform(flip) }, paint) }

    g.drawPath(head, brush { style = Paint.Style.STROKE; strokeWidth = 78f; strokeJoin = Paint.Join.ROUND; color = s.glow })
    g.drawPath(head, brush { color = s.fur })
    if (s.mark != Mark.NONE) {
      g.save()
      g.clipPath(head)
      marks(g, s, both)
      g.restore()
    }
    g.drawPath(head, brush { style = Paint.Style.STROKE; strokeWidth = 30f; strokeJoin = Paint.Join.ROUND; color = s.rim })
    both(inner, brush { shader = LinearGradient(0f, 180f, 0f, 645f, s.ear, floatArrayOf(.1f, .6f, 1f), Shader.TileMode.CLAMP) })
    both(whiskers, brush { color = s.hair })
    val iris = LinearGradient(0f, 735f, 0f, 885f, s.eye, null, Shader.TileMode.CLAMP)
    // на светлой шерсти глазам нужен тёмный контур
    if (s.light && m.o > 0) both(eye, brush { style = Paint.Style.STROKE; strokeWidth = 16f; strokeJoin = Paint.Join.ROUND; color = DARK })
    both(eye, brush { shader = iris })
    val lid = 22 * maxOf(0f, 1 - m.o * 1.6f)
    if (lid > 0) both(eye, brush { style = Paint.Style.STROKE; strokeWidth = lid; strokeJoin = Paint.Join.ROUND; color = if (s.light) DARK else s.eye[2] })
    if (m.o > .2f) {
      val rx = if (m.p < 1) 13 * m.p else 13 + (m.p - 1) * 48
      val ry = 57 - (m.p - 1) * 25
      g.save()
      g.clipPath(Path(eye).apply { addPath(eye, flip) })
      for (x in floatArrayOf(462f, 788f)) {
        g.drawOval(RectF(x + m.x - rx, 812 - ry, x + m.x + rx, 812 + ry), brush { color = 0xFF0B0212.toInt() })
        g.drawCircle(x + 14 + m.x, 782f, 14f, brush { color = -1 })
      }
      g.restore()
    }
    if (m == Mood.SLEEP) for ((x, y, d) in listOf(Triple(540f, 350f, 85f), Triple(650f, 150f, 125f))) {     // z z
      g.drawPath(Path().apply { moveTo(x, y); lineTo(x + d, y); lineTo(x, y + d); lineTo(x + d, y + d) },
        brush { style = Paint.Style.STROKE; strokeWidth = 32f; strokeCap = Paint.Cap.ROUND; strokeJoin = Paint.Join.ROUND; color = s.zzz })
    }
    if (m == Mood.WOW) g.drawPath(Path().apply {                                    // капля пота
      moveTo(1010f, 560f); cubicTo(1080f, 660f, 1075f, 740f, 1010f, 740f); cubicTo(945f, 740f, 940f, 660f, 1010f, 560f); close()
    }, brush { color = 0xFF7FD4FF.toInt() })
    return b
  }

  /** Окрас; рисуется обрезанным по голове. */
  private fun marks(g: Canvas, s: Skin, both: (Path, Paint) -> Unit) {
    val ink = brush { color = s.ink }
    when (s.mark) {
      Mark.TABBY -> {
        g.drawPath(Path().apply { moveTo(607f, 505f); lineTo(643f, 505f); lineTo(632f, 660f); lineTo(618f, 660f); close() }, ink)
        both(Path().apply {
          moveTo(548f, 512f); lineTo(580f, 507f); lineTo(598f, 625f); lineTo(586f, 630f); close()
          moveTo(225f, 700f); quadTo(300f, 690f, 345f, 715f); quadTo(290f, 712f, 232f, 740f); close()
          moveTo(240f, 790f); quadTo(290f, 770f, 330f, 790f); quadTo(290f, 792f, 262f, 822f); close()
        }, ink)
      }
      Mark.SIAM -> {
        ink.maskFilter = BlurMaskFilter(40f, BlurMaskFilter.Blur.NORMAL)
        g.drawOval(RectF(400f, 730f, 850f, 1240f), ink)
        both(Path().apply { moveTo(80f, 40f); lineTo(300f, 40f); lineTo(546f, 516f); quadTo(420f, 560f, 280f, 670f); lineTo(80f, 690f); close() }, ink)
      }
      Mark.CALICO -> {
        g.drawPath(Path().apply { moveTo(80f, 40f); lineTo(230f, 40f); lineTo(560f, 500f); quadTo(600f, 640f, 520f, 720f); quadTo(400f, 800f, 80f, 740f); close() }, ink)
        g.drawPath(Path().apply { moveTo(1170f, 40f); lineTo(1020f, 40f); lineTo(690f, 500f); quadTo(640f, 600f, 700f, 700f); quadTo(860f, 780f, 1170f, 720f); close() }, brush { color = s.ink2 })
      }
      Mark.NONE -> {}
    }
  }
}
