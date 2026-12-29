// Виджет главного экрана и кнопка «Заблокировать ПК» в шторке (modules/nyx-widget). Они работают без приложения,
// поэтому всё нужное для связи даём им заранее. В Expo Go модуля нет.
import { requireOptionalNativeModule } from 'expo';
import { useEffect } from 'react';
import { b64, sharedKey } from './crypto';
import { T } from './lang';
import { usePrefs } from './prefs';
import { baseUrl, secretOf } from './remote';

const Native = requireOptionalNativeModule('NyxWidget');
export const hasWidget = !!Native;

const texts = () => ({
  lock: T('Блок ПК'), lockShort: T('Заблокировать'), locking: T('Блокирую…'), locked: T('ПК заблокирован'), again: T('Нажми ещё раз'), asking: T('Спрашиваю ПК…'), fresh: T('Обновлено'), at: T('в {0}', '{0}'), short: T('обн. {0}', '{0}'), hint: T('Нажми на температуру, и она обновится'),
  silent: T('ПК не отвечает'), failed: T('Не получилось'), denied: T('Запрещено на ПК'), unpaired: T('Подключись к ПК заново'),
});

/** Живёт в App: виджет всегда знает, к какому ПК идти. conn: undefined — ещё читаем, null — не подключены. */
export function useWidget(conn) {
  const { askLock: ask, widgetCat } = usePrefs();
  useEffect(() => { Native?.skin(widgetCat).catch(() => {}); }, [widgetCat]);
  useEffect(() => {
    if (!Native || conn === undefined) return;
    if (!conn || conn.needsKey) { Native.forget().catch(() => {}); return; }
    Native.connect(JSON.stringify({
      base: baseUrl(conn.host, conn.port), dev: conn.deviceId, pk: conn.pcPk, name: conn.pcName || 'Nyx', ask,
      key: b64(sharedKey(conn.pcPk, conn.sk)), remote: conn.remoteId || '', secret: conn.remoteId ? b64(secretOf(conn)) : '', texts: texts(),
    })).catch(() => {});
  }, [conn, ask]);
}

/** Свежая сводка ПК — заодно и на виджет. */
export function feedWidget(conn, st) {
  Native?.feed(st?.cpu?.temp ?? null, st?.gpu?.temp ?? null, conn.pcName || 'Nyx').catch(() => {});
}

export const addLockTile = () => { try { return Native.addTile(); } catch { return false; } };
