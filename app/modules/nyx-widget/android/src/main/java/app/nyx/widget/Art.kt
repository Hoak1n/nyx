package app.nyx.widget

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.SweepGradient

/** Настроение котика; числа — те же позы, что в src/NyxCat.js. */
enum class Mood(val o: Float, val p: Float, val e: Float, val h: Float, val x: Float) {
  CALM(1f, 1f, 0f, 0f, 0f),
  SLEEP(0f, 1f, 1.35f, 0f, 0f),        // ПК не отвечает
  HAPPY(0f, 1f, .15f, 1f, 0f),         // ПК заблокирован
  LOOK(1f, 1f, .1f, 0f, 50f),          // ждёт ответа, косится на кнопку
  CROSS(.5f, .8f, 1f, 0f, 0f),         // отказ или жарко
  WOW(1.3f, 1.6f, 0f, 0f, 0f),         // перегрев
}

/** Рисунки для виджета: анимаций и своих видов там нельзя, поэтому котик и кольца — картинками. */
object Art {
  private const val LILAC = 0xFFF6B8FF.toInt()
  private fun scale(c: Context) = c.resources.displayMetrics.density.coerceIn(1.5f, 3f)     // крупнее не нужно: картинки летят в чужой процесс
  private fun brush(f: Paint.() -> Unit) = Paint(Paint.ANTI_ALIAS_FLAG).apply(f)
  private fun mix(a: Float, b: Float, k: Float) = a + (b - a) * k

  /** Кольцо температуры: пустая дорожка и цветная дуга от 30 до 100°. */
  fun ring(c: Context, t: Int?, from: Int, to: Int): Bitmap {
    val k = scale(c)
    val s = 54 * k
    val w = 4.5f * k
    val b = Bitmap.createBitmap(s.toInt(), s.toInt(), Bitmap.Config.ARGB_8888)
    val g = Canvas(b)
    val pad = w / 2 + 2 * k
    val box = RectF(pad, pad, s - pad, s - pad)
    val line = brush { style = Paint.Style.STROKE; strokeWidth = w; strokeCap = Paint.Cap.ROUND; color = 0xFF2F2350.toInt() }
    g.drawArc(box, 135f, 270f, false, line)
    if (t == null) return b
    val sweep = 270f * ((t - 30) / 70f).coerceIn(.04f, 1f)
    line.shader = SweepGradient(s / 2, s / 2, intArrayOf(from, to, to, from), floatArrayOf(0f, .75f, .87f, 1f)).apply {
      setLocalMatrix(Matrix().apply { setRotate(135f, s / 2, s / 2) })
    }
    line.alpha = 70                                       // мягкое свечение под дугой
    line.strokeWidth = w + 3 * k
    g.drawArc(box, 135f, sweep, false, line)
    line.alpha = 255
    line.strokeWidth = w
    g.drawArc(box, 135f, sweep, false, line)
    return b
  }

  /** Котик по числам из src/catShape.js — меняем вместе. */
  fun cat(c: Context, m: Mood): Bitmap {
    val k = scale(c)
    val b = Bitmap.createBitmap((60 * k).toInt(), (66 * k).toInt(), Bitmap.Config.ARGB_8888)
    val g = Canvas(b)
    val z = 58 * k / 1090f
    g.translate((60 * k - 880 * z) / 2 - 185 * z, 7 * k - 80 * z)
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

    g.drawPath(head, brush { style = Paint.Style.STROKE; strokeWidth = 78f; strokeJoin = Paint.Join.ROUND; color = 0x30C026F5 })
    g.drawPath(head, brush { color = 0xFF14051F.toInt() })
    g.drawPath(head, brush { style = Paint.Style.STROKE; strokeWidth = 30f; strokeJoin = Paint.Join.ROUND; color = LILAC })
    both(inner, brush { shader = LinearGradient(0f, 180f, 0f, 645f, intArrayOf(0xFF7A05C9.toInt(), 0xFFC026F5.toInt(), 0xFFFF4DF5.toInt()), floatArrayOf(.1f, .6f, 1f), Shader.TileMode.CLAMP) })
    both(whiskers, brush { color = LILAC })
    val iris = LinearGradient(0f, 735f, 0f, 885f, intArrayOf(0xFF7A0BD6.toInt(), 0xFFD935FB.toInt(), 0xFFFF8CFA.toInt()), null, Shader.TileMode.CLAMP)
    both(eye, brush { shader = iris })
    val lid = 22 * maxOf(0f, 1 - m.o * 1.6f)
    if (lid > 0) both(eye, brush { style = Paint.Style.STROKE; strokeWidth = lid; strokeJoin = Paint.Join.ROUND; color = 0xFFFF8CFA.toInt() })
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
    if (m == Mood.SLEEP) for ((x, y, s) in listOf(Triple(540f, 350f, 85f), Triple(650f, 150f, 125f))) {     // z z
      g.drawPath(Path().apply { moveTo(x, y); lineTo(x + s, y); lineTo(x, y + s); lineTo(x + s, y + s) },
        brush { style = Paint.Style.STROKE; strokeWidth = 32f; strokeCap = Paint.Cap.ROUND; strokeJoin = Paint.Join.ROUND; color = 0xFFA99CC9.toInt() })
    }
    if (m == Mood.WOW) g.drawPath(Path().apply {                                    // капля пота
      moveTo(1010f, 560f); cubicTo(1080f, 660f, 1075f, 740f, 1010f, 740f); cubicTo(945f, 740f, 940f, 660f, 1010f, 560f); close()
    }, brush { color = 0xFF7FD4FF.toInt() })
    return b
  }
}
