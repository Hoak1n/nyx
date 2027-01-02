// «Steam докачал игру». Когда закончил, Steam записывает сам, поэтому ПК ничего не отслеживает: телефон спрашивает
// «что нового с прошлого раза» — раз в минуту, пока Nyx открыт. Застали загрузку — за ней следит steamWatch.js, даже когда
// Nyx свёрнут; а если она началась без нас, проверит background.js.
import * as Notifications from 'expo-notifications';
import { useCallback, useEffect } from 'react';
import { Platform } from 'react-native';
import { askPermission } from './alerts';
import { api } from './api';
import { T } from './lang';
import { usePrefs } from './prefs';
import { registerSteamWatch, watchSteam } from './steamWatch';
import { loadPref, savePref } from './storage';
import usePoll from './usePoll';

let busy = false;

const keyOf = (conn) => `steam_${String(conn.pcId || 'pc').replace(/[^\w.-]/g, '')}`;
/** Вернулись к этому ПК: о том, что он докачал без нас, не вспоминаем. */
export async function steamAnew(conn) {
  await savePref(keyOf(conn), null);
  await savePref('steam_miss', { n: 0, at: 0 });
}

async function check(conn) {
  if (busy) return null;
  busy = true;
  try {
    const key = keyOf(conn);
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

/** Из фоновой задачи (background.js). */
export const steamInBack = (conn) => check(conn);

export function useSteamDone(conn) {
  const { steamDone } = usePrefs();
  const on = !!conn && !conn.needsKey && steamDone;
  useEffect(() => { if (on) askPermission().catch(() => {}); }, [on]);
  usePoll(useCallback(async () => { await watchSteam(await check(conn)); return true; }, [conn]), 60e3, on);
}
