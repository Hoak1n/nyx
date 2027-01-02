// Жарко дольше минуты? Идёт по замерам истории ПК и помнит, на чём остановилась. Отдельно от alerts.js: чистый счёт без Android.
const HOLD_S = 60, GAP_S = 90;
const FIRST_S = 15 * 60;       // в первый раз смотрим только последние четверть часа

/** st — { at, since, sent } с прошлого раза или null; t — секунды по часам ПК. → { st, peak }: peak — о каком градусе сказать, null — не о чем. */
export function walkHeat(st, t, vals, limit) {
  let { at = null, since = null, sent = false } = st || {};
  let peak = null, told = false;
  const from = at ?? (t[t.length - 1] ?? 0) - FIRST_S;
  for (let i = 0; i < t.length; i++) {
    if (t[i] <= from) continue;
    if (at != null && t[i] - at > GAP_S) since = null;         // ПК спал — что было, не знаем
    at = t[i];
    const v = vals[i];
    if (v == null) continue;
    if (v >= limit) {
      since ??= at;
      if (!sent && at - since >= HOLD_S) { sent = true; told = true; }
      if (told) peak = Math.max(peak ?? 0, v);
    } else {
      since = null;
      if (v < limit - 5) sent = false;         // остыл — в следующий раз снова предупредим
    }
  }
  return { st: { at, since, sent }, peak };
}
