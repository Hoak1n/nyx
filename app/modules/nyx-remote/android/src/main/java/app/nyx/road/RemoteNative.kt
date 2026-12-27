package app.nyx.road

import android.content.Context

/** Дверь в ../rust (libnyx_remote.so). */
object RemoteNative {
  /** false — библиотеки в сборке нет: тогда работаем только дома. */
  val ready = try { System.loadLibrary("nyx_remote"); true } catch (e: UnsatisfiedLinkError) { false }

  @JvmStatic external fun init(context: Context)
  @JvmStatic external fun publicId(secret: ByteArray): String
  @JvmStatic external fun start(secret: ByteArray, pc: String): Int
  @JvmStatic external fun stop()
  @JvmStatic external fun networkChanged()
  @JvmStatic external fun path(): String
}
