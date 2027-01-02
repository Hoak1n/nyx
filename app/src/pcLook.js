// Как ПК выглядит на телефоне: значок и свой цвет, чтобы не перепутать, каким управляешь.
import { C, light } from './theme';

export const PC_ICONS = ['laptop', 'tower'];
// без зелёного, жёлтого и красного: ими уже сказано «в сети», «горячо» и «опасно»
const PAINT = {
  pink: C.accent2,
  blue: light ? '#1D5FBF' : '#7DB7FF',
  orange: light ? '#B45309' : '#FFAA5C',
  teal: light ? '#0B7285' : '#5FD9E8',
  violet: light ? '#5B3FD6' : '#A594FF',
  grey: light ? '#5A6072' : '#C3C8D6',
};
export const PC_COLORS = Object.keys(PAINT);
export const colorKey = (c) => (PAINT[c?.color] ? c.color : 'pink');
export const paintOf = (key) => PAINT[key];
export const colorOf = (c) => PAINT[colorKey(c)];
// значок не выбирали: Windows сама зовёт обычные ПК DESKTOP-…
export const iconOf = (c) => (PC_ICONS.includes(c?.icon) ? c.icon : /^DESKTOP/i.test(c?.pcName) ? 'tower' : 'laptop');
/** Имя рисунка в icons.js. */
export const picOf = (key) => (key === 'tower' ? 'catPc' : 'catLaptop');
/** Новому ПК — цвет, которого в списке ещё нет. */
export const freeColor = (list) => PC_COLORS.find((k) => !list.some((c) => colorKey(c) === k)) || 'pink';
