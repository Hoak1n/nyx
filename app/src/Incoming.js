// Ждёт «Поделиться» из других приложений. Живёт внутри замка: пока вход закрыт, присланное просто ждёт.
import { useEffect, useRef } from 'react';
import { AppState } from 'react-native';
import { useDialog } from './dialog';
import { moving } from './jobs';
import { useLeaveFiles } from './PcSheet';
import { T } from './lang';
import { idOf, nameOf } from './pcs';
import { takeShared } from './share';

/** onOpen(id, got) — открыть «Файлы» этого ПК и предложить отправить. */
export default function Incoming({ list, active, onOpen }) {
  const ask = useDialog();
  const leaveFiles = useLeaveFiles();
  const now = useRef(null);
  useEffect(() => { now.current = { list, active, onOpen, ask, leaveFiles }; });
  useEffect(() => {
    let busy = false, again = false;
    const take = async () => {
      const got = await takeShared();
      if (!got) return;
      if (got.more) again = true;
      const ready = now.current.list.filter((c) => !c.needsKey);
      let id = now.current.active;
      if (ready.some((c) => idOf(c) === got.to)) {         // ПК выбрали уже в окне «Поделиться»
        if (got.to !== id && !await now.current.leaveFiles()) return;
        id = got.to;
      // файлы ещё едут к выбранному ПК — другой не предлагаем, передача бы оборвалась
      } else if (ready.length > 1 && !moving()) {
        id = await now.current.ask({
          title: T('На какой ПК отправить?'),
          buttons: [...ready.map((c) => ({ key: idOf(c), text: nameOf(c), primary: idOf(c) === id })), { key: 'no', text: T('Не надо') }],
        });
        if (!id || id === 'no') return;
      }
      now.current.onOpen(id, got);
    };
    const look = async () => {
      if (busy) { again = true; return; }          // прислали ещё, пока висит вопрос, — возьмём сразу после него
      busy = true;
      try { do { again = false; await take(); } while (again); } finally { busy = false; }
    };
    look();
    const sub = AppState.addEventListener('change', (s) => { if (s === 'active') look(); });
    return () => sub.remove();
  }, []);
  return null;
}
