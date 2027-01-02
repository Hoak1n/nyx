// Поиск ПК с Nyx в той же Wi-Fi сети: опрашиваем все адреса подсети (x.x.x.1–254)
// коротким ping. Ответ приходит только от ПК, где запущен Nyx.
import * as Network from 'expo-network';
import { api, isNyx } from './api';
import { T } from './lang';
import { baseUrl, hears } from './remote';

const PING_MS = 900;
const PARALLEL = 48;

// Ищем только в домашней сети: по мобильному интернету ПК не найти, а стучаться к чужим устройствам незачем.
const HOME_IP = /^(192\.168|10|172\.(1[6-9]|2\d|3[01]))\./;

export async function phoneSubnet() {
  try {
    const net = await Network.getNetworkStateAsync();
    if (net.type === Network.NetworkStateType.CELLULAR || net.type === Network.NetworkStateType.NONE) return null;
    const ip = await Network.getIpAddressAsync();
    const m = /^(\d+\.\d+\.\d+)\.\d+$/.exec(ip || '');
    return m && HOME_IP.test(ip) ? m[1] : null;
  } catch {
    return null;
  }
}

// onFound({host, pcName, pcId, hasPassword}) вызывается сразу, как ПК ответил.
// Возвращает массив найденных. shouldStop() — прервать досрочно.
export async function scanNetwork(onFound, shouldStop = () => false, port) {
  const subnet = await phoneSubnet();
  if (!subnet) return [];
  const found = [];
  const hosts = Array.from({ length: 254 }, (_, i) => `${subnet}.${i + 1}`);
  let next = 0;
  async function worker() {
    while (next < hosts.length && !shouldStop()) {
      const host = hosts[next++];
      try {
        const info = await api.ping({ host, port }, PING_MS);
        if (isNyx(info)) {
          const pc = { host, port, pcName: info.pc_name, pcId: info.pc_id, pcPk: info.pk, hasPassword: info.has_password };
          found.push(pc);
          onFound?.(pc);
        }
      } catch { /* тут никого */ }
    }
  }
  await Promise.all(Array.from({ length: PARALLEL }, worker));
  return found;
}

// Найти свой ПК, если у него сменился адрес. Номер и открытый ключ ПК видны всем и ничего не доказывают,
// поэтому новый адрес принимаем, только если там смогли ответить нашим шифром.
export async function findPc(conn, cancelled = () => false) {
  let hit = null;
  const checks = [];
  await scanNetwork((pc) => {
    if (pc.pcPk === conn.pcPk) checks.push(hears(conn, baseUrl(pc.host, conn.port), 3000).then((ok) => { if (ok) hit ||= pc; }));
  }, () => hit != null || cancelled(), conn.port);
  await Promise.all(checks);
  return hit;
}

/** То же сразу для нескольких ПК, одним обходом сети: открытый ключ ПК → адрес, где он ответил нашим шифром. */
export async function findPcs(conns, cancelled = () => false) {
  const hits = new Map();
  for (const port of new Set(conns.map((c) => c.port))) {
    const mine = conns.filter((c) => c.port === port), checks = [];
    await scanNetwork((pc) => {
      const c = mine.find((x) => x.pcPk === pc.pcPk);
      if (c) checks.push(hears(c, baseUrl(pc.host, port), 3000).then((ok) => { if (ok) hits.set(c.pcPk, pc.host); }));
    }, () => cancelled() || mine.every((c) => hits.has(c.pcPk)), port);
    await Promise.all(checks);
  }
  return hits;
}

// Из QR: пробуем все адреса ПК сразу, берём первый, кто ответил с тем же ключом, что в QR.
export async function firstReachable(hosts, port, pcId, pcPk) {
  const tries = hosts.slice(0, 6).map(async (host) => {
    const info = await api.ping({ host, port }, 2500);
    if (isNyx(info) && info.pk === pcPk && (!pcId || info.pc_id === pcId)) return { host, port, pcPk, info };
    throw new Error(T('не тот'));
  });
  // первый удачный (как Promise.any, но без надежды на его поддержку в движке)
  return new Promise((resolve) => {
    let left = tries.length;
    if (!left) resolve(null);
    tries.forEach((t) => t.then(resolve, () => { left -= 1; if (!left) resolve(null); }));
  });
}
