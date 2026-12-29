// «Есть обновление»: полоска на главной и строки в настройках. Сама работа — в updates.js.
import { useEffect, useRef, useState } from 'react';
import { Animated, Easing, Modal, ScrollView, StyleSheet, Text, useWindowDimensions, View } from 'react-native';
import { useShut } from './AppLock';
import { LANG, T } from './lang';
import { FadeIn, PressScale } from './motion';
import { newsItem } from './news';
import NyxCat from './NyxCat';
import { useSaver } from './saver';
import { C, F } from './theme';
import { checkUpdate, hideUpdate, installUpdate, takeNews, useUpdate, VERSION } from './updates';

const mb = (n) => Math.max(1, Math.round(n / 1048576));
const busyText = (u) => (u.phase === 'load' ? T('Скачиваю {0}%', u.done) : T('Открываю установку'));

// Пункты «Что нового»: значок, заголовок и пояснение
function Notes({ notes }) {
  return notes.slice(0, 12).map((n, i) => {
    const { icon, title, text } = newsItem(n, LANG);
    return (
      <View key={i} style={s.note} accessible accessibilityLabel={text ? `${title}. ${text}` : title}>
        <View style={s.noteIcon}><Text style={s.emoji} allowFontScaling={false}>{icon}</Text></View>
        <View style={s.noteBody}>
          <Text style={s.name}>{title}</Text>
          {text ? <Text style={s.noteText}>{text}</Text> : null}
        </View>
      </View>
    );
  });
}

// Первый запуск после обновления — «Что нового»
export function WhatsNew() {
  const [news, setNews] = useState(null);
  const shut = useShut();                   // под замком не показываем: появится после отпечатка
  const { still } = useSaver();
  const { height } = useWindowDimensions();
  const v = useRef(new Animated.Value(0)).current;
  const open = !!news && !shut;
  useEffect(() => { takeNews().then(setNews).catch(() => {}); }, []);
  useEffect(() => {
    if (!open) return;
    v.setValue(still ? 1 : 0);
    if (!still) Animated.timing(v, { toValue: 1, duration: 320, easing: Easing.out(Easing.cubic), useNativeDriver: true }).start();
  }, [open, still, v]);
  if (!open) return null;
  const close = () => setNews(null);
  const rise = (from) => v.interpolate({ inputRange: [0, 1], outputRange: [from, 0] });
  return (
    <Modal transparent visible statusBarTranslucent animationType="none" onRequestClose={close}>
      <Animated.View style={[s.shade, { opacity: v }]}>
        <Animated.View style={[s.sheet, { maxHeight: height * 0.8, transform: [{ translateY: rise(24) }] }]} accessibilityViewIsModal>
          <Animated.View style={[s.cat, { transform: [{ translateY: rise(40) }] }]} pointerEvents="none"><NyxCat pose="happy" size={112} line={20} /></Animated.View>
          <Text style={s.title} accessibilityRole="header">{T('Что нового в Nyx {0}', news.version)}</Text>
          <ScrollView style={s.list} contentContainerStyle={s.listIn}><Notes notes={news.notes} /></ScrollView>
          <PressScale style={s.ok} onPress={close} scaleTo={0.96} accessibilityRole="button"><Text style={s.okText}>{T('Понятно')}</Text></PressScale>
        </Animated.View>
      </Animated.View>
    </Modal>
  );
}

export function UpdateBanner() {
  const u = useUpdate();
  if (!u.found || (u.hidden === u.found.version && !u.phase)) return null;
  const busy = u.phase === 'load' || u.phase === 'install';
  return (
    <FadeIn style={s.banner}>
      <View style={{ flex: 1 }}>
        <Text style={s.name}>{T('Вышел Nyx {0}', u.found.version)}</Text>
        <Text style={[s.sub, !!u.error && { color: C.danger }]} accessibilityLiveRegion={u.phase === 'load' ? 'none' : 'polite'}>{busy ? busyText(u) : u.error || T('{0} МБ', mb(u.found.size))}</Text>
      </View>
      {busy ? null : (
        <>
          <PressScale style={s.later} onPress={hideUpdate} scaleTo={0.92} accessibilityRole="button"><Text style={s.laterText}>{T('Позже')}</Text></PressScale>
          <PressScale style={s.btn} onPress={installUpdate} scaleTo={0.92} accessibilityRole="button"><Text style={s.btnText}>{T('Обновить')}</Text></PressScale>
        </>
      )}
    </FadeIn>
  );
}

export function UpdateRow() {
  const u = useUpdate();
  const busy = u.phase === 'load' || u.phase === 'install';
  const sub = busy ? busyText(u) : u.phase === 'check' ? T('Проверяю') : u.error
    || (u.found ? T('Вышел Nyx {0}', u.found.version) : u.fresh ? T('Это последняя версия') : '');
  return (
    <>
      <View style={s.row}>
        <View style={{ flex: 1 }}>
          <Text style={s.name}>{T('Версия {0}', VERSION)}</Text>
          {sub ? <Text style={[s.sub, !!u.error && { color: C.danger }]} accessibilityLiveRegion={u.phase === 'load' ? 'none' : 'polite'}>{sub}</Text> : null}
        </View>
        {u.phase ? null : (
          <PressScale style={s.btn} onPress={u.found ? installUpdate : () => checkUpdate(true)} scaleTo={0.92} accessibilityRole="button">
            <Text style={s.btnText}>{u.found ? T('Обновить') : T('Проверить')}</Text>
          </PressScale>
        )}
      </View>
      {u.found ? <Notes notes={u.found.notes} /> : null}
    </>
  );
}

const s = StyleSheet.create({
  banner: { flexDirection: 'row', alignItems: 'center', gap: 8, backgroundColor: C.card, borderColor: C.accent, borderWidth: 1,
            borderRadius: 18, paddingLeft: 16, paddingRight: 8, paddingVertical: 8 },
  row: { flexDirection: 'row', alignItems: 'center', gap: 12, minHeight: 44 },
  name: { fontFamily: F.bold, color: C.text, fontSize: 15 },
  sub: { fontFamily: F.medium, color: C.dim, fontSize: 13, marginTop: 2 },
  later: { paddingHorizontal: 8, minHeight: 48, justifyContent: 'center' },
  laterText: { fontFamily: F.bold, color: C.dim, fontSize: 13 },
  btn: { backgroundColor: C.accent, borderRadius: 14, paddingHorizontal: 14, minHeight: 48, justifyContent: 'center' },
  btnText: { fontFamily: F.black, color: '#fff', fontSize: 13 },
  note: { flexDirection: 'row', gap: 12, paddingVertical: 7 },
  noteIcon: { width: 44, height: 44, borderRadius: 14, backgroundColor: C.picked, alignItems: 'center', justifyContent: 'center' },
  emoji: { fontSize: 22, lineHeight: 28, textAlign: 'center' },
  noteBody: { flex: 1, justifyContent: 'center' },
  noteText: { fontFamily: F.medium, color: C.muted, fontSize: 14, lineHeight: 19, marginTop: 1 },
  shade: { flex: 1, backgroundColor: 'rgba(5,3,12,0.78)', alignItems: 'center', justifyContent: 'center', padding: 24, paddingTop: 90 },
  sheet: { width: '100%', maxWidth: 400, backgroundColor: C.card, borderRadius: 28, borderWidth: 1, borderColor: C.line, paddingTop: 48, paddingBottom: 18 },
  cat: { position: 'absolute', top: -72, left: 0, right: 0, alignItems: 'center' },
  title: { fontFamily: F.black, color: C.text, fontSize: 21, textAlign: 'center', paddingHorizontal: 20 },
  list: { flexGrow: 0, flexShrink: 1, marginTop: 8 },
  listIn: { paddingHorizontal: 20, paddingVertical: 4 },
  ok: { backgroundColor: C.accent, borderRadius: 18, minHeight: 50, marginTop: 12, marginHorizontal: 20, alignItems: 'center', justifyContent: 'center' },
  okText: { fontFamily: F.black, color: '#fff', fontSize: 16 },
});
