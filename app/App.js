// Шрифт Nunito — тот же, что в окне Nyx на ПК.
// Каждое начертание отдельно: общий импорт кладёт в приложение все 16
import { Nunito_400Regular } from '@expo-google-fonts/nunito/400Regular';
import { Nunito_600SemiBold } from '@expo-google-fonts/nunito/600SemiBold';
import { Nunito_700Bold } from '@expo-google-fonts/nunito/700Bold';
import { Nunito_900Black } from '@expo-google-fonts/nunito/900Black';
import { useFonts } from 'expo-font';
import { StatusBar } from 'expo-status-bar';
import { Component, useCallback, useEffect, useRef, useState } from 'react';
import { BackHandler, Pressable, StyleSheet, Text, View } from 'react-native';
import { SafeAreaProvider, SafeAreaView } from 'react-native-safe-area-context';
import ConnectScreen from './src/ConnectScreen';
import HomeScreen from './src/HomeScreen';
import ScreenScreen from './src/ScreenScreen';
import AppsScreen from './src/AppsScreen';
import SystemScreen from './src/SystemScreen';
import { DialogProvider } from './src/dialog';
import Icon from './src/icons';
import { CatProvider, WinterSnow } from './src/cats';
import SnowDrift, { snowHands } from './src/drift';
import EyesBackdrop from './src/eyes';
import { accentOf, Backdrop, catRoom, hasCat, Paws, PeekCat, touched, useSeason } from './src/seasons';
import { cleanOldPreviews } from './src/shots';
import { SaverProvider, useSaver } from './src/saver';
import AppLock from './src/AppLock';
import HomeEdit from './src/HomeEdit';
import { steamAnew, useSteamDone } from './src/steamDone';
import SettingsScreen from './src/SettingsScreen';
import FilesScreen from './src/FilesScreen';
import PluginScreen from './src/PluginScreen';
import { usePlugins } from './src/plugins';
import { useAlertsPref, useHeatAlerts } from './src/alerts';
import { useBackground } from './src/background';
import Incoming from './src/Incoming';
import { FadeIn, PressScale } from './src/motion';
import PcSheet from './src/PcSheet';
import { activePc, addPc, askKey, idOf, loadPcs, patchPc, pickPc, removePc, usePcs } from './src/pcs';
import { forgetSeen, sawPc } from './src/seen';
import { forgetPassword } from './src/unlock';
import { C, F, light } from './src/theme';
import { cameBack, fromPc, T } from './src/lang';
import { getPrefs, usePrefs } from './src/prefs';
import { stopTransfers } from './src/jobs';
import { api, clearPcFiles, onStatus } from './src/api';
import { useRemote } from './src/remote';
import { feedWidget, useShareTargets, useWidget } from './src/widget';
import { useUpdateCheck } from './src/updates';
import { WhatsNew } from './src/UpdateCard';

const TABS = [
  { key: 'home', label: T('Главная'), icon: 'home' },
  { key: 'apps', label: T('Программы'), icon: 'monitor' },
  { key: 'system', label: T('Система'), icon: 'pulse' },
  { key: 'more', label: T('Ещё'), icon: 'more' },
];

const LEAVE_MS = 2500;

// один раз при запуске: убрать временные кадры, оставшиеся от старых версий
cleanOldPreviews();
onStatus((c, st) => { feedWidget(c, st); sawPc(c); });

export default function App() {
  const [fontsLoaded, fontError] = useFonts({ Nunito_400Regular, Nunito_600SemiBold, Nunito_700Bold, Nunito_900Black });
  const { ready, list, active, main } = usePcs();
  const byId = (id) => (ready ? list.find((c) => idOf(c) === id) || null : undefined);
  const conn = byId(active);         // выбранный ПК: undefined — ещё читаем из памяти, null — нет подключения
  const [pcsOpen, setPcsOpen] = useState(false);            // список ПК
  const [adding, setAdding] = useState(false);              // подключаем ещё один ПК
  const addingRef = useRef(false);
  useEffect(() => { addingRef.current = adding; }, [adding]);
  const [tab, setTab] = useState(cameBack ? 'more' : 'home');
  const [settingsOpen, setSettingsOpen] = useState(cameBack);   // «Ещё» → «Настройки»
  const season = useSeason();
  const [room, setRoom] = useState(null);                   // сколько пустого места под плитками главной; null — ещё не измерено
  const [homeEdit, setHomeEdit] = useState(false);           // настройка главного экрана
  const [filesOpen, setFilesOpen] = useState(false);         // «Ещё» → «Файлы»
  const closeFiles = useCallback(() => setFilesOpen(false), []);
  const [shared, setShared] = useState(null);               // прислали через «Поделиться» — «Файлы» предложат отправить
  const tookShared = useCallback(() => setShared(null), []);
  const [pluginOpen, setPluginOpen] = useState(null);       // «Ещё» → плагин ПК (если на ПК они есть)
  const closePlugin = useCallback(() => setPluginOpen(null), []);
  const [screenOpen, setScreenOpen] = useState(false);
  // когда ПК выключится по таймеру — живёт здесь, а не на главной, чтобы «Отменить» не терялось при смене вкладки
  const [shutdownAt, setShutdownAt] = useState(null);

  const [alertsOn, setAlertsOn] = useAlertsPref();
  useHeatAlerts(conn, alertsOn);
  useSteamDone(conn);
  useBackground(conn, alertsOn);
  useUpdateCheck();
  const plugins = usePlugins(conn, usePrefs().pluginNotes, tab === 'more');

  useEffect(() => { loadPcs(); }, []);

  // «Назад» на Android: с других вкладок — на главную; с главной — как обычно (выйти)
  useEffect(() => {
    const sub = BackHandler.addEventListener('hardwareBackPress', () => {
      if (adding) return false;                          // у экрана подключения своя «Назад»
      if (settingsOpen && tab === 'more') { setSettingsOpen(false); return true; }
      if (tab === 'more' && !screenOpen && (filesOpen || pluginOpen)) return false;     // у них своя «Назад»
      if (conn && !conn.needsKey && !screenOpen && tab !== 'home') { setTab('home'); return true; }
      return false;
    });
    return () => sub.remove();
  }, [conn, screenOpen, tab, settingsOpen, filesOpen, pluginOpen, adding]);

  // другой ПК — всё, что относилось к прежнему, закрываем
  const fresh = useCallback(() => {
    stopTransfers();
    clearPcFiles();
    setAdding(false); setPcsOpen(false); setScreenOpen(false);
    setSettingsOpen(false); setFilesOpen(false); setPluginOpen(null); setHomeEdit(false);
    setShutdownAt(null);
    setTab('home');
  }, []);
  const choosePc = useCallback((id) => {
    const was = activePc();
    if (was && idOf(was) === id) { setAdding(false); return; }
    fresh();
    pickPc(id);
    const now = activePc();
    if (now) steamAnew(now);
  }, [fresh]);
  // left — экран подключения закрыли, не дождавшись: ПК уже запомнил телефон, поэтому в список берём, но не переключаемся
  const onConnected = useCallback(async (c, left) => {
    const same = activePc()?.pcPk === c.pcPk;
    if (!left) fresh();
    const old = await addPc(c, !left);
    if (!same && !left) steamAnew(c);
    for (const o of old) {
      // ПК уже был подключён: пусть уберёт прежнюю запись о телефоне; ключ у ПК другой — и пароль Windows под него не годится
      if (o.pcPk !== c.pcPk) forgetPassword(o); else if (!o.needsKey && o.deviceId !== c.deviceId) api.leave(o).catch(() => {});
    }
  }, [fresh]);

  // Ключ перестал подходить (например, на ПК его сменили) — снова экран подключения.
  const dev = conn?.deviceId;
  const onAuthError = useCallback(() => {
    if (activePc()?.deviceId === dev) setScreenOpen(false);
    askKey(dev);
  }, [dev]);

  // узнали о ПК новое (адрес, номер для связи не из дома) — запоминаем
  const onHostChange = useCallback((host) => patchPc(dev, { host }), [dev]);
  useRemote(conn, patchPc, api.remoteHello);
  useWidget(byId(main));
  useShareTargets(ready, list, active);

  const openFiles = useCallback(() => { setSettingsOpen(false); setPluginOpen(null); setFilesOpen(true); setTab('more'); }, []);
  const openShared = useCallback((id, got) => {
    choosePc(id);              // тот же самый — ничего не меняет
    setScreenOpen(false); setPcsOpen(false); setHomeEdit(false);
    setShared(got);
    openFiles();
  }, [choosePc, openFiles]);
  // «Ещё» ещё раз — к её началу; с других вкладок возвращаемся туда, где были, если в настройках не выбрано иначе
  const openTab = (key) => {
    if (key === 'more' && (tab === 'more' || getPrefs().moreFresh)) { setSettingsOpen(false); setFilesOpen(false); setPluginOpen(null); }
    setTab(key);
    setHomeEdit(false);
  };
  const openEdit = useCallback(() => { setTab('home'); setHomeEdit(true); }, []);
  const closeEdit = useCallback(() => setHomeEdit(false), []);
  const openSystem = useCallback(() => setTab('system'), []);
  const closeScreen = useCallback(() => setScreenOpen(false), []);

  const openPcs = useCallback(() => setPcsOpen(true), []);
  const stopAdding = useCallback(() => setAdding(false), []);
  const closePcs = useCallback(() => setPcsOpen(false), []);

  async function forget(id = active) {
    const c = byId(id), here = id === active;
    if (!c) return;
    if (here) stopTransfers();
    // пусть ПК уберёт телефон из своего списка; не отвечает — отключаемся и без него
    const left = api.leave(c).catch(() => {});
    if (here) await Promise.race([left, new Promise((done) => setTimeout(done, LEAVE_MS))]);
    // пока ждали, могли выбрать другой ПК или добавлять новый — его экраны не трогаем
    if (here && idOf(activePc() || c) === id && !addingRef.current) fresh();
    await removePc(id).catch(() => {});
    forgetSeen(c);
    await forgetPassword(c);            // пароль Windows без ПК не нужен
    const next = activePc();
    if (here && next) steamAnew(next);
  }

  const peek = hasCat(season) && room >= catRoom(season) && tab === 'home' && !homeEdit;
  // шрифт не загрузился — не висим на пустом экране, показываем системным
  if ((!fontsLoaded && !fontError) || conn === undefined) return <View style={{ flex: 1, backgroundColor: C.bg }} />;

  return (
    <SafeAreaProvider>
     <StatusBar style={light && !screenOpen ? 'dark' : 'light'} />
     <AppLock>
     <SaverProvider>
     <DialogProvider>
     <WhatsNew />
     {conn && !conn.needsKey && <Incoming list={list} active={active} onOpen={openShared} />}
     <CatProvider shake={!screenOpen}>
      <Guard onForget={() => forget()}>
      <SafeAreaView style={s.root} edges={['top', 'bottom']} onTouchStart={touched} {...snowHands}>
        {!screenOpen && <Season free={(tab === 'home' && !homeEdit && room) || 0} />}
        {!conn || conn.needsKey || adding ? (
          <ConnectScreen key={adding ? 'add' : active} initial={conn} known={list} onConnected={onConnected} onPick={choosePc} onBack={adding ? stopAdding : undefined} />
        ) : screenOpen ? (
          <ScreenScreen key={active} conn={conn} onClose={closeScreen} onAuthError={onAuthError} />
        ) : (
          <>
            <View key={active} style={{ flex: 1 }}>
              {peek && <PeekCat key={season} season={season} />}
              {tab === 'home' && homeEdit && <HomeEdit onBack={closeEdit} />}
              {tab === 'home' && !homeEdit && <HomeScreen conn={conn} onOpenSystem={openSystem} onOpenFiles={openFiles} onEdit={openEdit} onOpenScreen={() => setScreenOpen(true)} onAuthError={onAuthError} onHostChange={onHostChange} onOpenPcs={openPcs} onPickPc={choosePc}
                                              shutdownAt={shutdownAt} setShutdownAt={setShutdownAt} onRoom={setRoom} />}
              {tab === 'apps' && <AppsScreen conn={conn} onAuthError={onAuthError} />}
              {tab === 'system' && <SystemScreen conn={conn} onAuthError={onAuthError} />}
              {tab === 'more' && settingsOpen && <SettingsScreen conn={conn} onBack={() => setSettingsOpen(false)} onEditHome={openEdit} alertsOn={alertsOn} setAlertsOn={setAlertsOn} plugins={plugins.length > 0} />}
              {tab === 'more' && filesOpen && <FilesScreen conn={conn} onBack={closeFiles} incoming={shared} onIncoming={tookShared} />}
              {tab === 'more' && pluginOpen && <PluginScreen conn={conn} plugin={pluginOpen} onBack={closePlugin} />}
              {tab === 'more' && !settingsOpen && !filesOpen && !pluginOpen && (
                <Soon title={T('Ещё')} text="">
                  <PressScale style={s.menuItem} scaleTo={0.97} onPress={() => setFilesOpen(true)} accessibilityRole="button">
                    <Icon name="folder" color={C.accent2} />
                    <Text style={s.menuText}>{T('Файлы')}</Text>
                    <Icon name="chevron" color={C.dim} size={20} />
                  </PressScale>
                  {plugins.map((p) => (
                    <PressScale key={p.id} style={s.menuItem} scaleTo={0.97} onPress={() => setPluginOpen(p)} accessibilityRole="button">
                      <Icon name={p.icon === 'box' || p.icon === 'puzzle' ? p.icon : 'puzzle'} color={C.accent2} />
                      <View style={{ flex: 1 }}>
                        <Text style={[s.menuText, { flex: 0 }]}>{p.title}</Text>
                        {p.subtitle ? <Text style={s.menuSub} numberOfLines={1}>{fromPc(p.subtitle)}</Text> : null}
                      </View>
                      <Icon name="chevron" color={C.dim} size={20} />
                    </PressScale>
                  ))}
                  <PressScale style={s.menuItem} scaleTo={0.97} onPress={() => setSettingsOpen(true)} accessibilityRole="button">
                    <Icon name="gear" color={C.accent2} />
                    <Text style={s.menuText}>{T('Настройки')}</Text>
                    <Icon name="chevron" color={C.dim} size={20} />
                  </PressScale>
                  <Pressable style={s.forget} onPress={() => forget()}>
                    <Text style={s.forgetText}>{T('Отключиться от ПК')}</Text>
                  </Pressable>
                </Soon>
              )}
            </View>
            <View style={s.nav}>
              {TABS.map((t) => {
                const on = tab === t.key;
                return (
                  <PressScale key={t.key} style={s.navItem} scaleTo={0.88} onPress={() => openTab(t.key)}
                              accessibilityRole="tab" accessibilityState={{ selected: on }} accessibilityLabel={t.label}>
                    <Icon name={t.icon} color={on ? accentOf(season) || C.accent2 : C.navIdle} />
                    <Text style={[s.navText, on && { color: C.text }]}>{t.label}</Text>
                  </PressScale>
                );
              })}
              {peek && <Paws />}
              {(season === 'winter' || (season === 'frost' && room !== null && !peek)) && tab === 'home' && !homeEdit && <Drift />}
            </View>
            {pcsOpen && <PcSheet onClose={closePcs} onPick={choosePc} onAdd={() => setAdding(true)} onRemove={forget} />}
          </>
        )}
      </SafeAreaView>
      </Guard>
     </CatProvider>
     </DialogProvider>
     </SaverProvider>
     </AppLock>
    </SafeAreaProvider>
  );
}

// Экран упал (например, ПК прислал не то): вместо закрытия приложения — выбор, что делать дальше.
class Guard extends Component {
  state = { bad: false };
  static getDerivedStateFromError() { return { bad: true }; }
  render() {
    if (!this.state.bad) return this.props.children;
    const again = () => this.setState({ bad: false });
    return (
      <SafeAreaView style={[s.root, { padding: 24, justifyContent: 'center' }]}>
        <Text style={s.soonTitle}>{T('Что-то сломалось')}</Text>
        <Text style={s.soonText}>{T('Этот экран не открылся. Попробуй ещё раз, а если не поможет — отключись от ПК и подключись заново.')}</Text>
        <PressScale style={s.menuItem} onPress={again} accessibilityRole="button"><Text style={s.menuText}>{T('Ещё раз')}</Text></PressScale>
        <Pressable style={s.forget} onPress={() => this.props.onForget().then(again)}><Text style={s.forgetText}>{T('Отключиться от ПК')}</Text></Pressable>
      </SafeAreaView>
    );
  }
}

// снег не идёт в режиме экономии и если в телефоне выключены анимации
function Season({ free }) {
  const { still } = useSaver();
  const season = useSeason();
  if (hasCat(season)) return <><Backdrop season={season} free={free} />{season === 'frost' && !still && <WinterSnow />}</>;
  if (season === 'eyes') return <EyesBackdrop free={free} />;
  return season === 'winter' && !still ? <WinterSnow /> : null;
}

// сугроб на нижней панели; в экономии нет и его
function Drift() {
  return useSaver().still ? null : <SnowDrift />;
}

function Soon({ title, text, children }) {
  return (
    <FadeIn style={{ flex: 1, padding: 20 }}>
      <Text style={s.soonTitle}>{title}</Text>
      {text ? <Text style={s.soonText}>{text}</Text> : null}
      {children}
    </FadeIn>
  );
}

const s = StyleSheet.create({
  root: { flex: 1, backgroundColor: C.bg },
  nav: { flexDirection: 'row', marginHorizontal: 16, marginBottom: 10, height: 68, borderRadius: 34,
         backgroundColor: C.nav, borderWidth: 1, borderColor: C.line, alignItems: 'center' },
  navItem: { flex: 1, alignItems: 'center', gap: 3 },
  navText: { fontFamily: F.bold, fontSize: 11, color: C.navIdle },
  soonTitle: { fontFamily: F.black, fontSize: 26, color: C.text, marginVertical: 12 },
  soonText: { fontFamily: F.regular, fontSize: 15, color: C.muted, lineHeight: 22 },
  menuItem: { flexDirection: 'row', alignItems: 'center', gap: 12, marginTop: 20, padding: 16, borderRadius: 20,
              backgroundColor: C.card, borderWidth: 1, borderColor: C.line },
  menuText: { flex: 1, fontFamily: F.bold, color: C.text, fontSize: 16 },
  menuSub: { fontFamily: F.medium, color: C.dim, fontSize: 12, marginTop: 1 },
  forget: { marginTop: 24, padding: 14, borderRadius: 18, borderWidth: 1, borderColor: C.line, alignItems: 'center' },
  forgetText: { fontFamily: F.bold, color: C.danger },
});
