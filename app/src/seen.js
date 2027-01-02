// Когда ПК отвечал в последний раз. Отдельно от подключений: меняется всё время, а экраны из-за этого перерисовывать незачем.
import { LOCALE, T } from './lang';
import { idOf } from './pcs';
import { loadPref, savePref } from './storage';

const SAVE_MS = 60e3;
let at = {}, saved = 0;
const reading = loadPref('seen', {}).then((v) => { if (v && typeof v === 'object') at = { ...v, ...at }; });

export function sawPc(conn) {
  at[idOf(conn)] = Date.now();
  if (Math.abs(Date.now() - saved) < SAVE_MS) return;
  saved = Date.now();
  reading.then(() => savePref('seen', at));
}

export function forgetSeen(conn) {
  delete at[idOf(conn)];
  reading.then(() => { delete at[idOf(conn)]; savePref('seen', at); });
}

/** «Был в сети вчера в 21:40»; пусто — не знаем. */
export function seenText(conn) {
  const t = at[idOf(conn)];
  if (!Number.isFinite(t)) return '';
  const d = new Date(t), day = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((day(new Date()) - day(d)) / 86400e3);
  const time = d.toLocaleTimeString(LOCALE, { hour: '2-digit', minute: '2-digit' });
  if (days <= 0) return T('Был в сети в {0}', time);
  if (days === 1) return T('Был в сети вчера в {0}', time);
  return T('Был в сети {0}', d.toLocaleDateString(LOCALE, { day: 'numeric', month: 'long' }));
}
