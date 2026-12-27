// Пасхалки с котиками 🐱. Где какой котик:
//   lick  — встряхнули телефон;     blep — «мяу» в поле клавиатуры / иногда при обновлении главной;
//   bye   — плашка таймера выключения; все — «дождь» после 7 тапов по имени ПК;
//   fbi   — ПК заблокирован; shock — ПК пропал из сети; typing — первое открытие клавиатуры.
import { Accelerometer } from 'expo-sensors';
import { createContext, memo, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import Svg, { Defs, LinearGradient, Path, Stop } from 'react-native-svg';
import { Animated, Dimensions, Easing, Image, Keyboard, StyleSheet, Text, View } from 'react-native';
import { C, F } from './theme';
import useAppActive from './useAppActive';
import { useSaver } from './saver';
import { T } from './lang';

export const CATS = {
  nerd: require('../assets/cats/nerd.jpg'),
  angry: require('../assets/cats/angry.jpg'),
  judge: require('../assets/cats/judge.jpg'),
  glasses: require('../assets/cats/glasses.jpg'),
  lick: require('../assets/cats/lick.jpg'),
  tree: require('../assets/cats/tree.jpg'),
  blep: require('../assets/cats/blep.jpg'),
  bye: require('../assets/cats/bye.jpg'),
  shock: require('../assets/cats/shock.jpg'),
  typing: require('../assets/cats/typing.jpg'),
  fbi: require('../assets/cats/fbi.jpg'),
  sleep: require('../assets/cats/sleep.jpg'),
};
const ALL = Object.values(CATS);
// «просто весёлые» котики — для случайных появлений (мяу, обновление); ситуативных (пока, ФБР, шок) тут нет
export const FUN = ['nerd', 'angry', 'judge', 'glasses', 'lick', 'tree', 'blep'];
export const randomFun = () => FUN[Math.floor(Math.random() * FUN.length)];

const Ctx = createContext({ showCat: () => {}, catRain: () => {} });
export const useCats = () => useContext(Ctx);

// Котик выезжает снизу с подписью и снегом, держится пару секунд и уезжает.
function CatPopup({ cat, onDone, top }) {
  const y = useRef(new Animated.Value(1)).current;
  useEffect(() => {
    Animated.sequence([
      Animated.spring(y, { toValue: 0, useNativeDriver: true, speed: 14, bounciness: 9 }),
      Animated.delay(2400),
      Animated.timing(y, { toValue: 1, duration: 280, easing: Easing.in(Easing.cubic), useNativeDriver: true }),
    ]).start(onDone);
  }, [y, onDone]);
  // клавиатура открыта — котик выезжает сверху, чтобы она его не закрыла
  const translateY = y.interpolate({ inputRange: [0, 1], outputRange: [0, top ? -560 : 360] });
  const { still } = useSaver();
  return (
    <View style={StyleSheet.absoluteFill} pointerEvents="none">
      {!still && <Snow count={18} />}
      <Animated.View style={[s.popup, top && s.popupTop, { transform: [{ translateY }, { scale: top ? 0.8 : 1 }] }]}>
        <Image source={cat.img} style={s.popupImg} />
        {cat.text ? <Text style={s.popupText}>{cat.text}</Text> : null}
      </Animated.View>
    </View>
  );
}

function Snow({ count }) {
  const { width, height } = Dimensions.get('window');
  const flakes = useMemo(() => Array.from({ length: count }, () => ({
    x: Math.random() * width, size: 3 + Math.random() * 4, delay: Math.random() * 900,
    dur: 2200 + Math.random() * 1400, v: new Animated.Value(0),
  })), [count, width]);
  useEffect(() => {
    flakes.forEach((f) => Animated.timing(f.v, { toValue: 1, duration: f.dur, delay: f.delay,
      easing: Easing.linear, useNativeDriver: true }).start());
  }, [flakes]);
  return flakes.map((f, i) => (
    <Animated.View key={i} style={{
      position: 'absolute', left: f.x, top: -10, width: f.size, height: f.size, borderRadius: f.size,
      backgroundColor: 'rgba(255,255,255,0.85)',
      opacity: f.v.interpolate({ inputRange: [0, 0.8, 1], outputRange: [1, 1, 0] }),
      transform: [{ translateY: f.v.interpolate({ inputRange: [0, 1], outputRange: [0, height * 0.9] }) }],
    }} />
  ));
}

// Дождь из котиков: падают все сразу, кружась.
// Снег «стряхнули» с имени ПК: хлопья разлетаются из точки и падают
function Puff({ x, y }) {
  const bits = useMemo(() => Array.from({ length: 16 }, () => {
    const a = -Math.PI * (0.1 + Math.random() * 0.8);          // вверх-в стороны
    const r = 30 + Math.random() * 60;
    return { dx: Math.cos(a) * r, dy: Math.sin(a) * r, size: 3 + Math.random() * 4, v: new Animated.Value(0) };
  }), []);
  useEffect(() => {
    Animated.parallel(bits.map((b) => Animated.timing(b.v, { toValue: 1, duration: 1100 + Math.random() * 500,
      easing: Easing.out(Easing.quad), useNativeDriver: true }))).start();
  }, [bits]);
  return bits.map((b, i) => (
    <Animated.View key={i} style={{
      position: 'absolute', left: x, top: y, width: b.size, height: b.size, borderRadius: b.size, backgroundColor: '#fff',
      opacity: b.v.interpolate({ inputRange: [0, 0.7, 1], outputRange: [1, 0.9, 0] }),
      transform: [
        { translateX: b.v.interpolate({ inputRange: [0, 1], outputRange: [0, b.dx] }) },
        // взлёт, потом падение вниз (параболой)
        { translateY: b.v.interpolate({ inputRange: [0, 0.4, 1], outputRange: [0, b.dy, b.dy + 90] }) },
      ],
    }} />
  ));
}

// Дождь из котиков вперемешку со снегом; внизу наметает сугроб, потом он тает
// Сугроб — одна гладкая векторная форма (а не набор кругов, похожий на облака):
// задний слой сиреневый, передний — белый с лёгким градиентом и холмиками по верху.
function driftPath(w, h, hills, base) {
  // плавная кривая по верху: холмы разной высоты, низ — прямоугольник до края
  const step = w / hills.length;
  let d = `M0 ${h} L0 ${base - hills[0] * 0.6}`;
  hills.forEach((hy, k) => {
    const x0 = k * step, x1 = x0 + step;
    d += ` C${x0 + step * 0.35} ${base - hy} ${x1 - step * 0.35} ${base - hy} ${x1} ${base - (hills[k + 1] ?? hy) * 0.6}`;
  });
  return `${d} L${w} ${h} Z`;
}

function SnowDrift({ width }) {
  const H = 130;
  const back = driftPath(width, H, [44, 62, 50, 70, 46], 86);
  const front = driftPath(width, H, [30, 46, 36, 52, 34, 44], 100);
  return (
    <Svg width={width} height={H} style={StyleSheet.absoluteFill}>
      <Defs>
        <LinearGradient id="snowFront" x1="0" y1="0" x2="0" y2="1">
          <Stop offset="0" stopColor="#ffffff" />
          <Stop offset="1" stopColor="#d9d1ff" />
        </LinearGradient>
      </Defs>
      <Path d={back} fill="#b9a9ff" opacity={0.45} />
      <Path d={front} fill="url(#snowFront)" />
    </Svg>
  );
}

function Sparkle({ x, y, delay, v }) {
  return (
    <Animated.Text style={{
      position: 'absolute', left: `${x}%`, bottom: y, color: '#fff', fontSize: 10,
      opacity: v.interpolate({ inputRange: [0, 0.5, 1], outputRange: [0, 1, 0] }),
      transform: [{ scale: v.interpolate({ inputRange: [0, 0.5, 1], outputRange: [0.4, 1.1, 0.4] }) }],
    }}>✦</Animated.Text>
  );
}

// Дождь из котиков вперемешку со снегом. Котики улетают за край экрана, а сугроб внизу
// растёт, искрится и тает последним.
function CatRain({ onDone, from }) {
  // 'screen', а не 'window': на Android «window» без полосы навигации — котики застревали над ней
  const { width, height } = Dimensions.get('screen');
  const drops = useMemo(() => Array.from({ length: 16 }, (_, i) => ({
    img: ALL[i % ALL.length], x: Math.random() * (width - 70), delay: 300 + Math.random() * 1100,
    dur: 1600 + Math.random() * 1000, spin: Math.random() > 0.5 ? 1 : -1, v: new Animated.Value(0),
  })), [width]);
  const flakes = useMemo(() => Array.from({ length: 46 }, () => ({
    x: Math.random() * width, size: 3 + Math.random() * 5, delay: Math.random() * 2400,
    dur: 1600 + Math.random() * 1400, drift: (Math.random() - 0.5) * 60, v: new Animated.Value(0),
  })), [width]);
  const sparkles = useMemo(() => Array.from({ length: 7 }, () => ({
    x: 4 + Math.random() * 90, y: 20 + Math.random() * 50, delay: Math.random() * 900, v: new Animated.Value(0),
  })), []);
  const drift = useRef(new Animated.Value(0)).current;      // сугроб: 0 → вырос → (держится) → растаял
  useEffect(() => {
    const fall = Animated.parallel([
      ...drops.map((d) => Animated.timing(d.v, { toValue: 1, duration: d.dur, delay: d.delay,
        easing: Easing.in(Easing.quad), useNativeDriver: true })),
      ...flakes.map((f) => Animated.timing(f.v, { toValue: 1, duration: f.dur, delay: f.delay,
        easing: Easing.linear, useNativeDriver: true })),
      Animated.sequence([
        Animated.delay(700),
        Animated.timing(drift, { toValue: 1, duration: 2400, easing: Easing.out(Easing.cubic), useNativeDriver: true }),
      ]),
    ]);
    const shine = Animated.loop(Animated.stagger(180, sparkles.map((sp) =>
      Animated.timing(sp.v, { toValue: 1, duration: 900, delay: sp.delay, easing: Easing.inOut(Easing.quad), useNativeDriver: true }))));
    let melt = null;
    fall.start(({ finished }) => {
      if (!finished) return;                    // остановили (ушли с экрана) — onDone не зовём
      shine.start();
      // котиков уже нет — сугроб ещё немного лежит, искрится и медленно тает
      melt = Animated.sequence([
        Animated.delay(1200),
        Animated.timing(drift, { toValue: 2, duration: 1600, easing: Easing.in(Easing.quad), useNativeDriver: true }),
      ]);
      melt.start(({ finished: ok }) => { shine.stop(); if (ok) onDone(); });
    });
    return () => { fall.stop(); shine.stop(); if (melt) melt.stop(); };
  }, [drops, flakes, sparkles, drift, onDone]);
  return (
    <View style={StyleSheet.absoluteFill} pointerEvents="none">
      {from && <Puff x={from.x} y={from.y} />}
      {drops.map((d, i) => (
        <Animated.Image key={i} source={d.img} style={[s.drop, { left: d.x, transform: [
          { translateY: d.v.interpolate({ inputRange: [0, 1], outputRange: [-90, height + 120] }) },
          { rotate: d.v.interpolate({ inputRange: [0, 1], outputRange: ['0deg', `${d.spin * 300}deg`] }) },
        ] }]} />
      ))}
      {flakes.map((f, i) => (
        <Animated.View key={'f' + i} style={{
          position: 'absolute', left: f.x, top: -10, width: f.size, height: f.size, borderRadius: f.size,
          backgroundColor: '#fff',
          // долетела до сугроба — тает (иначе внизу оставалась строчка точек)
          opacity: f.v.interpolate({ inputRange: [0, 0.8, 1], outputRange: [0.85, 0.85, 0] }),
          transform: [
            { translateY: f.v.interpolate({ inputRange: [0, 1], outputRange: [0, height - 60] }) },
            { translateX: f.v.interpolate({ inputRange: [0, 1], outputRange: [0, f.drift] }) },
          ],
        }} />
      ))}
      <Animated.View style={[s.drift, {
        opacity: drift.interpolate({ inputRange: [0, 0.15, 1, 1.6, 2], outputRange: [0, 1, 1, 0.8, 0] }),
        transform: [{ translateY: drift.interpolate({ inputRange: [0, 1, 2], outputRange: [110, 0, 60] }) }],
      }]}>
        <SnowDrift width={width} />
        {sparkles.map((sp, i) => <Sparkle key={i} {...sp} />)}
      </Animated.View>
    </View>
  );
}

export function CatProvider({ children, shake = true }) {
  const active = useAppActive();
  const [cat, setCat] = useState(null);
  const [rain, setRain] = useState(false);
  const busy = useRef(false);
  const kbd = useRef(false);   // ref, не state: место котика фиксируется в момент показа и не прыгает
  useEffect(() => {
    const a = Keyboard.addListener('keyboardDidShow', () => { kbd.current = true; });
    const b = Keyboard.addListener('keyboardDidHide', () => { kbd.current = false; });
    return () => { a.remove(); b.remove(); };
  }, []);

  // opts.top — показать сверху (экраны с клавиатурой: снизу её не видно)
  const showCat = useCallback((name, text, opts = {}) => {
    if (busy.current) return;                 // по одному котику за раз
    busy.current = true;
    setCat({ img: CATS[name] || ALL[Math.floor(Math.random() * ALL.length)], text, top: !!opts.top || kbd.current, id: Date.now() });
  }, []);
  // from — точка {x, y} на экране, откуда «стряхнуть» снежок (например, имя ПК)
  const { on: saver } = useSaver();
  const catRain = useCallback((from) => {
    if (busy.current) return;
    busy.current = true;
    setRain({ from: from || null });
  }, []);
  const done = useCallback(() => { busy.current = false; setCat(null); setRain(false); }, []);

  // потрясла телефон — котик-облизун
  // слушаем датчик только пока приложение на экране и не идёт управление ПК (там трясти — нормально)
  useEffect(() => {
    if (!active || !shake || saver) return undefined;       // в режиме экономии датчик не слушаем
    let last = 0;
    Accelerometer.setUpdateInterval(220);
    const sub = Accelerometer.addListener(({ x, y, z }) => {
      const g = Math.sqrt(x * x + y * y + z * z);
      if (g > 2.3 && Date.now() - last > 4000) {
        last = Date.now();
        showCat('lick', T('Мур! Не тряси, я падаю >_<'));
      }
    });
    return () => sub.remove();
  }, [showCat, active, shake, saver]);

  const value = useMemo(() => ({ showCat, catRain }), [showCat, catRain]);
  return (
    <Ctx.Provider value={value}>
      {children}
      {cat && <CatPopup key={cat.id} cat={cat} onDone={done} top={cat.top} />}
      {rain && <CatRain onDone={done} from={rain.from} />}
    </Ctx.Provider>
  );
}

const s = StyleSheet.create({
  popup: { position: 'absolute', alignSelf: 'center', bottom: 110, alignItems: 'center', backgroundColor: C.card,
           borderRadius: 26, padding: 10, borderWidth: 1, borderColor: C.line, maxWidth: 260 },
  // над клавиатурой: пониже шапки, чуть меньше, чтобы влезть между шапкой и полем ввода
  popupTop: { bottom: undefined, top: 200 },
  popupImg: { width: 220, height: 220, borderRadius: 18 },
  popupText: { fontFamily: F.bold, color: C.text, fontSize: 15, marginTop: 8, marginBottom: 2, textAlign: 'center' },
  star: { position: 'absolute', top: 0, color: '#e9e4ff' },
  cap: { position: 'absolute', left: -4, top: 0, height: 16 },
  drift: { position: 'absolute', left: 0, right: 0, bottom: -24, height: 130 },
  drop: { position: 'absolute', top: 0, width: 70, height: 70, borderRadius: 18 },
});

// ---------- зимняя тема: тихий снег на фоне (с 20 декабря по 10 января) ----------
export function isWinter(d = new Date()) {
  const m = d.getMonth() + 1, day = d.getDate();
  return (m === 12 && day >= 20) || (m === 1 && day <= 10);
}

// Слои глубины: дальние — мелкие, тусклые и медленные; ближние — крупнее и быстрее.
const LAYERS = [
  { n: 8, size: [1.5, 2.5], dur: [16000, 22000], op: [0.18, 0.32], drift: [6, 12] },
  { n: 6, size: [2.5, 4], dur: [10000, 14000], op: [0.3, 0.5], drift: [12, 22] },
  { n: 3, size: [4.5, 6], dur: [7000, 9000], op: [0.45, 0.65], drift: [20, 34] },
];
const rnd = ([a, b]) => a + Math.random() * (b - a);

const Flake = memo(function Flake({ layer, star, width, height, run }) {
  const cfg = useMemo(() => ({
    x: Math.random() * width, size: rnd(layer.size), dur: rnd(layer.dur), opacity: rnd(layer.op),
    drift: rnd(layer.drift), phase: Math.random(), spin: Math.random() > 0.5 ? 1 : -1,
  }), [layer, width]);
  const v = useRef(new Animated.Value(cfg.phase)).current;
  const pos = useRef(cfg.phase);          // где замерла
  useEffect(() => {
    if (!run) { v.stopAnimation((x) => { pos.current = x; }); return undefined; }
    v.setValue(pos.current);
    // начинаем с середины пути (phase), чтобы снег уже лежал на экране, а не начинался сверху
    const first = Animated.timing(v, { toValue: 1, duration: cfg.dur * (1 - pos.current), easing: Easing.linear, useNativeDriver: true });
    const loop = Animated.loop(Animated.timing(v, { toValue: 1, duration: cfg.dur, easing: Easing.linear, useNativeDriver: true }));
    first.start(({ finished }) => { if (finished) { v.setValue(0); loop.start(); } });
    return () => { first.stop(); loop.stop(); };
  }, [v, cfg, run]);
  const transform = [
    { translateY: v.interpolate({ inputRange: [0, 1], outputRange: [-20, height + 20] }) },
    { translateX: v.interpolate({ inputRange: [0, 0.25, 0.5, 0.75, 1], outputRange: [0, cfg.drift, 0, -cfg.drift, 0] }) },
  ];
  if (star) {
    // плоская снежинка не кувыркается ребром (выглядело как летающая картинка):
    // медленно вращается и чуть «дышит» размером — будто приближается и отдаляется
    transform.push(
      { rotate: v.interpolate({ inputRange: [0, 1], outputRange: ['0deg', `${cfg.spin * 200}deg`] }) },
      { scale: v.interpolate({ inputRange: [0, 0.5, 1], outputRange: [0.85, 1.15, 0.85] }) },
    );
    return (
      <Animated.Text style={[s.star, { left: cfg.x, fontSize: 10 + cfg.size * 1.6, opacity: cfg.opacity + 0.1, transform }]}>
        ❄
      </Animated.Text>
    );
  }
  // ближний слой — объёмный шарик с мягким сиянием вокруг, дальние — просто точки
  if (layer === LAYERS[2]) {
    const halo = cfg.size * 2.6;
    return (
      <Animated.View style={{ position: 'absolute', left: cfg.x - halo / 2, top: -halo / 2, width: halo, height: halo,
                              alignItems: 'center', justifyContent: 'center', opacity: cfg.opacity, transform }}>
        <View style={{ position: 'absolute', width: halo, height: halo, borderRadius: halo, backgroundColor: 'rgba(220,210,255,0.18)' }} />
        <View style={{ width: cfg.size, height: cfg.size, borderRadius: cfg.size, backgroundColor: '#fff' }}>
          <View style={{ position: 'absolute', left: cfg.size * 0.2, top: cfg.size * 0.15, width: cfg.size * 0.35,
                         height: cfg.size * 0.35, borderRadius: cfg.size, backgroundColor: '#ffffff' }} />
        </View>
      </Animated.View>
    );
  }
  return (
    <Animated.View style={{
      position: 'absolute', left: cfg.x, top: 0, width: cfg.size, height: cfg.size, borderRadius: cfg.size,
      backgroundColor: '#fff', opacity: cfg.opacity, transform,
    }} />
  );
});

// Анимации на «родном» потоке (useNativeDriver) JS не нагружают, но экран из-за них рисуется каждый кадр.
// Поэтому снег идёт, пока телефоном пользуются, а без касаний замирает до следующего.
const SNOW_IDLE_MS = 40e3;
let wake = null;
export const touched = () => wake?.();

export const WinterSnow = memo(function WinterSnow() {
  const { width, height } = Dimensions.get('window');
  const [run, setRun] = useState(true);
  useEffect(() => {
    let timer = null;
    const go = () => { setRun(true); clearTimeout(timer); timer = setTimeout(() => setRun(false), SNOW_IDLE_MS); };
    wake = go;
    go();
    return () => { clearTimeout(timer); if (wake === go) wake = null; };
  }, []);
  if (!isWinter()) return null;
  return (
    <View style={StyleSheet.absoluteFill} pointerEvents="none">
      {LAYERS.map((layer, li) => Array.from({ length: layer.n }, (_, i) => (
        <Flake key={`${li}-${i}`} layer={layer} star={li > 0 && i < 2} width={width} height={height} run={run} />
      )))}
    </View>
  );
});

// Снежная шапка поверх текста (имя ПК зимой): волнистый снежок по верху букв с капельками
export function SnowCap({ width }) {
  if (!isWinter() || !width) return null;
  const W = width + 8;
  return (
    <Svg width={W} height={16} viewBox="0 0 100 16" preserveAspectRatio="none" style={[s.cap, { width: W }]} pointerEvents="none">
      <Path fill="#5b3fa8" opacity={0.8} transform="translate(0 1.5)"
            d="M0 11 Q3 5 9 7 Q14 1 22 5 Q27 2 33 6 Q40 0 49 5 Q55 2 61 6 Q68 1 77 5 Q83 2 89 6 Q96 4 100 9 L100 11 Q95 13 90 11 Q86 16 82 11 Q70 13 60 11 Q56 15 52 11 Q40 13 30 11 Q26 14 22 11 Q10 13 0 12 Z" />
      <Path fill="#ece7ff"
            d="M0 11 Q3 5 9 7 Q14 1 22 5 Q27 2 33 6 Q40 0 49 5 Q55 2 61 6 Q68 1 77 5 Q83 2 89 6 Q96 4 100 9 L100 11 Q95 13 90 11 Q86 16 82 11 Q70 13 60 11 Q56 15 52 11 Q40 13 30 11 Q26 14 22 11 Q10 13 0 12 Z" />
    </Svg>
  );
}
