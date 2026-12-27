package app.nyx.road

import android.content.Context
import android.net.ConnectivityManager
import expo.modules.kotlin.exception.Exceptions
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

class RemoteModule : Module() {
  private val context: Context get() = appContext.reactContext?.applicationContext ?: throw Exceptions.ReactContextLost()

  override fun definition() = ModuleDefinition {
    Name("NyxRemote")

    Function("ready") { RemoteNative.ready }

    Function("publicId") { secret: ByteArray -> RemoteNative.publicId(secret) }

    /** Порт на 127.0.0.1, за которым ПК; 0 — не вышло. */
    AsyncFunction("start") { secret: ByteArray, pc: String ->
      RemoteNative.init(context)
      RemoteNative.start(secret, pc)
    }

    AsyncFunction("stop") { RemoteNative.stop() }

    Function("networkChanged") { RemoteNative.networkChanged() }

    Function("path") { RemoteNative.path() }

    /** За трафик платят: мобильный интернет или раздача с другого телефона. */
    Function("metered") {
      (context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager).isActiveNetworkMetered
    }

    OnDestroy { if (RemoteNative.ready) RemoteNative.stop() }
  }
}
