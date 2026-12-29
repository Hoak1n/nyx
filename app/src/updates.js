// Обновление приложения из выпусков Nyx на GitHub (на ПК то же делает ../../src/update.rs).
// Раз в день читаем phone.json и подпись к нему: без верной подписи список ничего не значит, поэтому чужой файл
// не поставится, даже если GitHub взломают. Сам apk сверяем по размеру и sha256 из списка. Ставит его Android и всегда спрашивает.
import { File, Paths } from 'expo-file-system';
import { startActivityAsync } from 'expo-intent-launcher';
import { useEffect, useSyncExternalStore } from 'react';
import { AppState, Platform } from 'react-native';
import nacl from 'tweetnacl';
import app from '../app.json';
import { unb64, utf8 } from './crypto';
import { getPrefs } from './prefs';
import { loadData, loadPref, saveData, savePref } from './storage';
import { T } from './lang';
import useAppActive from './useAppActive';

export const VERSION = app.expo.version;
// другой адрес бывает только в сборке для проверок; выпустить такую не даст tools/release.py
const BASE = process.env.EXPO_PUBLIC_NYX_UPDATE_URL || 'https://github.com/Hoak1n/nyx/releases';
const PUB = 'aIrDjewscdOaX+iVhroW8Qv58pFOuotoo8vUPQfmS4I=';   // тот же, что ../../res/update.pub
const CONTEXT = 'nyx-phone-1\n';                                 // подпись списка для ПК сюда не подойдёт
const DAY = 24 * 3600e3, HOUR = 3600e3, MAX = 200 << 20;

// phase: '' | 'check' | 'load' | 'install'
let st = { phase: '', found: null, done: 0, error: '', fresh: false, hidden: '' };
const subs = new Set();
const put = (p) => { st = { ...st, ...p }; subs.forEach((f) => f()); };
export const useUpdate = () => useSyncExternalStore((f) => { subs.add(f); return () => subs.delete(f); }, () => st);

const newer = (a, b) => {
  const x = a.split('.').map(Number), y = b.split('.').map(Number);
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i];
  return false;
};

// Разобрать список, только если подпись верна.
export function verified(text, sig) {
  const s = unb64(sig);
  if (s.length !== 64 || !nacl.sign.detached.verify(Uint8Array.from(utf8(CONTEXT + text)), s, unb64(PUB))) return null;
  const m = JSON.parse(text);
  const ok = /^\d+\.\d+\.\d+$/.test(m.version) && /^[\w-]+(\.[\w-]+)+$/.test(m.file) && /^v[\d.]+$/.test(m.tag)
    && Number.isInteger(m.size) && m.size > 0 && m.size <= MAX && /^[0-9a-f]{64}$/.test(m.sha256) && Array.isArray(m.notes);
  return ok ? m : null;
}

async function small(name) {
  const stop = new AbortController();
  const t = setTimeout(() => stop.abort(), 20e3);
  try {
    const r = await fetch(`${BASE}/latest/download/${name}`, { signal: stop.signal, cache: 'no-store' });
    if (!r.ok) throw Object.assign(new Error(`HTTP ${r.status}`), { http: true });
    return await r.text();
  } finally {
    clearTimeout(t);
  }
}

const apk = () => new File(Paths.cache, 'Nyx-update.apk');
const drop = () => { try { const f = apk(); if (f.exists) f.delete(); } catch { /* уберём в другой раз */ } };

let tried = 0;                                         // неудачную проверку повторяем через час, а не при каждом открытии
export async function checkUpdate(byHand) {
  if (st.phase) return;
  if (!byHand) {
    if (!getPrefs().appUpdate || st.found || Math.abs(Date.now() - tried) < HOUR) return;
    tried = Date.now();
    if (Math.abs(Date.now() - await loadPref('updChecked', 0)) < DAY || st.phase) return;
  }
  put({ phase: 'check', error: '', fresh: false });
  try {
    const [text, sig] = await Promise.all([small('phone.json'), small('phone.json.sig')]);
    const m = verified(text, sig);
    if (!m) { put({ phase: '', found: null, error: byHand ? T('Подпись обновления неверна, ставить не буду') : '' }); return; }
    const found = newer(m.version, VERSION) ? m : null;
    // нашлось — день не отсчитываем: после перезапуска приложение должно найти его снова
    savePref('updChecked', found ? 0 : Date.now());
    if (!found) drop();
    put({ phase: '', found, fresh: !found, hidden: byHand ? '' : await loadPref('updHidden', '') });
  } catch (e) {
    put({ phase: '', error: !byHand ? '' : e.http ? T('GitHub не отдал список версий. Попробуй позже') : T('Не получилось проверить: нет связи с GitHub') });
  }
}

async function good(m) {
  const f = apk();
  if (!f.exists || f.size !== m.size) return false;
  return (await f.digest('SHA-256')).toLowerCase() === m.sha256;
}

// Скачать (если ещё не скачано) и отдать Android на установку.
export async function installUpdate() {
  const m = st.found;
  if (!m || st.phase) return;
  put({ phase: 'load', done: 0, error: '' });
  try {
    if (!(await good(m))) {
      drop();
      let shown = 0;
      await File.createDownloadTask(`${BASE}/download/${m.tag}/${m.file}`, apk(), {
        onProgress: ({ bytesWritten }) => {
          const p = Math.min(99, Math.floor((bytesWritten / m.size) * 100));
          if (p !== shown) { shown = p; put({ done: p }); }
        },
      }).downloadAsync();
      if (!(await good(m))) { drop(); put({ phase: '', error: T('Файл скачался с ошибкой. Попробуй ещё раз') }); return; }
    }
  } catch {
    drop();
    put({ phase: '', error: T('Не скачалось. Проверь интернет и попробуй ещё раз') });
    return;
  }
  // приложение свернули — из фона Android установку не откроет; файл скачан, второе нажатие откроет сразу
  if (AppState.currentState !== 'active') { put({ phase: '' }); return; }
  await saveData('whats-new', { version: m.version, notes: m.notes });      // покажем после установки
  put({ phase: 'install' });
  try {
    await startActivityAsync('android.intent.action.VIEW', { data: apk().contentUri, type: 'application/vnd.android.package-archive', flags: 1 /* право на чтение */ });
    put({ phase: '' });
  } catch {
    put({ phase: '', error: T('Android не открыл установку. Попробуй ещё раз') });
  }
}

// После обновления: что нового в этой версии. Отдаём один раз.
export async function takeNews() {
  const n = await loadData('whats-new', null);
  if (!n || n.version !== VERSION || !Array.isArray(n.notes)) return null;
  await saveData('whats-new', null);
  return n;
}

export function hideUpdate() {
  if (!st.found) return;
  savePref('updHidden', st.found.version);
  put({ hidden: st.found.version });
}

export function useUpdateCheck() {
  const active = useAppActive();
  useEffect(() => { if (active && st.phase === 'install') put({ phase: '' }); }, [active]);     // вернулись из установки, не поставив
  useEffect(() => { if (active && Platform.OS === 'android' && !__DEV__) checkUpdate(false); }, [active]);
}
