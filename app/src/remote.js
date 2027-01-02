// Дорога до ПК. Дома ходим к нему прямо по Wi-Fi, а если там его не слышно — через интернет: modules/nyx-remote
// открывает порт на 127.0.0.1, за которым тот же ПК. Остальной код разницы не замечает: он спрашивает адрес через where().
// Через интернет ходим, только если это включено в окне Nyx на ПК и телефон хоть раз был с ним дома (conn.remoteId).
import { requireOptionalNativeModule } from 'expo';
import * as Network from 'expo-network';
import { useEffect, useSyncExternalStore } from 'react';
import { AppState } from 'react-native';
import nacl from 'tweetnacl';
import { b64, fromUtf8, open, seal, sharedKey, unb64, utf8 } from './crypto';

const Native = requireOptionalNativeModule('NyxRemote');
export const DEFAULT_PORT = 8765;
const LAN_MS = 2500;          // дома ПК отвечает за десятки миллисекунд
const AWAY_MS = 12e3;         // найти ПК в интернете: обычно 1–5 с, на плохой связи дольше
const WAIT_MS = 6e3;          // столько запрос ждёт конца поиска
const REST_MS = [10e3, 20e3, 40e3, 120e3, 300e3];     // не нашли — столько не ищем снова (ПК, скорее всего, выключен)
const HOME_EVERY_MS = 60e3;   // на Wi-Fi не из дома: вдруг уже дома
const HOME_IP = /^(192\.168|10|172\.(1[6-9]|2\d|3[01]))\./;

export const canRemote = () => { try { return !!Native?.ready(); } catch { return false; } };

export function baseUrl(host, port = DEFAULT_PORT) {
  const h = host.trim().replace(/^https?:\/\//, '').replace(/\/+$/, '');
  return `http://${h.includes(':') ? h : `${h}:${port}`}`;
}

// dev — чья это дорога (номер телефона на ПК); away — через интернет; port — порт дороги; metered — трафик платный;
// n растёт, когда пропавший ПК нашёлся: опросы, которые успели замедлиться, спрашивают сразу
let route = { dev: null, away: false, port: 0, metered: false, n: 0 };
const subs = new Set();
function setRoute(p) {
  const next = { ...route, ...p };
  if (Object.keys(next).every((k) => next[k] === route[k])) return;
  route = next;
  subs.forEach((f) => f());
}
// Последний известный домашний адрес по номеру телефона: у идущей передачи conn старый, а роутер мог дать ПК новый адрес
const hostNow = new Map();
const hostOf = (conn) => (conn.deviceId && hostNow.get(conn.deviceId)) || conn.host;
/** Адрес для того, кто ходит к ПК сам (экран). */
export const originOf = (conn, r) => (r.away && r.dev === conn.deviceId ? `http://127.0.0.1:${r.port}` : baseUrl(conn.host, conn.port));
export const useRoute = () => useSyncExternalStore((f) => { subs.add(f); return () => subs.delete(f); }, () => route);
const isAway = (conn) => route.away && !!conn.deviceId && route.dev === conn.deviceId;
/** Экономить: идём через интернет, и он платный. */
export const thrifty = () => route.away && route.metered;

const metered = () => { try { return !!Native?.metered(); } catch { return false; } };

// ---------- выбранный ПК
let cur;                   // номер телефона на выбранном ПК; undefined — ещё не сказали, null — ПК нет
let gen = 0;               // +1 — выбрали другой ПК: поиск, начатый для прежнего, больше ничего не меняет
const foreign = (conn) => cur !== undefined && conn.deviceId !== cur;
/** Дорога и поиск — только для этого ПК. К остальным ходим просто по их домашнему адресу. */
export function serve(dev) {
  if (dev === cur) return;
  const first = cur === undefined;
  cur = dev;
  gen += 1;
  finding = null; rest = 0; misses = 0; heard = 0; homes = [];
  if (first) return;
  setRoute({ dev: null, away: false, port: 0, metered: false });
  closeRoad().catch(() => {});
}

// ---------- дорога
let turn = Promise.resolve();        // открываем и закрываем строго по очереди
const inTurn = (f) => { const p = turn.then(f); turn = p.catch(() => {}); return p; };
const secrets = new Map();
// свой ключ для iroh, из ключа телефона: по нему ключ телефона не восстановить
export function secretOf(conn) {
  if (!secrets.has(conn.sk)) {
    const what = utf8('nyx-remote-1'), sk = unb64(conn.sk);
    const all = new Uint8Array(what.length + sk.length);
    all.set(what); all.set(sk, what.length);
    secrets.set(conn.sk, nacl.hash(all).slice(0, 32));
  }
  return secrets.get(conn.sk);
}
let opened = 0;            // порт последней дороги
// Открыта — вернётся она же; без дела дорога закрывается сама (IDLE_S в lib.rs), тогда откроется новая
const openRoad = (conn) => inTurn(async () => { if (foreign(conn)) return 0; opened = await Native.start(secretOf(conn), conn.remoteId); return opened; });
const closeRoad = () => inTurn(async () => {
  if (!opened) return;
  opened = 0;
  await Native.stop();
});

// Насколько часы ПК впереди наших, по ключу ПК. Верим только зашифрованному ответу: иначе чужой в сети мог бы
// сдвинуть время, записать нашу команду и отправить её ПК позже.
const clocks = new Map();
export const pcNow = (pk) => Date.now() + (clocks.get(pk) || 0);
export const setClock = (pk, time) => { if (Number.isFinite(time)) clocks.set(pk, time - Date.now()); };

/** Короткий ответ целиком. Длинный не дочитываем: чужое устройство могло бы забить память телефона. */
export async function bodyOf(res, max) {
  const big = () => new Error('too big');
  if (Number(res.headers.get('content-length')) > max) throw big();
  const r = res.body?.getReader?.();
  if (!r) {
    const all = new Uint8Array(await res.arrayBuffer());
    if (all.length > max) throw big();
    return all;
  }
  const parts = [];
  let n = 0;
  for (;;) {
    const { done, value } = await r.read();
    if (done) break;
    n += value.length;
    if (n > max) { r.cancel().catch(() => {}); throw big(); }
    parts.push(value);
  }
  const out = new Uint8Array(n);
  parts.reduce((at, p) => { out.set(p, at); return at + p.length; }, 0);
  return out;
}

/** По этому адресу точно наш ПК? Открытому /api/ping верить нельзя, ключ ПК может повторить кто угодно:
 *  просим зашифрованный ответ именно на этот вопрос. false — не он; иначе его ответ { s — код, r — короткая сводка }. */
export async function hears(conn, base, ms) {
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), ms);
  try {
    const key = sharedKey(conn.pcPk, conn.sk);
    const { nonce, box } = seal(key, utf8(JSON.stringify({ ts: pcNow(conn.pcPk), p: 'status', b: { widget: true }, c: 1 })));
    const n = b64(nonce);
    const res = await fetch(`${base}/api/x`, {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, redirect: 'error', signal: ctrl.signal,
      body: JSON.stringify({ d: conn.deviceId, n, c: b64(box) }),
    });
    const plain = open(key, await bodyOf(res, 256 * 1024));
    if (!plain || plain[0] !== 74) return false;
    const { s, r, q } = JSON.parse(fromUtf8(plain, 1));
    if (q !== n) return false;
    if (s === 425) setClock(conn.pcPk, r?.time);
    return { s, r };
  } catch {
    return false;
  } finally {
    clearTimeout(timer);
  }
}

// ---------- где ПК сейчас
let heard = 0;             // когда ПК в последний раз ответил через интернет: дорога жива, просто занята большим файлом
/** Запрос прошёл. */
export const answered = (away) => { if (away) heard = Date.now(); };
let finding = null, rest = 0, misses = 0, cell = false, homes = [];      // cell — ищем по мобильному интернету
let patch = () => {};          // записать новое о ПК в подключение (адрес, номер)

function goHome(conn, host) {
  if (foreign(conn)) return;
  const mine = gen;
  hostNow.set(conn.deviceId, host);
  setRoute({ dev: conn.deviceId, away: false, port: 0, metered: false });
  if (host !== conn.host) patch(conn, { host });
  // начатое ещё едет старой дорогой — даём доехать
  setTimeout(() => { if (!route.away && mine === gen) closeRoad().catch(() => {}); }, 15e3);
}

async function look(conn) {
  const net = await Network.getNetworkStateAsync().catch(() => ({}));
  const none = net.type === Network.NetworkStateType.NONE;
  if (none) return false;
  const hosts = [...new Set([hostOf(conn), conn.host, ...homes])];
  cell = net.type === Network.NetworkStateType.CELLULAR;
  // по мобильному интернету домашний адрес не ответит; Tailscale (100.x) — может
  const near = cell ? hosts.filter((h) => !HOME_IP.test(h)) : hosts;
  // ждём первого удачного, а не самого медленного
  const host = await new Promise((done) => {
    let left = near.length;
    if (!left) done(null);
    near.forEach((h) => hears(conn, baseUrl(h, conn.port), LAN_MS).then((ok) => { left -= 1; if (ok) done(h); else if (!left) done(null); }));
  });
  if (foreign(conn)) return false;
  if (host) { goHome(conn, host); return true; }
  for (;;) {
    const before = opened;
    const port = await openRoad(conn);
    const old = !!port && port === before;
    const ok = !!port && await hears(conn, `http://127.0.0.1:${port}`, old && Date.now() - heard > 15e3 ? AWAY_MS / 3 : AWAY_MS);
    if (foreign(conn)) return false;       // пока искали, выбрали другой ПК — его дорогу не трогаем
    if (ok) {
      setRoute({ dev: conn.deviceId, away: true, port, metered: metered() });
      return true;
    }
    await closeRoad();
    if (!old) return false;       // старое соединение могло умереть, пока телефон спал, — тогда ещё раз с чистого листа
  }
}

/** Найти ПК заново. Один поиск на всех; true — нашли. now — не ждать передышки после неудачи. */
export function find(conn, now = false) {
  if (!conn.remoteId || !conn.deviceId || foreign(conn) || !canRemote()) return Promise.resolve(false);
  if (finding) return finding;
  if (!now && Date.now() < rest) return Promise.resolve(false);
  const mine = gen;
  const job = look(conn).catch(() => false).then((ok) => {
    if (mine !== gen) return false;
    const was = misses;
    misses = ok ? 0 : misses + 1;
    rest = ok ? 0 : Date.now() + REST_MS[Math.min(misses, REST_MS.length) - 1];
    if (ok && was) setRoute({ n: route.n + 1 });      // только если ПК правда пропадал: иначе один медленный запрос гонял бы всех по кругу
    return ok;
  }).finally(() => { if (finding === job) finding = null; });
  finding = job;
  return job;
}

let asked = 0;
/** Адрес ПК для запроса. Идёт поиск — ждём его: незачем стучаться туда, где ПК уже не слышно. null — всё ещё не нашли. */
export async function where(conn) {
  if (foreign(conn)) return { base: baseUrl(conn.host, conn.port), away: false };       // hostNow — только про выбранный
  asked = Date.now();
  // далеко и в прошлый раз не нашли: во время передышки не беспокоим ни сеть, ни батарею, потом ищем снова
  if (conn.remoteId && conn.deviceId && misses && !finding && (isAway(conn) || (cell && HOME_IP.test(hostOf(conn))))) {
    if (Date.now() < rest) return null;
    find(conn);
  }
  if (conn.remoteId && conn.deviceId && finding) {
    const slow = Symbol('slow');
    const r = await Promise.race([finding, new Promise((done) => setTimeout(done, WAIT_MS, slow))]);
    if (r === slow || (!r && (isAway(conn) || cell))) return null;
  }
  if (!isAway(conn)) return { base: baseUrl(hostOf(conn), conn.port), away: false };
  // свернули — дорогу закрыли, а запрос всё же пришёл (уведомления Steam)
  const port = await openRoad(conn).catch(() => 0);
  if (!port) { lost(conn); return null; }
  if (isAway(conn)) setRoute({ port });
  return { base: `http://127.0.0.1:${port}`, away: true };
}

/** Ходим к ПК через интернет. */
export const far = () => route.away;

/** Фоновое дело закончено: приложение свёрнуто — дорогу закрываем сразу, не дожидаясь тишины. */
export const rested = () => (AppState.currentState === 'active' ? Promise.resolve() : closeRoad().catch(() => {}));

/** Запрос не прошёл. */
export function lost(conn) { find(conn); }

let meeting = false;
/** ПК в сводке сказал, можно ли к нему не из дома (st.remote). hello — познакомиться: { remote, hosts }. */
export async function learn(conn, remote, hello) {
  if (remote === undefined || meeting || !canRemote()) return;       // поля нет — старый Nyx на ПК
  if (!remote) { if (conn.remoteId) patch(conn, { remoteId: null }); return; }
  if (conn.remoteId === remote.id && remote.known) return;
  meeting = true;
  try {
    const r = await hello(conn, Native.publicId(secretOf(conn)));
    if (r.remote) patch(conn, { remoteId: r.remote });
  } catch { /* в следующий раз */ } finally { meeting = false; }
}

/** Живёт в App: следит за сетью и за тем, свёрнуто ли приложение. save(p) — дополнить подключение. hello — см. learn. */
export function useRemote(conn, save, hello) {
  const id = conn?.remoteId, dev = conn?.deviceId;
  useEffect(() => { patch = (c, p) => save(c.deviceId, p); return () => { patch = () => {}; }; }, [save]);
  useEffect(() => { if (dev && conn?.host) hostNow.set(dev, conn.host); }, [dev, conn?.host]);
  useEffect(() => {
    if (!id || !dev || conn.needsKey || !canRemote()) {
      setRoute({ dev: null, away: false, port: 0, metered: false });
      homes = [];
      closeRoad().catch(() => {});
      return undefined;
    }
    let hidden = 0, home = null;
    const tryHome = async () => {
      if (!route.away || finding || AppState.currentState !== 'active') return;
      const net = await Network.getNetworkStateAsync().catch(() => ({}));
      if (net.type === Network.NetworkStateType.CELLULAR || net.type === Network.NetworkStateType.NONE) return;
      // роутер мог дать ПК новый адрес — каждый раз узнаём его у самого ПК
      const r = await hello(conn, Native.publicId(secretOf(conn))).catch(() => null);
      if (foreign(conn)) return;
      if (r?.hosts) homes = r.hosts;
      for (const h of [...new Set([conn.host, ...homes])]) {
        if (await hears(conn, baseUrl(h, conn.port), LAN_MS)) { if (route.away) goHome(conn, h); return; }
      }
    };
    find(conn, true).then(tryHome);
    const every = setInterval(tryHome, HOME_EVERY_MS);
    let was = null;
    const net = Network.addNetworkStateListener((s) => {
      const now = `${s.type}|${s.isConnected}`;
      if (now === was) return;
      was = now;
      cell = false;            // новая сеть — узнаем заново
      heard = 0;
      try { Native.networkChanged(); } catch { /* */ }
      if (route.away) setRoute({ metered: metered() });
      clearTimeout(home);
      // новая сеть первые секунды ещё не работает
      home = setTimeout(() => { if (AppState.currentState === 'active') { if (route.away && !misses) tryHome(); else find(conn, true).then(tryHome); } }, 1500);
    });
    const app = AppState.addEventListener('change', (s) => {
      if (s !== 'active') { hidden ||= Date.now(); return; }
      // телефон спал — старое соединение, скорее всего, умерло, и сеть могла смениться
      if (hidden && Date.now() - hidden > 15e3 && Date.now() - asked > 10e3) closeRoad().then(() => find(conn, true)).catch(() => {});
      hidden = 0;
    });
    return () => { clearInterval(every); clearTimeout(home); net.remove(); app.remove(); };
  }, [id, dev, conn?.host, conn?.needsKey]);   // eslint-disable-line react-hooks/exhaustive-deps
}
