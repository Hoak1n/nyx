// Сезонные образы: чем украшены «Тихая зима», лето, осень и Хэллоуин. Когда какой — решает seasons.js.
// Здесь рисунки: что летает на фоне, что стоит внизу вокруг котика, что над именем ПК и что у котика на голове.
import { memo, useEffect, useMemo, useRef } from 'react';
import { Animated, Easing, StyleSheet, useWindowDimensions, View } from 'react-native';
import Svg, { Circle, Ellipse, G, Path } from 'react-native-svg';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { light } from './theme';
import useAppActive from './useAppActive';

const rnd = (a, b) => a + Math.random() * (b - a);
const MAPLE = 'M0 -11L2 -6L5.5 -8L5 -3.5L10.5 -4L8 0L10 2.5L4.5 4L5 7L.8 5.4L.8 11L-.8 11L-.8 5.4L-5 7L-4.5 4L-10 2.5L-8 0L-10.5 -4L-5 -3.5L-5.5 -8L-2 -6z';
const BAT = 'M0 -3L2 -6L3 -3C7 -7 13 -6 17 -2C13 -2 11 0 10 3C8 1 6 1 4.5 3.5C3.5 2 1.5 2 0 6C-1.5 2 -3.5 2 -4.5 3.5C-6 1 -8 1 -10 3C-11 0 -13 -2 -17 -2C-13 -6 -7 -7 -3 -3L-2 -6z';
const RED_LEAVES = ['#F28C38', '#D9532B', '#F2B93B', '#A83A2A'];
const PINK = '#FFD1EA', GLOW = light ? '#E09A00' : '#FFE27A';

export const MapleLeaf = memo(function MapleLeaf({ size, color = RED_LEAVES[0] }) {
  return <Svg width={size} height={size} viewBox="-12 -12 24 24"><Path d={MAPLE} fill={color} /></Svg>;
});
export const leafColor = (i) => RED_LEAVES[i % 4];
export const SnowStar = memo(function SnowStar({ size }) {
  return <Svg width={size} height={size} viewBox="-12 -12 24 24"><Path d="M0 -10V10M-8.7 -5L8.7 5M-8.7 5L8.7 -5" stroke="#BFDCFF" strokeWidth="2.4" strokeLinecap="round" /></Svg>;
});
export const Butterfly = memo(function Butterfly({ size }) {
  return (
    <Svg width={size} height={size} viewBox="-12 -12 24 24">
      <Path d="M0 -1C-3 -11 -12 -10 -11 -4C-10 1 -4 2 0 1C4 2 10 1 11 -4C12 -10 3 -11 0 -1z" fill="#FFB23D" /><Path d="M0 1C-5 1 -9 4 -7 8C-5 11 -1 8 0 3C1 8 5 11 7 8C9 4 5 1 0 1z" fill="#FF7FB6" />
      <Path d="M0 -5V7M0 -5L-3 -9M0 -5L3 -9" stroke="#3B1B2E" strokeWidth="1.6" strokeLinecap="round" />
    </Svg>
  );
});
const PETALS = [0, 45, 90, 135, 180, 225, 270, 315];
const Daisy = ({ x, y, k, color = '#fff' }) => (
  <G transform={`translate(${x} ${y}) scale(${k})`}>
    {PETALS.map((a) => <Ellipse key={a} cy="-7" rx="3" ry="6" fill={color} stroke={light ? '#D9B8D0' : undefined} strokeWidth={light ? 0.5 : 0} transform={`rotate(${a})`} />)}
    <Circle r="4" fill="#FFC93C" />
  </G>
);

// ---------- что движется на фоне ----------
// Бесконечное движение без рывков: встало — продолжит с того же места
function useLoop(run, dur, start = 0) {
  const v = useRef(new Animated.Value(start)).current, pos = useRef(start);
  useEffect(() => {
    if (!run) return undefined;
    v.setValue(pos.current);
    const go = (duration) => Animated.timing(v, { toValue: 1, duration, easing: Easing.linear, useNativeDriver: true });
    const first = go(dur * (1 - pos.current)), loop = Animated.loop(go(dur));
    first.start(({ finished }) => { if (finished) { v.setValue(0); loop.start(); } });
    return () => { first.stop(); loop.stop(); v.stopAnimation((x) => { pos.current = x; }); };
  }, [v, run, dur]);
  return v;
}
const at = (v, inputRange, outputRange) => v.interpolate({ inputRange, outputRange });
const FIVE = [0, 0.25, 0.5, 0.75, 1];

// светлячок бродит по кругу и то разгорается, то гаснет
const Firefly = memo(function Firefly({ width, height, run }) {
  const c = useMemo(() => ({ x: rnd(0.03, 0.95), y: rnd(0.2, 0.85), r: rnd(3, 5.5), dx: rnd(14, 40), dy: rnd(12, 34), dur: rnd(9e3, 16e3), from: Math.random() }), []);
  const v = useLoop(run, c.dur, c.from), d = c.r * 4;
  return (
    <Animated.View style={{ position: 'absolute', left: c.x * width, top: c.y * height, width: d, height: d, alignItems: 'center', justifyContent: 'center',
      opacity: at(v, [0, 0.2, 0.45, 0.7, 1], [0.15, 0.95, 0.3, 1, 0.15]),
      transform: [{ translateX: at(v, FIVE, [0, c.dx, 0, -c.dx, 0]) }, { translateY: at(v, FIVE, [-c.dy, 0, c.dy, 0, -c.dy]) }] }}>
      <View style={{ position: 'absolute', width: d, height: d, borderRadius: d, backgroundColor: GLOW, opacity: 0.18 }} />
      <View style={{ width: c.r, height: c.r, borderRadius: c.r, backgroundColor: light ? GLOW : '#FFF3B0' }} />
    </Animated.View>
  );
});

// летучая мышь пересекает экран по волне и машет крыльями
const Bat = memo(function Bat({ i, width, height, run }) {
  const c = useMemo(() => ({ y: 0.06 + (i * 0.17 + rnd(0, 0.1)) % 0.75, size: rnd(26, 44), wave: rnd(14, 34), dur: rnd(13e3, 22e3), back: i % 2 === 1, from: Math.random(), flap: rnd(420, 620) }), [i]);
  const v = useLoop(run, c.dur, c.from), f = useLoop(run, c.flap);
  const far = [-60, width + 60];
  return (
    <Animated.View style={{ position: 'absolute', left: 0, top: c.y * height, opacity: light ? 0.55 : 0.9, transform: [
      { translateX: at(v, [0, 1], c.back ? [far[1], far[0]] : far) }, { translateY: at(v, FIVE, [0, -c.wave, 0, c.wave, 0]) }, { scaleY: at(f, [0, 0.5, 1], [1, 0.45, 1]) }] }}>
      <Svg width={c.size} height={c.size / 2} viewBox="-18 -9 36 18"><Path d={BAT} fill={light ? '#4B2A70' : '#2A1146'} stroke="#A877E0" strokeWidth={light ? 0 : 1.1} /></Svg>
    </Animated.View>
  );
});

// падающая звезда: большую часть круга её не видно
const Comet = memo(function Comet({ width, run }) {
  const v = useLoop(run, 17e3, 0.3);
  return (
    <Animated.View style={{ position: 'absolute', left: width * 0.9, top: 20, width: 74, height: 2, borderRadius: 2, backgroundColor: '#fff',
      opacity: at(v, [0, 0.9, 0.92, 0.96, 1], [0, 0, 0.8, 0, 0]),
      transform: [{ translateX: at(v, [0, 0.9, 0.96, 1], [0, 0, -190, -190]) }, { translateY: at(v, [0, 0.9, 0.96, 1], [0, 0, 84, 84]) }, { rotate: '-24deg' }] }} />
  );
});

const many = (n, f) => Array.from({ length: n }, (_, i) => f(i));
export const Fireflies = () => {
  const { width, height } = useWindowDimensions(), run = useAppActive();
  return <>{many(13, (i) => <Firefly key={i} width={width} height={height} run={run} />)}{!light && <Comet width={width} run={run} />}</>;
};
export const Bats = () => {
  const { width, height } = useWindowDimensions(), run = useAppActive();
  return many(5, (i) => <Bat key={i} i={i} width={width} height={height} run={run} />);
};

// ---------- что стоит внизу, вокруг котика. Рисуется, только когда под плитками есть место ----------
const NAV = 78, FIELD = 290, MOON_ROOM = 180;       // нижняя панель с отступом; высота картинки; сколько места нужно луне
const Pumpkin = ({ x, y, k }) => (
  <G transform={`translate(${x} ${y}) scale(${k})`}>
    <Path d="M-2 -17C-3 -23 1 -25 5 -25L5 -21C2 -21 3 -18 3 -16z" fill="#6B8E3D" />
    <Ellipse cx="-9" rx="12" ry="15" fill="#D9601A" /><Ellipse cx="9" rx="12" ry="15" fill="#D9601A" /><Ellipse rx="11" ry="16.5" fill="#F47B20" />
    <Path d="M-11 -4L-5 -9L-3 -3zM11 -4L5 -9L3 -3zM-11 4Q0 14 11 4L7 5L5 8L2 5.5L0 9L-2 5.5L-5 8L-7 5z" fill="#FFE27A" />
  </G>
);
const Maple = ({ x, y, k, r, c }) => <Path d={MAPLE} fill={RED_LEAVES[c]} transform={`translate(${x} ${y}) rotate(${r}) scale(${k})`} />;

// одна строка на каждый оттенок травы, а не 70 отдельных травинок
function grass(w, bottom, nav) {
  const d = ['', '', ''];
  for (let x = 0, i = 0; x < w; x += 5.3, i++) {
    const s = Math.sin(i * 12.9898) * 43758.5453, k = s - Math.floor(s), h = bottom - nav + 18 + k * 62, lean = (k * 7 % 1 - 0.5) * 32;
    d[i % 3] += `M${x.toFixed(1)} ${bottom}Q${(x + lean * 0.3).toFixed(1)} ${(bottom - h * 0.6).toFixed(1)} ${(x + lean).toFixed(1)} ${(bottom - h).toFixed(1)}`;
  }
  return d;
}
const GRASS = light ? ['#A9D3A4', '#8FC08E', '#C3E0BC'] : ['#1F5A45', '#2B7355', '#174336'];

export const Scenery = memo(function Scenery({ season, free }) {
  const { width: w } = useWindowDimensions();
  const n = FIELD, h = n + NAV + useSafeAreaInsets().bottom;        // n — верх нижней панели
  const moon = free >= MOON_ROOM;
  const blades = useMemo(() => (season === 'summer' ? grass(w, h, n) : []), [season, w, h, n]);
  return (
    <Svg style={s.field} width={w} height={h} pointerEvents="none">
      {season === 'frost' && <>
        {moon && <Path transform={`translate(${w - 58} ${n - 142}) scale(0.9)`} d="M6 -32A32 32 0 1 0 32 8A27 27 0 1 1 6 -32z" fill={light ? '#F5C451' : '#DCEBFF'} />}
        <Path d={`M0 ${n - 62}Q${w * 0.25} ${n - 102} ${w * 0.53} ${n - 66}T${w} ${n - 84}V${h}H0z`} fill={light ? '#C4D8F5' : '#1B3157'} />
        <Path d={`M0 ${n - 30}Q${w * 0.33} ${n - 62} ${w * 0.64} ${n - 34}T${w} ${n - 46}V${h}H0z`} fill={light ? '#DCE8FB' : '#233E6B'} />
      </>}
      {season === 'summer' && <>
        {blades.map((d, i) => <Path key={i} d={d} stroke={GRASS[i]} strokeWidth="3.4" strokeLinecap="round" fill="none" />)}
        <Daisy x={34} y={n - 24} k={1} /><Daisy x={62} y={n - 9} k={0.7} color={PINK} /><Daisy x={w - 38} y={n - 32} k={1.15} color={PINK} />
      </>}
      {season === 'autumn' && <>
        <Maple x={28} y={n - 14} k={1.5} r={20} c={1} /><Maple x={54} y={n - 9} k={1.2} r={100} c={2} /><Maple x={80} y={n - 7} k={0.9} r={-60} c={3} />
        <Maple x={w - 40} y={n - 14} k={1.5} r={-30} c={0} /><Maple x={w - 66} y={n - 8} k={1.1} r={70} c={3} />
      </>}
      {season === 'halloween' && <>
        {moon && <G transform={`translate(${w - 78} ${n - 112}) scale(0.78)`}>
          <Circle r="92" fill="#FF9A3D" opacity="0.1" /><Circle r="66" fill="#FFB258" opacity="0.92" /><Circle cx="-18" cy="-28" r="11" fill="#F09A3C" /><Circle cx="28" cy="12" r="16" fill="#F09A3C" />
        </G>}
        <Pumpkin x={44} y={n - 18} k={1.25} /><Pumpkin x={84} y={n - 9} k={0.7} /><Pumpkin x={w - 44} y={n - 16} k={1.1} />
      </>}
    </Svg>
  );
});

// ---------- над именем ПК ----------
const TWIG = [[22, 30, 1, 0], [44, 20, 1.1, 50], [72, 35, 1.2, 100], [92, 16, 1.15, 150], [116, 30, 1, 200], [138, 12, 1.25, 250], [156, 24, 1.05, 300]];
export const MapleBranch = memo(function MapleBranch() {
  return (
    <Svg width={170} height={46} viewBox="0 0 170 46" style={s.right} pointerEvents="none">
      <Path d="M172 2C140 14 110 10 84 18C60 25 40 20 20 28M120 12C116 20 113 24 112 32M80 19C74 24 70 26 66 32" stroke="#7A4B3A" strokeWidth="3.4" strokeLinecap="round" fill="none" />
      {TWIG.map(([x, y, k, r], i) => <Maple key={x} x={x} y={y} k={k} r={r} c={i % 3} />)}
    </Svg>
  );
});
export const DaisyString = memo(function DaisyString() {
  return (
    <Svg width={170} height={30} viewBox="0 0 170 30" style={s.string} pointerEvents="none">
      <Path d="M2 5Q84 34 168 3" stroke={light ? '#6BA368' : '#3E8F68'} strokeWidth="2" fill="none" />
      {[[26, 11], [55, 16.5], [85, 18], [115, 15.5], [144, 9]].map(([x, y], i) => <Daisy key={x} x={x} y={y} k={0.66} color={i % 2 ? PINK : '#fff'} />)}
    </Svg>
  );
});
export const Web = memo(function Web() {
  return (
    <Svg width={62} height={62} viewBox="0 0 84 84" style={s.left} pointerEvents="none">
      <Path d="M0 0L80 6M0 0L64 42M0 0L36 68M0 0L4 80M28 2Q25 13 21 14Q16 20 12 23Q7 27 1 27M54 4Q49 22 42 27Q33 38 23 44Q13 51 3 53" stroke={light ? '#8A6BB0' : '#CDB8E8'} strokeWidth="1.1" fill="none" opacity="0.55" />
    </Svg>
  );
});

// ---------- что у котика на голове ----------
// Числа — в размерах самого котика (NyxCat). back рисуется за головой, front — поверх неё: уши торчат сквозь шапку.
// top — докуда поднимается шапка; лоб сверху на 516, верх глаз на 738.
function pom(x, y, r) {
  return [[22, 1], [18, 0.8], [12, 0.5], [8, 0.28]].map(([n, k], ring) => many(n, (i) => {
    const a = 2 * Math.PI * i / n + ring * 0.3, l = r * k * (1 + 0.1 * Math.sin(i * 5.3 + ring));
    return `M${x} ${y}L${(x + Math.cos(a) * l).toFixed(0)} ${(y + Math.sin(a) * l).toFixed(0)}`;
  }).join(''));
}
const Pom = ({ x, y, r, c = ['#EBCFC6', '#FFF6F0'] }) => pom(x, y, r).map((d, i) => <Path key={i} d={d} stroke={c[i % 2]} strokeWidth={r * 0.3} strokeLinecap="round" />);
const RED = '#D64562', DARK_RED = '#A82C48', CREAM = '#FFF6F0', BEIGE = '#EBCFC6';
const MIRROR = 'matrix(-1 0 0 1 1250 0)';
const KNIT = [[120, 3], [178, 5], [236, 6]].map(([y, n]) => many(n * 2 + 1, (i) => `${i ? 'L' : 'M'}${625 + (i - n) * 27} ${y + (i % 2) * 30}`).join('')).join('');
const RIBS = many(16, (i) => { const u = (i + 1) / 17, x = 246 + u * 758, d = (2 * u - 1) ** 2; return `M${x.toFixed(0)} ${(498 + d * 72).toFixed(0)}V${(622 + d * 58).toFixed(0)}`; }).join('');
const FLAP = 'M236 640C178 710 158 820 192 900C236 890 268 800 284 690z';

const beanie = {
  top: -60,
  back: <>
    <Pom x={625} y={62} r={100} />
    <Path d="M300 640C290 330 435 70 625 70C815 70 960 330 950 640z" fill={RED} stroke={DARK_RED} strokeWidth="16" />
    <Path d={KNIT} stroke={DARK_RED} strokeWidth="11" strokeLinecap="round" strokeLinejoin="round" />
    <Path d="M380 318Q625 272 870 318M420 446Q625 414 830 446" stroke="#FFE3E6" strokeWidth="13" />
    {[[528, 372], [625, 360], [722, 372]].map(([x, y]) => <Path key={x} transform={`translate(${x} ${y})`} d="M0 -34V34M-30 -17L30 17M-30 17L30 -17" stroke="#FFE3E6" strokeWidth="12" strokeLinecap="round" />)}
  </>,
  front: <>
    <Path d={FLAP} fill={RED} stroke={DARK_RED} strokeWidth="16" strokeLinejoin="round" /><Path d={FLAP} fill={RED} stroke={DARK_RED} strokeWidth="16" strokeLinejoin="round" transform={MIRROR} />
    <Path d="M246 590Q244 545 290 530Q625 408 960 530Q1006 545 1004 590L1006 668Q1000 716 950 700Q625 592 300 700Q250 716 244 668z" fill={CREAM} stroke={BEIGE} strokeWidth="12" />
    <Path d={RIBS} stroke={BEIGE} strokeWidth="13" strokeLinecap="round" />
  </>,
};
const WREATH = [[268, 640, 6.4], [352, 585, 7.4], [442, 548, 8.2], [533, 526, 9], [625, 518, 9.8], [717, 526, 9], [808, 548, 8.2], [898, 585, 7.4], [982, 640, 6.4]];
const wreath = {
  top: 80,
  front: <>
    <Path d="M262 645Q625 410 988 645" stroke="#3E8F68" strokeWidth="26" strokeLinecap="round" />
    {WREATH.map(([x, y, k], i) => <Daisy key={x} x={x} y={y} k={k} color={i % 2 ? PINK : '#fff'} />)}
  </>,
};
const leaf = {
  top: 80,
  front: <G transform="translate(650 455) rotate(-16) scale(17)"><Path d={MAPLE} fill={RED_LEAVES[0]} /><Path d="M0 9V-6M0 2L6 -2M0 2L-6 -2" stroke="#B8541C" strokeWidth="0.9" /></G>,
};
const witch = {
  top: -190,
  back: <>
    <Path d="M330 620C440 400 490 130 560 -50C605 -165 740 -180 800 -105C735 -105 705 -60 718 20C755 230 830 420 920 620z" fill="#4A2375" stroke="#7B4BB3" strokeWidth="16" strokeLinejoin="round" />
    <Path d="M412 452Q625 392 850 452L878 520Q625 455 384 520z" fill="#FF9A3D" />
    <Path d="M580 392H670V478H580z" stroke="#FFE27A" strokeWidth="18" strokeLinejoin="round" />
  </>,
  front: <Path d="M150 648Q625 400 1100 648Q1112 700 1050 696Q625 548 200 696Q138 700 150 648z" fill="#3B1B5E" stroke="#7B4BB3" strokeWidth="14" strokeLinejoin="round" />,
};
export const WEAR = { frost: beanie, summer: wreath, autumn: leaf, halloween: witch };

// кисточка зимней шапки: висит на «ухе» и покачивается
export const Tassel = memo(function Tassel({ unit, right, run }) {
  const v = useLoop(run, 3600, right ? 0.15 : 0), h = 170 * unit, w = 110 * unit;
  return (
    <Animated.View style={{ position: 'absolute', left: '50%', bottom: (1170 - 895) * unit - h, width: w, height: h, marginLeft: (right ? 433 : -433) * unit - w / 2, transformOrigin: 'top',
      transform: [{ rotate: at(v, FIVE, ['0deg', '11deg', '0deg', '-11deg', '0deg']) }] }}>
      <Svg width={w} height={h} viewBox="-55 0 110 170" fill="none">
        <Path d="M0 8C-8 40 8 60 0 100" stroke={CREAM} strokeWidth="24" strokeLinecap="round" /><Pom x={0} y={118} r={42} />
      </Svg>
    </Animated.View>
  );
});

const s = StyleSheet.create({
  field: { position: 'absolute', left: 0, bottom: 0 },
  right: { position: 'absolute', top: 0, right: 0 },
  left: { position: 'absolute', top: 0, left: 0 },
  string: { position: 'absolute', top: 2, left: 14 },
});
