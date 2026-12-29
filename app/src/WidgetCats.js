// Выбор кота для виджета: девять карточек, на каждой — тот самый кот в своих цветах.
// Цвета и окрас — из widgetCats.json (его делает modules/nyx-widget/gen-skins.mjs), форма та же, что рисует Art.kt.
import { memo } from 'react';
import { StyleSheet, Text, View } from 'react-native';
import Svg, { Circle, ClipPath, Defs, Ellipse, G, LinearGradient, Path, RadialGradient, Rect, Stop } from 'react-native-svg';
import { catShape } from './catShape';
import { T } from './lang';
import { PressScale } from './motion';
import { C, F } from './theme';
import CATS from './widgetCats.json';

const NAMES = {
  night: T('Ночь'), mint: T('Мята'), ginger: T('Рыжий'), white: T('Белый'), siam: T('Сиамский'),
  calico: T('Трёхцветный'), gold: T('Золотой'), pink: T('Розовый'), smoke: T('Дымчатый'),
};
const D = catShape({ e: 0, r: 0, o: 1, h: 0 }), MIRROR = 'matrix(-1 0 0 1 1250 0)', DARK = '#1A0F14';
const WHISKERS = 'M222 932Q300 900 383 943Q300 920 222 932zM248 995Q310 945 405 972Q320 965 248 995z';
const TWICE = ['', MIRROR];
const fade = (id, y1, y2, colors) => (
  <LinearGradient id={id} gradientUnits="userSpaceOnUse" x1="0" y1={y1} x2="0" y2={y2}>
    {colors.map((c, i) => <Stop key={c} offset={i / 2} stopColor={c} />)}
  </LinearGradient>
);

function marks({ mark, ink, ink2 }) {
  if (mark === 'TABBY') return (
    <>
      <Path d="M607 505L643 505L632 660L618 660z" fill={ink} />
      {TWICE.map((m) => <Path key={m} transform={m || undefined} fill={ink} d="M548 512L580 507L598 625L586 630zM225 700Q300 690 345 715Q290 712 232 740zM240 790Q290 770 330 790Q290 792 262 822z" />)}
    </>
  );
  if (mark === 'SIAM') return (
    <>
      <Ellipse cx="625" cy="985" rx="270" ry="300" fill="url(#mask)" />
      {TWICE.map((m) => <Path key={m} transform={m || undefined} fill={ink} d="M80 40L300 40L546 516Q420 560 280 670L80 690z" />)}
    </>
  );
  if (mark === 'CALICO') return (
    <>
      <Path d="M80 40L230 40L560 500Q600 640 520 720Q400 800 80 740z" fill={ink} />
      <Path d="M1170 40L1020 40L690 500Q640 600 700 700Q860 780 1170 720z" fill={ink2} />
    </>
  );
  return null;
}

const Cat = memo(function Cat({ c }) {
  return (
  <Svg width="100%" height="100%" viewBox="0 0 1250 1250">
    <Defs>
      <LinearGradient id="bg" x1="0" y1="0" x2="1" y2="1">{c.bg.map((x, i) => <Stop key={x} offset={i / 2} stopColor={x} />)}</LinearGradient>
      {fade('ear', 180, 645, c.ear)}
      {fade('eye', 735, 885, c.eye)}
      <RadialGradient id="mask" cx="50%" cy="50%" r="50%">
        <Stop offset="0.6" stopColor={c.ink || c.fur} /><Stop offset="1" stopColor={c.ink || c.fur} stopOpacity="0" />
      </RadialGradient>
      <ClipPath id="head"><Path d={D.head} clipRule="nonzero" /></ClipPath>
    </Defs>
    <Rect width="1250" height="1250" fill="url(#bg)" />
    <G transform="matrix(.88 0 0 .88 75 70)">
      <Path d={D.head} fill={c.fur} />
      {c.mark ? <G clipPath="url(#head)">{marks(c)}</G> : null}
      <Path d={D.head} fill="none" stroke={c.rim} strokeWidth="34" strokeLinejoin="round" />
      {TWICE.map((m) => (
        <G key={m} transform={m || undefined}>
          <Path d={D.in1} fill="url(#ear)" />
          <Path d={WHISKERS} fill={c.hair || c.rim} />
          {c.light ? <Path d={D.eye} fill="none" stroke={DARK} strokeWidth="18" strokeLinejoin="round" /> : null}
          <Path d={D.eye} fill="url(#eye)" />
        </G>
      ))}
      {[462, 788].map((x) => (
        <G key={x}><Ellipse cx={x} cy="812" rx="14" ry="50" fill="#0B0212" /><Circle cx={x + 14} cy="782" r="15" fill="#fff" /></G>
      ))}
    </G>
  </Svg>
  );
});

export default function WidgetCats({ value, onChange }) {
  return (
    <View style={s.grid} accessibilityRole="radiogroup">
      {CATS.map((c) => {
        const on = c.id === value;
        return (
          <View key={c.id} style={s.item}>
          <PressScale style={s.press} scaleTo={0.94} onPress={() => onChange(c.id)} accessibilityRole="radio"
                      accessibilityLabel={NAMES[c.id]} accessibilityState={{ selected: on }}>
            <View style={[s.pic, on && s.on]}><Cat c={c} /></View>
            <Text style={[s.name, on && { color: C.text }]} numberOfLines={1} adjustsFontSizeToFit>{NAMES[c.id]}</Text>
          </PressScale>
          </View>
        );
      })}
    </View>
  );
}

const s = StyleSheet.create({
  grid: { flexDirection: 'row', flexWrap: 'wrap', justifyContent: 'space-between', rowGap: 12 },
  item: { width: '31%' },
  press: { alignItems: 'center', gap: 6 },
  pic: { width: '100%', aspectRatio: 1, borderRadius: 18, overflow: 'hidden', borderWidth: 2, borderColor: C.line },
  on: { borderColor: C.accent2 },
  name: { fontFamily: F.bold, color: C.muted, fontSize: 13 },
});
