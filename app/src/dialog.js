// Свои окна-вопросы в стиле приложения вместо серого системного Alert.
//   const ask = useDialog();
//   const choice = await ask({ title, text, buttons: [{ key: 'cancel', text: 'Не надо' }, { key: 'ok', text: 'Закрыть', danger: true }] });
// Возвращает key нажатой кнопки или null (тапнула мимо / «Назад»).
import { createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';
import { Animated, BackHandler, Easing, Modal, Pressable, StyleSheet, Text, View } from 'react-native';
import { useShut } from './AppLock';
import { PressScale } from './motion';
import { C, F } from './theme';
import { T } from './lang';

const Ctx = createContext(async () => null);

export function DialogProvider({ children }) {
  const [dlg, setDlg] = useState(null);
  const shut = useShut();                   // вход закрыт: вопрос, который успел прийти, покажем после отпечатка
  const resolver = useRef(null);
  const seq = useRef(0);                    // номер текущего вопроса: старое закрытие не прячет новый
  const v = useRef(new Animated.Value(0)).current;

  const ask = useCallback((opts) => new Promise((resolve) => {
    resolver.current?.(null);               // прошлый вопрос (если висел) — отменён
    resolver.current = resolve;
    seq.current += 1;
    setDlg({ ...opts, n: seq.current });
  }), []);

  const close = useCallback((key) => {
    const done = resolver.current;
    resolver.current = null;
    const mine = seq.current;
    Animated.timing(v, { toValue: 0, duration: 140, easing: Easing.in(Easing.quad), useNativeDriver: true })
      .start(({ finished }) => { if (finished && seq.current === mine) setDlg(null); });
    done?.(key);
  }, [v]);

  useEffect(() => {
    if (!dlg) return undefined;
    v.stopAnimation();
    v.setValue(0);
    Animated.timing(v, { toValue: 1, duration: 200, easing: Easing.out(Easing.cubic), useNativeDriver: true }).start();
    const sub = BackHandler.addEventListener('hardwareBackPress', () => { close(null); return true; });
    return () => sub.remove();
  }, [dlg, v, close]);

  return (
    <Ctx.Provider value={ask}>
      {children}
      {dlg && !shut && (
        <Modal transparent visible statusBarTranslucent animationType="none" onRequestClose={() => close(null)}>
          <Animated.View style={[s.shade, { opacity: v }]}>
            <Pressable style={StyleSheet.absoluteFill} onPress={() => close(null)} accessibilityLabel={T('Закрыть')} />
            <Animated.View style={[s.card, {
              transform: [{ scale: v.interpolate({ inputRange: [0, 1], outputRange: [0.92, 1] }) }],
            }]} accessibilityViewIsModal>
              <Text style={s.title}>{dlg.title}</Text>
              {dlg.text ? <Text style={s.text}>{dlg.text}</Text> : null}
              <View style={[s.buttons, dlg.buttons.length > 2 && s.buttonsCol]}>
                {dlg.buttons.map((b) => (
                  <PressScale key={b.key} scaleTo={0.95} onPress={() => close(b.key)} accessibilityRole="button"
                              style={[s.btn, dlg.buttons.length <= 2 && { flex: 1 },
                                      b.danger ? s.btnDanger : b.primary ? s.btnPrimary : s.btnPlain]}>
                    <Text style={[s.btnText, (b.danger || b.primary) && { color: b.danger ? C.onDanger : '#fff' }]}>{b.text}</Text>
                  </PressScale>
                ))}
              </View>
            </Animated.View>
          </Animated.View>
        </Modal>
      )}
    </Ctx.Provider>
  );
}

export const useDialog = () => useContext(Ctx);

const s = StyleSheet.create({
  shade: { flex: 1, backgroundColor: 'rgba(5,3,12,0.72)', alignItems: 'center', justifyContent: 'center', padding: 28 },
  card: { width: '100%', maxWidth: 380, backgroundColor: C.card, borderRadius: 26, borderWidth: 1, borderColor: C.line,
          padding: 22, gap: 8 },
  title: { fontFamily: F.black, color: C.text, fontSize: 20 },
  text: { fontFamily: F.medium, color: C.muted, fontSize: 14, lineHeight: 20 },
  buttons: { flexDirection: 'row', gap: 10, marginTop: 12 },
  buttonsCol: { flexDirection: 'column' },
  btn: { paddingVertical: 13, borderRadius: 16, alignItems: 'center' },
  btnPlain: { backgroundColor: C.card2, borderWidth: 1, borderColor: C.line },
  btnPrimary: { backgroundColor: C.accent },
  btnDanger: { backgroundColor: C.danger },
  btnText: { fontFamily: F.bold, color: C.text, fontSize: 15 },
});
