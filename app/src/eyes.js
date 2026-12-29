// Обычный вид, без праздников: в темноте за плитками сидят коты, видно только глаза.
// Моргают вразнобой, поглядывают по сторонам, спящие изредка просыпаются, а иногда кто-то переходит на другое место.
// Между движениями экран не перерисовывается: за всех отвечает один таймер, а сами движения короткие.
import { memo, useEffect, useMemo, useRef, useState } from 'react';
import { Animated, Easing, StyleSheet, useWindowDimensions, View } from 'react-native';
import Svg, { Circle, Ellipse, G, Path } from 'react-native-svg';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { onTouch } from './seasons';
import useAppActive from './useAppActive';
import { useSaver } from './saver';

// места в долях свободного поля; первые шесть заняты сразу, на остальные переходят.
// Порядок важен: если поле маленькое, берутся только первые
const SPOTS = [[0.74, 0.22], [0.2, 0.5], [0.56, 0.82], [0.26, 0.08], [0.86, 0.6], [0.13, 0.88], [0.47, 0.36], [0.91, 0.38], [0.45, 0.6]];
const CATS = [        // размер, яркость, наклон, спит ли сначала
  { k: 1.05, dim: 0.6, tilt: -4 }, { k: 0.9, dim: 0.42, tilt: 5, nap: true }, { k: 1, dim: 0.5, tilt: 3 },
  { k: 0.85, dim: 0.42, tilt: -6, nap: true }, { k: 0.9, dim: 0.42, tilt: -5, nap: true }, { k: 0.8, dim: 0.42, tilt: 6 },
];
const NAV = 92, MIN_FREE = 110;      // высота нижней панели с отступом; меньше такого поля глазам тесно
const W = 60, H = 24;
const rnd = (a, b) => a + Math.random() * (b - a);
const ease = Easing.inOut(Easing.quad);
const to = (v, toValue, duration, delay = 0) => Animated.timing(v, { toValue, duration, delay, easing: ease, useNativeDriver: true });

const Both = ({ k, children }) => (
  <Svg width={W * k} height={H * k} viewBox="-30 -12 60 24">
    <G transform="translate(-17 0) scale(-1 1)">{children}</G>
    <G transform="translate(17 0)">{children}</G>
  </Svg>
);
const Lids = memo(({ k }) => <Both k={k}><Path d="M-10 1Q0 8 11 -3" stroke="#A77BE8" strokeWidth="2.4" strokeLinecap="round" fill="none" /></Both>);
const Balls = memo(({ k }) => <Both k={k}><Path d="M-11 4C-8 -7 4 -11 13 -8C12 4 2 11 -11 4z" fill="#B983F0" /></Both>);
const Pupils = memo(({ k }) => <Both k={k}><Ellipse cx="1" cy="-1" rx="2.6" ry="6" fill="#0B0212" /><Circle cx="2.4" cy="-3.6" r="1.3" fill="#fff" /></Both>);

// Один кот: значения анимаций и то, что он умеет. Живёт вне React, чтобы моргание не перерисовывало компоненты.
function makeCat(cfg, spot) {
  const open = new Animated.Value(cfg.nap ? 0 : 1), seen = new Animated.Value(1), look = new Animated.ValueXY({ x: 0, y: 0 });
  const cat = { ...cfg, open, seen, look, awake: !cfg.nap, spot, x: 0, y: 0 };
  const glance = (x, y, hold) => Animated.sequence([to(look, { x, y }, 220), to(look, { x: 0, y: 0 }, 320, hold)]);
  const blink = () => Animated.sequence([to(open, 0, 80), to(open, 1, 130)]);
  cat.blink = () => Animated.sequence(Math.random() < 0.25 ? [blink(), blink()] : [blink()]).start();
  cat.glance = () => glance(rnd(1.8, 3) * (Math.random() < 0.5 ? -1 : 1), rnd(-1, 1), rnd(900, 1800)).start();
  cat.lookAt = (px, py) => {
    const dx = px - cat.x, dy = py - cat.y, d = Math.hypot(dx, dy) || 1;
    glance((dx / d) * 3, (dy / d) * 2, 1700).start();
  };
  cat.sleep = () => { cat.awake = false; to(open, 0, 900).start(); };
  cat.wake = () => { cat.awake = true; to(open, 1, 700).start(); };
  // приоткрыл глаза, осмотрелся и снова уснул
  // (веки и взгляд — отдельно: касание перехватывает взгляд, а веки всё равно должны закрыться)
  cat.peep = () => {
    Animated.sequence([to(open, 0.65, 600), to(open, 0, 800, 2300)]).start();
    Animated.sequence([to(look, { x: -2.6, y: 0 }, 260, 900), to(look, { x: 2.6, y: 0 }, 420, 500), to(look, { x: 0, y: 0 }, 260, 400)]).start();
  };
  cat.move = (go) => to(seen, 0, 700).start(({ finished }) => { if (finished) { go(); to(seen, 1, 900, 500).start(); } });
  cat.rest = () => { open.setValue(cat.awake ? 1 : 0); look.setValue({ x: 0, y: 0 }); seen.setValue(1); };
  return cat;
}

const Eyes = memo(function Eyes({ cat, x, y, dim }) {
  const { k, open, look, seen, tilt } = cat;
  const px = (v) => Animated.multiply(v, k);
  return (
    <Animated.View style={{ position: 'absolute', left: x - (W * k) / 2, top: y - (H * k) / 2, width: W * k, height: H * k, transform: [{ rotate: `${tilt}deg` }],
      opacity: seen.interpolate({ inputRange: [0, 1], outputRange: [0, dim] }) }}>
      <Animated.View style={[StyleSheet.absoluteFill, { opacity: open.interpolate({ inputRange: [0, 0.2, 1], outputRange: [1, 0, 0] }) }]}><Lids k={k} /></Animated.View>
      <Animated.View style={[StyleSheet.absoluteFill, { opacity: open.interpolate({ inputRange: [0, 0.15, 1], outputRange: [0, 1, 1] }), transform: [{ scaleY: open }] }]}>
        <Balls k={k} />
        <Animated.View style={[StyleSheet.absoluteFill, { transform: [{ translateX: px(look.x) }, { translateY: px(look.y) }] }]}><Pupils k={k} /></Animated.View>
      </Animated.View>
    </Animated.View>
  );
});

// free — сколько пустого места под плитками главной; на других вкладках 0: там глаза в нижней половине и бледнее
export default memo(function EyesBackdrop({ free }) {
  const { width, height } = useWindowDimensions();
  const { top, bottom } = useSafeAreaInsets();
  const { still } = useSaver();
  const run = useAppActive() && !still;
  const cats = useMemo(() => CATS.map(makeCat), []);
  const [, redraw] = useState(0);

  const own = free >= MIN_FREE, end = height - bottom - NAV;
  const from = own ? Math.max(top, end - free) : height * 0.45, tall = end - from;
  const count = Math.max(2, Math.min(CATS.length, Math.floor(tall / 38)));
  const shown = useRef(count);
  shown.current = count;

  useEffect(() => {
    if (still) { cats.forEach((c) => c.rest()); return undefined; }
    return onTouch((e) => { const t = e?.nativeEvent; if (t) cats.forEach((c) => c.lookAt(t.pageX, t.pageY)); });
  }, [cats, still]);

  useEffect(() => {
    if (!run) return undefined;
    let timer = null, on = true, moved = 0;
    const act = () => {
      const list = cats.slice(0, shown.current), c = list[Math.floor(Math.random() * list.length)], r = Math.random();
      const awake = list.filter((x) => x.awake).length;
      if (r < 0.07 && list.length === CATS.length && Date.now() > moved) {
        moved = Date.now() + 4000;       // прошлый переход уже закончился
        const empty = SPOTS.map((_, i) => i).filter((i) => !cats.some((x) => x.spot === i));
        const next = empty[Math.floor(Math.random() * empty.length)];
        c.move(() => { if (on) { c.spot = next; redraw((n) => n + 1); } });
      } else if (!c.awake) {
        if (awake < 2 || (r > 0.75 && awake < 4)) c.wake(); else c.peep();
      } else if (r > 0.88 && awake > 2) c.sleep();
      else if (r > 0.55) c.glance();
      else c.blink();
      timer = setTimeout(act, rnd(1400, 3600));
    };
    timer = setTimeout(act, 1200);
    return () => { on = false; clearTimeout(timer); };
  }, [cats, run]);

  return (
    <View style={StyleSheet.absoluteFill} pointerEvents="none">
      {cats.slice(0, count).map((c, i) => {
        const [fx, fy] = SPOTS[c.spot];
        c.x = fx * width;
        c.y = from + 14 + fy * (tall - 28);
        return <Eyes key={i} cat={c} x={c.x} y={c.y} dim={own ? c.dim : c.dim * 0.6} />;
      })}
    </View>
  );
});
