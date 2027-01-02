package app.nyx.widget

import android.content.Context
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
      if (NyxWidget.ids(context).isNotEmpty()) AskJob.run(context, AskJob.QUIET)      // без ПК обновления затихли — начинаем снова
    }

    AsyncFunction("forget") {
      Store.clear(context)
      NyxWidget.draw(context)
    }

    /** ПК в верхнем ряду «Поделиться». */
    AsyncFunction("shareTargets") { json: String -> ShareTargets.set(context, json) }

    /** Какой кот на виджете. */
    AsyncFunction("skin") { id: String ->
      if (Store.setSkin(context, id)) NyxWidget.draw(context)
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
  }
}
