// Все ПК, к которым подключён телефон. Приложение в каждый момент работает с одним (active), виджет и кнопка
// в шторке — всегда с основным (main). Подключения лежат в защищённом хранилище телефона (Android Keystore), каждое
// отдельно: ключ даёт право выключать ПК, а на одно значение там всего ~2 КБ.
import * as SecureStore from 'expo-secure-store';
import { useSyncExternalStore } from 'react';
import { T } from './lang';
import { freeColor } from './pcLook';
import { serve } from './remote';

const INDEX = 'nyx_pcs';               // { list: [номера], active, main, first }
const OLD = 'nyx_connection';          // до 1.1 ПК был один
const safe = (t) => String(t).replace(/\W/g, '_');       // в именах хранилища и файлов + / = нельзя
/** Номер ПК на телефоне — его открытый ключ. */
export const idOf = (conn) => safe(conn.pcPk);
const slot = (id) => `nyx_pc_${id}`;
export const nameOf = (conn) => conn?.name || conn?.pcName || T('Мой ПК');

// first — pcId того ПК, что был на телефоне до 1.1: его списки программ лежат под старыми именами
let st = { ready: false, list: [], active: '', main: '', first: '' };
let unread = [];                       // не прочитались сейчас — из списка не выкидываем, вдруг прочтутся в другой раз
const subs = new Set();
const get = (id) => st.list.find((c) => idOf(c) === id) || null;
export const pcById = get;
export const activePc = () => get(st.active);
export const mainPc = () => get(st.main);

function put(p) {
  st = { ...st, ...p };
  serve(activePc()?.deviceId ?? null);           // дорога через интернет одна, и она к выбранному ПК
  subs.forEach((f) => f());
}
export const usePcs = () => useSyncExternalStore((f) => { subs.add(f); return () => subs.delete(f); }, () => st);

// ---------- хранилище: пишем строго по очереди и всегда последнее
let turn = Promise.resolve();
const later = (f) => { const p = turn.then(f); turn = p.catch(() => {}); return p; };
const writeIndex = () => later(() => SecureStore.setItemAsync(INDEX, JSON.stringify({
  list: [...st.list.map(idOf), ...unread], active: st.active, main: st.main, first: st.first,
})));
const writePc = (id) => later(async () => {
  const c = get(id);
  if (!c) return;                      // за это время ПК убрали
  const { needsKey, ...keep } = c;     // «отключён» узнаём заново
  await SecureStore.setItemAsync(slot(id), JSON.stringify(keep));
});

const parse = (raw) => { try { return JSON.parse(raw); } catch { return null; } };
function good(c) {
  if (!c || typeof c !== 'object' || typeof c.host !== 'string' || typeof c.pcPk !== 'string') return null;
  for (const k of ['pcName', 'pcId']) if (typeof c[k] !== 'string') c[k] = '';
  return c;
}

async function read() {
  const ix = parse(await SecureStore.getItemAsync(INDEX).catch(() => null));
  if (Array.isArray(ix?.list)) {
    const list = [];
    for (const id of ix.list) {
      const c = good(parse(await SecureStore.getItemAsync(slot(id)).catch(() => null)));
      if (c) list.push(c); else unread.push(id);
    }
    const has = (id) => list.some((c) => idOf(c) === id);
    const spare = list[0] ? idOf(list[0]) : '';
    // основной сейчас не прочитался — остаётся основным: виджет лучше отключить, чем молча направить на другой ПК
    const main = has(ix.main) || unread.includes(ix.main) ? ix.main : spare;
    put({ ready: true, list, main, active: has(ix.active) ? ix.active : has(main) ? main : spare, first: String(ix.first || '') });
    return;
  }
  const old = good(parse(await SecureStore.getItemAsync(OLD).catch(() => null)));
  if (!old) { put({ ready: true }); return; }
  const id = idOf(old);
  put({ ready: true, list: [old], active: id, main: id, first: old.pcId });
  try {
    await writePc(id);
    await writeIndex();
    await SecureStore.deleteItemAsync(OLD);
  } catch { /* старое на месте — перенесём при следующем запуске */ }
}
let reading = null;
export const loadPcs = () => (reading ??= read().catch(() => put({ ready: true })));
/** Выбранный ПК — для фоновых дел, где экранов нет. */
export const loadConnection = async () => { await loadPcs(); return activePc(); };

// ---------- перемены
/** Подключились к ПК: он и становится выбранным (pick = false — только в список). Возвращает прежние подключения к нему же (в том числе со старым ключом). */
export async function addPc(conn, pick = true) {
  const id = idOf(conn);
  const same = st.list.filter((c) => idOf(c) === id || (conn.pcId && c.pcId === conn.pcId));
  const gone = same.map(idOf);
  const { name, icon, color } = same[0] || { color: st.list.length ? freeColor(st.list) : undefined };
  const next = { ...conn, name, icon, color };
  const list = same.length ? st.list.filter((c) => c === same[0] || !same.includes(c)).map((c) => (c === same[0] ? next : c)) : [...st.list, next];
  unread = unread.filter((x) => x !== id);
  put({ list, active: pick || !activePc() || gone.includes(st.active) ? id : st.active, main: !st.main || gone.includes(st.main) ? id : st.main });
  await writePc(id);
  await writeIndex();
  for (const x of gone) if (x !== id) await later(() => SecureStore.deleteItemAsync(slot(x)));
  return same;
}

export function pickPc(id) {
  if (!get(id) || id === st.active) return;
  put({ active: id });
  writeIndex().catch(() => {});
}

export function setMainPc(id) {
  if (!get(id)) return;
  put({ main: id });
  writeIndex().catch(() => {});
}

/** Убрали выбранный — дальше работаем с основным, а нет и его — с первым из оставшихся. */
export async function removePc(id) {
  const list = st.list.filter((c) => idOf(c) !== id);
  const spare = list[0] ? idOf(list[0]) : '';
  const main = st.main === id ? spare : st.main;
  put({ list, main, active: st.active !== id ? st.active : list.some((c) => idOf(c) === main) ? main : spare });
  await writeIndex();
  await later(() => SecureStore.deleteItemAsync(slot(id)));
}

const change = (match, p) => {
  const c = st.list.find(match);
  if (!c) return null;
  put({ list: st.list.map((x) => (x === c ? { ...c, ...p } : x)) });
  return idOf(c);
};
/** Узнали о ПК новое: адрес, номер для связи не из дома. */
export function patchPc(deviceId, p) {
  const id = deviceId && change((c) => c.deviceId === deviceId, p);
  if (id) writePc(id).catch(() => {});
}
/** ПК больше не признаёт этот телефон. */
export const askKey = (deviceId) => { if (deviceId) change((c) => c.deviceId === deviceId, { needsKey: true }); };
/** Своё имя (пустое — вернуть имя из Windows), значок и цвет. */
export function stylePc(id, { name, icon, color }) {
  if (change((c) => idOf(c) === id, { name: name.trim().slice(0, 40), icon, color })) writePc(id).catch(() => {});
}

/** Имя файла для списка, который у каждого ПК свой (любимое, закреплённое). */
export const listName = (conn, name) => (conn.pcId && conn.pcId === st.first ? name : `${name}-${safe(conn.pcId || idOf(conn))}`);
