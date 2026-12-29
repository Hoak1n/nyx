// Вход по отпечатку: чужой с этим телефоном не должен управлять ПК. Спрашиваем при запуске и если
// приложения не было на экране больше минуты. Проверяет сам Android (отпечаток, лицо или код телефона).
import { requireOptionalNativeModule } from 'expo';
import * as LocalAuthentication from 'expo-local-authentication';
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { AppState, BackHandler, Modal, StyleSheet, Text, View } from 'react-native';
import NyxCat from './NyxCat';
import { T } from './lang';
import { PressScale } from './motion';
import { getPrefs, usePrefs } from './prefs';
import { C, F } from './theme';

const Native = requireOptionalNativeModule('NyxWatch');       // в Expo Go его нет
const AWAY_MS = 60e3;
let asking = false;
// по часам с включения телефона: обычные можно перевести назад и войти без отпечатка
const uptime = () => { try { return Native.uptime(); } catch { return Date.now(); } };

// Закрыт ли сейчас вход: вопросы приложения (dialog.js) под замком не показываем
let shut = false;
const subs = new Set();
function setShut(v) { if (shut !== v) { shut = v; subs.forEach((f) => f()); } }
export const useShut = () => useSyncExternalStore((f) => { subs.add(f); return () => subs.delete(f); }, () => shut);

const level = () => LocalAuthentication.getEnrolledLevelAsync().catch(() => null);     // null — телефон не ответил
export const canLock = async () => (await level()) >= LocalAuthentication.SecurityLevel.SECRET;

// true — человек подтвердил, что это он
export async function confirmOwner(text) {
  if (asking) return false;
  asking = true;
  try {
    return (await LocalAuthentication.authenticateAsync({ promptMessage: text, cancelLabel: T('Отмена') })).success;
  } catch {
    return false;
  } finally {
    asking = false;
  }
}

export default function AppLock({ children }) {
  const { appLock } = usePrefs();
  const [locked, setLocked] = useState(() => getPrefs().appLock);
  const [entered, setEntered] = useState(!locked);      // до первого входа сами экраны даже не создаём
  const awayAt = useRef(null);

  // под замком и картинка в списке недавних приложений не должна показывать экран ПК и имена файлов
  // (окна в этот миг может не быть — повторяем при каждом возвращении)
  useEffect(() => {
    const hide = () => { try { Native?.hidePreview?.(appLock); } catch { /* останется обычная картинка */ } };
    hide();
    const sub = AppState.addEventListener('change', (st) => { if (st === 'active') hide(); });
    return () => sub.remove();
  }, [appLock]);
  useEffect(() => { setShut(locked); }, [locked]);

  const unlock = useCallback(async () => {
    // замок с телефона сняли совсем — отпирать нечем, не запираем человека снаружи
    if ((await level()) === LocalAuthentication.SecurityLevel.NONE || await confirmOwner(T('Вход в Nyx'))) {
      awayAt.current = null;
      setLocked(false);
      setEntered(true);
    }
  }, []);

  useEffect(() => { if (locked && AppState.currentState === 'active') unlock(); }, [locked, unlock]);

  useEffect(() => {
    if (!appLock) return undefined;
    const sub = AppState.addEventListener('change', (st) => {
      if (st === 'background') { awayAt.current = uptime(); return; }
      if (st !== 'active') return;
      const at = awayAt.current;
      awayAt.current = null;
      if (at && Math.abs(uptime() - at) > AWAY_MS) { setShut(true); setLocked(true); }
    });
    return () => sub.remove();
  }, [appLock]);

  const wall = (
    <View style={s.wall}>
      <View style={s.cat}><NyxCat pose="shy" size={150} line={18} /></View>
      <Text style={s.title}>{T('Nyx закрыт')}</Text>
      <Text style={s.text}>{T('Подтверди, что это ты')}</Text>
      <PressScale style={s.btn} onPress={unlock} accessibilityRole="button"><Text style={s.btnText}>{T('Войти')}</Text></PressScale>
    </View>
  );
  if (!entered) return wall;
  return (
    <>
      {children}
      {/* отдельное окно, а не слой: иначе вопрос «Выключить ПК?», открытый до ухода, остался бы поверх замка */}
      {locked && <Modal visible statusBarTranslucent animationType="none" onRequestClose={() => BackHandler.exitApp()}>{wall}</Modal>}
    </>
  );
}

const s = StyleSheet.create({
  wall: { flex: 1, backgroundColor: C.bg, alignItems: 'center', justifyContent: 'center', gap: 10, padding: 24 },
  cat: { marginBottom: 10 },
  title: { fontFamily: F.black, fontSize: 24, color: C.text },
  text: { fontFamily: F.medium, fontSize: 15, color: C.muted },
  btn: { marginTop: 14, backgroundColor: C.accent, borderRadius: 18, paddingHorizontal: 34, paddingVertical: 13 },
  btnText: { fontFamily: F.black, color: '#fff', fontSize: 16 },
});
