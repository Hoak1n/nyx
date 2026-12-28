package app.nyx.widget

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService

/** Кнопка «Заблокировать ПК» в шторке. */
class LockTile : TileService() {
  override fun onStartListening() {
    live = this
    show()
  }

  override fun onStopListening() {
    if (live === this) live = null
  }

  override fun onClick() {
    // телефон под замком — сначала пусть его отопрут: чужой не должен управлять ПК со шторки
    if (isLocked) unlockAndRun { press() } else press()
  }

  private fun press() {
    if (Store.load(this) == null) return openApp()
    NyxWidget.lock(applicationContext, true)
  }

  @SuppressLint("StartActivityAndCollapseDeprecated")
  private fun openApp() {
    val i = packageManager.getLaunchIntentForPackage(packageName) ?: return
    if (Build.VERSION.SDK_INT >= 34) startActivityAndCollapse(PendingIntent.getActivity(this, 0, i, PendingIntent.FLAG_IMMUTABLE))
    else @Suppress("DEPRECATION") startActivityAndCollapse(i)
  }

  private fun show() {
    val tile = qsTile ?: return
    val conn = Store.load(this)
    val f = Store.face(this)
    val fresh = Math.abs(System.currentTimeMillis() - f.at) < 10_000
    tile.label = conn?.optJSONObject("texts")?.optString("lock")?.ifEmpty { null } ?: getString(R.string.nyx_lock)
    tile.state = if (f.busy && fresh) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
    if (Build.VERSION.SDK_INT >= 29) tile.subtitle = if (conn == null) getString(R.string.nyx_open) else if (fresh) f.line else conn.optString("name")
    tile.updateTile()
  }

  companion object {
    @SuppressLint("StaticFieldLeak")       // живёт, только пока открыта шторка
    @Volatile private var live: LockTile? = null
    fun redraw() { Handler(Looper.getMainLooper()).post { live?.show() } }
  }
}
