// «Steam докачал игру». Когда закончил, Steam записывает сам, поэтому ПК ничего не отслеживает: телефон спрашивает
// «что нового с прошлого раза» — раз в минуту, пока Nyx открыт. Застали загрузку — за ней следит steamWatch.js, даже когда
// Nyx свёрнут; а если она началась без нас, Android будит нас сам, не чаще раза в 15 минут.
import { isRunningInExpoGo } from 'expo';
import * as Notifications from 'expo-notifications';
import { useCallback, useEffect } from 'react';
import { Platform } from 'react-native';
import { askPermission } from './alerts';
import { api } from './api';
import { T } from './lang';
import { getPrefs, usePrefs } from './prefs';
import { moving } from './jobs';
import { find, rested } from './remote';
import { registerSteamWatch, watchSteam } from './steamWatch';
import { loadConnection, loadPref, savePref } from './storage';
import usePoll from './usePoll';

const TASK = 'nyx-steam-done';
const REST_MS = 55 * 60e3;       // чуть меньше часа: Android будит не минута в минуту
// в Expo Go фоновых задач нет, и сама загрузка этих модулей там может упасть — работает только проверка в открытом приложении
const BackgroundTask = isRunningInExpoGo() ? null : require('expo-background-task');
const TaskManager = isRunningInExpoGo() ? null : require('expo-task-manager');
let busy = false;
let turn = Promise.resolve();

async function check(conn) {
  if (busy) return null;
  busy = true;
  try {
    const key = `steam_${String(conn.pcId || 'pc').replace(/[^\w.-]/g, '')}`;
    const since = await loadPref(key, null);
    const r = await api.gamesDone(conn, since);
    if (since == null) { await savePref(key, r.now); return r; }       // первый раз: старое не вспоминаем
    if (!r.done.length || !(await Notifications.getPermissionsAsync()).granted) return r;   // показать нельзя — не считаем показанным
    const names = r.done.slice(0, 3).map((g) => g.name).join(', ');
    if (Platform.OS === 'android') {
      await Notifications.setNotificationChannelAsync('steam', { name: T('Steam докачал игру'), importance: Notifications.AndroidImportance.DEFAULT });
    }
    await Notifications.scheduleNotificationAsync({
      content: { title: T('Steam всё докачал 🎮'), body: r.done.length > 3 ? T('{0} и ещё {1}', names, r.done.length - 3) : names },
      trigger: Platform.OS === 'android' ? { channelId: 'steam' } : null,
    });
    // запоминаем время самой игры, а не «сейчас»: докачанное в эту секунду не потеряется
    await savePref(key, Math.max(...r.done.map((g) => g.at)));
    return r;
  } finally {
    busy = false;
  }
}

registerSteamWatch(check);

TaskManager?.defineTask(TASK, async () => {
  try {
    const conn = await loadConnection();
    if (conn && !conn.needsKey && getPrefs().steamDone) {
      // ПК выключен — искать его каждые 15 минут незачем: после двух неудач подряд пробуем раз в час
      const miss = await loadPref('steam_miss', { n: 0, at: 0 });
      const gone = Date.now() - miss.at;
      if (miss.n >= 2 && gone >= 0 && gone < REST_MS) return BackgroundTask.BackgroundTaskResult.Success;
      try {
        await find(conn, true);          // приложение могли разбудить с нуля: где ПК, ещё неизвестно
        await check(conn);
        if (miss.n) await savePref('steam_miss', { n: 0, at: 0 });
      } catch {
        await savePref('steam_miss', { n: miss.n + 1, at: Date.now() });
      } finally { if (!moving()) await rested(); }
    }
  } catch { /* ПК выключен или телефон не дома — в другой раз */ }
  return BackgroundTask.BackgroundTaskResult.Success;
});

export function useSteamDone(conn) {
  const { steamDone } = usePrefs();
  const on = !!conn && !conn.needsKey && steamDone;
  const ready = conn !== undefined;          // подключение ещё читается из памяти — задачу не трогаем
  useEffect(() => {
    if (!ready) return;
    if (on) askPermission().catch(() => {});
    if (!TaskManager) return;
    // по очереди: быстро выключили и включили — последнее слово за последним
    turn = turn.then(async () => {
      const has = await TaskManager.isTaskRegisteredAsync(TASK);
      if (on && !has) await BackgroundTask.registerTaskAsync(TASK, { minimumInterval: 15 });
      if (!on && has) await BackgroundTask.unregisterTaskAsync(TASK);
    }).catch(() => {});
  }, [on, ready]);
  usePoll(useCallback(async () => { await watchSteam(await check(conn)); return true; }, [conn]), 60e3, on);
}
