// Язык приложения. В коде остаётся русский текст: T('Найдено: {0}', n); английский берётся из en.json (его собирает
// ../../tools/lang.py). Язык известен до первого экрана; после смены приложение перезапускается само.
import { reloadAppAsync } from 'expo';
import * as SecureStore from 'expo-secure-store';
import { DevSettings } from 'react-native';
import EN from './en.json';
import { setPref } from './prefs';

const KEY = 'nyx_pref_lang';
const system = () => {
  try { return /^(ru|uk|be|kk)\b/i.test(Intl.DateTimeFormat().resolvedOptions().locale) ? 'ru' : 'en'; } catch { return 'ru'; }
};
const saved = () => { try { const v = JSON.parse(SecureStore.getItem(KEY)); return v === 'ru' || v === 'en' ? v : 'auto'; } catch { return 'auto'; } };

// язык или тему только что сменили — после перезапуска открываем то же место, а не главную: 'lang' | 'look' | false
const BACK = 'nyx_lang_back';
export const cameBack = (() => {
  try {
    const [at, where] = (SecureStore.getItem(BACK) || '').split(':');
    if (at) SecureStore.deleteItemAsync(BACK).catch(() => {});
    return Number(at) > 0 && Math.abs(Date.now() - at) < 60e3 && (where || 'lang');
  } catch { return false; }
})();

export const langPref = saved();                       // 'auto' | 'ru' | 'en'
export const LANG = langPref === 'auto' ? system() : langPref;
export const LOCALE = LANG === 'en' ? 'en-GB' : 'ru-RU';

export async function setLang(pref) {
  await SecureStore.setItemAsync(KEY, JSON.stringify(pref));
  await restart('lang');
}
export async function setTheme(theme) {
  await setPref({ theme });
  await restart('look');
}
async function restart(where) {
  try { SecureStore.setItem(BACK, `${Date.now()}:${where}`); } catch { /* откроется главная */ }
  if (__DEV__) DevSettings.reload();      // в Expo Go reloadAppAsync молча ничего не делает
  else await reloadAppAsync();
}

const fill = (s, a) => (a.length ? s.replace(/\{(\d)\}/g, (_, i) => a[i] ?? '') : s);
export const T = (ru, ...a) => fill(LANG === 'en' ? EN[ru] ?? ru : ru, a);

// Готовый текст с ПК («Запускаю Dota 2»): ищем фразу целиком, потом шаблон, под который она подходит.
let rules = null;
const seen = new Map();
export function fromPc(text) {
  if (LANG !== 'en' || typeof text !== 'string' || !/[А-Яа-яЁё]/.test(text)) return text;
  if (EN[text]) return EN[text];
  if (seen.has(text)) return seen.get(text);
  rules ||= Object.keys(EN).filter((k) => /\{\d\}/.test(k) && /[А-Яа-яЁё]{3}/.test(k)).sort((a, b) => b.length - a.length)
    .map((k) => [new RegExp(`^${k.split(/\{\d\}/).map((x) => x.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('([\\s\\S]*?)')}$`), k]);
  let out = text;
  for (const [re, k] of rules) {
    const m = re.exec(text);
    if (m) { out = fill(EN[k], m.slice(1).map((x) => EN[x] ?? x)); break; }
  }
  if (seen.size > 300) seen.clear();
  seen.set(text, out);
  return out;
}

// «1 файл, 2 файла, 5 файлов»; в английском форм две. Слова приходят уже переведёнными.
export const plural = (n, one, few, many) => (LANG === 'en' ? (n === 1 ? one : many)
  : n % 10 === 1 && n % 100 !== 11 ? one : n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 10 || n % 100 >= 20) ? few : many);
