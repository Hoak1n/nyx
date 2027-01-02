// Связь с сервером Nyx на ПК (../../src). Всё, кроме ping, — зашифровано (crypto.js).
// conn = { host, port, pcId, pcName, pcPk, deviceId, sk }:
//   pcPk — открытый ключ ПК (из QR), sk — секретный ключ этого телефона, deviceId — номер телефона на ПК.
import * as Device from 'expo-device';
import { b64, fromUtf8, plainName, newKeyPair, open, seal, sealOnce, sharedKey, utf8 } from './crypto';
import { fromPc, T } from './lang';
import { answered, baseUrl, bodyOf, DEFAULT_PORT, learn, lost, pcNow, setClock, where } from './remote';

export { baseUrl, DEFAULT_PORT };
const TIMEOUT_MS = 4000;
const AWAY_TIMEOUT_MS = 12000;     // через интернет, да ещё рядом с большим файлом

export class ApiError extends Error {
  constructor(message, kind, status) {
    super(fromPc(message));
    this.kind = kind; // 'offline' | 'auth' | 'server' | 'denied'
    this.status = status;   // код ответа ПК, если он ответил
  }
}

export function deviceName() {
  return (Device.modelName || Device.deviceName || T('Телефон')).slice(0, 40);
}

let lastStatus = null;       // последняя сводка: { pk, at, st }

// Запрос целиком — и заголовки, и тело — укладывается в timeout: если Wi-Fi пропал посреди
// картинки, запрос не повиснет навсегда. Возвращает { status, type, body: Uint8Array }.
async function http(conn, path, init, timeout, max = 0) {
  const silent = () => new ApiError(T('ПК не отвечает. Он включён и Nyx запущен?'), 'offline');
  const to = await where(conn);
  if (!to) throw silent();
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), to.away ? Math.max(timeout, AWAY_TIMEOUT_MS) : timeout);
  try {
    const res = await fetch(to.base + path, { ...init, redirect: 'error', signal: ctrl.signal });     // Nyx никуда не перенаправляет
    const body = max ? await bodyOf(res, max) : new Uint8Array(await res.arrayBuffer());
    answered(to.away);
    return { status: res.status, ok: res.ok, type: res.headers.get('content-type') || '', body };
  } catch {
    lost(conn);
    throw silent();
  } finally {
    clearTimeout(timer);
  }
}

const jsonOf = (res) => { try { return JSON.parse(fromUtf8(res.body)); } catch { return null; } };

async function ping(conn, timeout = TIMEOUT_MS) {
  const res = await http(conn, '/api/ping', {}, timeout, 8192);
  const info = jsonOf(res);
  if (!res.ok || !info || typeof info !== 'object') throw new ApiError(T('По этому адресу отвечает не Nyx.'), 'server');
  // ответ ничем не подписан, прислать могли что угодно
  return { app: info.app, pk: info.pk, pc_id: str(info.pc_id, 40), pc_name: str(info.pc_name, 40), has_password: info.has_password === true };
}

const str = (v, max) => (typeof v === 'string' ? plainName(v).slice(0, max) : '');

// Зашифрованный запрос. Возвращает объект или (для снимка экрана) Uint8Array.
async function call(conn, path, body, { timeout = TIMEOUT_MS, pairing = null, retried = false } = {}) {
  const sk = pairing ? pairing.sk : conn.sk;
  if (!conn.pcPk || !sk) throw new ApiError(T('Обновилась защита — подключись к ПК заново по QR.'), 'auth');
  const key = sharedKey(conn.pcPk, sk);
  const msg = { ts: pcNow(conn.pcPk), p: path, b: body || {}, c: 1 };       // c — понимаем зашифрованный ответ «часы разошлись»
  const { nonce, box } = seal(key, utf8(JSON.stringify(msg)));
  const env = { n: b64(nonce), c: b64(box), ...(pairing ? { k: pairing.pk } : { d: conn.deviceId }) };
  const res = await http(conn, '/api/x', {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(env),
  }, timeout);

  if (res.type.includes('application/json')) {
    // Открытый ответ: ПК не смог расшифровать запрос. Он ничем не подписан, его мог прислать кто угодно в сети,
    // поэтому ни словам, ни «ты отключён» из него не верим: настоящий отказ ПК присылает зашифрованным
    throw plainError(res.status);
  }

  const plain = open(key, res.body);
  if (!plain) throw new ApiError(T('Ответил не твой ПК (ключи не совпали).'), 'server');
  if (plain[0] === 66) {                                              // 'B' + nonce запроса + картинка
    if (b64(plain.subarray(1, 25)) !== env.n) throw new ApiError(T('Ответ не на этот запрос — повтори.'), 'server');
    return plain.subarray(25);
  }
  if (plain[0] !== 74) throw new ApiError(T('Ответил не твой ПК (ключи не совпали).'), 'server');
  const { s, r, q } = JSON.parse(fromUtf8(plain, 1));                // 'J' — JSON
  // ответ привязан к этому запросу: старый перехваченный ответ сюда не подсунуть
  if (q !== env.n) throw new ApiError(T('Ответ не на этот запрос — повтори.'), 'server');
  if (s === 200) return r;
  if (s === 425 && !retried) {              // часы разошлись; команда не выполнялась, повторить можно
    setClock(conn.pcPk, r?.time);
    return call(conn, path, body, { timeout, pairing, retried: true });
  }
  if (s === 401) throw new ApiError(r?.detail || T('Этот телефон отключён от ПК.'), 'auth');
  if (s === 403 || s === 429) throw new ApiError(r?.detail || T('Отказано.'), 'denied');
  if (s === 404 && r?.detail === 'Нет такой команды') throw new ApiError(T('Обнови Nyx на ПК, чтобы это заработало'), 'old', s);
  throw new ApiError(r?.detail || T('Ошибка сервера ({0})', s), 'server', s);
}

// Двоичный запрос — кусок файла на ПК. Внутри шифра: длина заголовка (2 байта) + JSON + байты.
// Без base64 и JSON-обёртки: трафик ×1, а не ×1,8.
const plainError = (status) => new ApiError(status === 401 ? T('ПК не узнал этот телефон. Обнови Nyx на ПК или подключись заново.')
  : T('Ошибка сервера ({0})', status), 'server', status);

async function callBin(conn, path, body, data, { timeout = 30000, retried = false } = {}) {
  const key = sharedKey(conn.pcPk, conn.sk);
  const head = utf8(JSON.stringify({ ts: pcNow(conn.pcPk), p: path, b: body || {}, c: 1 }));
  const plain = new Uint8Array(2 + head.length + data.length);
  plain[0] = head.length >> 8; plain[1] = head.length & 255;
  plain.set(head, 2);
  plain.set(data, 2 + head.length);
  const { nonce, box } = seal(key, plain);
  const raw = new Uint8Array(nonce.length + box.length);
  raw.set(nonce, 0); raw.set(box, nonce.length);
  const res = await http(conn, '/api/xb', {
    method: 'POST', headers: { 'Content-Type': 'application/octet-stream', 'X-Nyx-Device': conn.deviceId }, body: raw.buffer,
  }, timeout);
  if (res.type.includes('application/json')) throw plainError(res.status);
  const out = open(key, res.body);
  if (!out || out[0] !== 74) throw new ApiError(T('Ответил не твой ПК (ключи не совпали).'), 'server');
  const { s, r, q } = JSON.parse(fromUtf8(out, 1));
  if (q !== b64(nonce)) throw new ApiError(T('Ответ не на этот запрос — повтори.'), 'server');
  if (s === 200) return r;
  if (s === 425 && !retried) {
    setClock(conn.pcPk, r?.time);
    return callBin(conn, path, body, data, { timeout, retried: true });
  }
  throw new ApiError(r?.detail || T('Ошибка сервера ({0})', s), s === 401 ? 'auth' : 'server', s);
}

// Подключение: новая пара ключей телефона; ПК запоминает только открытую половину.
async function connect(target, path, body) {
  const kp = newKeyPair();
  const r = await call(target, path, { ...body, device: deviceName() }, { pairing: kp });
  if (typeof r?.device_id !== 'string') throw new ApiError(T('ПК ответил непонятно. Обнови Nyx на ПК.'), 'server');
  return {
    host: target.host, port: target.port || DEFAULT_PORT, pcPk: target.pcPk,
    deviceId: r.device_id, sk: kp.sk, pcName: str(r.pc_name, 40), pcId: str(r.pc_id, 40),
  };
}

export let pcFiles = {};
/** Выбрали другой ПК: про его папки ещё не знаем. */
export const clearPcFiles = () => { pcFiles = {}; };
let tell = null;
// Пароль Windows шифруем ещё и одноразовым ключом ПК: записанный трафик потом не откроет никто
async function withPassword(conn, path, pw, timeout) {
  const { pk } = await call(conn, 'unlock/key');
  if (typeof pk !== 'string') throw new ApiError(T('ПК ответил непонятно. Обнови Nyx на ПК.'), 'server');
  return call(conn, path, sealOnce(pk, utf8(pw)), { timeout });
}
/** Каждую свежую сводку отдаём и сюда (виджет). */
export const onStatus = (f) => { tell = f; };
export const api = {
  ping: (conn, timeout) => ping(conn, timeout),
  pair: (target, code) => connect(target, 'pair', { code }),
  login: (target, password) => connect(target, 'login', { password }),
  status: async (conn) => {
    const st = await call(conn, 'status');
    if (!Array.isArray(st.denied)) delete st.denied;
    lastStatus = { pk: conn.pcPk, at: Date.now(), st };
    learn(conn, st.remote, api.remoteHello);
    tell?.(conn, st);
    return st;
  },
  // то же, но если экран только что спрашивал — берём его ответ, а не беспокоим ПК ещё раз
  recentStatus: async (conn, age = 12000) => (lastStatus && lastStatus.pk === conn.pcPk && Date.now() - lastStatus.at < age
    ? lastStatus.st : api.status(conn)),
  leave: (conn) => call(conn, 'device/leave'),
  remoteHello: (conn, id) => call(conn, 'remote/hello', { id }),
  history: (conn, range = 600) => call(conn, 'history', { range }),
  // заодно запоминаем, куда ПК складывает файлы (inbox) и принимает ли их без вопроса (auto_accept)
  fileRoots: async (conn) => { const r = await call(conn, 'files/roots'); pcFiles = r; return r; },
  fileSearch: (conn, q) => call(conn, 'files/search', { q }),
  fileFound: (conn, id, from) => call(conn, 'files/found', { id, from }),
  fileList: (conn, root, path) => call(conn, 'files/list', { root, path }),
  fileGet: (conn, root, path, offset) => call(conn, 'files/get', { root, path, offset }, { timeout: 30000 }),
  fileStart: (conn, name, size, mime, offer) => call(conn, 'files/start', { name, size, mime, offer }),
  fileOffer: (conn, files) => call(conn, 'files/offer', { files }),
  fileOfferState: (conn, id) => call(conn, 'files/offer_state', { id }),
  filePut: (conn, id, offset, data) => callBin(conn, 'files/put', { id, offset }, data),
  fileFinish: (conn, id) => call(conn, 'files/finish', { id }),
  fileCancel: (conn, id) => call(conn, 'files/cancel', { id }),
  openInbox: (conn) => call(conn, 'files/open_inbox'),
  media: (conn) => call(conn, 'media/get'),
  mediaCmd: (conn, what, v, own) => call(conn, 'media/cmd', { do: what, v, own }),
  mediaArt: (conn, key) => call(conn, 'media/art', { key }),
  disks: (conn) => call(conn, 'disks'),
  recentFiles: (conn) => call(conn, 'files/recent'),
  gamesDone: (conn, since) => call(conn, 'games/done', { since }),
  clipGet: (conn) => call(conn, 'clip/get'),
  pluginsList: (conn) => call(conn, 'plugins/list'),
  pluginStatus: (conn, id) => call(conn, 'plugins/status', { id }),
  pluginAction: (conn, id, name, args) => call(conn, 'plugins/action', { id, name, args }, { timeout: 15000 }),
  pluginThumb: (conn, id, key) => call(conn, 'plugins/thumb', { id, key }, { timeout: 15000 }),
  clipSet: (conn, text) => call(conn, 'clip/set', { text }),
  fileOutbox: (conn) => call(conn, 'files/outbox'),
  fileThumb: (conn, root, path) => call(conn, 'files/thumb', { root, path }, { timeout: 15000 }),
  fileOutThumb: (conn, id) => call(conn, 'files/out_thumb', { id }, { timeout: 15000 }),
  fileOutGet: (conn, id, offset) => call(conn, 'files/out_get', { id, offset }, { timeout: 30000 }),
  lock: (conn) => call(conn, 'power/lock'),
  unlock: (conn, pw) => withPassword(conn, 'unlock/open', pw, 40000),
  unlockCheck: (conn, pw) => withPassword(conn, 'unlock/check', pw, 15000),
  sleep: (conn) => call(conn, 'power/sleep'),
  pcScreen: (conn, on, hold) => call(conn, 'power/screen', { on, hold }),
  calm: (conn, on) => call(conn, 'power/calm', { on }),
  quiet: (conn, on) => call(conn, 'power/quiet', { on }),
  shutdown: (conn, delay_s = 0) => call(conn, 'power/shutdown', { delay_s }),
  cancelShutdown: (conn) => call(conn, 'power/cancel'),
  shutdownWhen: (conn, when) => call(conn, 'power/when', { when }),
  screenSession: (conn) => call(conn, 'screen/session'),
  screenRenew: (conn, ticket) => call(conn, 'screen/renew', { ticket }),
  input: (conn, cmd) => call(conn, 'input', cmd),
  apps: (conn) => call(conn, 'apps/list'),
  killApp: (conn, exe) => call(conn, 'apps/kill', { exe }),
  games: (conn) => call(conn, 'games/list'),
  launchGame: (conn, id) => call(conn, 'games/launch', { id }),
  gameCover: (conn, id) => call(conn, 'games/cover', { id }),
  launcherList: (conn) => call(conn, 'launcher/list'),
  appIcon: (conn, id) => call(conn, 'launcher/icon', { id }),
  openApp: (conn, id) => call(conn, 'launcher/open', { id }),
};

// Снимок экрана ПК (JPEG-байты): 640 — для превью, 1920 — полный скриншот.
export function screenShot(conn, width = 640) {
  return call(conn, 'screen/shot', { w: width }, { timeout: width > 1000 ? 10000 : 6000 });
}

// Ответ ping → это точно Nyx (новой версии, с ключом)?
export function isNyx(info) {
  return info?.app === 'pult' && typeof info.pk === 'string';
}
