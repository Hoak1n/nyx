// Вкладка «Программы» — лаунчер. Сверху карточка Steam «веером» (за значком — обложки последних игр),
// нажатие раскрывает полку игр. Ниже сетка закреплённых программ с их иконками с ПК и «+».
// Нажатие — открыть на ПК, долгое нажатие — убрать. Список закреплённых хранится на телефоне.
import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { BackHandler, Dimensions, Image, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { api } from './api';
import usePoll, { keep } from './usePoll';
import { useDialog } from './dialog';
import Icon from './icons';
import { FadeIn, PressScale, Toast } from './motion';
import { useAppIcon, useGameCover } from './pcImages';
import { listName } from './pcs';
import { loadData, saveData } from './storage';
import { C, DARK, F } from './theme';
import { fromPc, T } from './lang';

const PAD = 20;
const GAP = 12;
const COLS = 3;
const cellW = () => Math.floor((Dimensions.get('window').width - PAD * 2 - GAP * (COLS - 1)) / COLS);
// при первом заходе закрепляем то, что обычно нужно, если оно установлено
const STARTERS = ['discord', 'spotify', 'telegram', 'firefox', 'google chrome', 'obs studio'];

// ---------- маленькие кирпичики ----------
export const AppIcon = memo(function AppIcon({ conn, id, size }) {
  const uri = useAppIcon(conn, id);
  return uri
    ? <Image source={{ uri }} style={{ width: size, height: size }} fadeDuration={150} />
    : <View style={[s.iconStub, { width: size, height: size, borderRadius: size / 4 }]} />;
});

export const Cover = memo(function Cover({ conn, game, style }) {
  const uri = useGameCover(conn, game.id);
  return (
    <View style={[s.cover, style]}>
      {uri ? <Image source={{ uri }} style={StyleSheet.absoluteFill} fadeDuration={150} />
        : <Text style={s.coverName} numberOfLines={3}>{game.name}</Text>}
      {game.update != null && (
        <View style={s.upd}>
          <Text style={s.updText}>{T('Обновляется {0}%', game.update)}</Text>
          <View style={s.updBar}><View style={[s.updFill, { width: `${game.update}%` }]} /></View>
        </View>
      )}
    </View>
  );
});

function Header({ title, onBack }) {
  return (
    <View style={s.head}>
      {onBack && (
        <PressScale style={s.back} scaleTo={0.88} onPress={onBack} accessibilityRole="button" accessibilityLabel={T('Назад')}>
          <Icon name="back" color={C.text} />
        </PressScale>
      )}
      <Text style={s.title}>{title}</Text>
    </View>
  );
}

// ---------- карточка Steam: значок и «веер» обложек ----------
function SteamCard({ conn, games, onPress }) {
  const fan = games.slice(0, 3);
  return (
    <PressScale style={s.steam} scaleTo={0.97} onPress={onPress} accessibilityRole="button"
                accessibilityLabel={T('Steam, {0} игр', games.length)}>
      <View style={s.steamLeft}>
        <AppIcon conn={conn} id="steam" size={44} />
        <Text style={s.steamTitle}>Steam</Text>
        <Text style={s.steamSub}>{games.length ? T('{0} игр · недавние', games.length) : T('игры не найдены')}</Text>
      </View>
      <View style={s.fan} pointerEvents="none">
        {fan.map((g, i) => (
          <Cover key={g.id} conn={conn} game={g} style={[s.fanCard, {
            right: (fan.length - 1 - i) * 30,
            zIndex: i,
            transform: [{ rotate: `${(i - (fan.length - 1) / 2) * 9}deg` }, { translateY: Math.abs(i - (fan.length - 1) / 2) * 6 }],
          }]} />
        ))}
      </View>
    </PressScale>
  );
}

// ---------- полка игр Steam ----------
function SteamShelf({ conn, games, onBack, onLaunch, onOpenSteam }) {
  const w = cellW();
  return (
    <FadeIn style={{ flex: 1 }}>
      <ScrollView contentContainerStyle={s.page} showsVerticalScrollIndicator={false}>
        <Header title="Steam" onBack={onBack} />
        <PressScale style={s.openSteam} scaleTo={0.97} onPress={onOpenSteam} accessibilityRole="button">
          <AppIcon conn={conn} id="steam" size={28} />
          <Text style={s.openSteamText}>{T('Открыть Steam')}</Text>
        </PressScale>
        <Text style={s.section}>{T('Игры')}</Text>
        <View style={s.grid}>
          {games.map((g) => (
            <PressScale key={g.id} style={{ width: w }} scaleTo={0.95} onPress={() => onLaunch(g)}
                        accessibilityRole="button" accessibilityLabel={T('Запустить {0}', g.name)}>
              <Cover conn={conn} game={g} style={{ width: w, height: Math.round(w * 1.5) }} />
              <Text style={s.cellName} numberOfLines={2}>{g.name}</Text>
            </PressScale>
          ))}
        </View>
        {!games.length && <Text style={s.empty}>{T('Установленных игр не нашла')}</Text>}
      </ScrollView>
    </FadeIn>
  );
}

// ---------- выбор программы для закрепления ----------
function AddApp({ conn, pinned, onBack, onPick }) {
  const [list, setList] = useState(null);
  const [q, setQ] = useState('');
  usePoll(useCallback(async (on) => { const r = await api.launcherList(conn); if (on()) setList(r.apps); }, [conn]), 0);
  const have = useMemo(() => new Set(pinned.map((p) => p.id)), [pinned]);
  const shown = (list || []).filter((a) => a.name.toLowerCase().includes(q.trim().toLowerCase()));
  return (
    <FadeIn style={{ flex: 1 }}>
      <View style={[s.page, { paddingBottom: 0 }]}>
        <Header title={T('Добавить')} onBack={onBack} />
        <TextInput style={s.search} value={q} onChangeText={setQ} placeholder={T('Найти программу')}
                   placeholderTextColor={C.dim} autoCorrect={false} />
      </View>
      <ScrollView contentContainerStyle={[s.page, { paddingTop: 12 }]} keyboardShouldPersistTaps="handled">
        <View style={s.list}>
          {!list && <Text style={s.empty}>{T('Смотрю, что установлено на ПК…')}</Text>}
          {list && !shown.length && <Text style={s.empty}>{T('Ничего не нашла')}</Text>}
          {shown.slice(0, 80).map((a) => (
            <PressScale key={a.id} style={s.pickRow} scaleTo={0.98} onPress={() => onPick(a)} disabled={have.has(a.id)}
                        accessibilityRole="button" accessibilityLabel={T('Добавить {0}', a.name)}>
              <AppIcon conn={conn} id={a.id} size={32} />
              <Text style={s.pickName} numberOfLines={1}>{a.name}</Text>
              {have.has(a.id) ? <Text style={s.pickDone}>✓</Text> : <Text style={s.pickAdd}>＋</Text>}
            </PressScale>
          ))}
        </View>
      </ScrollView>
    </FadeIn>
  );
}

// ---------- поиск: игры и программы ПК в одном списке ----------
function Results({ conn, q, games, apps, onGame, onApp, picked }) {
  const needle = q.trim().toLowerCase();
  const g = games.filter((x) => x.name.toLowerCase().includes(needle)).slice(0, picked ? 40 : 8);
  const a = (apps || []).filter((x) => x.name.toLowerCase().includes(needle)).slice(0, picked ? 80 : 30);
  return (
    <View style={s.list}>
      {g.map((x) => (
        <PressScale key={`g${x.id}`} style={s.pickRow} scaleTo={0.98} onPress={() => onGame(x)} accessibilityRole="button">
          <Cover conn={conn} game={{ id: x.id, name: '' }} style={{ width: 32, height: 48, borderRadius: 6, padding: 0 }} />
          <Text style={s.pickName} numberOfLines={1}>{x.name}</Text>
          <Text style={s.kind}>{T('игра')}</Text>
          {picked ? <Text style={picked(x, true) ? s.pickDone : s.pickAdd}>{picked(x, true) ? '✓' : '＋'}</Text> : null}
        </PressScale>
      ))}
      {a.map((x) => (
        <PressScale key={x.id} style={s.pickRow} scaleTo={0.98} onPress={() => onApp(x)} accessibilityRole="button">
          <AppIcon conn={conn} id={x.id} size={32} />
          <Text style={s.pickName} numberOfLines={1}>{x.name}</Text>
          {picked ? <Text style={picked(x, false) ? s.pickDone : s.pickAdd}>{picked(x, false) ? '✓' : '＋'}</Text> : null}
        </PressScale>
      ))}
      {apps === null && <Text style={s.empty}>{T('Ищу…')}</Text>}
      {apps !== null && !g.length && !a.length && <Text style={s.empty}>{T('Ничего не нашла')}</Text>}
    </View>
  );
}

// ---------- выбор любимого для главного экрана ----------
export function PickFavs({ conn, favs, onChange, onBack }) {
  const [games, setGames] = useState([]);
  const [apps, setApps] = useState(null);
  const [q, setQ] = useState('');
  usePoll(useCallback(async (on) => { const r = await api.games(conn); if (on()) setGames(r.games); }, [conn]), 0);
  usePoll(useCallback(async (on) => { const r = await api.launcherList(conn); if (on()) setApps(r.apps); }, [conn]), 0);
  useEffect(() => {
    const sub = BackHandler.addEventListener('hardwareBackPress', () => { onBack(); return true; });
    return () => sub.remove();
  }, [onBack]);
  const add = (x, game) => {
    const has = favs.some((f) => f.id === x.id && !!f.game === game);
    onChange(has ? favs.filter((f) => !(f.id === x.id && !!f.game === game)) : [...favs, game ? { id: x.id, name: x.name, game } : { id: x.id, name: x.name }]);
  };
  return (
    <FadeIn style={{ flex: 1 }}>
      <View style={[s.page, { paddingBottom: 0 }]}>
        <Header title={T('Любимое')} onBack={onBack} />
        <TextInput style={s.search} value={q} onChangeText={setQ} placeholder={T('Найти программу или игру')}
                   placeholderTextColor={C.dim} autoCorrect={false} />
      </View>
      <ScrollView contentContainerStyle={[s.page, { paddingTop: 12 }]} keyboardShouldPersistTaps="handled">
        <Results conn={conn} q={q} games={games} apps={apps} onGame={(x) => add(x, true)} onApp={(x) => add(x, false)}
                 picked={(x, game) => favs.some((f) => f.id === x.id && !!f.game === game)} />
      </ScrollView>
    </FadeIn>
  );
}

// ---------- сама вкладка ----------
export default function AppsScreen({ conn, onAuthError }) {
  const [view, setView] = useState('grid');          // grid | steam | add
  const [games, setGames] = useState([]);
  const [pinned, setPinned] = useState(null);
  const [toast, setToast] = useState('');
  const [q, setQ] = useState('');
  const [all, setAll] = useState(null);             // все программы ПК — грузим, когда начали искать
  const toastTimer = useRef(null);
  const ask = useDialog();

  usePoll(useCallback(async (on) => { const r = await api.launcherList(conn); if (on()) setAll(r.apps); }, [conn]), 0, !!q.trim() && !all);

  useEffect(() => () => clearTimeout(toastTimer.current), []);
  const showToast = useCallback((t) => {
    setToast(t);
    clearTimeout(toastTimer.current);
    toastTimer.current = setTimeout(() => setToast(''), 2600);
  }, []);
  const fail = useCallback((e) => { if (e.kind === 'auth') onAuthError(); else showToast(e.message); }, [onAuthError, showToast]);

  // список игр; пока открыта полка Steam — обновляем раз в 5 с (видно, как идёт загрузка)
  usePoll(useCallback(async (alive) => {
    const r = await api.games(conn);
    if (alive()) setGames(keep(r.games));
  }, [conn]), view === 'steam' ? 5000 : 0);

  // закреплённые: из памяти телефона; при самом первом заходе — подберём знакомые программы
  useEffect(() => {
    let alive = true;
    loadData(listName(conn, 'pinned'), null).then(async (saved) => {
      if (Array.isArray(saved)) { if (alive) setPinned(saved); return; }
      try {
        const { apps } = await api.launcherList(conn);
        const start = STARTERS.map((n) => apps.find((a) => a.name.toLowerCase() === n)).filter(Boolean).slice(0, 5)
          .map((a) => ({ id: a.id, name: a.name }));
        if (!alive) return;
        setPinned(start);
        saveData(listName(conn, 'pinned'), start);
      } catch {
        if (alive) setPinned([]);   // ПК не ответил — пустой список, но не запоминаем: в другой раз подберём
      }
    });
    return () => { alive = false; };
  }, [conn]);

  const savePinned = useCallback((next) => {
    setPinned(next);
    saveData(listName(conn, 'pinned'), next).then((ok) => { if (!ok) showToast(T('Не получилось сохранить список')); });
  }, [conn, showToast]);

  // «Назад» телефона: из полки/добавления — обратно в сетку
  useEffect(() => {
    if (view === 'grid') return undefined;
    const sub = BackHandler.addEventListener('hardwareBackPress', () => { setView('grid'); return true; });
    return () => sub.remove();
  }, [view]);

  const openApp = useCallback(async (id) => {
    try { showToast(fromPc((await api.openApp(conn, id)).message)); } catch (e) { fail(e); }
  }, [conn, showToast, fail]);

  const launch = useCallback(async (g) => {
    const k = await ask({
      title: T('Запустить {0}?', g.name), text: T('Игра откроется на ПК через Steam.'),
      buttons: [{ key: 'no', text: T('Не надо') }, { key: 'yes', text: T('Запустить'), primary: true }],
    });
    if (k !== 'yes') return;
    try { showToast(fromPc((await api.launchGame(conn, g.id)).message)); } catch (e) { fail(e); }
  }, [ask, conn, showToast, fail]);

  const askRemove = useCallback(async (app) => {
    const k = await ask({
      title: T('Убрать {0}?', app.name), text: T('Из списка на телефоне. С ПК ничего не удалится.'),
      buttons: [{ key: 'no', text: T('Оставить') }, { key: 'yes', text: T('Убрать'), danger: true }],
    });
    if (k === 'yes') savePinned(pinned.filter((p) => p.id !== app.id));
  }, [ask, pinned, savePinned]);

  const toastView = <Toast text={toast} style={s.toast} textStyle={s.toastText} TextComponent={Text} />;
  if (view === 'steam') {
    return (
      <View style={{ flex: 1 }}>
        <SteamShelf conn={conn} games={games} onBack={() => setView('grid')} onLaunch={launch}
                    onOpenSteam={() => openApp('steam')} />
        {toastView}
      </View>
    );
  }
  if (view === 'add') {
    return (
      <View style={{ flex: 1 }}>
        <AddApp conn={conn} pinned={pinned || []} onBack={() => setView('grid')}
                onPick={(a) => { savePinned([...(pinned || []), { id: a.id, name: a.name }]); showToast(T('{0} добавлен', a.name)); }} />
        {toastView}
      </View>
    );
  }

  const w = cellW();
  return (
    <FadeIn style={{ flex: 1 }}>
      <ScrollView contentContainerStyle={s.page} showsVerticalScrollIndicator={false}>
        <Header title={T('Программы')} />
        <TextInput style={[s.search, { marginBottom: 14 }]} value={q} onChangeText={setQ} placeholder={T('Найти программу или игру')}
                   placeholderTextColor={C.dim} autoCorrect={false} returnKeyType="search" />
        {q.trim() ? <Results conn={conn} q={q} games={games} apps={all} onGame={launch} onApp={(a) => openApp(a.id)} /> : <>
        <SteamCard conn={conn} games={games} onPress={() => setView('steam')} />
        <View style={[s.grid, { marginTop: 18 }]}>
          {(pinned || []).map((a) => (
            <PressScale key={a.id} style={[s.cell, { width: w }]} scaleTo={0.93} onPress={() => openApp(a.id)}
                        onLongPress={() => askRemove(a)} delayLongPress={380}
                        accessibilityRole="button" accessibilityLabel={T('Открыть {0}', a.name)}
                        accessibilityHint={T('Долгое нажатие — убрать')}>
              <AppIcon conn={conn} id={a.id} size={52} />
              <Text style={s.cellLabel} numberOfLines={2}>{a.name}</Text>
            </PressScale>
          ))}
          <PressScale style={[s.cell, s.addCell, { width: w }]} scaleTo={0.93} onPress={() => setView('add')}
                      disabled={pinned === null}
                      accessibilityRole="button" accessibilityLabel={T('Добавить программу')}>
            <Text style={s.plus}>＋</Text>
            <Text style={[s.cellLabel, { color: C.muted }]}>{T('Добавить')}</Text>
          </PressScale>
        </View>
        {pinned && pinned.length > 0 && <Text style={s.hint}>{T('Долгое нажатие на карточку — убрать её.')}</Text>}
        </>}
      </ScrollView>
      {toastView}
    </FadeIn>
  );
}

const s = StyleSheet.create({
  page: { padding: PAD, paddingBottom: 40 },
  head: { flexDirection: 'row', alignItems: 'center', gap: 12, marginVertical: 12 },
  back: { width: 40, height: 40, borderRadius: 20, backgroundColor: C.card2, alignItems: 'center', justifyContent: 'center' },
  title: { fontFamily: F.black, fontSize: 26, color: C.text },
  section: { fontFamily: F.black, color: C.text, fontSize: 19, marginTop: 22, marginBottom: 12 },
  grid: { flexDirection: 'row', flexWrap: 'wrap', gap: GAP },
  iconStub: { backgroundColor: C.card2 },

  steam: { height: 150, borderRadius: 26, backgroundColor: C.card, borderWidth: 1, borderColor: C.line, overflow: 'hidden',
           flexDirection: 'row', alignItems: 'center', paddingLeft: 20 },
  steamLeft: { gap: 4, zIndex: 5 },
  steamTitle: { fontFamily: F.black, color: C.text, fontSize: 22, marginTop: 6 },
  steamSub: { fontFamily: F.medium, color: C.muted, fontSize: 13 },
  fan: { position: 'absolute', right: 26, top: 18, width: 160, height: 120 },
  fanCard: { position: 'absolute', top: 0, width: 76, height: 114, borderRadius: 12, borderWidth: 2, borderColor: C.bg },

  cover: { borderRadius: 14, overflow: 'hidden', backgroundColor: C.card2, justifyContent: 'flex-end', padding: 8 },
  coverName: { fontFamily: F.bold, color: C.muted, fontSize: 11 },
  cellName: { fontFamily: F.bold, color: C.text, fontSize: 12, marginTop: 6 },
  upd: { position: 'absolute', left: 0, right: 0, bottom: 0, padding: 6, backgroundColor: 'rgba(10,7,19,0.82)', gap: 4 },
  updText: { fontFamily: F.bold, color: DARK.text, fontSize: 10 },
  updBar: { height: 4, borderRadius: 2, backgroundColor: DARK.line, overflow: 'hidden' },
  updFill: { height: 4, borderRadius: 2, backgroundColor: DARK.accent2 },
  openSteam: { flexDirection: 'row', alignItems: 'center', justifyContent: 'center', gap: 10, backgroundColor: C.accent,
               borderRadius: 18, paddingVertical: 14 },
  openSteamText: { fontFamily: F.black, color: '#fff', fontSize: 16 },

  cell: { aspectRatio: 0.95, borderRadius: 22, backgroundColor: C.card, borderWidth: 1, borderColor: C.line,
          alignItems: 'center', justifyContent: 'center', gap: 8, padding: 8 },
  addCell: { borderStyle: 'dashed', borderColor: C.line, backgroundColor: 'transparent' },
  plus: { fontSize: 30, color: C.accent2, lineHeight: 34 },
  cellLabel: { fontFamily: F.bold, color: C.text, fontSize: 12, textAlign: 'center' },
  hint: { fontFamily: F.medium, color: C.dim, fontSize: 12, marginTop: 12, marginLeft: 4 },

  search: { height: 46, borderRadius: 16, backgroundColor: C.card, borderWidth: 1, borderColor: C.line, paddingHorizontal: 16,
            fontFamily: F.medium, color: C.text, fontSize: 15 },
  list: { backgroundColor: C.card, borderRadius: 22, borderWidth: 1, borderColor: C.line, overflow: 'hidden' },
  pickRow: { flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 16, paddingVertical: 11,
             borderBottomWidth: StyleSheet.hairlineWidth, borderBottomColor: C.line },
  pickName: { flex: 1, fontFamily: F.bold, color: C.text, fontSize: 15 },
  pickAdd: { color: C.accent2, fontSize: 20 },
  kind: { fontFamily: F.medium, color: C.dim, fontSize: 12 },
  pickDone: { color: C.ok, fontSize: 18, fontFamily: F.bold },
  empty: { fontFamily: F.medium, color: C.dim, fontSize: 14, textAlign: 'center', padding: 22 },

  toast: { position: 'absolute', left: 20, right: 20, bottom: 16, backgroundColor: C.toast, borderRadius: 16,
           paddingVertical: 12, paddingHorizontal: 16, borderWidth: 1, borderColor: C.line },
  toastText: { fontFamily: F.medium, color: C.text, fontSize: 14, textAlign: 'center' },
});
