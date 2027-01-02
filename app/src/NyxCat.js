// Котик Nyx: тот же, что в окне на ПК. Рисуется, только пока меняет позу или моргает.
import { memo, useEffect, useRef, useState } from 'react';
import Svg, { Circle, ClipPath, Defs, Ellipse, G, LinearGradient, Path, Stop } from 'react-native-svg';
import { catShape } from './catShape';
import { useSaver } from './saver';
import useAppActive from './useAppActive';

export const POSES = {
  calm: { o: 1, p: 1, e: 0, r: 0, h: 0, x: 0 },
  sleep: { o: 0, p: 1, e: 1.35, r: 1.35, h: 0, x: 0 },
  happy: { o: 0, p: 1, e: 0.15, r: 0.15, h: 1, x: 0 },
  wow: { o: 1.3, p: 1.6, e: 0, r: 0, h: 0, x: 0 },
  cross: { o: 0.5, p: 0.8, e: 1, r: 1, h: 0, x: 0 },
  shy: { o: 0, p: 1, e: 0, r: 0, h: 0, x: 0 },
  side: { o: 1, p: 1, e: 0, r: 0.45, h: 0, x: -50 },
};
const MIRROR = 'matrix(-1 0 0 1 1250 0)', LILAC = '#F6B8FF';
// Android запоминает форму обрезки навсегда, если не указать clipRule="nonzero", а с ним портит зеркальные части:
// поэтому второй глаз для обрезки отражается здесь, без transform
const mirror = (d) => d.replace(/([\d.]+) ([\d.]+)/g, (_, x, y) => `${(1250 - x).toFixed(1)} ${y}`);
const WHISKERS = 'M222 932Q300 900 383 943Q300 920 222 932zM248 995Q310 945 405 972Q320 965 248 995z';
const MOVE_MS = 240, BLINK_MS = 190;

export default memo(function NyxCat({ pose = 'calm', size = 64, line = 26, whiskers = true, wear, paused }) {
  const [cur, setCur] = useState(POSES[pose]);
  const now = useRef(cur);
  const active = useAppActive();
  const { still } = useSaver();

  // плавно в новую позу
  useEffect(() => {
    const from = now.current, to = POSES[pose], t0 = Date.now();
    if (from === to) return undefined;
    if (still) { now.current = to; setCur(to); return undefined; }
    let raf = 0;
    const step = () => {
      const k = Math.min(1, (Date.now() - t0) / MOVE_MS), q = 1 - (1 - k) ** 3;
      now.current = k === 1 ? to : Object.fromEntries(Object.keys(to).map((n) => [n, from[n] + (to[n] - from[n]) * q]));
      setCur(now.current);
      if (k < 1) raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [pose, still]);

  // моргает, пока глаза открыты и экран перед человеком
  useEffect(() => {
    if (!active || still || paused || POSES[pose].o < 0.6) return undefined;
    let timer = 0, raf = 0;
    const blink = () => {
      const t0 = Date.now(), base = POSES[pose];
      const step = () => {
        const k = Math.min(1, (Date.now() - t0) / BLINK_MS);
        setCur(k === 1 ? base : { ...base, o: base.o * Math.abs(k * 2 - 1) ** 1.5 });
        if (k < 1) raf = requestAnimationFrame(step); else plan();
      };
      step();
    };
    const plan = () => { timer = setTimeout(blink, 3500 + Math.random() * 5000); };
    plan();
    return () => { clearTimeout(timer); cancelAnimationFrame(raf); setCur(now.current); };
  }, [pose, active, still, paused]);

  const d = catShape(cur), { o, p, x } = cur;
  const rx = p < 1 ? 13 * p : 13 + (p - 1) * 48, ry = 57 - (p - 1) * 25, lid = 16 * Math.max(0, 1 - o * 1.6);
  // шапка (looks.js) выше и шире головы: холст растёт, а сам котик остаётся того же размера
  const u = size / 1090, top = wear?.top ?? 80;
  const box = wear ? { width: 1000 * u, height: (1170 - top) * u, viewBox: `125 ${top} 1000 ${1170 - top}` } : { width: size * 0.8, height: size, viewBox: '185 80 880 1090' };
  return (
    <Svg {...box} fill="none">
      <Defs>
        <LinearGradient id="ear" gradientUnits="userSpaceOnUse" x1="0" y1="180" x2="0" y2="645">
          <Stop offset="0.1" stopColor="#7A05C9" /><Stop offset="0.6" stopColor="#C026F5" /><Stop offset="1" stopColor="#FF4DF5" />
        </LinearGradient>
        <LinearGradient id="iris" gradientUnits="userSpaceOnUse" x1="0" y1="735" x2="0" y2="885">
          <Stop offset="0" stopColor="#7A0BD6" /><Stop offset="0.5" stopColor="#D935FB" /><Stop offset="1" stopColor="#FF8CFA" />
        </LinearGradient>
        <ClipPath id="eyes"><Path d={d.eye + mirror(d.eye)} /></ClipPath>
      </Defs>
      {wear?.back}
      <Path d={d.head} fill="#14051F" stroke={LILAC} strokeWidth={line} strokeLinejoin="round" />
      <Path d={d.in1} fill="url(#ear)" /><Path d={d.in2} fill="url(#ear)" transform={MIRROR} />
      {whiskers && <><Path d={WHISKERS} fill={LILAC} /><Path d={WHISKERS} fill={LILAC} transform={MIRROR} /></>}
      <Path d={d.eye} fill="url(#iris)" stroke="#FF8CFA" strokeWidth={lid} strokeLinejoin="round" />
      <Path d={d.eye} fill="url(#iris)" stroke="#FF8CFA" strokeWidth={lid} strokeLinejoin="round" transform={MIRROR} />
      {o > 0.2 && (
        <G clipPath="url(#eyes)" clipRule="nonzero" opacity={Math.min(1, o * 5 - 1)}>
          {[462, 788].map((cx) => <Ellipse key={cx} cx={cx + x} cy="812" rx={rx} ry={ry} fill="#0B0212" />)}
          {[476, 802].map((cx) => <Circle key={cx} cx={cx + x} cy="782" r="11" fill="#fff" />)}
        </G>
      )}
      {wear?.front}
    </Svg>
  );
});
