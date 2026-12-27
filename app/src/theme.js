// Цвета и шрифты Nyx — одни на всё приложение (как в макете «C»: тёмный + фиолетовый).
export const C = {
  bg: '#0A0713',
  bgTop: '#120B22',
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
};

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
