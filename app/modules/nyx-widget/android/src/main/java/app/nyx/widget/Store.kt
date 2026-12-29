package app.nyx.widget

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Что нужно виджету и кнопке, когда само приложение закрыто: куда идти и общий ключ с ПК (собирает src/widget.js).
 * Ключ даёт право управлять ПК, поэтому на диске всё зашифровано ключом из Android Keystore, как и в самом приложении.
 */
object Store {
  private const val ALIAS = "nyx_widget"
  private fun prefs(c: Context) = c.getSharedPreferences("nyx_widget", Context.MODE_PRIVATE)

  private fun key(): SecretKey {
    val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
    return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
      init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).setKeySize(256).build())
      generateKey()
    }
  }

  @Synchronized fun save(c: Context, json: String) {
    val x = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key()) }
    val out = x.iv + x.doFinal(json.toByteArray())
    prefs(c).edit().putString("conn", Base64.encodeToString(out, Base64.NO_WRAP)).apply()
  }

  /** null — телефон не подключён к ПК. */
  @Synchronized fun load(c: Context): JSONObject? = try {
    prefs(c).getString("conn", null)?.let {
      val b = Base64.decode(it, Base64.NO_WRAP)
      val x = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, b, 0, 12)) }
      JSONObject(String(x.doFinal(b, 12, b.size - 12)))
    }
  } catch (e: Exception) {
    null
  }

  /** Отключились от ПК: стираем всё, кроме того, что подсказку уже показали и какого кота выбрали. */
  fun clear(c: Context) = prefs(c).run { edit().clear().putBoolean("told", getBoolean("told", false)).putString("skin", getString("skin", null)).apply() }

  fun skin(c: Context) = Skins.of(prefs(c).getString("skin", null))

  /** false — этот кот уже стоит. */
  fun setSkin(c: Context, id: String): Boolean {
    if (skin(c).id == Skins.of(id).id) return false
    prefs(c).edit().putString("skin", id).apply()
    return true
  }

  fun firstTime(c: Context): Boolean = !prefs(c).getBoolean("told", false).also { if (!it) prefs(c).edit().putBoolean("told", true).apply() }

  // ---------- что показываем; line — строка под температурой, busy — ещё спрашиваем ПК
  class Face(val cpu: Int?, val gpu: Int?, val line: String, val at: Long, val busy: Boolean)

  fun face(c: Context): Face = prefs(c).run {
    val t = { k: String -> getInt(k, -1).takeIf { it >= 0 } }
    Face(t("cpu"), t("gpu"), getString("line", "") ?: "", getLong("at", 0), getBoolean("busy", false))
  }

  fun temps(c: Context, cpu: Int?, gpu: Int?, line: String) {
    prefs(c).edit().putInt("cpu", cpu ?: -1).putInt("gpu", gpu ?: -1).putString("line", line)
      .putLong("at", System.currentTimeMillis()).putBoolean("busy", false).apply()
  }

  fun say(c: Context, line: String, busy: Boolean = false) {
    prefs(c).edit().putString("line", line).putLong("at", System.currentTimeMillis()).putBoolean("busy", busy).apply()
  }

  /** Вернуть, что было на виджете, вместе с его временем. */
  fun back(c: Context, f: Face) {
    prefs(c).edit().putString("line", f.line).putLong("at", f.at).putBoolean("busy", f.busy).apply()
  }

  /** «Спрашивать перед блокировкой»: когда нажали в первый раз (по часам с включения телефона). */
  @Volatile var armed = 0L
}
