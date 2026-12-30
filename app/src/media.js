// Музыка и громкость ПК — одни на главную: их показывают и плитка, и быстрые кнопки «Пауза» и «Без звука».
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { api } from './api';
import usePoll, { keep } from './usePoll';

export default function useMedia(conn, every, on) {
  const [m, setM] = useState(null);
  const [error, setError] = useState('');
  const seq = useRef({ n: 0, wait: 0 });    // нажали несколько раз — верим ответу на последнее, а опросу — когда всё дошло
  const later = useRef(null);
  const load = useCallback(async (alive = () => true) => {
    const n = seq.current.n;
    try {
      const r = await api.media(conn);
      if (alive() && n === seq.current.n && !seq.current.wait) { setM(keep(r)); setError(''); }
      return true;
    } catch (e) {
      if (alive()) setError(e.message);
      return false;
    }
  }, [conn]);
  usePoll(load, every, on);
  useEffect(() => () => clearTimeout(later.current), []);

  // own — показывали громкость плеера, а не всего ПК. Ответ ПК — новое состояние; не вышло — ошибка летит тому, кто нажал
  const send = useCallback(async (what, v, own) => {
    const q = seq.current, n = ++q.n;
    q.wait += 1;
    try {
      const r = await api.mediaCmd(conn, what, v, own);
      if (n === q.n) { setM(r); setError(''); }
      return r;
    } finally {
      q.wait -= 1;
      clearTimeout(later.current);
      later.current = setTimeout(load, 900);      // плееру нужно время, чтобы сменить трек
    }
  }, [conn, load]);
  return useMemo(() => ({ m, error, send }), [m, error, send]);
}
