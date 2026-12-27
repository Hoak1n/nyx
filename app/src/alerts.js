// Уведомление «ПК перегревается»: процессор или видеокарта выше порога из настроек дольше минуты.
// Проверяем раз в 15 с, пока приложение открыто (у свёрнутого Android останавливает таймеры;
// настоящую фоновую проверку сделаем в собранном apk). Выключается в «Ещё» → «Настройки».
import { useEffect, useRef, useState } from 'react';
import { AppState, Platform } from 'react-native';
import * as Notifications from 'expo-notifications';
import { api } from './api';
import { slower } from './usePoll';
import { loadPref, savePref } from './storage';
import { getPrefs } from './prefs';
import { far } from './remote';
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
              await channel();
              await Notifications.scheduleNotificationAsync({
                content: {
                  title: k === 'cpu' ? T('Процессор {0}° 🔥', Math.round(t)) : T('Видеокарта {0}° 🔥', Math.round(t)),
                  body: T('Держится больше минуты. Проверь охлаждение или сбавь нагрузку.'),
                },
                trigger: Platform.OS === 'android' ? { channelId: 'heat' } : null,
              });
            }
          } else {
            since.current[k] = null;
            if (t < limits[k] - 5) sent.current[k] = false;   // остыл — в следующий раз снова предупредим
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
