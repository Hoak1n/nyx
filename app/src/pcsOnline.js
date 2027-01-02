// Кто из ПК сейчас отвечает — для списка ПК и плитки «Мои ПК».
import { useEffect, useRef, useState } from 'react';
import { api } from './api';
import { findPcs } from './discovery';
import { askKey, idOf, patchPc } from './pcs';
import { baseUrl, hears } from './remote';
import { sawPc } from './seen';
import useAppActive from './useAppActive';

let last = { who: '', at: 0 };          // когда в последний раз обходили сеть

// rest — столько не обходить сеть снова, даже если экран открыли заново (плитка появляется на каждом возврате на главную)
// { номер ПК: { cpu, gpu } — температуры | false }, нет ответа в списке — ещё спрашиваем
export function useOnline(list, active, every = 10e3, rest = 0) {
  const [on, setOn] = useState({});
  const now = useRef({ list, active });
  useEffect(() => { now.current = { list, active }; }, [list, active]);
  const who = list.map(idOf).join();
  const awake = useAppActive();
  const searched = useRef('');         // для каких ПК сеть уже обходили: роутер мог дать ПК новый адрес, но всю сеть обходим один раз
  useEffect(() => {
    if (!awake) return undefined;
    let alive = true, timer = null;
    const set = (c, v) => { if (alive) setOn((o) => ({ ...o, [idOf(c)]: v })); };
    const deg = (p) => (Number.isFinite(p?.temp) ? Math.round(p.temp) : null);
    const live = (st) => ({ cpu: deg(st?.cpu), gpu: deg(st?.gpu) });
    // чужой ли это ответ, hears уже проверил: верим и сводке, и отказу
    const visit = async (c, host) => {
      const a = await hears(c, baseUrl(host, c.port), 2500);
      if (!a) return false;
      if (a.s === 401) { if (alive) askKey(c.deviceId); return false; }
      sawPc(c);
      return live(a.r);
    };
    const look = async () => {
      const lost = [], skip = searched.current === who || (last.who === who && Date.now() - last.at < rest);
      await Promise.all(now.current.list.map(async (c) => {
        // к выбранному знаем и дорогу через интернет, остальных ищем только в этой сети
        const mine = idOf(c) === now.current.active;
        const ok = !c.needsKey && (mine ? await api.recentStatus(c).then(live, () => false) : await visit(c, c.host));
        if (!ok && !skip && !c.needsKey && !mine) lost.push(c); else set(c, ok);
      }));
      if (lost.length && alive) {
        const found = await findPcs(lost, () => !alive);
        if (alive) { searched.current = who; last = { who, at: Date.now() }; }
        for (const c of lost) {
          const host = found.get(c.pcPk);
          if (alive && host && host !== c.host) patchPc(c.deviceId, { host });
          set(c, host ? await visit(c, host) : false);
        }
      }
      if (alive) timer = setTimeout(look, every);
    };
    look();
    return () => { alive = false; clearTimeout(timer); };
  }, [who, awake, every, rest]);
  return on;
}
