// Украшения по времени года. Зимой — снег (cats.js), весной — сакура, 14 февраля — сердечки: фон,
// то, что летает вокруг, и котик, который выглядывает из-за нижней панели главной. В обычные дни — глаза в темноте (eyes.js). Меняются сами, по дате.
import { memo, useEffect, useMemo, useRef, useState } from 'react';
import { Animated, Easing, StyleSheet, useWindowDimensions, View } from 'react-native';
import Svg, { Circle, Defs, G, LinearGradient, Path, Rect, Stop } from 'react-native-svg';
import NyxCat from './NyxCat';
import { useSaver } from './saver';
import { light } from './theme';
import useAppActive from './useAppActive';

export function seasonOf(d) {
  const m = d.getMonth() + 1, day = d.getDate();
  if ((m === 12 && day >= 20) || (m === 1 && day <= 15)) return 'winter';
  if (m === 2 && day >= 13 && day <= 15) return 'love';
  if (m >= 3 && m <= 5) return 'spring';
  return 'eyes';
}
export const useSeason = () => seasonOf(new Date());

// где коснулись экрана: туда смотрят глаза, оттуда начинается снежок
const touches = new Set();
export const onTouch = (f) => { touches.add(f); return () => touches.delete(f); };
export const touched = (e) => touches.forEach((f) => f(e));

// Снег и лепестки движутся, пока приложением пользуются. Экран не трогают — замирают: ради них телефон
// рисует 60 кадров в секунду (треть ядра), а смотреть уже некому. Коснулись — летят дальше с того же места.
const CALM_MS = 20e3;
export function useAwake() {
  const active = useAppActive();
  const [on, setOn] = useState(true);
  useEffect(() => {
    if (!active) return undefined;
    let t;
    const wake = () => { setOn(true); clearTimeout(t); t = setTimeout(() => setOn(false), CALM_MS); };
    wake();
    const off = onTouch(wake);
    return () => { off(); clearTimeout(t); };
  }, [active]);
  return active && on;
}

const PINK = '#FFB7D9';
// общее у весны и 14 февраля: фон сверху и снизу, цвет выбранной вкладки
const LOOKS = light ? { spring: ['#FFDFEE', '#F6F1FC', '#C2377F'], love: ['#FFD6E4', '#F8F0F8', '#D61F69'] }
  : { spring: ['#2B1633', '#0D0A18', PINK], love: ['#2A0F2C', '#0F0714', '#FF7DB2'] };
export const accentOf = (season) => LOOKS[season]?.[2];
export const hasCat = (season) => season in LOOKS;
const PETAL = 'M0 -10C7 -7 8 3 0 10C-8 3 -7 -7 0 -10z';
const Leaf = memo(function Leaf({ size }) {
  return <Svg width={size} height={size} viewBox="-11 -11 22 22"><Path d={PETAL} fill={light ? '#F48DBD' : PINK} /></Svg>;
});

const HEART = 'M0 6C-5 -3 -14 1 -10 9C-8 13 -3 16 0 19C3 16 8 13 10 9C14 1 5 -3 0 6z', REDS = ['#FF5C9A', '#F9A8D4'];
const Heart = memo(function Heart({ size, color = REDS[0] }) {
  return <Svg width={size} height={size} viewBox="-12 -1 24 22"><Path d={HEART} fill={color} /></Svg>;
});

// ---------- лепестки и сердечки на фоне ----------
const rnd = (a, b) => a + Math.random() * (b - a);
const Petal = memo(function Petal({ love, color, near, width, height, run }) {
  const cfg = useMemo(() => ({
    x: Math.random(), size: near ? rnd(13, 18) : rnd(7, 11), dur: near ? rnd(11e3, 15e3) : rnd(17e3, 24e3),
    opacity: near ? rnd(0.6, 0.85) : rnd(0.3, 0.5), drift: rnd(18, 46), at: Math.random(),
    // сердечко кувыркаться не должно — только покачивается
    turn: (love ? rnd(15, 30) : rnd(200, 420)) * (Math.random() > 0.5 ? 1 : -1),
  }), [near, love]);
  const v = useRef(new Animated.Value(cfg.at)).current;
  const pos = useRef(cfg.at);          // где замер
  useEffect(() => {
    if (!run) return undefined;
    v.setValue(pos.current);
    const fall = (dur) => Animated.timing(v, { toValue: 1, duration: dur, easing: Easing.linear, useNativeDriver: true });
    const first = fall(cfg.dur * (1 - pos.current)), loop = Animated.loop(fall(cfg.dur));
    first.start(({ finished }) => { if (finished) { v.setValue(0); loop.start(); } });
    return () => { first.stop(); loop.stop(); v.stopAnimation((x) => { pos.current = x; }); };
  }, [v, cfg, run]);
  return (
    <Animated.View style={{ position: 'absolute', left: cfg.x * width, top: 0, opacity: cfg.opacity, transform: [
      { translateY: v.interpolate({ inputRange: [0, 1], outputRange: love ? [height + 24, -24] : [-24, height + 24] }) },
      { translateX: v.interpolate({ inputRange: [0, 0.25, 0.5, 0.75, 1], outputRange: [0, cfg.drift, 0, -cfg.drift, 0] }) },
      { rotate: v.interpolate({ inputRange: [0, 1], outputRange: [love ? `${-cfg.turn}deg` : '0deg', `${cfg.turn}deg`] }) },
    ] }}>
      {love ? <Heart size={cfg.size * 1.15} color={color} /> : <Leaf size={cfg.size} />}
    </Animated.View>
  );
});

function Petals({ love }) {
  const { width, height } = useWindowDimensions();
  const run = useAwake();
  return Array.from({ length: 12 }, (_, i) => <Petal key={i} love={love} color={REDS[i % 2]} near={i < 4} width={width} height={height} run={run} />);
}

// Фон остаётся и в экономии батареи: он стоит на месте. Лепестки — нет.
export const Backdrop = memo(function Backdrop({ season }) {
  const { still } = useSaver();
  const [top, bottom] = LOOKS[season];
  return (
    <View style={StyleSheet.absoluteFill} pointerEvents="none">
      <Svg style={StyleSheet.absoluteFill} width="100%" height="100%">
        <Defs>
          <LinearGradient id="season" x1="0" y1="0" x2="0" y2="1">
            <Stop offset="0" stopColor={top} /><Stop offset="1" stopColor={bottom} />
          </LinearGradient>
        </Defs>
        <Rect width="100%" height="100%" fill="url(#season)" />
      </Svg>
      {still ? null : <Petals key={season} love={season === 'love'} />}
    </View>
  );
});

// ---------- ветка сакуры над шапкой главной ----------
export const BRANCH_H = 46;
const FLOWER = 'M0 0C-9 -6 -7 -16 -2 -17L0 -14L2 -17C7 -16 9 -6 0 0z';
const FLOWERS = [[22, 27, 0.62], [45, 17, 0.8], [66, 30, 0.7], [90, 15, 0.9], [112, 30, 0.82], [134, 12, 0.95], [150, 28, 0.75], [161, 8, 0.8]];
export const Branch = memo(function Branch() {
  return (
    <Svg width={170} height={BRANCH_H} viewBox="0 0 170 46" style={s.branch} pointerEvents="none">
      <Path d="M172 2C140 14 110 10 84 18C60 25 40 20 20 28M120 12C116 20 113 24 112 32M80 19C74 24 70 26 66 32M154 9C152 16 151 22 150 30"
            stroke="#7A4B4B" strokeWidth="3.4" strokeLinecap="round" fill="none" />
      {FLOWERS.map(([x, y, k]) => (
        <G key={x} transform={`translate(${x} ${y}) scale(${k})`}>
          {[0, 72, 144, 216, 288].map((a) => <Path key={a} d={FLOWER} fill={PINK} transform={`rotate(${a})`} />)}
          <Circle r="3.4" fill="#FF6FB0" />
        </G>
      ))}
    </Svg>
  );
});

// 14 февраля — ниточка с сердечками над именем ПК
export const HeartString = memo(function HeartString() {
  return (
    <Svg width={170} height={30} viewBox="0 0 170 30" style={s.string} pointerEvents="none">
      <Path d="M2 5Q84 34 168 3" stroke="#FF9CC6" strokeWidth="1.6" fill="none" />
      {[[26, 11], [55, 16.5], [85, 18], [115, 15.5], [144, 9]].map(([x, y], i) => (
        <Path key={x} d={HEART} fill={REDS[i % 2]} transform={`translate(${x} ${y - 3}) scale(.62)`} />
      ))}
    </Svg>
  );
});

// ---------- котик за нижней панелью ----------
const CAT = 142, HIDDEN = 14;                 // рост и сколько подбородка прячется за панелью
export const CAT_ROOM = CAT - HIDDEN + 6;     // столько пустого места ему нужно под плитками
const NOSE = CAT * 0.74;

export const PeekCat = memo(function PeekCat({ season }) {
  const love = season === 'love';
  const { still } = useSaver();
  const run = useAppActive() && !still;
  const up = useRef(new Animated.Value(still ? 1 : 0)).current;
  const fall = useRef(new Animated.Value(still ? 1 : 0)).current;      // 0 — вверху, 1 — на носу, 2 — слетел
  const [pose, setPose] = useState('calm');

  useEffect(() => {
    if (still) { up.setValue(1); return undefined; }
    const a = Animated.spring(up, { toValue: 1, speed: 5, bounciness: 7, useNativeDriver: true });
    a.start();
    return () => a.stop();
  }, [up, still]);

  // лепесток садится на нос, котик удивляется, потом сдувает его; через полминуты — снова
  useEffect(() => {
    if (love) { setPose('happy'); return undefined; }
    if (!run) { fall.setValue(1); setPose('calm'); return undefined; }
    let timer = null, on = true;
    const wait = (ms, f) => { timer = setTimeout(f, ms); };
    const go = (toValue, duration, then) => Animated.timing(fall, { toValue, duration, easing: Easing.inOut(Easing.quad), useNativeDriver: true })
      .start(({ finished }) => finished && on && then());
    const round = () => {
      fall.setValue(0);
      go(1, 3200, () => {
        setPose('wow');
        wait(1400, () => { setPose('calm'); wait(5000, () => { setPose('happy'); go(2, 900, () => { setPose('calm'); wait(22e3, round); }); }); });
      });
    };
    wait(900, round);
    return () => { on = false; clearTimeout(timer); fall.stopAnimation(); };
  }, [run, fall, love]);

  const at = (outputRange) => fall.interpolate({ inputRange: [0, 0.35, 0.7, 1, 2], outputRange });
  return (
    <View style={s.catWrap} pointerEvents="none" accessibilityElementsHidden importantForAccessibility="no-hide-descendants">
      <Animated.View style={{ transform: [{ translateY: up.interpolate({ inputRange: [0, 1], outputRange: [CAT, 0] }) }] }}>
        <NyxCat pose={pose} size={CAT} />
        {love ? <><View style={[s.cheek, { marginLeft: -78 }]} /><View style={[s.cheek, { marginLeft: 78 }]} /><View style={s.earHeart}><Heart size={34} /></View></> : <Animated.View style={[s.nose, { opacity: at([0, 0.9, 1, 1, 0]), transform: [
          { translateX: at([-46, 26, -14, 0, 70]) }, { translateY: at([-150, -95, -40, 0, -36]) }, { rotate: at(['-120deg', '-20deg', '20deg', '65deg', '300deg']) },
        ] }]}>
          <Leaf size={17} />
        </Animated.View>}
      </Animated.View>
    </View>
  );
});

// лапки лежат на самой панели, поэтому рисуются отдельно, поверх неё
const PAW = 'M6 12C6 5 10 2 16 2S26 5 26 12C30 15 31 22 28 25.5C26 28.5 22.5 28.5 21 27C19.5 30.5 12.5 30.5 11 27C9.5 28.5 6 28.5 4 25.5C1 22 2 15 6 12z';
const TOES = 'M11 27C10.4 25 10.6 23 11.4 21.3M21 27C21.6 25 21.4 23 20.6 21.3';
export const Paws = memo(function Paws() {
  const { still } = useSaver();
  const v = useRef(new Animated.Value(still ? 1 : 0)).current;
  useEffect(() => {
    const a = Animated.timing(v, { toValue: 1, duration: still ? 0 : 220, delay: still ? 0 : 260, useNativeDriver: true });
    a.start();
    return () => a.stop();
  }, [v, still]);
  return (
    <Animated.View style={[s.paws, { opacity: v, transform: [{ translateY: v.interpolate({ inputRange: [0, 1], outputRange: [10, 0] }) }] }]} pointerEvents="none">
      {[0, 1].map((i) => (
        <Svg key={i} width={33} height={33} viewBox="0 0 32 32" fill="none">
          <Path d={PAW} fill="#14051F" stroke="#F6B8FF" strokeWidth="2.2" strokeLinejoin="round" />
          <Path d={TOES} stroke="#F6B8FF" strokeWidth="1.7" strokeLinecap="round" />
        </Svg>
      ))}
    </Animated.View>
  );
});

const s = StyleSheet.create({
  branch: { position: 'absolute', top: 0, right: 0 },
  catWrap: { position: 'absolute', left: 0, right: 0, bottom: -HIDDEN, height: CAT, alignItems: 'center' },
  nose: { position: 'absolute', alignSelf: 'center', top: NOSE - 8.5 },
  cheek: { position: 'absolute', alignSelf: 'center', top: CAT * 0.76, width: 16, height: 8, borderRadius: 8, backgroundColor: 'rgba(255,111,168,0.75)' },
  earHeart: { position: 'absolute', alignSelf: 'center', top: 6, marginLeft: 88, transform: [{ rotate: '18deg' }] },
  string: { position: 'absolute', top: 2, left: 14 },
  paws: { position: 'absolute', top: -20, left: 0, right: 0, flexDirection: 'row', justifyContent: 'center', gap: 38 },
});
