// Цвета и шрифты Nyx — одни на всё приложение. Тем две: тёмная (как в макете «C») и светлая.
// Тема известна до первого экрана; после смены приложение перезапускается само, как при смене языка.
import { getPrefs } from './prefs';

// экран ПК и подписи поверх картинок тёмные в любой теме
export const DARK = {
  bg: '#0A0713',
  card: '#16102A',
  card2: '#17112B',
  seg: '#261C45',      // общая дорожка у «Выкл / Вкл / Авто»
  line: '#2D2147',
  text: '#F7F2FF',
  muted: '#A99CC9',
  dim: '#6E6390',
  accent: '#A855F7',
  accent2: '#E879F9',
  ok: '#7CF0BD',
  warn: '#F5C451',
  danger: '#FF8A7A',
  onDanger: '#1A0B12',      // надпись на красной кнопке
  label: '#D8C9FF',         // подписи под кнопками
  nav: 'rgba(27,19,48,0.95)', navIdle: '#8A7FAA',
  toast: '#241B3B',
  picked: '#24173F',        // выбранная строка
  track: '#43356B',         // выключенный переключатель
  alarm: '#2A1420', alarmLine: '#5A2A35',
  remove: '#3A1B2C',
  snow: '#FFFFFF', snowTop: '#FFFFFF', snowLow: '#B9ABF0',
};
const LIGHT = {
  bg: '#F3EEFB',
  card: '#FFFFFF',
  card2: '#F0E9FB',
  seg: '#E6DCF6',
  line: '#DCCFF0',
  text: '#22143D',
  muted: '#5F5080',
  dim: '#7B6D9A',
  accent: '#9333EA',
  accent2: '#A21CAF',
  ok: '#0B7A50',
  warn: '#8F5B00',
  danger: '#C22F3A',
  onDanger: '#FFFFFF',
  label: '#4A3A6B',
  nav: 'rgba(255,255,255,0.97)', navIdle: '#7B6D9A',
  toast: '#FFFFFF',
  picked: '#EBDDFD',
  track: '#C3B3DE',
  alarm: '#FFE8EB', alarmLine: '#F3B9C1',
  remove: '#FBDDE3',
  snow: '#8FA3DC', snowTop: '#E3E9FF', snowLow: '#93A6E4',
};
export const light = getPrefs().theme === 'light';
export const C = light ? LIGHT : DARK;

export const F = {
  regular: 'Nunito_400Regular',
  medium: 'Nunito_600SemiBold',
  bold: 'Nunito_700Bold',
  black: 'Nunito_900Black',
};

// Цвет температуры: обычная — белая, горячо — жёлтая, перегрев — красная.
// Пороги под ноутбук: процессор у тебя ограничен ~95°, видеокарта ~87°.
export function tempColor(t, kind = 'cpu') {
  if (t == null) return C.dim;
  const [hot, crit] = kind === 'gpu' ? [80, 86] : [88, 94];
  if (t >= crit) return C.danger;
  if (t >= hot) return C.warn;
  return C.text;
}
