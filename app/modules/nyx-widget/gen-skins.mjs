// Коты виджета: одна таблица → рисунки Android (res/drawable), Skins.kt и src/widgetCats.json для настроек.
// Запуск: node modules/nyx-widget/gen-skins.mjs. «Ночь» — исходные рисунки, их здесь не трогаем.
import fs from 'node:fs';
import path from 'node:path';

const HERE = import.meta.dirname, MAIN = path.join(HERE, 'android/src/main'), RES = path.join(MAIN, 'res/drawable');
// btn темнее, чем bar: на кнопке белые буквы. light — светлая шерсть: глазам нужен тёмный контур
const T = [
  { id: 'night', bg: ['#241542', '#150D29', '#0B0716'], glow: '#C026F5', rim: '#F6B8FF', fur: '#14051F', ear: ['#7A05C9', '#C026F5', '#FF4DF5'], eye: ['#7A0BD6', '#D935FB', '#FF8CFA'], soft: '#C3B4E6' },
  { id: 'mint', bg: ['#0E3038', '#0A1D26', '#060F16'], glow: '#0EA5A5', cor: '#5EEAD4', rim: '#B5FFF0', fur: '#04161A', ear: ['#046B75', '#10B5A6', '#5CF2D0'], eye: ['#058C8C', '#22D3BE', '#A6FFE6'], bar: ['#0B8F9C', '#2BC79F'], btn: ['#0A7A86', '#149A7E'], soft: '#A9E8DF', line: '#245A63' },
  { id: 'ginger', bg: ['#3D1D12', '#26120E', '#120808'], glow: '#EA6A1E', cor: '#FBBF6B', rim: '#FFDDB0', fur: '#E5812B', ear: ['#A83E12', '#F0906A', '#FFC2A8'], eye: ['#3E8E1E', '#9BD62F', '#EDFF8A'], bar: ['#D9480F', '#F59A2E'], btn: ['#C7400C', '#DE7218'], soft: '#FFD0A3', line: '#744028', light: true, mark: 'TABBY', ink: '#A94A10' },
  { id: 'white', bg: ['#1B2C55', '#111B38', '#090E1F'], glow: '#4F7DF5', cor: '#A5C8FF', rim: '#8FB4FF', fur: '#F4F7FF', ear: ['#F2A9C0', '#F7BFD0', '#FFD9E4'], eye: ['#1450C8', '#3E94FF', '#9CDCFF'], bar: ['#3563E9', '#62A8FF'], btn: ['#3563E9', '#4488EE'], soft: '#BCD2FF', line: '#35508C', light: true, hair: '#8CA6D9' },
  { id: 'siam', bg: ['#33281F', '#211A18', '#110D0E'], glow: '#B98A5E', cor: '#F1D9B8', rim: '#FFF1DA', fur: '#EBD8BC', ear: ['#35211B', '#5A3A2E', '#8E5F4C'], eye: ['#1D6FD1', '#46B4F5', '#B8ECFF'], bar: ['#8A5A3C', '#C99763'], btn: ['#855638', '#A87444'], soft: '#EBD6BC', line: '#655144', light: true, mark: 'SIAM', ink: '#4A2E26', paw: '#4A2E26' },
  { id: 'calico', bg: ['#40202F', '#28141F', '#130A10'], glow: '#E0526E', cor: '#FFB5A0', rim: '#FFD3D8', fur: '#FFF6EE', ear: ['#E58A9E', '#F5A9B8', '#FFD0D8'], eye: ['#4B8A17', '#9CCB2B', '#F0F78A'], bar: ['#D43F6A', '#F58A6B'], btn: ['#D43F6A', '#E0684C'], soft: '#FFC9CF', line: '#763F55', light: true, mark: 'CALICO', ink: '#E8842C', ink2: '#2B1B20', hair: '#C9798A' },
  { id: 'gold', bg: ['#2B2416', '#19150F', '#0B0908'], glow: '#B8860B', cor: '#FFE08A', rim: '#FFD56B', fur: '#0D0A06', ear: ['#7A5200', '#C98E12', '#FFD25E'], eye: ['#B87800', '#FFC933', '#FFF3B0'], bar: ['#A87408', '#E8B53A'], btn: ['#8F6206', '#C08A1C'], soft: '#EBD59B', line: '#66552B' },
  { id: 'pink', bg: ['#4A1D3F', '#2E1229', '#170915'], glow: '#EC4899', cor: '#FBCFE8', rim: '#FFE3F1', fur: '#F59AC4', ear: ['#D13C88', '#EE6FAE', '#FFB9DA'], eye: ['#8B1FA8', '#D24BE8', '#FFB3FA'], bar: ['#DB2777', '#F779B5'], btn: ['#DB2777', '#E8559C'], soft: '#FFC7E1', line: '#843B6D', light: true, hair: '#FFF0F8' },
  { id: 'smoke', bg: ['#262C38', '#181C25', '#0C0E14'], glow: '#64748B', cor: '#CBD5E1', rim: '#E2E8F0', fur: '#5F6B7E', ear: ['#A8748A', '#D49AAF', '#F2C6D3'], eye: ['#C47A05', '#FFB82E', '#FFEFA6'], bar: ['#475569', '#7C8DA6'], btn: ['#475569', '#64748B'], soft: '#CBD5E1', line: '#475266', light: true, mark: 'TABBY', ink: '#434D5E' },
];
const A = 'xmlns:android="http://schemas.android.com/apk/res/android"', NOTE = '<!-- сделано gen-skins.mjs -->\n';
const put = (name, s) => fs.writeFileSync(path.join(RES, `${name}.xml`), `${NOTE}${s}\n`);
const a = (alpha, c) => `#${alpha}${c.slice(1)}`;
const paws = fs.readFileSync(path.join(RES, 'nyx_paws.xml'), 'utf8').replace(/^<!--.*-->\s*/, '').trim();

for (const t of T.slice(1)) {
  const item = (s) => `  <item><shape><corners android:radius="26dp" />${s}</shape></item>`;
  const glow = (x, y, r, from, c) => item(`<gradient android:type="radial" android:centerX="${x}" android:centerY="${y}" android:gradientRadius="${r}dp" android:startColor="${a(from, c)}" android:endColor="${a('00', c)}" />`);
  put(`nyx_bg_${t.id}`, `<layer-list ${A}>\n${[
    item(`<gradient android:startColor="${t.bg[0]}" android:centerColor="${t.bg[1]}" android:endColor="${t.bg[2]}" android:angle="315" />`),
    glow(0.12, 0.55, 120, '6B', t.glow), glow(0.95, 0, 150, '40', t.cor),
    item(`<stroke android:width="1dp" android:color="${t.line}" />`)].join('\n')}\n</layer-list>`);
  put(`nyx_btn_${t.id}`, `<ripple ${A} android:color="#50FFFFFF">\n  <item><shape><corners android:radius="18dp" /><gradient android:startColor="${t.btn[0]}" android:endColor="${t.btn[1]}" android:angle="45" /><stroke android:width="1dp" android:color="#59FFFFFF" /></shape></item>\n</ripple>`);
  put(`nyx_bar_${t.id}`, `<scale ${A} android:scaleWidth="100%" android:scaleGravity="left">\n  <shape><corners android:radius="4dp" /><gradient android:startColor="${t.bar[0]}" android:endColor="${t.bar[1]}" /></shape>\n</scale>`);
  put(`nyx_paws_${t.id}`, paws.replaceAll('#14051F', t.paw || t.fur).replaceAll('#F6B8FF', t.rim));
}
put('nyx_track_any', `<shape ${A}><corners android:radius="4dp" /><solid android:color="#2EFFFFFF" /></shape>`);

const k = (c, alpha = 'FF') => `0x${alpha}${c.slice(1)}.toInt()`, list = (l) => `intArrayOf(${l.map((c) => k(c)).join(', ')})`;
const res = (t, n, old) => `R.drawable.${t.id === 'night' ? old : `nyx_${n}_${t.id}`}`;
fs.writeFileSync(path.join(MAIN, 'java/app/nyx/widget/Skins.kt'), `// сделано gen-skins.mjs — цвета менять там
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
${T.map((t) => { const n = t.id === 'night'; return `    Skin("${t.id}", ${k(t.fur)}, ${k(t.rim)}, ${k(t.glow, n ? '30' : '47')}, ${k(t.hair || t.rim)}, ${list(t.ear)}, ${list(t.eye)},
      ${!!t.light}, Mark.${t.mark || 'NONE'}, ${t.ink ? k(t.ink) : 0}, ${t.ink2 ? k(t.ink2) : 0},
      ${k(t.soft)}, ${k(n ? '#D9CCF5' : t.soft)}, ${k(n ? '#F0DDFF' : t.rim)}, ${k(n ? '#A99CC9' : t.soft)}, ${n ? 0 : k(t.soft)},
      ${res(t, 'bg', 'nyx_widget_bg')}, ${res(t, 'btn', 'nyx_widget_btn_main')}, ${res(t, 'bar', 'nyx_bar')}, ${res(t, 'paws', 'nyx_paws')}, R.drawable.${n ? 'nyx_track' : 'nyx_track_any'}),`; }).join('\n')}
  )
  fun of(id: String?) = all.find { it.id == id } ?: all[0]
}
`);
fs.writeFileSync(path.join(HERE, '../../src/widgetCats.json'), `[\n${T.map(({ id, bg, rim, fur, ear, eye, light, mark, ink, ink2, hair }) =>
  `  ${JSON.stringify({ id, bg, rim, fur, ear, eye, light, mark, ink, ink2, hair })}`).join(',\n')}\n]\n`);
