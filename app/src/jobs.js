// Передачи файлов. Живут здесь, а не на экране: ушли на другую вкладку или в другую папку — файл всё равно дойдёт,
// а вернулись — видно, как он идёт. Экраны только подписываются.
import { useSyncExternalStore } from 'react';
import { api, pcFiles } from './api';
import { fromPc, T } from './lang';
import { trafficGuard } from './traffic';
import { dropTemp } from './share';
import { download, saveToPhone, upload } from './transfer';

const subs = new Set();
const subscribe = (f) => { subs.add(f); return () => subs.delete(f); };
const changed = () => subs.forEach((f) => f());
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

// «12 МБ/с · ещё 20 с» — считаем по последним секундам, а не с начала (скорость Wi-Fi скачет)
function rateMeter(total) {
  const marks = [];
  return (done) => {
    const now = Date.now();
    marks.push([now, done]);
    while (marks.length > 2 && now - marks[0][0] > 4000) marks.shift();
    const [t0, d0] = marks[0];
    if (now - t0 < 700) return '';
    const bps = ((done - d0) * 1000) / (now - t0);
    if (bps <= 0) return '';
    const left = Math.max(0, (total - done) / bps);
    const sp = bps >= 1024 ** 2 ? T('{0} МБ/с', (bps / 1024 ** 2).toFixed(1)) : T('{0} КБ/с', Math.round(bps / 1024));
    const tl = left < 60 ? T('{0} с', Math.ceil(left)) : T('{0} мин {1} с', Math.floor(left / 60), Math.round(left % 60));
    return T('{0} · ещё {1}', sp, tl);
  };
}

// ---------- ПК → телефон ----------
// p — доля (null — не качается), file — скачанный файл, where — куда сохранили, error — почему не вышло
const IDLE = Object.freeze({ p: null, file: null, where: null, info: '', queued: false, error: '' });
const downs = new Map();      // ключ файла → состояние
const tokens = new Map();     // ключ файла → { v: отменено } — у каждого задания свой
let queue = Promise.resolve();       // по одному: несколько файлов разом душат Wi-Fi

function put(key, v) {
  downs.set(key, { ...IDLE, ...v });
  changed();
}

export const useDownload = (key) => useSyncExternalStore(subscribe, () => downs.get(key) || IDLE);

export function startDownload(key, { name, size, fetchChunk, paid }) {
  if (tokens.has(key)) return;             // уже в очереди или качается
  const token = { v: false };
  tokens.set(key, token);
  const set = (v) => { if (tokens.get(key) === token) put(key, v); };
  set({ queued: true });
  queue = queue.then(async () => {
    if (token.v) return;
    const meter = rateMeter(size);
    set({ p: 0 });
    try {
      const file = await download({ name, size, fetchChunk, guard: trafficGuard(size, paid), cancelled: () => token.v, onProgress: (p) => set({ p, info: meter(p * size) }) });
      let where = null, error = '';
      try { where = await saveToPhone(file, name); } catch (e) {
        if (e.message !== 'cancel') error = e.message || T('Не получилось сохранить — нажми «Открыть»');
      }
      set({ file, where, error });
    } catch (e) {
      set({ error: e.message === 'cancel' ? '' : e.message || T('Не получилось скачать') });
    }
  }).catch(() => {}).finally(() => { if (tokens.get(key) === token) tokens.delete(key); });
}

export function stopDownload(key) {
  const t = tokens.get(key);
  if (!t) return;
  t.v = true;
  tokens.delete(key);        // можно сразу поставить снова
  put(key, IDLE);
}

// ---------- телефон → ПК ----------
// items: [{ key, name, p, info, queued }]; failed: [{ ...файл, error }] — не отправились, ждут «Повторить»
let up = { waiting: false, items: [], failed: [] };
const cancelled = new Set();
let talk = null, missed = '';                // экрана нет — последнее сообщение покажем, когда его откроют
const setUp = (v) => { up = { ...up, ...v }; changed(); };
const say = (t) => { if (talk) talk(t); else missed = t; };

/** Файлы сейчас передаются. */
export const moving = () => tokens.size > 0 || up.waiting || up.items.length > 0;
export const useUploads = () => useSyncExternalStore(subscribe, () => up);
export function listenUploads(fn) {
  talk = fn;
  if (missed) { fn(missed); missed = ''; }
  return () => { if (talk === fn) talk = null; };
}
export function cancelUpload(key) {
  cancelled.add(key);
  setUp({ items: up.items.filter((x) => x.key !== key) });
}

/** Не отправился и больше не нужен. */
export function dropFailed(key) {
  const j = up.failed.find((x) => x.key === key);
  if (!j) return;
  dropTemp(j);
  setUp({ failed: up.failed.filter((x) => x.key !== key) });
}

let life = 0;      // +1 — отключились от ПК: всё, что шло, бросаем

// paid — согласие на мобильный интернет;
// ждём «Принять» на ПК и отправляем ровно эти файлы; onAccepted — приняли, список на экране можно очистить
export async function sendFiles(conn, jobs, onAccepted, paid) {
  if (up.waiting) return;
  const mine = life;
  setUp({ waiting: true });
  let offer, st = 'pending';
  try {
    offer = (await api.fileOffer(conn, jobs.map((j) => ({ name: j.name, size: j.size })))).id;
    const until = Date.now() + 125000;
    while (st === 'pending' && Date.now() < until && mine === life) {
      await wait(pcFiles.auto_accept ? 200 : 1500);
      try { st = (await api.fileOfferState(conn, offer)).state; } catch { /* сеть моргнула — ждём дальше */ }
    }
  } catch (e) {
    if (mine === life) say(e.message || T('ПК не ответил'));
    return;
  } finally {
    if (mine === life) setUp({ waiting: false });
  }
  if (mine !== life) return;
  if (st !== 'accepted') {
    say(st === 'declined' ? T('На ПК отклонили отправку') : T('На ПК не ответили — попробуй ещё раз'));
    return;
  }
  onAccepted?.();
  setUp({ failed: up.failed.filter((x) => !jobs.some((j) => j.key === x.key)), items: [...up.items, ...jobs.map((j) => ({ key: j.key, name: j.name, p: 0, info: '', queued: true }))] });
  let ok = 0, to = '';
  for (const j of jobs) {
    if (mine !== life) return;
    if (!cancelled.has(j.key)) {
      const meter = j.size > 0 ? rateMeter(j.size) : () => '';
      const stop = () => mine !== life || cancelled.has(j.key);
      try {
        const r = await upload(conn, { file: j.file, name: j.name, size: j.size, offer }, {
          cancelled: stop, guard: trafficGuard(j.size, paid),
          onProgress: (p) => setUp({ items: up.items.map((x) => (x.key === j.key ? { ...x, p, queued: false, info: meter(p * j.size) } : x)) }),
        });
        ok++;
        dropTemp(j);
        to = fromPc(r?.to || 'Загрузки\\Nyx');
      } catch (e) {
        if (e.message !== 'cancel' && !stop()) {
          const error = e.message || T('не отправилось');
          setUp({ failed: [...up.failed, { ...j, error }] });
          say(`${j.name}: ${error}`);
        }
      }
    }
    cancelled.delete(j.key);
    setUp({ items: up.items.filter((x) => x.key !== j.key) });
  }
  if (ok && mine === life) say(ok === 1 ? T('Файл на ПК, в папке {0}', to) : T('Файлов на ПК: {0}, в папке {1}', ok, to));
}

// отключились от ПК — его файлы больше не наши
export function stopTransfers() {
  life += 1;
  for (const t of tokens.values()) t.v = true;
  tokens.clear();
  downs.clear();
  cancelled.clear();
  missed = '';
  up.failed.forEach(dropTemp);
  setUp({ waiting: false, items: [], failed: [] });
}
