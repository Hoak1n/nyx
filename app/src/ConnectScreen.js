// Подключение телефона к ПК. Три способа:
//   1) QR из окна Nyx на ПК (там адрес + одноразовый код) — ничего не вводишь;
//   2) выбрать найденный в Wi-Fi ПК и ввести код из 6 символов (меняется каждые 30 с);
//   3) выбрать ПК и войти паролем (если он задан в окне Nyx на ПК).
// Результат — постоянный ключ этого телефона; он сохраняется, и вход больше не нужен.
import { CameraView, useCameraPermissions } from 'expo-camera';
import { useCallback, useEffect, useRef, useState } from 'react';
import { ActivityIndicator, BackHandler, KeyboardAvoidingView, Platform, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { api, DEFAULT_PORT, isNyx } from './api';
import { firstReachable, scanNetwork } from './discovery';
import { fingerprint } from './crypto';
import Icon from './icons';
import { colorOf, iconOf, picOf } from './pcLook';
import { idOf, nameOf } from './pcs';
import { C, F } from './theme';
import { T } from './lang';

// initial — ПК, который нас отключил (подключаемся к нему заново); known — все знакомые ПК; onPick — выбрать знакомый;
// onBack — есть, когда добавляют ещё один ПК
export default function ConnectScreen({ initial, known, onConnected, onPick, onBack }) {
  const [mode, setMode] = useState('list'); // list | scan | verify | code | password | manual
  const [pcs, setPcs] = useState([]);
  const [searching, setSearching] = useState(false);
  const [pc, setPc] = useState(null);       // выбранный ПК
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const scanId = useRef(0);
  const here = useRef(true);                // экран ещё открыт
  useEffect(() => { here.current = true; return () => { here.current = false; }; }, []);

  const search = useCallback(async () => {
    const id = ++scanId.current;
    setSearching(true);
    setPcs([]);
    await scanNetwork(
      (found) => { if (id === scanId.current) setPcs((list) => [...list.filter((p) => p.host !== found.host), found]); },
      () => id !== scanId.current,
    );
    if (id === scanId.current) setSearching(false);
  }, []);

  useEffect(() => { search(); return () => { scanId.current++; }; }, [search]);

  const mine = (p) => known.find((c) => c.pcPk === p.pcPk);
  const ready = known.filter((c) => !c.needsKey);

  function choose(p) {
    if (busy) return;                       // уже подключаемся
    const old = mine(p);
    if (old && !old.needsKey) { onPick(idOf(old)); return; }       // уже подключены
    setPc(p);
    setError('');
    try { checkKnown(p); } catch (e) { setError(e.message); setMode('list'); return; }
    // ключ уже знаком — это тот самый ПК; иначе сначала сверяем отпечаток: код и пароль уходят тому, чей это ключ
    setMode(old ? 'code' : 'verify');
  }

  function back() {
    if (busy) return;
    setError('');
    setMode('list');
  }

  // «Назад» на Android: со сканера/кода/пароля — на шаг назад, а не выход из приложения
  useEffect(() => {
    if (mode === 'list' && !onBack) return undefined;
    const sub = BackHandler.addEventListener('hardwareBackPress', () => {
      if (mode === 'list') { onBack(); return true; }
      if (busy) return true;
      setError('');
      setMode(mode === 'password' ? 'code' : 'list');
      return true;
    });
    return () => sub.remove();
  }, [mode, onBack, busy]);

  async function finish(fn) {
    setBusy(true);
    setError('');
    try {
      await fn();
    } catch (e) {
      setError(e.message);
    } finally {
      setBusy(false);
    }
  }

  // Этот ПК уже был подключён, а ключ у него теперь другой? Тогда это может быть подделка в сети —
  // код и пароль ему не отдаём, только заново по QR (в QR ключ настоящего ПК).
  function checkKnown(target) {
    if (known.some((c) => c.pcId && c.pcId === target.pcId && c.pcPk !== target.pcPk)) {
      throw new Error(T('Ключ этого ПК изменился. Подключись заново по QR-коду из окна Nyx.'));
    }
  }
  const submitCode = (code) => finish(async () => { checkKnown(pc); onConnected(await api.pair(pc, code), !here.current); });
  const submitPassword = (pw) => finish(async () => { checkKnown(pc); onConnected(await api.login(pc, pw), !here.current); });

  async function onQr(data) {
    let q;
    try { q = JSON.parse(data); } catch { q = null; }
    if (!q || q.nyx !== 1 || !Array.isArray(q.h) || !q.c || typeof q.k !== 'string') {
      setError(T('Это не QR от Nyx. Открой окно Nyx на ПК (значок в трее).'));
      setMode('list');
      return;
    }
    setMode('list');
    await finish(async () => {
      const hit = await firstReachable(q.h, q.p || DEFAULT_PORT, q.id, q.k);
      if (!hit) throw new Error(T('ПК не отвечает. Телефон и ноутбук в одной Wi-Fi сети?'));
      onConnected(await api.pair(hit, q.c), !here.current);
    });
  }

  if (mode === 'scan') return <QrScanner onScanned={onQr} onCancel={back} />;

  return (
    <KeyboardAvoidingView style={{ flex: 1 }} behavior={Platform.OS === 'ios' ? 'padding' : undefined}>
      <ScrollView contentContainerStyle={s.wrap} keyboardShouldPersistTaps="handled">
        {mode === 'list' && (
          <>
            {onBack ? <Pressable onPress={onBack} hitSlop={12} style={s.back} accessibilityRole="button" accessibilityLabel={T('Назад')}><Icon name="back" color={C.muted} /></Pressable> : null}
            <Text style={s.logo}>{onBack ? T('Новый ПК') : 'Nyx'}</Text>
            <Text style={s.lead}>
              {onBack ? T('Поставь Nyx на второй ПК и открой его окно кликом по значку в трее. Прежний ПК останется в списке.') : initial?.needsKey
                ? T('Этот телефон отключили от ПК. Подключись заново.')
                : T('Подключи телефон к ПК. Окно Nyx на ПК открывается кликом по значку в трее.')}
            </Text>

            <Pressable style={({ pressed }) => [s.primary, pressed && s.pressed]} onPress={() => { setError(''); setMode('scan'); }} disabled={busy}>
              {busy ? <ActivityIndicator color="#fff" /> : (
                <><Icon name="qr" color="#fff" size={24} /><Text style={s.primaryText}>{T('Сканировать QR')}</Text></>
              )}
            </Pressable>
            {error ? <Text style={s.error}>{error}</Text> : null}

            {!onBack && initial?.needsKey && ready.length ? (
              <>
                <Text style={[s.section, { marginTop: 34, marginBottom: 10 }]}>{T('Мои ПК')}</Text>
                {ready.map((c) => (
                  <Pressable key={idOf(c)} style={({ pressed }) => [s.pc, pressed && s.pressed]} disabled={busy} onPress={() => onPick(idOf(c))} accessibilityRole="button">
                    <Icon name={picOf(iconOf(c))} color={colorOf(c)} />
                    <Text style={[s.pcName, { flex: 1 }]} numberOfLines={1}>{nameOf(c)}</Text>
                    <Icon name="chevron" color={C.dim} size={18} />
                  </Pressable>
                ))}
              </>
            ) : null}

            <View style={s.sectionRow}>
              <Text style={s.section}>{T('Или выбери ПК и введи код')}</Text>
              {searching ? <ActivityIndicator color={C.muted} size="small" /> : (
                <Pressable onPress={search} hitSlop={12}><Icon name="refresh" color={C.muted} size={20} /></Pressable>
              )}
            </View>
            {pcs.map((p) => (
              <Pressable key={p.host} style={({ pressed }) => [s.pc, pressed && s.pressed]} onPress={() => choose(p)}>
                <Icon name={picOf(iconOf(mine(p) || p))} color={mine(p) ? colorOf(mine(p)) : C.accent2} />
                <View style={{ flex: 1 }}>
                  <Text style={s.pcName}>{p.pcName || T('ПК')}</Text>
                  <Text style={s.pcHost}>{p.host}{mine(p) ? T(' · твой ПК') : ''}</Text>
                </View>
                <Icon name="chevron" color={C.dim} size={18} />
              </Pressable>
            ))}
            {!searching && pcs.length === 0 && (
              <Text style={s.hint}>{T('В этой сети ПК с Nyx не нашёлся. Проверь, что Nyx запущен на ПК и телефон в той же Wi-Fi.')}</Text>
            )}
            <Pressable onPress={() => { setError(''); setMode('manual'); }} hitSlop={8}>
              <Text style={s.link}>{T('Ввести адрес вручную')}</Text>
            </Pressable>
          </>
        )}

        {mode === 'manual' && <ManualHost onBack={back} onFound={choose} />}

        {mode === 'verify' && pc && (
          <Verify pc={pc} other={!onBack && !!initial?.pcPk} onBack={back} onYes={() => setMode('code')}
                  onNo={() => { setError(T('Код и пароль сюда не вводи: это может быть чужое устройство. Подключись по QR-коду из окна Nyx.')); setMode('list'); }} />
        )}

        {mode === 'code' && pc && (
          <CodeEntry pc={pc} busy={busy} error={error} onBack={back} onSubmit={submitCode}
                     onPassword={pc.hasPassword ? () => { setError(''); setMode('password'); } : null} />
        )}

        {mode === 'password' && pc && (
          <PasswordEntry pc={pc} busy={busy} error={error} onBack={() => { setError(''); setMode('code'); }} onSubmit={submitPassword} />
        )}
      </ScrollView>
    </KeyboardAvoidingView>
  );
}

// ---------------- части экрана ----------------

function Header({ title, sub, onBack }) {
  return (
    <>
      <Pressable onPress={onBack} hitSlop={12} style={s.back}><Icon name="back" color={C.muted} /></Pressable>
      <Text style={s.title}>{title}</Text>
      {sub ? <Text style={s.lead}>{sub}</Text> : null}
    </>
  );
}

// Кто угодно в этой Wi-Fi может назваться твоим ПК. Отпечаток ключа подделать нельзя — его и сверяем.
function Verify({ pc, other, onBack, onYes, onNo }) {
  const fp = fingerprint(pc.pcPk);
  return (
    <>
      <Header title={pc.pcName || T('ПК')} sub={T('Проверь, что это твой ПК. Открой на нём окно Nyx и найди строку «Отпечаток»: там должно быть то же самое.')} onBack={onBack} />
      {other ? <Text style={[s.error, { marginTop: -10, marginBottom: 14 }]}>{T('Это не тот ПК, к которому телефон был подключён раньше.')}</Text> : null}
      <View style={s.bigFp} accessible accessibilityLabel={fp}>
        <Text style={s.bigFpText}>{fp.slice(0, 9)}</Text>
        <Text style={s.bigFpText}>{fp.slice(10)}</Text>
      </View>
      <Pressable style={({ pressed }) => [s.primary, { marginTop: 18 }, pressed && s.pressed]} onPress={onYes} accessibilityRole="button"><Text style={s.primaryText}>{T('Совпадает')}</Text></Pressable>
      <Pressable onPress={onNo} style={s.alt} accessibilityRole="button"><Text style={[s.link, { color: C.danger }]}>{T('Не совпадает')}</Text></Pressable>
      <Text style={[s.hint, { textAlign: 'center', marginTop: 18 }]}>{T('По QR-коду проще: он сверяет всё сам.')}</Text>
    </>
  );
}

function CodeEntry({ pc, busy, error, onBack, onSubmit, onPassword }) {
  const [code, setCode] = useState('');
  const sent = useRef('');   // этот код уже отправлен — вставка/двойное событие не отправит его второй раз
  useEffect(() => { if (error) sent.current = ''; }, [error]);   // не прошёл (сеть) — тот же код можно отправить снова
  const clean = (t) => t.toUpperCase().replace(/[^A-Z0-9]/g, '').slice(0, 6);
  function change(t) {
    const c = clean(t);
    setCode(c);
    if (c.length < 6) sent.current = '';
    else if (!busy && sent.current !== c) { sent.current = c; onSubmit(c); }   // 6 символов — отправляем сами
  }
  return (
    <>
      <Header title={pc.pcName || T('ПК')} sub={T('Введи код из окна Nyx на ПК. Он меняется каждые 30 секунд.')} onBack={onBack} />
      <TextInput style={s.code} value={code} onChangeText={change} autoFocus autoCapitalize="characters"
                 autoCorrect={false} maxLength={7} placeholder="K7Q M2X" placeholderTextColor={C.line}
                 keyboardType={Platform.OS === 'android' ? 'visible-password' : 'default'} />
      {busy ? <ActivityIndicator color={C.accent2} style={{ marginTop: 8 }} /> : null}
      {error ? <Text style={s.error}>{error}</Text> : null}
      {onPassword && (
        <Pressable onPress={onPassword} style={s.alt}>
          <Icon name="key" color={C.muted} size={18} /><Text style={s.link}>{T('Войти паролем')}</Text>
        </Pressable>
      )}
    </>
  );
}

function PasswordEntry({ pc, busy, error, onBack, onSubmit }) {
  const [pw, setPw] = useState('');
  return (
    <>
      <Header title={pc.pcName || T('ПК')} sub={T('Пароль из окна Nyx на ПК.')} onBack={onBack} />
      <TextInput style={s.input} value={pw} onChangeText={setPw} secureTextEntry autoFocus placeholder={T('Пароль')}
                 placeholderTextColor={C.dim} onSubmitEditing={() => pw && onSubmit(pw)} />
      {error ? <Text style={s.error}>{error}</Text> : null}
      <Pressable style={({ pressed }) => [s.primary, pressed && s.pressed]} onPress={() => pw && onSubmit(pw)} disabled={busy}>
        {busy ? <ActivityIndicator color="#fff" /> : <Text style={s.primaryText}>{T('Войти')}</Text>}
      </Pressable>
    </>
  );
}

function ManualHost({ onBack, onFound }) {
  const [host, setHost] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  async function check() {
    setBusy(true);
    setError('');
    try {
      const info = await api.ping({ host });
      if (!isNyx(info)) throw new Error(T('По этому адресу отвечает не Nyx.'));
      onFound({ host: host.trim(), pcName: info.pc_name, pcId: info.pc_id, pcPk: info.pk, hasPassword: info.has_password });
    } catch (e) {
      setError(e.message);
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      <Header title={T('Адрес ПК')} sub={T('Адрес написан в окне Nyx на ПК, под QR-кодом.')} onBack={onBack} />
      <TextInput style={s.input} value={host} onChangeText={setHost} placeholder="192.168.1.5" placeholderTextColor={C.dim}
                 autoCapitalize="none" autoCorrect={false} keyboardType="url" autoFocus onSubmitEditing={check} />
      {error ? <Text style={s.error}>{error}</Text> : null}
      <Pressable style={({ pressed }) => [s.primary, pressed && s.pressed]} onPress={check} disabled={busy || !host.trim()}>
        {busy ? <ActivityIndicator color="#fff" /> : <Text style={s.primaryText}>{T('Дальше')}</Text>}
      </Pressable>
    </>
  );
}

function QrScanner({ onScanned, onCancel }) {
  const [perm, requestPerm] = useCameraPermissions();
  const done = useRef(false);   // камера присылает один QR много раз подряд — берём первый

  useEffect(() => { if (perm && !perm.granted && perm.canAskAgain) requestPerm(); }, [perm, requestPerm]);

  if (!perm) return <View style={s.scanWrap} />;
  if (!perm.granted) {
    return (
      <View style={[s.scanWrap, { padding: 24, justifyContent: 'center' }]}>
        <Text style={s.title}>{T('Нужна камера')}</Text>
        <Text style={s.lead}>{T('Без доступа к камере QR не отсканировать. Можно подключиться по коду.')}</Text>
        <Pressable style={s.primary} onPress={requestPerm}><Text style={s.primaryText}>{T('Разрешить камеру')}</Text></Pressable>
        <Pressable onPress={onCancel} hitSlop={8}><Text style={s.link}>{T('Назад')}</Text></Pressable>
      </View>
    );
  }
  return (
    <View style={s.scanWrap}>
      <CameraView style={StyleSheet.absoluteFill} facing="back"
                  barcodeScannerSettings={{ barcodeTypes: ['qr'] }}
                  onBarcodeScanned={({ data }) => { if (!done.current) { done.current = true; onScanned(data); } }} />
      <View style={s.scanOverlay} pointerEvents="box-none">
        <Text style={s.scanText}>{T('Наведи на QR в окне Nyx на ПК')}</Text>
        <View style={s.scanFrame} />
        <Pressable style={s.scanCancel} onPress={onCancel}><Text style={s.primaryText}>{T('Отмена')}</Text></Pressable>
      </View>
    </View>
  );
}

const s = StyleSheet.create({
  bigFp: { backgroundColor: C.card, borderWidth: 1, borderColor: C.line, borderRadius: 22, paddingVertical: 16, alignItems: 'center' },
  bigFpText: { fontFamily: F.black, fontSize: 28, letterSpacing: 3, color: C.text, lineHeight: 40 },
  wrap: { flexGrow: 1, padding: 24, paddingTop: 40 },
  logo: { fontFamily: F.black, fontSize: 48, color: C.text, marginBottom: 6 },
  title: { fontFamily: F.black, fontSize: 30, color: C.text, marginBottom: 6 },
  lead: { fontFamily: F.regular, fontSize: 15, color: C.muted, lineHeight: 22, marginBottom: 24 },
  back: { alignSelf: 'flex-start', marginBottom: 16, marginLeft: -4 },
  primary: { flexDirection: 'row', gap: 10, backgroundColor: C.accent, borderRadius: 28, height: 58,
             alignItems: 'center', justifyContent: 'center', marginTop: 4 },
  primaryText: { fontFamily: F.black, fontSize: 16, color: '#fff' },
  pressed: { opacity: 0.8 },
  error: { fontFamily: F.medium, color: C.danger, fontSize: 14, marginTop: 12, lineHeight: 20 },
  sectionRow: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', marginTop: 34, marginBottom: 10 },
  section: { fontFamily: F.bold, fontSize: 14, color: C.muted },
  pc: { flexDirection: 'row', alignItems: 'center', gap: 14, backgroundColor: C.card, borderWidth: 1, borderColor: C.line,
        borderRadius: 20, padding: 16, marginBottom: 10 },
  pcName: { fontFamily: F.bold, fontSize: 16, color: C.text },
  pcHost: { fontFamily: F.regular, fontSize: 13, color: C.dim, marginTop: 1 },
  hint: { fontFamily: F.regular, fontSize: 14, color: C.dim, lineHeight: 20, marginBottom: 6 },
  link: { fontFamily: F.bold, fontSize: 14, color: C.accent2, marginTop: 14 },
  alt: { flexDirection: 'row', alignItems: 'center', gap: 8, alignSelf: 'center', marginTop: 18 },
  code: { fontFamily: F.black, fontSize: 40, letterSpacing: 8, color: C.text, textAlign: 'center', backgroundColor: C.card,
          borderWidth: 1, borderColor: C.line, borderRadius: 22, paddingVertical: 18 },
  input: { backgroundColor: C.card, borderColor: C.line, borderWidth: 1, borderRadius: 16, color: C.text,
           fontFamily: F.medium, fontSize: 16, paddingHorizontal: 16, paddingVertical: 14, marginBottom: 8 },
  scanWrap: { flex: 1, backgroundColor: '#000' },
  scanOverlay: { ...StyleSheet.absoluteFill, alignItems: 'center', justifyContent: 'space-between', paddingVertical: 60 },
  scanText: { fontFamily: F.bold, fontSize: 16, color: '#fff', backgroundColor: 'rgba(10,7,19,0.7)', paddingHorizontal: 16,
              paddingVertical: 8, borderRadius: 14, overflow: 'hidden' },
  scanFrame: { width: 250, height: 250, borderRadius: 28, borderWidth: 3, borderColor: C.accent2 },
  scanCancel: { backgroundColor: 'rgba(10,7,19,0.8)', borderRadius: 26, paddingHorizontal: 36, paddingVertical: 14 },
});
