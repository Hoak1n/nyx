// Уведомление «ПК перегревается»: процессор или видеокарта выше порога из настроек дольше минуты.
// Проверяем раз в 15 с, пока приложение открыто. У свёрнутого Android останавливает таймеры, поэтому там
// background.js изредка зовёт heatInBack, и та смотрит историю температур ПК. Выключается в «Ещё» → «Настройки».
import { useEffect, useRef, useState } from 'react';
import { AppState, Platform } from 'react-native';
import * as Notifications from 'expo-notifications';
import { api } from './api';
import { slower } from './usePoll';
import { loadPref, savePref } from './storage';
import { getPrefs } from './prefs';
import { far, find, pcNow, rested } from './remote';
import { moving } from './jobs';
import { activePc, idOf, loadPcs, pcById } from './pcs';
import { walkHeat } from './heat';
import { T } from './lang';

const HOLD_MS = 60e3;
const EVERY_MS = 15e3;

Notifications.setNotificationHandler({
  handleNotification: async () => ({ shouldShowBanner: true, shouldShowList: true, shouldPlaySound: true, shouldSetBadge: false }),
});

let channelReady = null;
function channel() {
  if (Platform.OS !== 'android') return Promise.resolve();
  channelReady ??= Notifications.setNotificationChannelAsync('heat', {
    name: T('Перегрев ПК'), importance: Notifications.AndroidImportance.HIGH,
  }).catch(() => {});
  return channelReady;
}

const keyOf = (conn) => `heat_${String(conn.pcId || 'pc').replace(/[^\w.-]/g, '')}`;
const pcSec = (conn) => Math.round(pcNow(conn.pcPk) / 1000);
/** Открытое приложение и фоновая проверка помнят одно и то же: о чём уже сказано и что с тех пор остыло. */
async function note(conn, k, sent) {
  const was = await loadPref(keyOf(conn), {}) || {};
  await savePref(keyOf(conn), { ...was, [k]: { at: pcSec(conn), since: null, sent } });
}
const FRESH_S = 30 * 60;
async function noted(conn) {
  const was = await loadPref(keyOf(conn), {}) || {};
  return (k) => !!was[k]?.sent && Math.abs(pcSec(conn) - was[k].at) < FRESH_S;         // старое не считается: могло остыть и нагреться снова
}
// кнопка под уведомлением работает и при закрытом Nyx: calm — «Тихо», fast — вернуть скорость
async function show(identifier, title, body, button) {
  await channel();
  const kind = button ? `heat${button}` : undefined;
  if (kind) await Notifications.setNotificationCategoryAsync(kind, [{
    identifier: button, buttonTitle: button === 'calm' ? T('Остудить ПК') : T('Вернуть скорость'), options: { opensAppToForeground: false },
  }]).catch(() => {});
  await Notifications.scheduleNotificationAsync({
    identifier, content: { title, body, categoryIdentifier: kind },          // то же имя — новое уведомление встаёт на место старого
    trigger: Platform.OS === 'android' ? { channelId: 'heat' } : null,
  });
}
const tell = (conn, k, t, body, calm) => show(`heat_${k}_${idOf(conn)}`,
  k === 'cpu' ? T('Процессор {0}° 🔥', Math.round(t)) : T('Видеокарта {0}° 🔥', Math.round(t)), body, calm ? undefined : 'calm');

let pressed = '';
/** Нажали кнопку под уведомлением. Android может рассказать об этом дважды, и второй раз — спустя часы, когда откроют Nyx. */
export async function heatAction(r) {
  const act = r?.actionIdentifier, id = r?.notification?.request?.identifier;
  if ((act !== 'calm' && act !== 'fast') || !id?.startsWith('heat_')) return;
  const mark = `${id}|${r.notification.date}|${act}`;
  if (pressed === mark) return;
  pressed = mark;
  if (await loadPref('heat_pressed', '') === mark) return;
  await savePref('heat_pressed', mark);
  const on = act === 'calm';
  try {
    await loadPcs();
    const conn = pcById(id.split('_').slice(2).join('_'));
    if (!conn || conn.needsKey) throw new Error(T('Подключись к ПК заново'));
    if (conn === activePc()) await find(conn, true);          // Nyx могли разбудить с нуля: где ПК, ещё неизвестно
    await api.calm(conn, on);
    await show(id, on ? T('Теперь тише') : T('Скорость как раньше'),
      on ? T('Включено «Тихо»: процессор сбавил скорость и остывает.') : T('Процессор снова работает в полную силу.'), on ? 'fast' : undefined);
  } catch (e) {
    await show(id, T('Не получилось'), e.message || T('ПК не ответил'), act).catch(() => {});
  } finally { if (!moving()) await rested(); }
}

/** Nyx закрыт: что было с температурой с прошлой проверки. */
export async function heatInBack(conn) {
  if (AppState.currentState === 'active' || !(await Notifications.getPermissionsAsync()).granted) return;
  const h = await api.history(conn, 3600);
  if (!Array.isArray(h?.t) || !h.t.length) return;
  const was = await loadPref(keyOf(conn), {}) || {}, next = {}, p = getPrefs();
  for (const [k, limit] of [['cpu', p.heatCpu], ['gpu', p.heatGpu]]) {
    const vals = h[k] || [], now = vals[vals.length - 1];
    const { st, peak } = walkHeat(was[k], h.t, vals, limit);
    next[k] = st;
    if (peak == null) continue;
    await tell(conn, k, peak, now == null || now >= limit ? T('Держится больше минуты. Проверь охлаждение или сбавь нагрузку.')
      : T('Было жарко больше минуты. Сейчас {0}°.', Math.round(now)));
  }
  await savePref(keyOf(conn), next);
}

// спросить могут сразу двое (перегрев и Steam) — окно Android одно
let asking = null;
export function askPermission() {
  asking ??= request().finally(() => { asking = null; });
  return asking;
}
async function request() {
  const cur = await Notifications.getPermissionsAsync();
  if (cur.granted) return true;
  const r = await Notifications.requestPermissionsAsync();
  return r.granted;
}

export function useAlertsPref() {
  const [on, setOn] = useState(null);
  useEffect(() => {
    loadPref('alerts', true).then((v) => {
      setOn(v);
      if (v) askPermission().catch(() => {});     // по умолчанию включены — разрешение спросим один раз
    });
  }, []);
  const set = async (v) => {
    if (v && !(await askPermission())) return false;
    setOn(v);
    savePref('alerts', v);
    return true;
  };
  return [on, set];
}

// следит за температурами; enabled — включены ли уведомления в настройках
export function useHeatAlerts(conn, enabled) {
  const since = useRef({ cpu: null, gpu: null });     // с какого момента выше порога
  const seen = useRef(0);                              // когда ПК отвечал в прошлый раз
  const sent = useRef({ cpu: false, gpu: false });    // уже предупредили — ждём, пока остынет
  const pc = conn?.pcPk;
  useEffect(() => {            // выбрали другой ПК — минуту считаем заново
    since.current = { cpu: null, gpu: null };
    sent.current = { cpu: false, gpu: false };
    seen.current = 0;
  }, [pc]);
  useEffect(() => {
    if (!conn || conn.needsKey || !enabled) return undefined;
    let alive = true, timer = null, running = false, fails = 0;
    const check = async () => {
      if (!alive || running) return;          // уже идёт проверка — вторую цепочку не запускаем
      // свёрнуты и не дома — ради температуры связь через интернет не держим; вернутся в приложение — проверим сразу
      if (far() && AppState.currentState !== 'active') return;
      running = true;
      try {
        const st = await api.recentStatus(conn);
        // пока нас не было, о перегреве могла сказать фоновая проверка
        const told = Date.now() - seen.current > 90e3 ? await noted(conn) : null;
        if (!alive) return;
        if (told) for (const k of ['cpu', 'gpu']) sent.current[k] ||= told(k);
        fails = 0;
        const now = Date.now(), p = getPrefs(), limits = { cpu: p.heatCpu, gpu: p.heatGpu };
        // был перерыв (ПК спал, приложение свёрнуто) — что было в это время, не знаем, минуту считаем заново
        if (now - seen.current > 90e3) since.current = { cpu: null, gpu: null };
        seen.current = now;
        for (const k of ['cpu', 'gpu']) {
          const t = st?.[k]?.temp;
          if (t == null) continue;
          if (t >= limits[k]) {
            since.current[k] ??= now;
            if (!sent.current[k] && now - since.current[k] >= HOLD_MS) {
              sent.current[k] = true;
              await tell(conn, k, t, T('Держится больше минуты. Проверь охлаждение или сбавь нагрузку.'), st?.calm);
              await note(conn, k, true);
            }
          } else {
            since.current[k] = null;
            if (t < limits[k] - 5 && sent.current[k]) { sent.current[k] = false; await note(conn, k, false); }   // остыл — в следующий раз снова предупредим
          }
        }
      } catch { fails++; /* ПК не ответил — проверим позже */ }
      running = false;
      clearTimeout(timer);
      // свёрнуты (живы, пока Steam качает) — хватит раза в минуту
      if (alive) timer = setTimeout(check, slower(AppState.currentState === 'active' ? EVERY_MS : 60e3, fails));
    };
    check();
    const sub = AppState.addEventListener('change', (s) => {
      if (s === 'active' && alive) { clearTimeout(timer); check(); }
    });
    return () => { alive = false; clearTimeout(timer); sub.remove(); };
  }, [conn, enabled]);
}
