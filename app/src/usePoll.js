// Повторяющийся запрос к ПК. Следующий — только после ответа на предыдущий (запросы не копятся),
// а пока ПК не отвечает — всё реже (до 30 с), чтобы не жечь батарею зря. Вернулись в приложение — сразу свежие данные.
import { useCallback, useEffect, useRef } from 'react';
import { useRoute } from './remote';
import useAppActive from './useAppActive';

const MAX_MS = 30e3;
export const slower = (every, fails) => Math.max(every, Math.min(MAX_MS, every * 2 ** Math.min(fails, 4)));

// fn(alive) → false, если ПК не ответил; every = 0 — спросить один раз (не ответил — повторяем, пока не получится). fn — через useCallback.
// Возвращает reset(): данные только что обновили вручную — снова опрашиваем в обычном темпе.
export default function usePoll(fn, every, enabled = true) {
  const active = useAppActive();
  const on = enabled && active;
  const again = useRef(null);
  const { away, n } = useRoute();        // нашлась другая дорога до ПК — спрашиваем сразу
  useEffect(() => {
    if (!on) return undefined;
    let alive = true, timer = null, fails = 0;
    const tick = async () => {
      let ok = false;
      try { ok = (await fn(() => alive)) !== false; } catch { /* не ответил */ }
      fails = ok ? 0 : fails + 1;
      clearTimeout(timer);
      if (alive && (every || !ok)) timer = setTimeout(tick, slower(every || 1500, fails));
    };
    again.current = () => { fails = 0; clearTimeout(timer); if (every) timer = setTimeout(tick, every); };
    tick();
    return () => { alive = false; again.current = null; clearTimeout(timer); };
  }, [fn, every, on, away, n]);
  return useCallback(() => again.current?.(), []);
}

// тот же ответ, что и был, — оставляем старый объект: экран не перерисовывается
export const keep = (next) => (old) => (JSON.stringify(old) === JSON.stringify(next) ? old : next);
