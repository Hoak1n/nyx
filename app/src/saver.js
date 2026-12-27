// Режим экономии батареи: «Выкл» / «Вкл» / «Авто» (сам включается, когда на телефоне
// системная экономия энергии или заряд ниже 20 %). Экраны читают итог через useSaver().
import * as Battery from 'expo-battery';
import { createContext, useContext, useEffect, useMemo, useState } from 'react';
import { AccessibilityInfo } from 'react-native';
import { loadPref, savePref } from './storage';
import useAppActive from './useAppActive';

const LOW_LEVEL = 0.2;
const Ctx = createContext({ mode: null, on: false, still: false, setMode: () => {} });

export function SaverProvider({ children }) {
  const [mode, setModeState] = useState(null);     // null — ещё не прочитали сохранённое: экономию не включаем
  const active = useAppActive();
  const [lowPower, setLowPower] = useState(false);
  const [lowLevel, setLowLevel] = useState(false);
  const [noMotion, setNoMotion] = useState(false);        // в настройках телефона выключены анимации

  useEffect(() => {
    AccessibilityInfo.isReduceMotionEnabled().then(setNoMotion).catch(() => {});
    const sub = AccessibilityInfo.addEventListener('reduceMotionChanged', setNoMotion);
    return () => sub.remove();
  }, []);

  useEffect(() => {
    loadPref('saver', 'auto').then((v) => setModeState(v === 'on' || v === 'off' ? v : 'auto'));
  }, []);

  // за батареей следим только в «Авто». Android шлёт событие уровня лишь на «мало/норм» (~15 %),
  // поэтому уровень перечитываем сами: при каждом событии и каждый раз, когда приложение снова на экране
  useEffect(() => {
    if (mode !== 'auto' || !active) return undefined;
    let alive = true;
    const readLevel = () => Battery.getBatteryLevelAsync()
      .then((v) => alive && setLowLevel(v >= 0 && v < LOW_LEVEL)).catch(() => {});
    Battery.isLowPowerModeEnabledAsync().then((v) => alive && setLowPower(v)).catch(() => {});
    readLevel();
    const subs = [
      Battery.addLowPowerModeListener(({ lowPowerMode }) => setLowPower(lowPowerMode)),
      Battery.addBatteryLevelListener(readLevel),
    ];
    return () => { alive = false; subs.forEach((s) => s.remove()); };
  }, [mode, active]);

  const on = mode === 'on' || (mode === 'auto' && (lowPower || lowLevel));
  const value = useMemo(() => ({
    mode, on,
    still: on || noMotion,                                 // украшения стоят на месте
    setMode: (m) => {
      if (m !== 'auto') { setLowPower(false); setLowLevel(false); }   // вернёмся в «Авто» — перечитаем заново
      setModeState(m); savePref('saver', m);
    },
  }), [mode, on, noMotion]);

  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export const useSaver = () => useContext(Ctx);
