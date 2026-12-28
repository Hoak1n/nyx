package app.nyx.widget

import android.app.StatusBarManager
import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.graphics.drawable.Icon
import android.os.Build
import android.os.SystemClock
import expo.modules.kotlin.exception.Exceptions
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

class WidgetModule : Module() {
  private val context: Context get() = appContext.reactContext?.applicationContext ?: throw Exceptions.ReactContextLost()
  private var fed = 0L

  override fun definition() = ModuleDefinition {
    Name("NyxWidget")

    AsyncFunction("connect") { json: String ->
      Store.save(context, json)
      NyxWidget.draw(context)
    }

    AsyncFunction("forget") {
      Store.clear(context)
      NyxWidget.draw(context)
    }

    /** Приложение и так спрашивает ПК — показываем свежее и на виджете, не чаще раза в минуту. */
    AsyncFunction("feed") { cpu: Double?, gpu: Double?, name: String ->
      val now = SystemClock.elapsedRealtime()
      if ((fed == 0L || now - fed > 60_000) && NyxWidget.ids(context).isNotEmpty()) {
        fed = now
        Store.temps(context, cpu?.let { Math.round(it).toInt() }, gpu?.let { Math.round(it).toInt() }, name)
        NyxWidget.draw(context)
      }
    }

    /** Android сам спросит, куда поставить. false — эта оболочка так не умеет. */
    Function("pin") { big: Boolean ->
      val m = AppWidgetManager.getInstance(context)
      Build.VERSION.SDK_INT >= 26 && m != null && m.isRequestPinAppWidgetSupported &&
        m.requestPinAppWidget(ComponentName(context, if (big) NyxWidgetBig::class.java else NyxWidget::class.java), null, null)
    }

    /** false — до Android 13 кнопку в шторку добавляют только руками. */
    Function("addTile") {
      if (Build.VERSION.SDK_INT < 33) return@Function false
      val bar = context.getSystemService(StatusBarManager::class.java) ?: return@Function false
      bar.requestAddTileService(ComponentName(context, LockTile::class.java), context.getString(R.string.nyx_tile),
        Icon.createWithResource(context, R.drawable.nyx_lock), context.mainExecutor) { }
      true
    }
  }
}
