// Пока Nyx закрыт: раз в 15 минут (чаще Android не даёт, а бывает и реже) один раз спрашиваем ПК, докачал ли Steam и не было ли
// перегрева. Сеть будим один раз на всё.
import { isRunningInExpoGo } from 'expo';
import * as Notifications from 'expo-notifications';
import { useEffect } from 'react';
import { heatAction, heatInBack } from './alerts';
import { loadConnection } from './pcs';
import { getPrefs, usePrefs } from './prefs';
import { moving } from './jobs';
import { find, rested } from './remote';
import { steamInBack } from './steamDone';
import { loadPref, savePref } from './storage';

const TASK = 'nyx-steam-done';       // имя старое: под ним задача уже записана в телефонах
const PRESS = 'nyx-heat-press';       // кнопка под уведомлением, пока Nyx не на экране
const REST_MS = 55 * 60e3;       // чуть меньше часа: Android будит не минута в минуту
// в Expo Go фоновых задач нет, и сама загрузка этих модулей там может упасть — работает только проверка в открытом приложении
const BackgroundTask = isRunningInExpoGo() ? null : require('expo-background-task');
const TaskManager = isRunningInExpoGo() ? null : require('expo-task-manager');
let turn = Promise.resolve();

TaskManager?.defineTask(TASK, async () => {
  try {
    const conn = await loadConnection();
    const steam = getPrefs().steamDone, heat = await loadPref('alerts', true);
    // показать уведомление нельзя — и сеть не будим
    if (conn && !conn.needsKey && (steam || heat) && (await Notifications.getPermissionsAsync()).granted) {
      // ПК выключен — искать его каждые 15 минут незачем: после двух неудач подряд пробуем раз в час
      const miss = await loadPref('steam_miss', { n: 0, at: 0 });
      const gone = Date.now() - miss.at;
      if (miss.n >= 2 && gone >= 0 && gone < REST_MS) return BackgroundTask.BackgroundTaskResult.Success;
      try {
        await find(conn, true);          // приложение могли разбудить с нуля: где ПК, ещё неизвестно
        const done = await Promise.allSettled([steam && steamInBack(conn), heat && heatInBack(conn)]);
        // одно могли запретить на ПК — это не «ПК пропал»
        const lost = done.find((r) => r.status === 'rejected' && r.reason?.kind === 'offline');
        if (lost) throw lost.reason;
        if (miss.n) await savePref('steam_miss', { n: 0, at: 0 });
      } catch {
        await savePref('steam_miss', { n: miss.n + 1, at: Date.now() });
      } finally { if (!moving()) await rested(); }
    }
  } catch { /* ПК выключен или телефон не дома — в другой раз */ }
  return BackgroundTask.BackgroundTaskResult.Success;
});

TaskManager?.defineTask(PRESS, ({ data }) => heatAction(data).catch(() => {}));

/** alertsOn: null — настройка ещё читается, conn: undefined — подключение ещё читается; задачу пока не трогаем. */
export function useBackground(conn, alertsOn) {
  const { steamDone } = usePrefs();
  const ready = conn !== undefined && alertsOn != null;
  const on = !!conn && !conn.needsKey && (steamDone || !!alertsOn);
  useEffect(() => {
    if (TaskManager) Notifications.registerTaskAsync(PRESS).catch(() => {});
    const sub = Notifications.addNotificationResponseReceivedListener((r) => { heatAction(r).catch(() => {}); });
    return () => sub.remove();
  }, []);
  useEffect(() => {
    if (!ready || !TaskManager) return;
    // по очереди: быстро выключили и включили — последнее слово за последним
    turn = turn.then(async () => {
      const has = await TaskManager.isTaskRegisteredAsync(TASK);
      if (on && !has) await BackgroundTask.registerTaskAsync(TASK, { minimumInterval: 15 });
      if (!on && has) await BackgroundTask.unregisterTaskAsync(TASK);
    }).catch(() => {});
  }, [on, ready]);
}
