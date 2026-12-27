// Ход загрузки Steam в уведомлении. Служба Android (modules/nyx-watch) держит приложение живым, пока ПК качает, —
// поэтому «докачал» приходит сразу, даже если Nyx свёрнут. Нет загрузки — нет и службы. В Expo Go её нет вовсе.
import { requireOptionalNativeModule } from 'expo';
import * as Notifications from 'expo-notifications';
import { AppRegistry, AppState } from 'react-native';
import { T } from './lang';
import { getPrefs } from './prefs';
import { moving } from './jobs';
import { far, rested } from './remote';
import { loadConnection } from './storage';

const Watch = requireOptionalNativeModule('NyxWatch');
const EVERY_MS = 15e3, HIDDEN_MS = 45e3;     // свёрнуты — реже: загрузка бывает на часы, а каждый запрос будит Wi-Fi
const FAR_MS = 180e3;       // не дома: каждый запрос заново открывает дорогу через интернет
const LOST_MS = 15 * 60e3;   // столько ПК молчит — ПК выключили или телефон ушёл из дома
const STUCK_MS = 3600e3;     // час без единого процента: загрузка зависла, батарею на неё не тратим
const IDLE = 2;             // Steam между файлами ненадолго замирает: верим только второму «не качаю» подряд

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function face(loading) {
  const [g] = loading, more = loading.length - 1;
  if (!g) return [T('Steam качает игру'), '', -1];
  return [T('Steam качает игру'), more > 0 ? T('{0}: {1}% и ещё {2}', g.name, g.pct, more) : `${g.name}: ${g.pct}%`, g.pct];
}

// r — ответ games/done. Зовут, когда приложение открыто
export async function watchSteam(r) {
  if (!Watch || !r?.busy || !r.loading?.length || Watch.running()) return;
  // уведомления запрещены — показывать нечего, и службу не держим
  if (!(await Notifications.getPermissionsAsync()).granted) return;
  if (Watch.running() || AppState.currentState !== 'active') return;
  const [title, text] = face(r.loading);
  Watch.start(title, text);
}

// check — та же проверка, что и в открытом приложении: сама показывает «докачал» и помнит, о чём уже сказала
export function registerSteamWatch(check) {
  if (!Watch) return;
  AppRegistry.registerHeadlessTask('NyxSteam', () => async () => {
    let heard = Date.now(), idle = 0, last = '', moved = Date.now();
    while (Watch.running() && Date.now() - moved < STUCK_MS && Date.now() - heard < LOST_MS && idle < IDLE && getPrefs().steamDone) {
      try {
        const conn = await loadConnection();
        if (!conn || conn.needsKey) break;
        const r = await check(conn);
        heard = Date.now();
        if (r) {                      // пусто — в эту секунду уже спрашивает открытое приложение
          idle = r.busy ? 0 : idle + 1;
          const now = JSON.stringify(r.loading || []);
          if (now !== last) { last = now; moved = Date.now(); }
          if (r.busy) Watch.update(...face(r.loading || []));
        }
      } catch (e) {
        if (e.kind === 'auth') break;
      }
      const away = far();
      if (away && !moving()) await rested();
      await sleep(AppState.currentState === 'active' ? EVERY_MS : away ? FAR_MS : HIDDEN_MS);
    }
  });
}
