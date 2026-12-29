// «Есть обновление»: полоска на главной и строки в настройках. Сама работа — в updates.js.
import { useEffect } from 'react';
import { StyleSheet, Text, View } from 'react-native';
import { useDialog } from './dialog';
import { LANG, T } from './lang';
import { FadeIn, PressScale } from './motion';
import { C, F } from './theme';
import { checkUpdate, hideUpdate, installUpdate, takeNews, useUpdate, VERSION } from './updates';

const mb = (n) => Math.max(1, Math.round(n / 1048576));
const note = (n) => { const [ru, en] = String(n).split(' ⇒ '); return LANG === 'en' ? en || ru : ru; };
const busyText = (u) => (u.phase === 'load' ? T('Скачиваю {0}%', u.done) : T('Открываю установку'));

// Первый запуск после обновления — «Что нового»
export function WhatsNew() {
  const ask = useDialog();
  useEffect(() => {
    takeNews().then((n) => {
      if (n) ask({ title: T('Что нового в Nyx {0}', n.version), text: n.notes.slice(0, 12).map((x) => `• ${note(x)}`).join('\n'), buttons: [{ key: 'ok', text: T('Понятно'), primary: true }] });
    }).catch(() => {});
  }, [ask]);
  return null;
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
      {u.found ? u.found.notes.slice(0, 12).map((n, i) => <Text key={i} style={s.sub}>{`• ${note(n)}`}</Text>) : null}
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
});
