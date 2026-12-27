// Графики для «Системы»: линия ЦП и ГП (одна ось — у обоих одни единицы), сетка, подписи,
// и «перекрестие» с подсказкой: ведёшь пальцем по графику — видно время и значения.
// Цвета проверены валидатором палитры на тёмном фоне карточки (#16102A): различимы и при дальтонизме.
import { memo, useMemo, useRef, useState } from 'react';
import { PanResponder, StyleSheet, Text, View } from 'react-native';
import Svg, { Circle, Line, Path, Rect } from 'react-native-svg';
import { C, F } from './theme';
import { T } from './lang';

export const SERIES = [
  { key: 'cpu', name: T('ЦП'), color: '#9B7BF0' },
  { key: 'gpu', name: T('ГП'), color: '#E0559C' },
];
const H = 200;
const PAD = { l: 38, r: 10, t: 12, b: 22 };
const GAME_H = 18;                       // полоска с играми над графиком

const hhmm = (t) => { const d = new Date(t * 1000); return `${d.getHours()}:${String(d.getMinutes()).padStart(2, '0')}`; };
// значение с единицей: частоты приходят в МГц, показываем в ГГц
export const GHZ = T(' ГГц');
export const fmtVal = (v, unit) => (v == null ? '—'
  : unit === GHZ ? `${(v / 1000).toFixed(1)}${unit}` : `${Math.round(v)}${unit}`);

function pathOf(vals, x, y, gap) {
  let d = '', pen = false;
  vals.forEach((v, i) => {
    if (gap?.(i)) pen = false;                         // дыра во времени (сон ПК, перезапуск Nyx) — разрыв
    if (v == null) { pen = false; return; }          // нет замера — разрыв, а не выдуманная линия
    d += `${pen ? 'L' : 'M'}${x(i).toFixed(1)} ${y(v).toFixed(1)} `;
    pen = true;
  });
  return d;
}

function niceRange(vals, unit) {
  const nums = vals.filter((v) => v != null);
  if (unit === '%') return [0, 100];
  if (!nums.length) return [0, 100];
  const step = unit === GHZ ? 500 : 10, pad = unit === GHZ ? 200 : 5;   // МГц / градусы
  const lo = Math.floor((Math.min(...nums) - pad) / step) * step;
  const hi = Math.ceil((Math.max(...nums) + pad) / step) * step;
  return [Math.max(0, lo), Math.max(lo + 2 * step, hi)];
}

export const LineChart = memo(function LineChart({ t, series, unit, width, games = [] }) {
  const [hover, setHover] = useState(null);
  const n = t.length;
  const [lo, hi] = useMemo(() => niceRange(series.flatMap((s) => s.values), unit), [series, unit]);
  const padT = PAD.t + (games.length ? GAME_H : 0);
  const iw = width - PAD.l - PAD.r, ih = H - padT - PAD.b;
  const y = (v) => padT + ih - ((v - lo) / (hi - lo)) * ih;
  // всё по времени (и точки, и игры), чтобы полосы игр совпадали с линиями даже при дырах в истории
  const t0 = t[0], t1 = t[n - 1];
  const xt = (sec) => PAD.l + Math.max(0, Math.min(1, (sec - t0) / Math.max(1, t1 - t0))) * iw;
  const x = (i) => xt(t[i]);
  const step = n > 1 ? (t1 - t0) / (n - 1) : 10;
  const gap = (i) => i > 0 && t[i] - t[i - 1] > 3 * Math.max(step, 10);
  const bands = games.map(([a, b, name]) => ({ x1: xt(a), x2: Math.max(xt(b), xt(a) + 3), name }))
    .filter((g) => g.x2 > PAD.l && g.x1 < PAD.l + iw);
  const ticks = [lo, (lo + hi) / 2, hi];
  // линии строим заново, только когда пришли новые данные, а не на каждое движение пальца
  const paths = useMemo(() => (n < 2 ? [] : series.map((sr) => pathOf(sr.values, x, y, gap))),
    [t, series, lo, hi, iw, ih]);   // eslint-disable-line react-hooks/exhaustive-deps

  const pick = (px) => {
    if (n < 2) return;
    // ближайшая по времени точка к пальцу
    const sec = t[0] + ((px - PAD.l) / iw) * (t[n - 1] - t[0]);
    let best = 0;
    for (let i = 1; i < n; i++) if (Math.abs(t[i] - sec) < Math.abs(t[best] - sec)) best = i;
    setHover(best);
  };
  const live = useRef(pick);
  live.current = pick;                       // PanResponder создаётся один раз — размеры берём свежие
  const pan = useRef(PanResponder.create({
    onStartShouldSetPanResponder: () => true,
    onMoveShouldSetPanResponder: (_, g) => Math.abs(g.dx) > Math.abs(g.dy),   // вертикально — это прокрутка
    onPanResponderGrant: (e) => live.current(e.nativeEvent.locationX),
    onPanResponderMove: (e) => live.current(e.nativeEvent.locationX),
    onPanResponderRelease: () => setHover(null),
    onPanResponderTerminate: () => setHover(null),
  })).current;

  if (n < 2) {
    return <View style={[s.empty, { width }]}><Text style={s.emptyText}>{T('Собираю данные — первые точки появятся через минуту')}</Text></View>;
  }
  const hx = hover != null ? x(hover) : 0;
  return (
    <View style={{ width, height: H }}
          {...pan.panHandlers}
          accessible accessibilityLabel={series.map((sr) => {
            const last = [...sr.values].reverse().find((v) => v != null);
            return T('{0}: сейчас {1}{2}', sr.name, last ?? T('нет данных'), unit);
          }).join(', ')}>
      <Svg width={width} height={H}>
        {bands.map((g, i) => (
          <Rect key={`b${i}`} x={g.x1} width={g.x2 - g.x1} y={PAD.t} height={GAME_H + ih - 4}
                fill={C.accent} opacity={0.10} rx={4} />
        ))}
        {bands.map((g, i) => (
          <Rect key={`s${i}`} x={g.x1} width={g.x2 - g.x1} y={PAD.t} height={4} fill={C.accent} rx={2} />
        ))}
        {ticks.map((v) => (
          <Line key={v} x1={PAD.l} x2={width - PAD.r} y1={y(v)} y2={y(v)} stroke={C.line} strokeWidth={1} />
        ))}
        {series.map((sr, i) => (
          <Path key={sr.key} d={paths[i]} stroke={sr.color} strokeWidth={2} fill="none"
                strokeLinejoin="round" strokeLinecap="round" />
        ))}
        {hover != null && (
          <>
            <Line x1={hx} x2={hx} y1={padT} y2={padT + ih} stroke={C.muted} strokeWidth={1} strokeDasharray="3 3" />
            {series.map((sr) => sr.values[hover] != null && (
              <Circle key={sr.key} cx={hx} cy={y(sr.values[hover])} r={4.5} fill={sr.color} stroke={C.card} strokeWidth={2} />
            ))}
          </>
        )}
      </Svg>
      {ticks.map((v) => (
        <Text key={v} pointerEvents="none" style={[s.tick, { top: y(v) - 8 }]}>{unit === GHZ ? (v / 1000).toFixed(1) : `${Math.round(v)}${unit}`}</Text>
      ))}
      {bands.map((g, i) => g.x2 - g.x1 > 40 && (
        <Text key={`n${i}`} pointerEvents="none" numberOfLines={1}
              style={[s.game, { left: g.x1 + 4, width: g.x2 - g.x1 - 6 }]}>{g.name}</Text>
      ))}
      <Text pointerEvents="none" style={[s.axis, { left: PAD.l }]}>{hhmm(t[0])}</Text>
      <Text pointerEvents="none" style={[s.axis, { right: PAD.r }]}>{T('сейчас')}</Text>
      {hover != null && (
        <View pointerEvents="none" style={[s.tip, hx > width / 2 ? { right: width - hx + 10 } : { left: hx + 10 }]}>
          <Text style={s.tipTime}>{hhmm(t[hover])}</Text>
          {series.map((sr) => (
            <View key={sr.key} style={s.tipRow}>
              <View style={[s.dot, { backgroundColor: sr.color }]} />
              <Text style={s.tipText}>{sr.name} {fmtVal(sr.values[hover], unit)}</Text>
            </View>
          ))}
        </View>
      )}
    </View>
  );
});

// график для плитки главного экрана: обе температуры на одной шкале, без перекрестия
export const MiniChart = memo(function MiniChart({ data, width, height }) {
  const { t } = data, n = t.length;
  const paths = useMemo(() => {
    if (n < 2) return null;
    const [lo, hi] = niceRange(SERIES.flatMap((x) => data[x.key]), '°');
    const x = (i) => 30 + ((t[i] - t[0]) / Math.max(1, t[n - 1] - t[0])) * (width - 32);
    const y = (v) => height - 6 - ((v - lo) / (hi - lo)) * (height - 12);
    const gap = (i) => i > 0 && t[i] - t[i - 1] > 3 * Math.max(data.step, 10);
    return { lo, hi, lines: SERIES.map((sr) => pathOf(data[sr.key], x, y, gap)) };
  }, [data, t, n, width, height]);
  if (!paths) return <Text style={s.emptyText}>{T('Собираю данные — первые точки появятся через минуту')}</Text>;
  return (
    <View style={{ width, height }}>
      <Svg width={width} height={height}>
        {[6, height - 6].map((y) => <Line key={y} x1={30} x2={width} y1={y} y2={y} stroke={C.line} strokeWidth={1} />)}
        {SERIES.map((sr, i) => <Path key={sr.key} d={paths.lines[i]} stroke={sr.color} strokeWidth={2} fill="none" strokeLinejoin="round" strokeLinecap="round" />)}
      </Svg>
      <Text style={[s.tick, { width: 26, top: -2 }]}>{paths.hi}°</Text>
      <Text style={[s.tick, { width: 26, bottom: -2 }]}>{paths.lo}°</Text>
    </View>
  );
});

// маленький график для карточки: одна линия, без осей
export const Sparkline = memo(function Sparkline({ values, color, width, height }) {
  const nums = values.filter((v) => v != null);
  if (nums.length < 2) return <View style={{ width, height }} />;
  const lo = Math.min(...nums) - 2, hi = Math.max(...nums) + 2;
  const x = (i) => (i / (values.length - 1)) * width;
  const y = (v) => height - ((v - lo) / (hi - lo)) * height;
  return (
    <Svg width={width} height={height}>
      <Path d={pathOf(values, x, y)} stroke={color} strokeWidth={2} fill="none" strokeLinejoin="round" strokeLinecap="round" />
    </Svg>
  );
});

const s = StyleSheet.create({
  empty: { height: H, alignItems: 'center', justifyContent: 'center', padding: 20 },
  emptyText: { fontFamily: F.medium, color: C.dim, fontSize: 13, textAlign: 'center' },
  tick: { position: 'absolute', left: 0, width: PAD.l - 6, textAlign: 'right', fontFamily: F.medium, color: C.dim, fontSize: 11 },
  axis: { position: 'absolute', bottom: 2, fontFamily: F.medium, color: C.dim, fontSize: 11 },
  tip: { position: 'absolute', top: 6, backgroundColor: C.card2, borderRadius: 12, borderWidth: 1, borderColor: C.line,
         paddingHorizontal: 10, paddingVertical: 7, gap: 3 },
  tipTime: { fontFamily: F.bold, color: C.text, fontSize: 12 },
  tipRow: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  dot: { width: 8, height: 8, borderRadius: 4 },
  tipText: { fontFamily: F.bold, color: C.text, fontSize: 12 },
  game: { position: 'absolute', top: PAD.t + 4, fontFamily: F.bold, color: C.text, fontSize: 10, opacity: 0.85 },
});
