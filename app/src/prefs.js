// Настройки приложения одним набором. Читаются сразу (до первого экрана), меняются через setPref,
// экраны видят перемены через usePrefs().
import * as SecureStore from 'expo-secure-store';
import { useSyncExternalStore } from 'react';

const KEY = 'nyx_pref_settings';
const DEFAULTS = {
  heatCpu: 95, heatGpu: 87,     // уведомление о перегреве, °C
  quality: 1,                   // экран ПК: 0 — экономить трафик, 1 — обычное, 2 — чётче
  touch: 'pad',                 // чем открывается экран: 'pad' — тачпад, 'touch' — касание
  sens: 2.2,                    // скорость тачпада
  askSleep: true, askLock: false,
  darkHold: false,              // погашенный экран ПК включает только телефон
  appUpdate: true,              // раз в день смотреть, вышла ли новая версия приложения
  unlockPcs: [],                // для каких ПК (их ключи) сохранён пароль Windows; сами пароли — в unlock.js
  unlockPc: '',                 // то же до 1.1, когда ПК был один
  appLock: false,               // вход по отпечатку
  widgetCat: 'night',           // кот на виджете (widgetCats.json)
  theme: 'dark',                // 'dark' | 'light'; меняет setTheme (lang.js)
  decor: 'all',                 // украшения: 'all' — весь год, 'days' — только праздники, 'off'
  haptic: false,                // вибрация при нажатии
  moreFresh: false,             // вкладка «Ещё» каждый раз открывается с начала
  steamDone: true,              // уведомление «Steam докачал»
  pluginNotes: true,            // уведомления плагинов ПК
  tiles: ['screen', 'buttons', 'temps'],            // главный экран: что стоит и в каком порядке
  buttons: ['lock', 'sleep', 'shot', 'off'],
  perRow: 4,                    // быстрых кнопок в ряду
};
const TILE_IDS = ['screen', 'buttons', 'temps', 'cat', 'music', 'game', 'favs', 'chart', 'storage', 'files', 'pcs'];
const BUTTON_IDS = ['lock', 'sleep', 'shot', 'off', 'play', 'mute', 'files', 'steam', 'dark', 'quiet', 'calm'];
const OK = {
  unlockPcs: Array.isArray, tiles: Array.isArray, buttons: Array.isArray,
  theme: (v) => v === 'dark' || v === 'light', decor: (v) => ['all', 'days', 'off'].includes(v),
  perRow: (v) => v === 3 || v === 4,
  heatCpu: (v) => v >= 60 && v <= 105, heatGpu: (v) => v >= 60 && v <= 105, quality: (v) => [0, 1, 2].includes(v),
  touch: (v) => v === 'pad' || v === 'touch', sens: (v) => v >= 0.8 && v <= 5,
};

function read() {
  try {
    const v = JSON.parse(SecureStore.getItem(KEY)) || {};
    const good = Object.keys(DEFAULTS).filter((k) => typeof v[k] === typeof DEFAULTS[k] && (!OK[k] || OK[k](v[k])));
    const p = { ...DEFAULTS, ...Object.fromEntries(good.map((k) => [k, v[k]])) };
    // незнакомое (от другой версии) и повторы выкидываем
    p.tiles = [...new Set(p.tiles)].filter((k) => TILE_IDS.includes(k));
    p.buttons = [...new Set(p.buttons)].filter((k) => BUTTON_IDS.includes(k));
    return p;
  } catch {
    return DEFAULTS;
  }
}

let prefs = read();
const subs = new Set();

export const getPrefs = () => prefs;
export function setPref(patch) {
  prefs = { ...prefs, ...patch };
  subs.forEach((f) => f());
  return SecureStore.setItemAsync(KEY, JSON.stringify(prefs)).catch(() => {});
}
export const onPrefs = (f) => { subs.add(f); return () => subs.delete(f); };
export const usePrefs = () => useSyncExternalStore(onPrefs, getPrefs);
