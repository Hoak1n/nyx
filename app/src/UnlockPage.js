// «Настройки» → «Разблокировка ПК»: сохранить пароль Windows под отпечатком.
import { useEffect, useState } from 'react';
import { BackHandler, KeyboardAvoidingView, Platform, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { api } from './api';
import { T } from './lang';
import { FadeIn, PressScale } from './motion';
import { usePrefs } from './prefs';
import { Card, Head } from './SettingsScreen';
import { C, F } from './theme';
import { canKeep, forgetPassword, hasPassword, savePassword } from './unlock';

export default function UnlockPage({ conn, onBack }) {
  usePrefs();                                      // сохранили или забыли — страница меняется сама
  const has = hasPassword(conn);
  const [why, setWhy] = useState('');              // почему пока нельзя
  const [pw, setPw] = useState('');
  const [open, setOpen] = useState(false);         // показать, что введено
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState(null);          // { text, bad }

  useEffect(() => {
    const sub = BackHandler.addEventListener('hardwareBackPress', () => { onBack(); return true; });
    return () => sub.remove();
  }, [onBack]);
  useEffect(() => {
    let alive = true, timer = null;
    // разблокировку включают на ПК, пока эта страница открыта, — ждём этого
    const look = async () => {
      let text = '';
      try {
        const st = await api.status(conn);
        if (st.locked === undefined) text = T('Сначала обнови Nyx на ПК');
        else if (st.denied?.includes('unlock')) text = T('Сначала включи разблокировку в окне Nyx на ПК: Настройки → Телефону можно');
      } catch (e) { text = e.message; }
      if (!alive) return;
      setWhy(!canKeep() ? T('Нужен отпечаток: включи его в настройках телефона') : text);
      timer = setTimeout(look, 4000);
    };
    look();
    return () => { alive = false; clearTimeout(timer); };
  }, [conn]);

  async function save() {
    if (busy) return;
    if (!pw) { setNote({ text: T('Введи пароль'), bad: true }); return; }
    setBusy(true);
    setNote({ text: T('Проверяю…') });
    try {
      await savePassword(conn, pw);
      setNote({ text: T('Пароль сохранён') });
    } catch (e) { setNote({ text: e.message, bad: true }); }
    setPw('');
    setOpen(false);
    setBusy(false);
  }

  return (
    <FadeIn style={{ flex: 1 }}>
      <KeyboardAvoidingView style={{ flex: 1 }} behavior={Platform.OS === 'ios' ? 'padding' : 'height'}>
        <ScrollView contentContainerStyle={s.page} showsVerticalScrollIndicator={false} keyboardShouldPersistTaps="handled">
          <Head title={T('Разблокировка ПК')} onBack={onBack} />
          <Card title={has ? T('Включена') : T('Сохранить пароль Windows')}>
            {has ? <Text style={s.text}>{T('Когда ПК заперт, кнопка «Блок» на главной станет «Отпереть». Нажми её и приложи палец.')}</Text> : null}
            {!has && why ? <Text style={[s.text, { color: C.accent2 }]}>{why}</Text> : null}
            {!has && !why ? (
              <>
                <View style={s.field}>
                <TextInput style={s.input} value={pw} onChangeText={setPw} secureTextEntry={!open} autoCapitalize="none" autoCorrect={false} autoComplete="off"
                           importantForAutofill="no" maxLength={256} placeholder={T('Пароль Windows, не PIN')} placeholderTextColor={C.dim}
                           editable={!busy} onSubmitEditing={save} />
                <PressScale style={s.eye} hitSlop={8} onPress={() => setOpen((v) => !v)} accessibilityRole="button">
                  <Text style={s.eyeText}>{open ? T('Скрыть') : T('Показать')}</Text>
                </PressScale>
                </View>
                <PressScale style={[s.btn, busy && { opacity: 0.5 }]} disabled={busy} onPress={save} accessibilityRole="button">
                  <Text style={s.btnText}>{T('Проверить и сохранить')}</Text>
                </PressScale>
              </>
            ) : null}
            {note ? <Text style={[s.text, note.bad && { color: C.danger }]} accessibilityLiveRegion="polite">{note.text}</Text> : null}
            {has ? (
              <PressScale style={[s.btn, s.plain]} onPress={() => { setNote(null); forgetPassword(conn); }} accessibilityRole="button">
                <Text style={[s.btnText, { color: C.text }]}>{T('Забыть пароль')}</Text>
              </PressScale>
            ) : null}
          </Card>
          <Text style={s.sub}>{T('Пароль хранится только на этом телефоне и достаётся по отпечатку. На ПК он уходит зашифрованным и не записывается.')}</Text>
          <Text style={s.sub}>{T('После включения ПК первый вход всё равно руками: Nyx ещё не запущен.')}</Text>
        </ScrollView>
      </KeyboardAvoidingView>
    </FadeIn>
  );
}

const s = StyleSheet.create({
  page: { padding: 20, paddingBottom: 28, gap: 16 },
  text: { fontFamily: F.medium, color: C.muted, fontSize: 14, lineHeight: 20 },
  sub: { fontFamily: F.medium, color: C.dim, fontSize: 13, lineHeight: 18, paddingHorizontal: 4 },
  field: { flexDirection: 'row', alignItems: 'center', backgroundColor: C.card2, borderColor: C.line, borderWidth: 1, borderRadius: 16 },
  eye: { paddingHorizontal: 14, paddingVertical: 12 },
  eyeText: { fontFamily: F.bold, color: C.accent2, fontSize: 14 },
  input: { flex: 1, color: C.text, fontFamily: F.medium, fontSize: 16, paddingHorizontal: 16, paddingVertical: 13 },
  btn: { backgroundColor: C.accent, borderRadius: 16, paddingVertical: 13, alignItems: 'center' },
  plain: { backgroundColor: C.card2, borderWidth: 1, borderColor: C.line },
  btnText: { fontFamily: F.black, color: '#fff', fontSize: 15 },
});
