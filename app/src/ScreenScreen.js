// Экран ПК на весь телефон + управление: тачпад/касание, клавиатура и быстрые клавиши.
// Картинка и жесты — страница screenPage.js внутри WebView (кадры и мышь — зашифрованный WebSocket);
// клавиатура и кнопки — здесь, команды уходят на ПК зашифрованными запросами.
import { useCallback, useEffect, useRef, useState } from 'react';
import { ActivityIndicator, BackHandler, Keyboard, KeyboardAvoidingView, Platform, Pressable, ScrollView, StatusBar, StyleSheet, Text, TextInput, View } from 'react-native';
import * as ScreenOrientation from 'expo-screen-orientation';
import { WebView } from 'react-native-webview';
import { api } from './api';
import { originOf, useRoute } from './remote';
import SCREEN_HTML from './screenPage';
import { randomFun, useCats } from './cats';
import { loadPref, savePref } from './storage';
import useAppActive from './useAppActive';
import { useSaver } from './saver';
import Icon from './icons';
import { FadeIn, PressScale } from './motion';
import { DARK as C, F } from './theme';
import { getPrefs } from './prefs';
import usePoll from './usePoll';
import { canUnlock, unlockPc } from './unlock';
import { fromPc, LANG, T } from './lang';

const RENEW_MS = 8 * 60 * 1000;   // билет живёт 10 мин — продлеваем заранее
const RETRY_MS = 15 * 1000;       // продление не удалось — пробуем снова, пока билет ещё жив
const wsOrigin = (origin) => origin.replace(/^http/, 'ws');
// Адрес страницы экрана. Декодер видео браузер даёт только «безопасным» страницам, localhost к ним относится;
// сама страница лежит внутри приложения, с сети ничего не грузится.
const PAGE_ORIGIN = 'http://localhost';
const MAX_QUEUE = 40;             // ПК не отвечает — не копим нажатия на минуты вперёд

// Сетка кнопок: 4 ряда по 5, всё видно сразу, без прокрутки вбок
const KEYS = [
  [['Esc', 'esc'], ['Tab', 'tab'], ['Win', 'win'], ['⌫', 'backspace'], ['Enter', 'enter']],
  [['←', 'left'], ['↑', 'up'], ['↓', 'down'], ['→', 'right'], ['Del', 'delete']],
  [['Alt+Tab', 'alt+tab'], [T('Стол'), 'win+d'], [T('Язык'), 'alt+shift'], [T('Пробел'), 'space'], [T('Выделить'), 'ctrl+a']],
  [[T('Копир.'), 'ctrl+c'], [T('Вырезать'), 'ctrl+x'], [T('Вставить'), 'ctrl+v'], [LANG === 'en' ? 'Undo' : 'Отмена', 'ctrl+z'], [T('Сохр.'), 'ctrl+s']],
];
const KEY_NAMES = {
  'win+d': T('Свернуть всё (рабочий стол)'), 'ctrl+c': T('Копировать'), 'ctrl+z': LANG === 'en' ? 'Undo' : 'Отменить', 'alt+shift': T('Сменить язык'),
  'ctrl+a': T('Выделить всё'), 'ctrl+s': T('Сохранить'),
};

export default function ScreenScreen({ conn, onClose, onAuthError }) {
  const [session, setSession] = useState(null);     // { ticket, key } — билет и ключ сессии экрана
  const [pageReady, setPageReady] = useState(false);
  const [error, setError] = useState('');
  const [attempt, setAttempt] = useState(0);        // +1 — заново открыть экран после ошибки
  const [lost, setLost] = useState(false);          // команды не доходят до ПК
  const [mode, setMode] = useState(() => getPrefs().touch);
  const modeRef = useRef(mode);
  const [video, setVideo] = useState(false);
  const [typed, setTyped] = useState('');
  const typedRef = useRef('');
  const web = useRef(null);
  const { showCat } = useCats();
  // первый раз за запуск открыли клавиатуру — котик-печатник (сверху: снизу клавиатура)
  const onFocusInput = () => { if (!ScreenScreen.typedOnce) { ScreenScreen.typedOnce = true; showCat('typing', T('Печатаю лапками… ⌨️'), { top: true }); } };
  const queue = useRef(Promise.resolve());   // команды клавиатуры строго по очереди
  const pending = useRef(0);
  const gen = useRef(0);   // при обрыве связи накопленные нажатия выбрасываем, чтобы они не «допечатались» потом

  // Аппаратная «Назад» на Android закрывает экран управления, а не всё приложение
  useEffect(() => {
    const sub = BackHandler.addEventListener('hardwareBackPress', () => {
      if (fullRef.current) setFull(false); else onClose();   // «Назад» сначала выходит из полного экрана
      return true;
    });
    return () => sub.remove();
  }, [onClose]);

  // Пока открыта клавиатура, сетку кнопок прячем — картинке ПК больше места, видно, что печатаешь
  const [kbd, setKbd] = useState(false);
  useEffect(() => {
    const a = Keyboard.addListener('keyboardDidShow', () => setKbd(true));
    const b = Keyboard.addListener('keyboardDidHide', () => setKbd(false));
    return () => { a.remove(); b.remove(); };
  }, []);

  // Полный экран: телефон боком, только картинка ПК. Выход — кнопка в углу или «Назад».
  const [full, setFull] = useState(false);
  const fullRef = useRef(false);
  useEffect(() => {
    fullRef.current = full;
    ScreenOrientation.lockAsync(full ? ScreenOrientation.OrientationLock.LANDSCAPE : ScreenOrientation.OrientationLock.PORTRAIT_UP)
      .catch(() => { /* устройство не умеет — просто растянем */ });
  }, [full]);
  // ушли с экрана управления — вернуть обычную ориентацию
  useEffect(() => () => { ScreenOrientation.lockAsync(ScreenOrientation.OrientationLock.PORTRAIT_UP).catch(() => {}); }, []);

  // Сессия экрана: билет + ключ. Пока экран открыт — продлеваем билет заранее (ключ тот же,
  // картинка не перезагружается); билет пропал — берём новую сессию.
  useEffect(() => {
    let alive = true;
    let timer = null;
    setError('');
    setSession(null);
    async function start() {
      try {
        const r = await api.screenSession(conn);
        if (!alive) return;
        setSession({ ticket: r.ticket, key: r.key });
        timer = setTimeout(() => renew(r.ticket), RENEW_MS);
      } catch (e) {
        if (!alive) return;
        if (e.kind === 'auth') onAuthError?.();
        else setError(e.message);
      }
    }
    async function renew(t) {
      try {
        await api.screenRenew(conn, t);
        if (alive) timer = setTimeout(() => renew(t), RENEW_MS);
      } catch (e) {
        if (!alive) return;
        if (e.kind === 'auth') onAuthError?.();
        else if (e.kind === 'offline') timer = setTimeout(() => renew(t), RETRY_MS);
        else setAttempt((n) => n + 1);              // билет уже не продлить — новая сессия
      }
    }
    start();
    return () => { alive = false; clearTimeout(timer); };
  }, [conn, attempt, onAuthError]);

  const route = useRoute();
  const origin = originOf(conn, route);
  const thrifty = route.away && route.metered;      // мобильный интернет: картинка экономная


  // при ошибке страница закрывается — после «Повторить» она загрузится и сообщит о готовности заново
  useEffect(() => { if (error) setPageReady(false); }, [error]);

  // страница готова и сессия есть — даём ей адрес потока и ключ.
  // Свернули приложение — поток закрываем (ПК не снимает экран зря), вернулись — открываем снова.
  const active = useAppActive();
  useEffect(() => {
    if (!pageReady || !session) return;
    if (!active) { web.current?.injectJavaScript('window.nyxStop && window.nyxStop(); true;'); return; }
    web.current?.injectJavaScript(`window.nyxSetMode(${JSON.stringify(modeRef.current)}); window.nyxSetSens(${getPrefs().sens}); true;`);
    const url = `${wsOrigin(origin)}/api/screen/ws?t=${encodeURIComponent(session.ticket)}`;
    web.current?.injectJavaScript(`window.nyxStart(${JSON.stringify(url)}, ${JSON.stringify(session.key)}, ${fpsRef.current}, ${thrifty ? 0 : getPrefs().quality}); true;`);
  }, [pageReady, session, origin, active, thrifty]);

  // Картинки нет из-за замка (или запроса администратора — его с телефона не закрыть). Что именно, знает status:
  // спрашиваем его, только пока картинки нет
  const [shut, setShut] = useState(false);
  const [pc, setPc] = useState(null);
  const [note, setNote] = useState('');              // чем кончилось отпирание
  const [opening, setOpening] = useState(false);
  usePoll(useCallback(async (alive) => {
    const st = await api.status(conn);
    if (alive()) setPc(st);
  }, [conn]), 3000, shut && !error);
  const canOpen = shut && !error && canUnlock(conn, pc);
  async function openPc() {
    if (opening) return;
    setOpening(true);
    setNote('');
    try {
      const r = await unlockPc(conn, () => setNote(T('Открываю ПК…')));
      setNote(r ? fromPc(r.message) || T('ПК открыт') : '');
      if (r) setPc((p) => p && { ...p, locked: false });
    } catch (e) {
      setNote(e.message);
      if (e.kind === 'auth') onAuthError?.();
    }
    setOpening(false);
  }

  // «Плавность»: 15, 30 или 60 кадров. Запоминаем выбор. По умолчанию 15, а если ПК сжимает видео
  // видеокартой — 30: движение уже плавное, а батареи уходит заметно меньше, чем на 60 (60 — кнопкой).
  const [fps, setFps] = useState(15);
  const fpsRef = useRef(15);
  const touchedFps = useRef(false);
  const smooth = useRef(false);       // ПК сжимает видео видеокартой
  const savedFps = useRef(null);      // null — ещё не прочитали, 0 — человек не выбирал
  const saver = useSaver().on || thrifty;
  useEffect(() => {
    // экономия батареи или трафика: начинаем с 15 (и если Wi-Fi пропал посреди просмотра), поднять можно кнопкой
    if (saver) {
      touchedFps.current = false;        // экономия кончится — вернём выбранную плавность
      fpsRef.current = 15;
      setFps(15);
      web.current?.injectJavaScript('window.nyxSetFps && window.nyxSetFps(15); true;');
      return undefined;
    }
    let alive = true;
    loadPref('fps', 0).then((v) => {
      if (!alive) return;
      savedFps.current = v;
      if (!v && smooth.current) preferSmooth();
      if ((v !== 15 && v !== 30 && v !== 60) || touchedFps.current) return;   // уже переключили руками — не перебиваем
      fpsRef.current = v;
      setFps(v);
      // поток мог уже стартовать с 15 — сообщим странице (если ещё не стартовал, nyxStart возьмёт fpsRef)
      web.current?.injectJavaScript(`window.nyxSetFps && window.nyxSetFps(${v}); true;`);
    });
    return () => { alive = false; };
  }, [saver]);
  function preferSmooth() {
    smooth.current = true;            // настройка могла ещё не прочитаться — тогда вызовут снова
    if (saver || touchedFps.current || savedFps.current !== 0 || fpsRef.current === 30) return;
    fpsRef.current = 30;
    setFps(30);
    web.current?.injectJavaScript('window.nyxSetFps && window.nyxSetFps(30); true;');
  }
  function toggleFps() {
    touchedFps.current = true;
    const v = fps === 15 ? 30 : fps === 30 ? 60 : 15;    // 15 → 30 → 60 → 15
    fpsRef.current = v;
    setFps(v);
    savePref('fps', v);
    web.current?.injectJavaScript(`window.nyxSetFps(${v}); true;`);
  }

  // batch — часть одной правки текста: её шлём целиком, иначе на ПК сотрётся не всё
  const send = useCallback((cmd, batch) => {
    if (!batch && pending.current >= MAX_QUEUE) return;     // связи нет — лишнее не копим
    pending.current += 1;
    const mine = gen.current;
    queue.current = queue.current
      .then(() => (mine === gen.current ? api.input(conn, cmd) : null))
      .then(() => { if (mine === gen.current) setLost(false); })
      .catch((e) => {
        if (mine === gen.current) {
          gen.current += 1;
          typedRef.current = ''; setTyped('');      // набранное дошло не всё: дальше Backspace стёр бы на ПК чужой текст
        }
        setLost(true);
        if (e.kind === 'auth') onAuthError?.();
      })
      .finally(() => { pending.current -= 1; });
  }, [conn, onAuthError]);

  function switchMode(m) {
    setMode(m);
    modeRef.current = m;
    web.current?.injectJavaScript(`window.nyxSetMode(${JSON.stringify(m)}); true;`);
  }

  // Печать: в поле видно, что набрала; на ПК уходит только разница с прошлым состоянием.
  // Сравниваем по символам, а не по половинкам UTF-16: эмодзи стирается одним Backspace.
  function setTypedBoth(v) { typedRef.current = v; setTyped(v); }
  function onType(next) {
    if (pending.current >= MAX_QUEUE) { setTypedBoth(''); return; }       // ПК не успевает — в поле не должно быть того, чего нет на ПК
    const a = Array.from(typedRef.current);
    const b = Array.from(next);
    let common = 0;
    while (common < a.length && common < b.length && a[common] === b[common]) common++;
    const removed = a.length - common;
    for (let i = 0; i < removed; i++) send({ t: 'key', k: 'backspace' }, true);
    const added = b.slice(common).join('');
    if (added) send({ t: 'text', s: added }, true);
    // пасхалка: «мяу» или meow — вместо текста на ПК выскакивает котик (уже ушедшее «мяу» стираем)
    const cat = added && /(?:^|[^a-zа-яё])(мяу|meow)$/i.exec(next)?.[1].length;
    if (cat) {
      for (let i = 0; i < cat; i++) send({ t: 'key', k: 'backspace' }, true);
      setTypedBoth(Array.from(next).slice(0, -cat).join(''));
      showCat(randomFun(), T('Мяу! 🐾'), { top: true });
      return;
    }
    setTypedBoth(next);
  }

  // Enter: на ПК новая строка — поле начинаем с чистого листа, иначе Backspace сотрёт не то
  function enter() {
    send({ t: 'key', k: 'enter' });
    setTypedBoth('');
  }

  function onKeyPress(e) {
    if (e.nativeEvent.key === 'Backspace' && typed === '') send({ t: 'key', k: 'backspace' });
  }


  return (
    <KeyboardAvoidingView style={s.wrap} behavior={Platform.OS === 'ios' ? 'padding' : 'height'}>
      <StatusBar hidden={full} />
      {!full && <View style={s.top}>
        <PressScale style={s.round} onPress={onClose} scaleTo={0.88} accessibilityRole="button" accessibilityLabel={T('Назад')}><Icon name="back" color={C.text} /></PressScale>
        <View style={s.seg}>
          {[['pad', T('Тачпад')], ['touch', T('Касание')]].map(([k, label]) => (
            <Pressable key={k} onPress={() => switchMode(k)} style={[s.segItem, mode === k && s.segOn]}>
              <Text style={[s.segText, mode === k && { color: '#fff' }]}>{label}</Text>
            </Pressable>
          ))}
        </View>
        <View style={[s.dot, { backgroundColor: lost ? C.danger : video ? C.ok : C.dim }]}
              accessibilityLabel={lost ? T('Нет связи с ПК') : video ? T('Экран идёт') : T('Нет картинки')} />
      </View>}

      <View style={[s.screen, full && s.screenFull]}>
        {!error ? (
          <WebView
            ref={web}
            source={{ html: SCREEN_HTML, baseUrl: PAGE_ORIGIN }}
            style={{ backgroundColor: '#05030a' }}
            containerStyle={{ backgroundColor: '#05030a' }}
            originWhitelist={['*']}
            setSupportMultipleWindows={false}
            // страница своя и никуда не переходит; любые попытки уйти на другой адрес — отклоняем
            onShouldStartLoadWithRequest={(r) => r.url === 'about:blank' || r.url === PAGE_ORIGIN || r.url === `${PAGE_ORIGIN}/`}
            javaScriptEnabled
            onError={() => setError(T('Экран не открылся.'))}
            scrollEnabled={false}
            overScrollMode="never"
            setBuiltInZoomControls={false}
            onMessage={(e) => {
              try {
                const m = JSON.parse(e.nativeEvent.data);
                if (m.type === 'video') { setVideo(m.ok); if (m.ok) { setShut(false); setPc(null); setNote(''); } }
                else if (m.type === 'locked') setShut(true);
                else if (m.type === 'ready') setPageReady(true);
                else if (m.type === 'smooth') preferSmooth();
                else if (m.type === 'expired') setAttempt((n) => n + 1);
              } catch { /* не наше */ }
            }}
          />
        ) : (
          <View style={s.center}>
            {error ? (
              <>
                <Text style={s.error}>{error}</Text>
                <PressScale style={s.retry} onPress={() => setAttempt((n) => n + 1)} scaleTo={0.92} accessibilityRole="button">
                  <Text style={s.retryText}>{T('Повторить')}</Text>
                </PressScale>
              </>
            ) : <ActivityIndicator color={C.accent2} />}
          </View>
        )}
        {shut && !error && (canOpen || !!note) && (
          <View style={s.unlock} pointerEvents="box-none">
            {!!note && <Text style={s.note}>{note}</Text>}
            {canOpen && (
              <PressScale style={[s.unlockBtn, opening && { opacity: 0.6 }]} onPress={openPc} scaleTo={0.94} accessibilityRole="button"
                          accessibilityState={{ disabled: opening, busy: opening }}>
                <Icon name="unlock" color="#fff" size={20} />
                <Text style={s.unlockText}>{T('Отпереть')}</Text>
              </PressScale>
            )}
          </View>
        )}
        {!error && (
          <PressScale style={s.fps} onPress={toggleFps} scaleTo={0.9} accessibilityRole="button"
                      accessibilityLabel={T('Плавность: {0} кадров в секунду. Нажми, чтобы сменить', fps)}>
            <Text style={[s.fpsText, fps > 15 && { color: C.accent2 }]}>{fps} FPS</Text>
          </PressScale>
        )}
        {!error && (
          <PressScale style={s.expand} onPress={() => setFull((f) => !f)} scaleTo={0.88} accessibilityRole="button"
                      accessibilityLabel={full ? T('Свернуть экран') : T('Развернуть на весь экран')}>
            <Icon name={full ? 'shrink' : 'expand'} color="#fff" size={18} />
          </PressScale>
        )}
      </View>

      {!full && <>
      {/* видно 2 ряда, остальные — листнуть вниз: картинке ПК больше места */}
      {!kbd && <ScrollView style={s.keysBox} contentContainerStyle={s.keys} showsVerticalScrollIndicator persistentScrollbar
                           nestedScrollEnabled keyboardShouldPersistTaps="always">
        {KEYS.map((row, r) => (
          <View key={r} style={s.keyRow}>
            {row.map(([label, k]) => (
              <PressScale key={k} style={s.key} scaleTo={0.9} accessibilityRole="button" accessibilityLabel={KEY_NAMES[k] || label}
                          onPress={() => (k === 'enter' ? enter() : send({ t: 'key', k }))}>
                <Text style={s.keyText} numberOfLines={1} adjustsFontSizeToFit>{label}</Text>
              </PressScale>
            ))}
          </View>
        ))}
      </ScrollView>}

      <FadeIn style={s.inputRow}>
        <TextInput
          style={s.input}
          value={typed}
          onChangeText={onType}
          onKeyPress={onKeyPress}
          onFocus={onFocusInput}
          onSubmitEditing={enter}
          submitBehavior="submit"
          placeholder={T('Печатай: текст сразу идёт на ПК')}
          placeholderTextColor={C.dim}
          autoCorrect={false}
          autoCapitalize="none"
          returnKeyType="send"
          multiline={false}
        />
        {typed ? (
          <PressScale style={s.clear} onPress={() => setTypedBoth('')} scaleTo={0.88}>
            <Text style={s.clearText}>{T('Очистить')}</Text>
          </PressScale>
        ) : null}
      </FadeIn>
      </>}
    </KeyboardAvoidingView>
  );
}

const s = StyleSheet.create({
  retry: { marginTop: 14, backgroundColor: C.accent, borderRadius: 16, paddingHorizontal: 20, paddingVertical: 10 },
  retryText: { fontFamily: F.bold, color: '#fff', fontSize: 14 },
  // под надписью страницы «ПК заблокирован», которая стоит посередине
  unlock: { position: 'absolute', left: 16, right: 16, top: '58%', alignItems: 'center', gap: 10 },
  unlockBtn: { flexDirection: 'row', alignItems: 'center', gap: 8, backgroundColor: C.accent, borderRadius: 18, paddingHorizontal: 22, paddingVertical: 12 },
  unlockText: { fontFamily: F.bold, color: '#fff', fontSize: 16 },
  note: { fontFamily: F.medium, color: C.text, fontSize: 14, textAlign: 'center' },
  wrap: { flex: 1, backgroundColor: C.bg },
  screenFull: { marginHorizontal: 0, borderRadius: 0 },
  expand: { position: 'absolute', right: 10, top: 10, width: 38, height: 38, borderRadius: 19, alignItems: 'center',
            justifyContent: 'center', backgroundColor: 'rgba(10,6,20,0.6)', borderWidth: 1, borderColor: 'rgba(255,255,255,0.15)' },
  fps: { position: 'absolute', left: 10, top: 10, height: 30, paddingHorizontal: 10, borderRadius: 15, justifyContent: 'center',
         backgroundColor: 'rgba(10,6,20,0.6)', borderWidth: 1, borderColor: 'rgba(255,255,255,0.15)' },
  fpsText: { fontFamily: F.bold, color: '#fff', fontSize: 12 },
  top: { flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 16, paddingVertical: 10 },
  round: { width: 42, height: 42, borderRadius: 21, backgroundColor: C.card, borderWidth: 1, borderColor: C.line,
           alignItems: 'center', justifyContent: 'center' },
  seg: { flex: 1, flexDirection: 'row', backgroundColor: C.card, borderRadius: 22, borderWidth: 1, borderColor: C.line, padding: 4 },
  segItem: { flex: 1, alignItems: 'center', paddingVertical: 8, borderRadius: 18 },
  segOn: { backgroundColor: '#2A1D4A' },
  segText: { fontFamily: F.bold, fontSize: 14, color: C.muted },
  dot: { width: 10, height: 10, borderRadius: 5 },
  screen: { flex: 1, marginHorizontal: 10, borderRadius: 20, overflow: 'hidden', backgroundColor: '#05030a',
            borderWidth: 1, borderColor: C.line },
  center: { flex: 1, alignItems: 'center', justifyContent: 'center', padding: 24 },
  error: { fontFamily: F.medium, color: C.danger, textAlign: 'center' },
  // высота ровно на 2 ряда кнопок (42 + 7 + 42) + отступы
  // ровно 2 ряда: 6 + 50 + 8 + 50 + 6 = 120; третий начинается ниже края и не выглядывает
  keysBox: { flexGrow: 0, height: 120, marginTop: 6 },
  keys: { gap: 8, paddingHorizontal: 12, paddingTop: 6, paddingBottom: 8 },
  keyRow: { flexDirection: 'row', gap: 8 },
  key: { flex: 1, height: 50, alignItems: 'center', justifyContent: 'center', backgroundColor: C.card2, borderRadius: 13,
         borderWidth: 1, borderColor: C.line, paddingHorizontal: 4 },
  keyText: { fontFamily: F.bold, color: C.text, fontSize: 14 },
  inputRow: { flexDirection: 'row', alignItems: 'center', gap: 8, paddingHorizontal: 12, paddingBottom: 12 },
  input: { flex: 1, backgroundColor: C.card, borderWidth: 1, borderColor: C.line, borderRadius: 22, color: C.text,
           fontFamily: F.medium, fontSize: 16, paddingHorizontal: 18, paddingVertical: 12 },
  clear: { paddingHorizontal: 14, paddingVertical: 12, borderRadius: 22, backgroundColor: C.card2 },
  clearText: { fontFamily: F.bold, color: C.muted, fontSize: 13 },
});
