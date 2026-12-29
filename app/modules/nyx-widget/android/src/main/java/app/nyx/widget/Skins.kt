// сделано gen-skins.mjs — цвета менять там
package app.nyx.widget

enum class Mark { NONE, TABBY, SIAM, CALICO }

/** Кот и цвета виджета. time, line — цвет подписей; tint — перекраска звёзд и стрелки, 0 — свои цвета. */
class Skin(
  val id: String, val fur: Int, val rim: Int, val glow: Int, val hair: Int, val ear: IntArray, val eye: IntArray,
  val light: Boolean, val mark: Mark, val ink: Int, val ink2: Int,
  val label: Int, val time: Int, val line: Int, val zzz: Int, val tint: Int,
  val bg: Int, val btn: Int, val bar: Int, val paws: Int, val track: Int,
)

object Skins {
  private val all = listOf(
    Skin("night", 0xFF14051F.toInt(), 0xFFF6B8FF.toInt(), 0x30C026F5.toInt(), 0xFFF6B8FF.toInt(), intArrayOf(0xFF7A05C9.toInt(), 0xFFC026F5.toInt(), 0xFFFF4DF5.toInt()), intArrayOf(0xFF7A0BD6.toInt(), 0xFFD935FB.toInt(), 0xFFFF8CFA.toInt()),
      false, Mark.NONE, 0, 0,
      0xFFC3B4E6.toInt(), 0xFFD9CCF5.toInt(), 0xFFF0DDFF.toInt(), 0xFFA99CC9.toInt(), 0,
      R.drawable.nyx_widget_bg, R.drawable.nyx_widget_btn_main, R.drawable.nyx_bar, R.drawable.nyx_paws, R.drawable.nyx_track),
    Skin("mint", 0xFF04161A.toInt(), 0xFFB5FFF0.toInt(), 0x470EA5A5.toInt(), 0xFFB5FFF0.toInt(), intArrayOf(0xFF046B75.toInt(), 0xFF10B5A6.toInt(), 0xFF5CF2D0.toInt()), intArrayOf(0xFF058C8C.toInt(), 0xFF22D3BE.toInt(), 0xFFA6FFE6.toInt()),
      false, Mark.NONE, 0, 0,
      0xFFA9E8DF.toInt(), 0xFFA9E8DF.toInt(), 0xFFB5FFF0.toInt(), 0xFFA9E8DF.toInt(), 0xFFA9E8DF.toInt(),
      R.drawable.nyx_bg_mint, R.drawable.nyx_btn_mint, R.drawable.nyx_bar_mint, R.drawable.nyx_paws_mint, R.drawable.nyx_track_any),
    Skin("ginger", 0xFFE5812B.toInt(), 0xFFFFDDB0.toInt(), 0x47EA6A1E.toInt(), 0xFFFFDDB0.toInt(), intArrayOf(0xFFA83E12.toInt(), 0xFFF0906A.toInt(), 0xFFFFC2A8.toInt()), intArrayOf(0xFF3E8E1E.toInt(), 0xFF9BD62F.toInt(), 0xFFEDFF8A.toInt()),
      true, Mark.TABBY, 0xFFA94A10.toInt(), 0,
      0xFFFFD0A3.toInt(), 0xFFFFD0A3.toInt(), 0xFFFFDDB0.toInt(), 0xFFFFD0A3.toInt(), 0xFFFFD0A3.toInt(),
      R.drawable.nyx_bg_ginger, R.drawable.nyx_btn_ginger, R.drawable.nyx_bar_ginger, R.drawable.nyx_paws_ginger, R.drawable.nyx_track_any),
    Skin("white", 0xFFF4F7FF.toInt(), 0xFF8FB4FF.toInt(), 0x474F7DF5.toInt(), 0xFF8CA6D9.toInt(), intArrayOf(0xFFF2A9C0.toInt(), 0xFFF7BFD0.toInt(), 0xFFFFD9E4.toInt()), intArrayOf(0xFF1450C8.toInt(), 0xFF3E94FF.toInt(), 0xFF9CDCFF.toInt()),
      true, Mark.NONE, 0, 0,
      0xFFBCD2FF.toInt(), 0xFFBCD2FF.toInt(), 0xFF8FB4FF.toInt(), 0xFFBCD2FF.toInt(), 0xFFBCD2FF.toInt(),
      R.drawable.nyx_bg_white, R.drawable.nyx_btn_white, R.drawable.nyx_bar_white, R.drawable.nyx_paws_white, R.drawable.nyx_track_any),
    Skin("siam", 0xFFEBD8BC.toInt(), 0xFFFFF1DA.toInt(), 0x47B98A5E.toInt(), 0xFFFFF1DA.toInt(), intArrayOf(0xFF35211B.toInt(), 0xFF5A3A2E.toInt(), 0xFF8E5F4C.toInt()), intArrayOf(0xFF1D6FD1.toInt(), 0xFF46B4F5.toInt(), 0xFFB8ECFF.toInt()),
      true, Mark.SIAM, 0xFF4A2E26.toInt(), 0,
      0xFFEBD6BC.toInt(), 0xFFEBD6BC.toInt(), 0xFFFFF1DA.toInt(), 0xFFEBD6BC.toInt(), 0xFFEBD6BC.toInt(),
      R.drawable.nyx_bg_siam, R.drawable.nyx_btn_siam, R.drawable.nyx_bar_siam, R.drawable.nyx_paws_siam, R.drawable.nyx_track_any),
    Skin("calico", 0xFFFFF6EE.toInt(), 0xFFFFD3D8.toInt(), 0x47E0526E.toInt(), 0xFFC9798A.toInt(), intArrayOf(0xFFE58A9E.toInt(), 0xFFF5A9B8.toInt(), 0xFFFFD0D8.toInt()), intArrayOf(0xFF4B8A17.toInt(), 0xFF9CCB2B.toInt(), 0xFFF0F78A.toInt()),
      true, Mark.CALICO, 0xFFE8842C.toInt(), 0xFF2B1B20.toInt(),
      0xFFFFC9CF.toInt(), 0xFFFFC9CF.toInt(), 0xFFFFD3D8.toInt(), 0xFFFFC9CF.toInt(), 0xFFFFC9CF.toInt(),
      R.drawable.nyx_bg_calico, R.drawable.nyx_btn_calico, R.drawable.nyx_bar_calico, R.drawable.nyx_paws_calico, R.drawable.nyx_track_any),
    Skin("gold", 0xFF0D0A06.toInt(), 0xFFFFD56B.toInt(), 0x47B8860B.toInt(), 0xFFFFD56B.toInt(), intArrayOf(0xFF7A5200.toInt(), 0xFFC98E12.toInt(), 0xFFFFD25E.toInt()), intArrayOf(0xFFB87800.toInt(), 0xFFFFC933.toInt(), 0xFFFFF3B0.toInt()),
      false, Mark.NONE, 0, 0,
      0xFFEBD59B.toInt(), 0xFFEBD59B.toInt(), 0xFFFFD56B.toInt(), 0xFFEBD59B.toInt(), 0xFFEBD59B.toInt(),
      R.drawable.nyx_bg_gold, R.drawable.nyx_btn_gold, R.drawable.nyx_bar_gold, R.drawable.nyx_paws_gold, R.drawable.nyx_track_any),
    Skin("pink", 0xFFF59AC4.toInt(), 0xFFFFE3F1.toInt(), 0x47EC4899.toInt(), 0xFFFFF0F8.toInt(), intArrayOf(0xFFD13C88.toInt(), 0xFFEE6FAE.toInt(), 0xFFFFB9DA.toInt()), intArrayOf(0xFF8B1FA8.toInt(), 0xFFD24BE8.toInt(), 0xFFFFB3FA.toInt()),
      true, Mark.NONE, 0, 0,
      0xFFFFC7E1.toInt(), 0xFFFFC7E1.toInt(), 0xFFFFE3F1.toInt(), 0xFFFFC7E1.toInt(), 0xFFFFC7E1.toInt(),
      R.drawable.nyx_bg_pink, R.drawable.nyx_btn_pink, R.drawable.nyx_bar_pink, R.drawable.nyx_paws_pink, R.drawable.nyx_track_any),
    Skin("smoke", 0xFF5F6B7E.toInt(), 0xFFE2E8F0.toInt(), 0x4764748B.toInt(), 0xFFE2E8F0.toInt(), intArrayOf(0xFFA8748A.toInt(), 0xFFD49AAF.toInt(), 0xFFF2C6D3.toInt()), intArrayOf(0xFFC47A05.toInt(), 0xFFFFB82E.toInt(), 0xFFFFEFA6.toInt()),
      true, Mark.TABBY, 0xFF434D5E.toInt(), 0,
      0xFFCBD5E1.toInt(), 0xFFCBD5E1.toInt(), 0xFFE2E8F0.toInt(), 0xFFCBD5E1.toInt(), 0xFFCBD5E1.toInt(),
      R.drawable.nyx_bg_smoke, R.drawable.nyx_btn_smoke, R.drawable.nyx_bar_smoke, R.drawable.nyx_paws_smoke, R.drawable.nyx_track_any),
  )
  fun of(id: String?) = all.find { it.id == id } ?: all[0]
}
