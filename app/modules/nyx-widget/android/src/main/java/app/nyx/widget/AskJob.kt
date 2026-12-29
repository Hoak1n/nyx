package app.nyx.widget

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.PersistableBundle
import android.os.SystemClock
import android.widget.Toast
import org.json.JSONObject

/** Сам разговор с ПК: система держит нас живыми, пока он идёт, даже если шторку уже закрыли. */
class AskJob : JobService() {
  override fun onStartJob(p: JobParameters): Boolean {
    val what = p.extras.getString("what") ?: return false
    val at = p.extras.getLong("at")
    val toast = p.extras.getInt("toast") == 1
    Thread {
      val ok = try { work(what, at, toast) } catch (e: Exception) { false }
      jobFinished(p, false)
      next(applicationContext, if (ok) EVERY_MS else REST_MS)
    }.start()
    return true
  }

  override fun onStopJob(p: JobParameters) = false       // повторять не нужно: блокировка с опозданием никому не нужна

  /** false — ПК не ответил. */
  private fun work(what: String, at: Long, toast: Boolean): Boolean {
    val c = applicationContext
    val conn = Store.load(c)
    if (conn == null) { NyxWidget.draw(c); return false }
    val t = conn.getJSONObject("texts")
    val name = conn.optString("name", "Nyx")
    val pc = Pc(c, conn)
    if (what == QUIET || what == TICK) {
      // на погасший экран никто не смотрит — ни сеть, ни ПК не беспокоим
      if (what == TICK && !(c.getSystemService(Context.POWER_SERVICE) as PowerManager).isInteractive) return true
      // само по себе — только дома и только бесплатно; не вышло — на виджете останется прошлое со своим временем
      if ((c.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager).isActiveNetworkMetered) return false
      try { status(c, pc, name, false) } catch (e: Exception) { return false }
      NyxWidget.draw(c)
      return true
    }
    var line = name
    var ok = true
    if (what == LOCK) {
      line = try {
        pc.ask("power/lock", JSONObject(), true, at + LATE_MS)       // нажали давно — за ПК уже могли сесть
        t.getString("locked")
      } catch (e: Refused) {
        ok = false
        t.getString(when (e.code) { 401 -> "unpaired"; 403 -> "denied"; else -> "failed" })
      } catch (e: Exception) {
        ok = false
        t.getString("silent")
      }
      if (toast && !ok) Handler(Looper.getMainLooper()).post { Toast.makeText(c, line, Toast.LENGTH_LONG).show() }
    }
    // температура всегда того же времени, что и строка под ней: не узнали — прочерк
    try {
      if (line == t.getString("silent")) throw java.io.IOException("silent")
      status(c, pc, line, true)
    } catch (e: Exception) {
      if (ok && what == STATUS) line = t.getString(if (e is Refused) (if (e.code == 401) "unpaired" else "failed") else "silent")
      Store.temps(c, null, null, line)
      ok = false
    }
    NyxWidget.draw(c)
    return ok
  }

  private fun status(c: Context, pc: Pc, line: String, far: Boolean) {
    val r = pc.ask("status", JSONObject().put("widget", true), far)
    val temp = { k: String -> r.optJSONObject(k)?.optDouble("temp")?.takeIf { !it.isNaN() }?.let { Math.round(it).toInt() } }
    Store.temps(c, temp("cpu"), temp("gpu"), line)
  }

  companion object {
    const val LOCK = "lock"
    const val STATUS = "status"
    const val QUIET = "quiet"
    private const val TICK = "tick"
    private const val EVERY_MS = 5 * 60_000L
    private const val REST_MS = 15 * 60_000L       // ПК выключен или телефон не дома
    private const val LATE_MS = 30_000L
    private val IDS = mapOf(LOCK to 74101, STATUS to 74102, QUIET to 74103, TICK to 74104)

    /**
     * Следующее обновление. Не по расписанию, а по одному: виджет сняли — и всё затихло само. Спящий телефон Android ради этого не будит.
     */
    private fun next(c: Context, wait: Long) {
      if (NyxWidget.ids(c).isEmpty() || Store.load(c) == null) return
      val js = c.getSystemService(Context.JOB_SCHEDULER_SERVICE) as JobScheduler
      val extras = PersistableBundle().apply { putString("what", TICK) }
      js.schedule(JobInfo.Builder(IDS.getValue(TICK), ComponentName(c, AskJob::class.java)).setExtras(extras).setMinimumLatency(wait).build())
    }

    fun run(c: Context, what: String, toast: Boolean = false) {
      val js = c.getSystemService(Context.JOB_SCHEDULER_SERVICE) as JobScheduler
      val extras = PersistableBundle().apply {
        putString("what", what)
        putLong("at", SystemClock.elapsedRealtime())
        putInt("toast", if (toast) 1 else 0)
      }
      val b = {
        JobInfo.Builder(IDS.getValue(what), ComponentName(c, AskJob::class.java)).setExtras(extras).apply {
          // любая сеть, даже без интернета: ПК рядом, в домашнем Wi-Fi. И через VPN тоже (Tailscale)
          if (Build.VERSION.SDK_INT >= 28) setRequiredNetwork(NetworkRequest.Builder().removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN).build())
          else setOverrideDeadline(0)
        }
      }
      if (what != QUIET && Build.VERSION.SDK_INT >= 31 && js.schedule(b().setExpedited(true).build()) == JobScheduler.RESULT_SUCCESS) return
      js.schedule(b().build())      // срочные кончились или это обычное обновление
    }
  }
}
