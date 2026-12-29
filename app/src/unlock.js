// Пароль Windows для разблокировки ПК. Лежит в хранилище Android под ключом, который телефон отдаёт только по отпечатку:
// ни само приложение, ни другой человек с этим телефоном прочесть его без пальца не могут. Добавили новый отпечаток —
// Android ключ уничтожает, и пароль надо сохранить заново.
import * as SecureStore from 'expo-secure-store';
import { api } from './api';
import { T } from './lang';
import { getPrefs, setPref } from './prefs';

const KEY = 'nyx_unlock';
const opts = (text) => ({ requireAuthentication: true, keychainService: 'nyx-unlock', authenticationPrompt: text });

export const canKeep = () => { try { return SecureStore.canUseBiometricAuthentication(); } catch { return false; } };
export const hasPassword = (conn) => !!conn?.pcPk && getPrefs().unlockPc === conn.pcPk;
// ПК заперт, разрешает открыть себя, и пароль на телефоне есть
export const canUnlock = (conn, status) => !!status?.locked && !status.denied?.includes('unlock') && hasPassword(conn);

// сначала ПК проверяет пароль, потом сохраняем: неверный не должен тратить попытки на экране входа
export async function savePassword(conn, pw) {
  await api.unlockCheck(conn, pw);
  try {
    await SecureStore.setItemAsync(KEY, JSON.stringify({ pc: conn.pcPk, pw }), opts(T('Сохранить пароль Windows')));
  } catch {
    throw new Error(T('Не получилось сохранить пароль на телефоне'));
  }
  await setPref({ unlockPc: conn.pcPk });
}

export async function forgetPassword() {
  await SecureStore.deleteItemAsync(KEY, { keychainService: 'nyx-unlock' }).catch(() => {});
  if (getPrefs().unlockPc) await setPref({ unlockPc: '' });
}

// null — палец не приложили; onSend — отпечаток принят, дальше дело за ПК
export async function unlockPc(conn, onSend) {
  let raw;
  try { raw = await SecureStore.getItemAsync(KEY, opts(T('Открыть ПК'))); } catch (e) {
    // тексты — из AuthenticationPrompt.kt; 5 — окно закрыла сама система
    if (/cancel|Timeout|code: 5\)/i.test(e?.message)) return null;
    throw new Error(T('Не получилось прочитать отпечаток. Разблокируй телефон кодом и попробуй ещё раз'));
  }
  let v = null;
  try { v = JSON.parse(raw); } catch { /* испорчено — как будто нет */ }
  // пароль отдаём только тому ПК, для которого его сохраняли
  if (!v || v.pc !== conn.pcPk || typeof v.pw !== 'string') {
    await forgetPassword();
    throw new Error(T('Отпечатки на телефоне поменялись. Сохрани пароль Windows заново: Ещё → Настройки'));
  }
  onSend();
  try { return await api.unlock(conn, v.pw); } catch (e) {
    if (e.status !== 422 && e.status !== 423) throw e;
    // пароль Windows сменили: старый больше не шлём, иначе он истратит все попытки
    await forgetPassword();
    if (e.status === 423) throw e;           // ПК ещё и выключил разблокировку — сам об этом скажет
    throw new Error(T('Windows не приняла пароль. Сохрани его заново: Ещё → Настройки → Разблокировка ПК'));
  }
}
