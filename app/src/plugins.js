// Плагины ПК (личные разделы, которые живут только на конкретном ПК — например, у кого-то «Виталик»).
// Приложение про них ничего не знает: ПК присылает список и «что нарисовать», мы рисуем.
// Тут же — уведомления от плагинов («очередь закончилась»), пока приложение живо.
import { useEffect, useRef, useState } from 'react';
import { AppState, Platform } from 'react-native';
import * as Notifications from 'expo-notifications';
import { api } from './api';
import { far } from './remote';
import { loadPref, savePref } from './storage';
import { T } from './lang';

const EVERY_MS = 20e3, HIDDEN_MS = 60e3;     // открыт раздел «Ещё» — чаще; на других экранах нужны только уведомления

let channelReady = null;
function channel() {
  if (Platform.OS !== 'android') return Promise.resolve();
  channelReady ??= Notifications.setNotificationChannelAsync('plugins', {
    name: T('Плагины ПК'), importance: Notifications.AndroidImportance.HIGH,
  }).catch(() => {});
  return channelReady;
}

export function usePlugins(conn, notifyOn, visible) {
  const [list, setList] = useState([]);
  const seen = useRef(null);                    // ключи уведомлений, которые уже показали
  const pc = conn?.pcPk;
  useEffect(() => { setList([]); }, [pc]);        // у другого ПК плагины свои
  useEffect(() => {
    if (!conn || conn.needsKey) { setList([]); return undefined; }
    let alive = true, timer = null, running = false;
    const check = async () => {
      if (!alive || running) return;
      // свёрнуты и не дома — связь через интернет ради плагинов не держим; вернутся в приложение — спросим сразу
      if (far() && AppState.currentState !== 'active') return;
      running = true;
      try {
        const r = await api.pluginsList(conn);
        if (!alive) return;
        const plugins = Array.isArray(r?.plugins) ? r.plugins : [];
        setList((old) => (JSON.stringify(old) === JSON.stringify(plugins) ? old : plugins));
        seen.current ??= new Set(await loadPref('pluginNotified', []));
        for (const p of plugins) {
          const n = p.notify;
          if (!n?.key || seen.current.has(n.key)) continue;
          seen.current.add(n.key);
          savePref('pluginNotified', [...seen.current].slice(-50));
          if (!notifyOn) continue;
          await channel();
          await Notifications.scheduleNotificationAsync({
            content: { title: String(n.title || p.title), body: String(n.body || '') },
            trigger: Platform.OS === 'android' ? { channelId: 'plugins' } : null,
          }).catch(() => {});
        }
      } catch { /* у старого Nyx на ПК плагинов нет — просто пусто */ }
      running = false;
      clearTimeout(timer);
      if (alive) timer = setTimeout(check, visible && AppState.currentState === 'active' ? EVERY_MS : HIDDEN_MS);
    };
    check();
    const sub = AppState.addEventListener('change', (s) => { if (s === 'active' && alive) { clearTimeout(timer); check(); } });
    return () => { alive = false; clearTimeout(timer); sub.remove(); };
  }, [conn, notifyOn, visible]);
  return list;
}
