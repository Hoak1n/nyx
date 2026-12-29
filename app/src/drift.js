// Зимой снег копится на нижней панели главной. Ведёшь по нему пальцем — сметается и скатывается в снежок:
// бросишь — разобьётся о «стекло», отпустишь тихо — упадёт обратно горкой.
import { memo, useEffect, useMemo, useRef, useState } from 'react';
import { Animated, Easing, StyleSheet, useWindowDimensions, View } from 'react-native';
import Svg, { Circle, Defs, G, LinearGradient, Path, Stop } from 'react-native-svg';
import { onTouch, useAwake } from './seasons';
import { C } from './theme';

const N = 44, EDGE = 9, ROUND = 34;          // столбиков снега; отступ от краёв панели; её скругление
const TOP = 44, TICK = 300;                  // место над панелью; как часто подсыпает
const BALL = 32, SMALL = 6;                  // самый большой снежок (радиус) и слишком мелкий, чтобы лететь
// где ветер надул больше, а где меньше — каждый раз по-своему
const PH = [0, 0, 0].map(() => Math.random() * 6.28);
const cap = (i) => 15 + 7 * Math.sin(i * 0.2 + PH[0]) + 4 * Math.sin(i * 0.43 + PH[1]) + 1.5 * Math.sin(i * 1.1 + PH[2]);
// круче этого склон не держится (разница соседних столбиков); надутые ветром горки стоят
const HOLD = Array.from({ length: N }, (_, i) => 0.7 + Math.abs(cap(i) - cap(i + 1)));
// живёт, пока открыто приложение: при смене вкладки сугроб не пропадает
let snow = Array.from({ length: N }, () => 0);

// подсыпает так, чтобы рос незаметно для глаза (весь сугроб — минут за шесть); true — если что-то изменилось
function grow() {
  const next = snow.slice(), was = snow;
  const at = Math.random() * N, much = 0.09 * cap(Math.floor(at)) / 15;
  for (let i = 0; i < N; i++) next[i] += much * Math.exp(-((i - at) ** 2) / 24);
  // горка выше обычного оседает понемногу
  snow = next.map((v, i) => Math.min(Math.max(cap(i), was[i] - 0.03), v));
  return snow.some((v, i) => Math.abs(v - was[i]) > 0.004);
}
// Крутой склон осыпается к соседям, пока не станет пологим: снег не пропадает, а стекает. true — ещё сыплется
let back = false;
function slide() {
  let moving = false;
  back = !back;                              // то слева направо, то наоборот: иначе всё уползало бы в одну сторону
  for (let k = 0; k < N - 1; k++) {
    const i = back ? N - 2 - k : k, d = snow[i] - snow[i + 1], over = Math.abs(d) - HOLD[i];
    if (over < 0.1) continue;
    const q = Math.sign(d) * over * 0.22;
    snow[i] -= q; snow[i + 1] += q;
    moving = true;
  }
  return moving;
}

// Верх панели — «таблетка»: у краёв он уходит вниз, и снега на склоне держится меньше
const slope = (x, w) => { const d = ROUND - Math.min(x, w - x); return d > 0 ? Math.sqrt(1 - Math.min(1, d / ROUND) ** 2) : 1; };
const panelY = (x, w) => ROUND * (1 - slope(x, w));
function shape(w) {
  const step = (w - EDGE * 2) / (N - 1), up = [], down = [];
  for (let i = 0; i < N; i++) {
    const x = EDGE + i * step, y = TOP + panelY(x, w), h = snow[i] * slope(x, w) * Math.min(1, Math.sqrt(Math.min(i, N - 1 - i) / 4));      // к краям сходит на нет
    up.push([x, y - h]);
    // чуть свисает с панели; где снега нет — ничего не свисает
    down.push([x, y + Math.min(h * 0.5, 3.5 + 1.8 * Math.sin(i * 0.9))]);
  }
  const line = (p) => p.slice(1).map(([x, y], i) => { const [a, b] = p[i]; return `Q${a.toFixed(1)} ${b.toFixed(1)} ${((a + x) / 2).toFixed(1)} ${((b + y) / 2).toFixed(1)}`; }).join('') + `L${p[N - 1].map((v) => v.toFixed(1)).join(' ')}`;
  down.reverse();
  return `M${up[0].map((v) => v.toFixed(1)).join(' ')}${line(up)}L${down[0].map((v) => v.toFixed(1)).join(' ')}${line(down)}Z`;
}

// Касания ловит корень приложения: снег не закрывает плитки и вкладки, а забирает палец, только если повели вбок по снегу
let live = null;
export const snowHands = {
  onMoveShouldSetResponderCapture: (e) => !!live?.wants(e.nativeEvent),
  onResponderGrant: (e) => live?.take(e.nativeEvent),
  onResponderMove: (e) => live?.drag(e.nativeEvent),
  onResponderRelease: () => live?.drop(true),
  onResponderTerminate: () => live?.drop(false),
};

const Ball = memo(() => (
  <Svg width={BALL * 2} height={BALL * 2} viewBox="-32 -32 64 64">
    <Path fill="#F1EEFF" d="M0 -31C6 -32 10 -28 16 -27S25 -20 27 -14S32 -6 31 1S28 11 25 17S16 25 11 28S-2 32 -8 30S-20 26 -24 20S-32 8 -31 0S-28 -12 -23 -19S-8 -31 0 -31z" />
    <Path fill="none" stroke="#CFC8F2" strokeWidth="3" strokeLinecap="round" d="M-19 -8Q-14 -19 -2 -20M20 -9Q23 2 16 11M-14 17Q-4 23 6 19M-8 -3Q-3 -9 5 -7M-3 8Q4 9 7 3" />
    <Path fill="none" stroke="#fff" strokeWidth="3.5" strokeLinecap="round" d="M7 -20Q13 -18 16 -13M-22 3Q-21 9 -17 13" />
  </Svg>
));
const Splat = memo(() => (
  <Svg width={120} height={120} viewBox="-60 -60 120 120">
    <Path fill="#F1EEFF" d="M0 -30C8 -34 12 -46 19 -42S16 -26 23 -22S44 -26 45 -18S30 -8 30 0S46 10 42 18S24 16 19 22S20 44 11 45S2 30 -5 29S-22 42 -28 36S-20 20 -26 14S-46 10 -45 2S-28 -4 -27 -11S-38 -28 -31 -33S-14 -22 -9 -26S-6 -28 0 -30z" />
    <Path fill="#fff" d="M-2 -17C10 -19 17 -9 16 1S4 17 -6 14S-18 2 -15 -7S-8 -16 -2 -17z" />
    <G fill="#F1EEFF"><Circle cx="34" cy="-39" r="4" /><Circle cx="53" cy="4" r="3" /><Circle cx="30" cy="41" r="4.500" /><Circle cx="-44" cy="26" r="3.500" /><Circle cx="-51" cy="-18" r="3" /><Circle cx="-10" cy="-49" r="3" /></G>
  </Svg>
));

const to = (v, toValue, duration, easing = Easing.linear, delay = 0) => Animated.timing(v, { toValue, duration, easing, delay, useNativeDriver: true });

export default memo(function SnowDrift() {
  const { width: screenW } = useWindowDimensions();
  const [w, setW] = useState(0);
  const [, redraw] = useState(0);
  const run = useAwake();
  const box = useRef(null);
  const a = useMemo(() => ({
    x: new Animated.Value(0), y: new Animated.Value(0), size: new Animated.Value(0), turn: new Animated.Value(0),
    sx: new Animated.Value(0), sy: new Animated.Value(0), ss: new Animated.Value(1), so: new Animated.Value(0),
  }), []);

  useEffect(() => {
    if (!run) return undefined;
    const t = setInterval(() => { if (grow()) redraw((n) => n + 1); }, TICK);
    return () => clearInterval(t);
  }, [run]);

  useEffect(() => {
    if (!w) return undefined;
    const step = (w - EDGE * 2) / (N - 1), col = (x) => (x - EDGE) / step;
    let org = null, start = null, ball = null, on = true;
    const paint = () => on && redraw((n) => n + 1);
    let falling = 0;
    const flow = () => {
      if (falling || !on) return;
      falling = setInterval(() => { if (slide()) paint(); else { clearInterval(falling); falling = 0; } }, 33);
    };
    const locate = (then) => box.current?.measure((_x, _y, _w, _h, px, py) => { org = { x: px, y: py + TOP }; then?.(); });
    locate();
    const at = (t) => ({ x: t.pageX - org.x, y: t.pageY - org.y });       // от левого верхнего угла панели
    const radius = (mass) => Math.min(BALL, Math.sqrt(mass));
    const off = onTouch((e) => {
      const t = e?.nativeEvent;
      start = null;
      if (!t || !org || t.touches?.length > 1) return;
      const p = at(t), c = Math.round(col(p.x));
      if (p.y > -TOP && p.y < 18 && snow.some((h, i) => Math.abs(i - c) <= 3 && h > 2)) start = p;
    });

    // куда упал тихо отпущенный снежок — там горка
    const pile = (x, mass) => {
      const c = Math.max(1, Math.min(N - 2, col(x))), wide = Math.max(2, Math.sqrt(mass) / 6);
      const bell = snow.map((_, i) => Math.exp(-((i - c) ** 2) / (2 * wide * wide))), sum = bell.reduce((s, v) => s + v, 0);
      snow = snow.map((h, i) => Math.min(TOP - 6, h + (bell[i] / sum) * mass));
      paint(); flow();
    };
    const splat = (x, y, r) => {
      a.sx.setValue(x); a.sy.setValue(y); a.ss.setValue(r / 60); a.so.setValue(1); a.size.setValue(0);
      Animated.sequence([
        to(a.ss, r / 26, 130, Easing.out(Easing.quad)),
        Animated.parallel([to(a.sy, y + 26, 1800, Easing.in(Easing.quad), 500), to(a.so, 0, 1500, Easing.linear, 800)]),
      ]).start();
    };

    live = {
      wants: (t) => {
        if (!start || !org || ball || t.touches?.length > 1) return false;
        const p = at(t), dx = Math.abs(p.x - start.x), dy = Math.abs(p.y - start.y);
        return dx > 6 && dx > dy;
      },
      take: (t) => {
        [a.x, a.y, a.size, a.turn].forEach((v) => v.stopAnimation());
        ball = { ...start, mass: 0, turn: 0, path: [] };
        start = null;
        live.drag(t);
      },
      drag: (t) => {
        if (!ball) return;
        const p = at(t), from = Math.min(ball.x, p.x), till = Math.max(ball.x, p.x), r = radius(ball.mass);
        if (p.y > -TOP - r && p.y < 40) {
          let got = 0;
          snow = snow.map((h, i) => {
            const x = EDGE + i * step;
            if (x < from - r * 0.7 - 6 || x > till + r * 0.7 + 6) return h;
            got += h;
            return 0;
          });
          if (got) { ball.mass += got; paint(); flow(); }
        }
        const now = radius(ball.mass);
        ball.turn += (p.x - ball.x) / Math.max(10, now);
        ball.x = p.x; ball.y = p.y;
        ball.path = [...ball.path.filter((q) => t.timestamp - q.t < 90), { x: p.x, y: p.y, t: t.timestamp }];
        a.x.setValue(p.x); a.y.setValue(Math.min(p.y, 4) - now * 0.8); a.size.setValue(now / BALL); a.turn.setValue(ball.turn);
      },
      drop: (thrown) => {
        const b = ball;
        ball = null;
        if (!b) return;
        const r = radius(b.mass), first = b.path[0], last = b.path[b.path.length - 1];
        const dt = Math.max(16, last.t - first.t), vx = (last.x - first.x) / dt, vy = (last.y - first.y) / dt;
        if (r < SMALL) { to(a.size, 0, 160).start(); pile(b.x, b.mass); return; }
        if (thrown && vy < -0.35) {                       // бросок вверх
          const x = Math.max(r - org.x, Math.min(screenW - org.x - r, b.x + vx * 420)), y = Math.max(60 - org.y, b.y + vy * 420 - 60);
          Animated.parallel([to(a.x, x, 380), to(a.y, y, 380, Easing.out(Easing.quad)), to(a.turn, b.turn + vx * 6, 380), to(a.size, (r / BALL) * 0.8, 380)])
            .start(({ finished }) => finished && on && splat(x, y, r));
          return;
        }
        const x = Math.max(r, Math.min(w - r, b.x + (thrown ? vx * 160 : 0)));
        Animated.parallel([to(a.x, x, 260, Easing.out(Easing.quad)), to(a.y, -r * 0.6, 260, Easing.in(Easing.quad))]).start(() => {
          to(a.size, 0, 140).start();
          pile(x, b.mass);
        });
      },
    };
    const mine = live;
    return () => { on = false; clearInterval(falling); off(); if (ball) pile(ball.x, ball.mass); if (live === mine) live = null; };
  }, [w, a, screenW]);

  return (
    <View ref={box} style={s.box} pointerEvents="none" onLayout={(e) => setW(e.nativeEvent.layout.width)}>
      {w > 0 && (
        <Svg width={w} height={TOP + ROUND + 6} style={StyleSheet.absoluteFill}>
          <Defs>
            <LinearGradient id="drift" gradientUnits="userSpaceOnUse" x1="0" y1={TOP - 26} x2="0" y2={TOP + 8}>
              <Stop offset="0" stopColor={C.snowTop} /><Stop offset="1" stopColor={C.snowLow} />
            </LinearGradient>
          </Defs>
          <Path d={shape(w)} fill="url(#drift)" />
        </Svg>
      )}
      <Animated.View style={[s.ball, { transform: [{ translateX: a.x }, { translateY: a.y }, { scale: a.size }, { rotate: a.turn.interpolate({ inputRange: [-1, 1], outputRange: ['-1rad', '1rad'] }) }] }]}><Ball /></Animated.View>
      <Animated.View style={[s.splat, { opacity: a.so, transform: [{ translateX: a.sx }, { translateY: a.sy }, { scale: a.ss }] }]}><Splat /></Animated.View>
    </View>
  );
});

const s = StyleSheet.create({
  box: { position: 'absolute', left: 0, right: 0, top: -TOP, height: TOP + ROUND + 6 },
  ball: { position: 'absolute', left: -BALL, top: TOP - BALL },
  splat: { position: 'absolute', left: -60, top: TOP - 60 },
});
