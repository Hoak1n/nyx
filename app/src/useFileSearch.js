// Поиск файла на ПК по имени. ПК ищет, только пока мы забираем находки: свернули приложение или стёрли текст — поиск стоит.
import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from './api';
import useAppActive from './useAppActive';
import { T } from './lang';

const TYPING = 450;     // ждём паузу в наборе, чтобы не искать на каждую букву
const EVERY = 350;

// { items, busy, more, error }; items = null — поиска нет (в поле меньше двух букв)
const NONE = { items: null, busy: false, more: false, error: '' };

export default function useFileSearch(conn, text) {
  const q = text.trim();
  const on = q.replace(/\s/g, '').length >= 2;
  const active = useAppActive();
  const [res, setRes] = useState(NONE);
  const finished = useRef('');                    // этот запрос уже досмотрен до конца — вернулись в приложение, заново не ищем
  const shown = useRef('');                       // чьи находки сейчас на экране
  const [again, setAgain] = useState(0);
  useEffect(() => {
    if (!on) { finished.current = shown.current = ''; setRes(NONE); return undefined; }
    if (!active || finished.current === q) return undefined;
    let dead = false, timer = null, started = false;
    const sleep = (ms) => new Promise((r) => { timer = setTimeout(r, ms); });
    (async () => {
      await sleep(TYPING);
      if (dead) return;
      finished.current = '';
      // тот же запрос ещё раз (вернулись в приложение, ПК перезапустился): список не трогаем, пока не готов новый, —
      // иначе исчезли бы строки, в которых идёт скачивание
      let hold = shown.current === q;
      shown.current = q;
      setRes((r) => (hold ? { ...r, busy: true, error: '' } : { items: [], busy: true, more: false, error: '' }));
      let all = [], fails = 0, id = null;
      while (!dead) {
        try {
          if (!id) { started = true; id = (await api.fileSearch(conn, q)).id; all = []; if (dead) return; }
          const r = await api.fileFound(conn, id, all.length);
          if (dead) return;
          fails = 0;
          if (r.gone) { id = null; hold = true; } // ПК перезапустился или решил, что мы ушли, — ищем заново
          else {
            if (r.items.length || r.done) {
              all = [...all, ...r.items];
              if (r.done) finished.current = q;
              if (!hold || r.done) setRes({ items: all, busy: !r.done, more: r.more, error: '' });
            }
            if (r.done) return;
          }
        } catch (e) {
          if (dead) return;
          if (++fails >= 4 || e.status) { setRes((r) => ({ ...r, busy: false, more: false, error: e.message || T('ПК не ответил') })); return; }
        }
        await sleep(EVERY * 2 ** fails);
      }
    })();
    return () => {
      dead = true; clearTimeout(timer);
      if (started && finished.current !== q) api.fileSearch(conn, '').catch(() => {});   // не ждём 6 секунд, пока ПК поймёт сам
    };
  }, [conn, q, on, active, again]);
  const retry = useCallback(() => { finished.current = ''; setAgain((n) => n + 1); }, []);
  return { ...res, on, retry };
}
