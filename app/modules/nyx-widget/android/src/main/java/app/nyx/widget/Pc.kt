package app.nyx.widget

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.SystemClock
import android.util.Base64
import app.nyx.crypto.SecretBox
import app.nyx.road.RemoteNative
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.SecureRandom

/** ПК ответил, но отказал: code — его код (401 — телефон отключён, 403 — запрещено в настройках). */
class Refused(val code: Int) : Exception()

/** Одна команда ПК без запуска приложения. То же шифрование и те же правила, что в src/api.js и src/remote.js. */
class Pc(private val context: Context, private val conn: JSONObject) {
  private val key = unb64(conn.getString("key"))
  private var shift = 0L                     // часы ПК минус часы телефона
  private var base: String? = null           // где ПК отозвался
  private var fresh: JSONObject? = null      // сводка, которой он доказал, что он — наш

  /**
   * far — можно ли идти через интернет, если дома ПК не слышно; until — позже этого команду уже не посылаем.
   * Сначала сводка — ею ПК доказывает, что он наш, — потом сама команда, и только один раз: блокировка не должна прийти дважды.
   * IOException — ПК не отвечает.
   */
  fun ask(path: String, body: JSONObject, far: Boolean, until: Long = Long.MAX_VALUE): JSONObject {
    val base = base ?: find(far).also { base = it }
    if (path == "status") fresh?.let { fresh = null; return it }
    if (SystemClock.elapsedRealtime() > until) throw IOException("late")
    return call(base, path, body)
  }

  private fun find(far: Boolean): String {
    val home = conn.getString("base")
    if (!(cellular() && HOME.containsMatchIn(home))) {
      try { return hello(home, 2500, 3000) } catch (e: IOException) { /* не дома */ }
    }
    val remote = conn.optString("remote")
    if (!far || remote.isEmpty() || !RemoteNative.ready) throw IOException("away")
    RemoteNative.init(context.applicationContext)
    // закрывать не нужно: без дела дорога закроется сама, а её может использовать и приложение
    val port = RemoteNative.start(unb64(conn.getString("secret")), remote)
    if (port == 0) throw IOException("road")
    return hello("http://127.0.0.1:$port", 2500, 20000)
  }

  /** По этому адресу точно наш ПК: зашифровать ответ на наш вопрос может только он. */
  private fun hello(base: String, connect: Int, read: Int): String {
    fresh = call(base, "status", JSONObject().put("widget", true), connect, read)
    return base
  }

  private fun cellular(): Boolean {
    val m = context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
    val n = m.getNetworkCapabilities(m.activeNetwork ?: return false) ?: return false
    return n.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) && !n.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
  }

  private fun call(base: String, path: String, body: JSONObject, connect: Int = 2500, read: Int = 12000, again: Boolean = true): JSONObject {
    val nonce = ByteArray(24).also { SecureRandom().nextBytes(it) }
    val msg = JSONObject().put("ts", System.currentTimeMillis() + shift).put("p", path).put("b", body).put("c", 1)
    val box = SecretBox.seal(key, nonce, msg.toString().toByteArray())
    val n = b64(nonce)
    val env = JSONObject().put("d", conn.getString("dev")).put("n", n).put("c", b64(box.copyOfRange(24, box.size)))
    val (code, json, data) = http("$base/api/x", env.toString().toByteArray(), connect, read)
    if (json) throw IOException("http $code")       // открытый отказ мог прислать кто угодно; настоящий — зашифрован
    val plain = SecretBox.open(key, data) ?: throw IOException("key")
    if (plain.isEmpty() || plain[0] != 'J'.code.toByte()) throw IOException("format")
    val r = parse(plain.copyOfRange(1, plain.size))
    if (r.optString("q") != n) throw IOException("replay")          // ответ не на этот запрос
    if (r.optInt("s") == 425 && again) {             // часы разошлись; команда не выполнялась. Времени верим только здесь, в шифре
      shift = (r.optJSONObject("r")?.optLong("time") ?: 0L) - System.currentTimeMillis()
      return call(base, path, body, connect, read, false)
    }
    if (r.optInt("s") != 200) throw Refused(r.optInt("s"))
    return r.optJSONObject("r") ?: JSONObject()
  }

  private fun parse(b: ByteArray) = try { JSONObject(String(b)) } catch (e: org.json.JSONException) { throw IOException(e) }

  private fun http(url: String, body: ByteArray?, connect: Int, read: Int): Triple<Int, Boolean, ByteArray> {
    val h = URL(url).openConnection() as HttpURLConnection
    try {
      h.connectTimeout = connect
      h.readTimeout = read
      h.instanceFollowRedirects = false
      h.useCaches = false
      h.setRequestProperty("Connection", "close")
      if (body != null) {
        h.doOutput = true
        h.setRequestProperty("Content-Type", "application/json")
        h.outputStream.use { it.write(body) }
      }
      val code = h.responseCode
      val s = (if (code >= 400) h.errorStream else h.inputStream) ?: throw IOException("empty")
      val out = java.io.ByteArrayOutputStream()
      s.use {
        val buf = ByteArray(8192)
        while (true) {
          val n = it.read(buf)
          if (n < 0) break
          out.write(buf, 0, n)
          if (out.size() > MAX) throw IOException("too big")
        }
      }
      return Triple(code, (h.contentType ?: "").contains("application/json"), out.toByteArray())
    } finally {
      h.disconnect()
    }
  }

  private companion object {
    const val MAX = 256 * 1024
    val HOME = Regex("^http://(192\\.168|10|172\\.(1[6-9]|2\\d|3[01]))\\.")
    fun b64(b: ByteArray): String = Base64.encodeToString(b, Base64.NO_WRAP)
    fun unb64(s: String): ByteArray = Base64.decode(s, Base64.DEFAULT)
  }
}
