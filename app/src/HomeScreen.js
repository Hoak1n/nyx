// Главная: превью экрана (пока заглушка), 4 кнопки, сводка температур.
// Данные обновляются раз в 2 секунды, пока экран открыт.
import { Fragment, useCallback, useEffect, useRef, useState } from 'react';
import { Image, Pressable, RefreshControl, ScrollView, StyleSheet, Text, View } from 'react-native';
import { api, screenShot } from './api';
import { b64 } from './crypto';
import { findPc, phoneSubnet } from './discovery';
import Icon from './icons';
import { FadeIn, PressScale, Toast } from './motion';
import useAppActive from './useAppActive';
import { useDialog } from './dialog';
import { useSaver } from './saver';
import { getPrefs, usePrefs } from './prefs';
import { find, useRoute } from './remote';
import { loadPref, saveData } from './storage';
import { PickFavs } from './AppsScreen';
import { BUTTONS } from './homeTiles';
import useMedia from './media';
import { CatTile, ChartTile, favsOf, FavsTile, FAVS_MAX, GameTile, loadFavs, MusicTile, PcsTile, RecentTile, StorageTile } from './tiles';
import { CATS, randomFun, SnowCap, useCats } from './cats';
import { DaisyString, MapleBranch, Web } from './looks';
import { Branch, BRANCH_H, catRoom, hasCat, HeartString, PeekCat, useSeason } from './seasons';
import { colorOf } from './pcLook';
import { nameOf, usePcs } from './pcs';
import { canUnlock, unlockPc } from './unlock';
import { openInGallery, saveScreenshot } from './shots';
import { UpdateBanner } from './UpdateCard';
import { C, F, tempColor } from './theme';
import { fromPc, LOCALE, T } from './lang';

const POLL_MS = 3000;
const TOPS = { spring: BRANCH_H - 8, autumn: BRANCH_H - 8, love: 26, summer: 26, halloween: 26 };   // место для украшения над именем ПК
const SAVER_POLL_MS = 10000;        // температурам чаще не нужно, а Wi-Fi телефона успевает засыпать
const REFIND_AFTER = 3;      // столько неудачных опросов подряд — ищем ПК по сети заново
const REFIND_EVERY_MS = [60000, 5 * 60000, 15 * 60000];   // ПК выключен — ищем всё реже, не гоняя сеть зря

// новые цифры — перерисовываем; те же самые (как обычно) — экран не трогаем
// сравниваем то, что видно: на экране числа округлены
const same = (a, b) => (a == null || b == null ? a === b : Math.round(a) === Math.round(b));
// когда последний раз искали ПК и сколько раз подряд — помним и после смены вкладки
const search = { id: null, last: 0, n: 0 };
const sameStatus = (a, b) => a && b && same(a.cpu?.temp, b.cpu?.temp) && same(a.gpu?.temp, b.gpu?.temp)
  && same(a.cpu?.load, b.cpu?.load) && same(a.memory?.used_gb, b.memory?.used_gb) && a.game?.id === b.game?.id && a.game?.name === b.game?.name && a.game?.mins === b.game?.mins && String(a.denied) === String(b.denied) && a.shutdown_at === b.shutdown_at
  && a.locked === b.locked && a.dark === b.dark && a.quiet === b.quiet && a.calm === b.calm
  && JSON.stringify(a.shutdown_when) === JSON.stringify(b.shutdown_when);

export default function HomeScreen({ conn, onOpenSystem, onOpenFiles, onEdit, onOpenScreen, onAuthError, onHostChange, onOpenPcs, onPickPc, shutdownAt, setShutdownAt, onRoom }) {
  const [status, setStatus] = useState(null);
  const [online, setOnline] = useState(null); // null — ещё не знаем
  const [toast, setToast] = useState('');
  const toastTimer = useRef(null);
  const [shot, setShot] = useState(null);
  const shotTimer = useRef(null);
  useEffect(() => () => { clearTimeout(shotTimer.current); clearTimeout(toastTimer.current); }, []);
  const active = useAppActive();
  const { on: saver } = useSaver();
  const { away, n, metered } = useRoute();       // away — ПК далеко, идём через интернет
  const ask = useDialog();
  const { showCat, catRain } = useCats();
  const [refreshing, setRefreshing] = useState(false);
  const [shotTick, setShotTick] = useState(0);      // +1 при «потянуть вниз» — превью экрана тоже обновится
  const taps = useRef([]);
  const titleRef = useRef(null);
  const [titleW, setTitleW] = useState(0);
  const wasOnline = useRef(false);

  // ПК был на связи и пропал — котик в шоке (не чаще раза в 10 минут)
  useEffect(() => {
    if (online === true) wasOnline.current = true;
    if (online === false && wasOnline.current && Date.now() - (HomeScreen.lastShock || 0) > 600000) {
      wasOnline.current = false;
      HomeScreen.lastShock = Date.now();
      showCat('shock', T('Ой… ПК потерялся из сети'));
    }
  }, [online, showCat]);

  // тайная пасхалка: 7 быстрых тапов по «В сети» — дождь из котиков
  function tapState() {
    const now = Date.now();
    taps.current = [...taps.current.filter((t) => now - t < 2500), now];
    if (taps.current.length >= 7) {
      taps.current = [];
      // снежок «стряхивается» с имени ПК
      if (titleRef.current) titleRef.current.measureInWindow((x, y, w, h) => catRain({ x: x + w / 2, y: y + h / 2 }));
      else catRain();
    }
  }

  // потянула главную вниз — обновляем данные, а иногда (1 из 10) выглядывает котик
  async function refresh() {
    setRefreshing(true);
    search.n = 0; search.last = 0;                 // попросили обновить — ПК снова можно искать сразу
    setShotTick((t) => t + 1);
    if (!online) find(conn, true);
    try { setStatus(await api.status(conn)); setOnline(true); } catch { /* опрос сам покажет */ }
    setRefreshing(false);
    if (Math.random() < 0.1) showCat(randomFun(), T('Обновлено! Всё мур ✨'));
  }

  const showToast = useCallback((text) => {
    setToast(text);
    clearTimeout(toastTimer.current);
    toastTimer.current = setTimeout(() => setToast(''), 2500);
  }, []);

  // Опрос ПК: следующий запрос — только после ответа на предыдущий (на медленной сети
  // запросы не копятся и старый ответ не затрёт новый). В свёрнутом приложении — пауза.
  useEffect(() => {
    if (!active) return undefined;
    let alive = true;
    let timer = null;
    let fails = 0;
    if (search.id !== conn.pcId) Object.assign(search, { id: conn.pcId, last: 0, n: 0 });
    // экономия: опрос раз в 10 с — но если на экране выбрали больше 15 кадров, как обычно
    let every = away && metered ? SAVER_POLL_MS : POLL_MS;       // мобильный интернет — бережём трафик
    if (saver) loadPref('fps', 15).then((v) => { every = v > 15 ? POLL_MS : SAVER_POLL_MS; });
    async function tick() {
      try {
        const st = await api.status(conn);
        if (!alive) return;
        fails = 0;
        search.n = 0; search.last = 0;
        setStatus((p) => (sameStatus(p, st) ? p : st));
        setOnline(true);
      } catch (e) {
        if (!alive) return;
        setOnline(false);
        if (e.kind === 'auth') { onAuthError(); return; }
        // Роутер мог выдать ноутбуку новый адрес — найдём его в сети по номеру ПК.
        fails += 1;
        const wait = REFIND_EVERY_MS[Math.min(search.n - 1, REFIND_EVERY_MS.length - 1)] || 0;
        if (conn.pcId && fails >= REFIND_AFTER && Date.now() - search.last > wait && await phoneSubnet()) {
          search.last = Date.now();
          search.n += 1;
          const pc = await findPc(conn, () => !alive);
          if (!alive) { search.n = Math.max(0, search.n - 1); search.last = 0; return; }   // не доискали — не считается
          if (alive && pc && pc.host !== conn.host) onHostChange(pc.host);
        }
      }
      // ПК не отвечает — спрашиваем реже (3 → 6 → 12 → 15 с), ответил — снова как обычно
      if (alive) timer = setTimeout(tick, fails ? Math.min(15000, every * 2 ** Math.min(fails, 3)) : every);
    }
    tick();
    return () => { alive = false; clearTimeout(timer); };
  }, [conn, active, saver, onAuthError, onHostChange, away, n, metered]);

  // ПК несколько — в вопросах пишем имя, чтобы не выключить не тот
  const { list } = usePcs();
  const named = list.length > 1 ? nameOf(conn) : '';

  async function run(fn, okText) {
    try {
      const r = await fn(conn);
      showToast(fromPc(r?.message) || okText);
      return true;
    } catch (e) {
      showToast(e.message);
      return false;
    }
  }

  async function refreshStatus() {
    try { setStatus(await api.status(conn)); } catch { /* опрос сам подтянет */ }
  }

  // «Отменить таймер» живёт в отдельной плашке, которая появляется, пока таймер идёт.
  async function askShutdown() {
    const k = await ask({
      title: named ? T('Выключить {0}?', named) : T('Выключить ПК?'), text: T('Несохранённое в программах может пропасть.'),
      buttons: [{ key: 'now', text: T('Сейчас'), danger: true }, { key: 'later', text: T('Через 30 мин'), primary: true },
                { key: 'game', text: T('Когда закроется игра') }, { key: 'steam', text: T('Когда Steam докачает') },
                { key: 'no', text: T('Не надо') }],
    });
    if (k === 'now') run((c) => api.shutdown(c, 0));
    if (k === 'later') run((c) => api.shutdown(c, 1800)).then((ok) => { if (ok) { setShutdownAt(Date.now() + 1800e3); refreshStatus(); } });
    if (k === 'game' || k === 'steam') {
      run((c) => api.shutdownWhen(c, k)).then((ok) => { if (ok) refreshStatus(); });
    }
  }

  // ПК не разрешает (настройки окна Nyx) — кнопка бледная, а нажатие объясняет почему
  const denied = (what) => !!status?.denied?.includes(what);
  const guard = (what, fn) => () => (denied(what) ? showToast(T('Это выключено в настройках Nyx на ПК')) : fn());

  async function askLock() {
    if (getPrefs().askLock) {
      const k = await ask({ title: named ? T('Заблокировать {0}?', named) : T('Заблокировать ПК?'), buttons: [{ key: 'no', text: T('Не надо') }, { key: 'yes', text: T('Блок'), primary: true }] });
      if (k !== 'yes') return;
    }
    if (!await run(api.lock, T('Блокирую'))) return;
    showCat('fbi', T('ПК под охраной 🔒'));
    setTimeout(refreshStatus, 1200);          // «Отпереть» появится сразу, не дожидаясь опроса
  }

  // ПК заперт, а пароль Windows сохранён на телефоне — кнопка «Блок» открывает
  const canOpen = canUnlock(conn, status);
  const opening = useRef(false);
  async function openPc() {
    if (opening.current) return;
    opening.current = true;
    try {
      const r = await unlockPc(conn, () => showToast(T('Открываю ПК…')));
      if (r) { showToast(fromPc(r.message) || T('ПК открыт')); setStatus((p) => p && { ...p, locked: false }); }
    } catch (e) { showToast(e.message); } finally { opening.current = false; }
    refreshStatus();
  }

  async function askSleep() {
    const k = !getPrefs().askSleep ? 'yes' : await ask({
      title: named ? T('Усыпить {0}?', named) : T('Усыпить ПК?'), text: T('Если на нём кто-то работает, всё остановится.'),
      buttons: [{ key: 'no', text: T('Не надо') }, { key: 'yes', text: T('Усыпить'), primary: true }],
    });
    if (k === 'yes' && await run(api.sleep, T('Усыпляю'))) showCat('sleep', T('Спокойной ночи, ПК 💤'));
  }

  // Старый Nyx на ПК этих команд не знает: полей dark и quiet в его ответе нет
  const switchPc = (field, send, say, warn) => async () => {
    if (status && status[field] === undefined) { showToast(T('Сначала обнови Nyx на ПК')); return; }
    const on = !status?.[field];
    if (on && warn && !await warn()) return;
    if (!await run((c) => send(c, on), say(on))) return;
    setStatus((p) => p && { ...p, [field]: on });
    setTimeout(refreshStatus, 3000);          // экран гаснет не сразу
  };
  const toggleDark = switchPc('dark', (c, off) => api.pcScreen(c, !off, off && getPrefs().darkHold), (off) => (off ? T('Гашу экран') : T('Включаю экран')));
  const toggleQuiet = switchPc('quiet', api.quiet, (on) => (on ? T('Отдых') : T('Возвращаю')), async () => await ask({
    title: named ? T('Включить отдых на {0}?', named) : T('Включить отдых?'),
    text: T('ПК запрётся, погасит экран и будет экономить, но останется на связи. Батарею тратит быстрее, чем сон. Это эксперимент.'),
    buttons: [{ key: 'no', text: T('Не надо') }, { key: 'yes', text: T('Включить'), primary: true }],
  }) === 'yes');

  const toggleCalm = switchPc('calm', api.calm, (on) => (on ? T('Теперь тише') : T('Скорость как раньше')));

  // Скриншот экрана ПК в полном качестве → галерея телефона
  const [shooting, setShooting] = useState(false);
  async function takeScreenshot() {
    if (shooting) return;
    setShooting(true);
    showToast(T('Снимаю экран…'));
    try {
      const { where, uri } = await saveScreenshot(await screenShot(conn, 1920));
      if (uri) {
        setToast('');                            // убираем «Снимаю экран…», чтобы не лежал под плашкой
        // плашка с кнопкой «Открыть» — посмотреть или отредактировать в галерее
        setShot(uri);
        clearTimeout(shotTimer.current);
        shotTimer.current = setTimeout(() => setShot(null), 6000);
      } else {
        showToast(where === 'gallery' ? T('Скриншот сохранён в галерею 📸') : T('Скриншот готов'));
      }
    } catch (e) {
      showToast(e.message || T('Не получилось сохранить скриншот'));
    } finally {
      setShooting(false);
    }
  }

  // выключение могли запустить с телефона (таймер) или сам ПК («когда закроется игра» сработало)
  // новый Nyx на ПК сообщает о любом таймере — верим ему; у старого поля нет, тогда помним сами
  const offAt = status?.shutdown_at !== undefined ? status.shutdown_at : shutdownAt;

  async function cancelShutdown() {
    if (await run(api.cancelShutdown)) {
      setShutdownAt(null);
      setStatus((p) => p && { ...p, shutdown_when: null, shutdown_at: null });
    }
  }

  const { tiles, buttons, perRow } = usePrefs();
  const [favs, setFavs] = useState(null);          // открыт выбор любимых — их список, иначе null
  const closeFavs = useCallback(() => setFavs(null), []);
  const pickFavs = useCallback(() => { loadFavs(conn).then(setFavs); }, [conn]);
  const changeFavs = (l) => {
    if (l.length > FAVS_MAX) { showToast(T('Не больше {0}', FAVS_MAX)); return; }
    setFavs(l);
    saveData(favsOf(conn), l).then((ok) => { if (!ok) showToast(T('Не получилось сохранить список')); });
  };

  // музыку спрашиваем, только если на главной есть плитка или кнопка для неё
  const media = useMedia(conn, saver || (away && metered) ? 15000 : 5000, !denied('media')
    && (tiles.includes('music') || (tiles.includes('buttons') && buttons.some((k) => k === 'play' || k === 'mute'))));
  const press = (what) => async () => {
    try {
      // кнопка глушит весь ПК, а не только плеер; старый Nyx так и делает на mute
      const all = what === 'mute' && (media.m || await api.media(conn)).pc_muted !== undefined;
      const r = await media.send(all ? 'mute_pc' : what);
      if (what === 'mute') showToast(r.pc_muted ?? r.muted ? T('Звук выключен') : T('Звук включён'));
    } catch (e) { showToast(e.message); }
  };
  const silent = media.m?.pc_muted ?? media.m?.muted;
  const act = { lock: canOpen ? openPc : askLock, sleep: askSleep, dark: toggleDark, quiet: toggleQuiet, calm: toggleCalm, shot: takeScreenshot, off: askShutdown, play: press('play'), mute: press('mute'),
                files: onOpenFiles, steam: () => run((c) => api.openApp(c, 'steam')) };

  const needOf = (k) => (k === 'lock' && canOpen ? 'unlock' : BUTTONS[k].need);
  // эти кнопки показывают, что случится по нажатию
  const face = (k) => {
    if (k === 'play' && media.m) return media.m.playing ? ['pause', T('Пауза')] : ['play', T('Играть')];
    if (k === 'lock' && canOpen) return ['unlock', T('Отпереть')];
    if (k === 'dark' && status?.dark) return ['monitor', T('Вкл. экран')];
    if (k === 'quiet' && status?.quiet) return ['quiet', T('Вернуть ПК')];
    if (k === 'calm' && status?.calm) return ['fan', T('Вернуть скорость')];
    if (k === 'mute' && silent) return ['sound', T('Вкл. звук')];
    return [BUTTONS[k].icon, BUTTONS[k].short || BUTTONS[k].name];
  };

  const cpuT = status?.cpu?.temp;
  const gpuT = status?.gpu?.temp;
  const load = status?.cpu?.load;
  const fmt = (v, unit) => (v == null ? '—' : `${Math.round(v)}${unit}`);

  const draw = {
    screen: () => (
      <PressScale scaleTo={0.98} style={s.screenCard} onPress={guard('screen', onOpenScreen)}
                  accessibilityRole="button" accessibilityLabel={T('Экран ПК, открыть управление')}>
        <View style={s.preview}>
          <LivePreview conn={conn} paused={!active || denied('screen') || online === false || (saver && shotTick === 0)} tick={shotTick} />
        </View>
        <View style={s.screenInfo}>
          <Text style={s.screenTitle}>{T('Экран ПК')}</Text>
          <Text style={s.screenSub}>{denied('screen') ? T('Выключено на ПК') : T('Смотреть и управлять')}</Text>
        </View>
        <Icon name="chevron" color={C.dim} size={20} />
      </PressScale>
    ),
    buttons: () => (buttons.length ? (
      <View style={s.btns}>
        {buttons.map((k) => (
          <Btn key={k} icon={face(k)[0]} label={face(k)[1]} color={k === 'off' ? C.danger : (k === 'mute' && silent) || (k === 'calm' && status?.calm) ? C.accent2 : undefined}
               wide={100 / Math.min(buttons.length, perRow)} dim={denied(needOf(k))} onPress={guard(needOf(k), act[k])} />
        ))}
      </View>
    ) : null),
    temps: () => (
      <PressScale scaleTo={0.98} style={s.temps} onPress={onOpenSystem}>
        <Cell label={T('Процессор')} value={fmt(cpuT, '°')} color={tempColor(cpuT, 'cpu')} />
        <View style={s.sep} />
        <Cell label={T('Видеокарта')} value={fmt(gpuT, '°')} color={tempColor(gpuT, 'gpu')} />
        <View style={s.sep} />
        <Cell label={T('Нагрузка ЦП')} value={fmt(load, '%')} color={C.text} />
      </PressScale>
    ),
    cat: () => <CatTile online={online} status={status} />,
    music: () => <MusicTile conn={conn} media={media} off={denied('media')} onToast={showToast} />,
    game: () => <GameTile conn={conn} status={online === false ? null : status} />,
    favs: () => <FavsTile conn={conn} off={denied('apps')} onToast={showToast} onAdd={pickFavs} />,
    chart: () => <ChartTile conn={conn} onOpen={onOpenSystem} />,
    storage: () => <StorageTile conn={conn} status={status} />,
    files: () => <RecentTile conn={conn} off={denied('files')} onToast={showToast} onOpenFiles={onOpenFiles} />,
    pcs: () => <PcsTile onPick={onPickPc} onOpenPcs={onOpenPcs} />,
  };

  // сколько пустого места под плитками: там сидит котик или глаза
  const season = useSeason(), top = TOPS[season] || 0;
  const [pageH, setPageH] = useState(0);
  const [endY, setEndY] = useState(0);
  const room = !favs && endY > 0 ? Math.max(0, Math.round(pageH - endY)) : 0;
  const known = pageH > 0 && endY > 0;
  useEffect(() => { onRoom(known ? room : null); return () => onRoom(null); }, [known, room, onRoom]);
  const [atEnd, setAtEnd] = useState(false);          // долистали до котика в конце
  const onScroll = (e) => setAtEnd(e.nativeEvent.contentOffset.y + pageH > endY + 14);

  if (favs) {
    return (
      <View style={{ flex: 1 }}>
        <PickFavs conn={conn} favs={favs} onChange={changeFavs} onBack={closeFavs} />
        <Toast text={toast} style={s.toast} textStyle={s.toastText} TextComponent={Text} />
      </View>
    );
  }
  return (
    <FadeIn style={{ flex: 1 }}>
     <ScrollView contentContainerStyle={s.wrap} onLayout={(e) => setPageH(e.nativeEvent.layout.height)} showsVerticalScrollIndicator={false}
                 onScroll={onScroll} scrollEventThrottle={100}
                 refreshControl={<RefreshControl refreshing={refreshing} onRefresh={refresh}
                                                 tintColor={C.accent2} colors={[C.accent2]} progressBackgroundColor={C.card} />}>
      {season === 'spring' && <Branch />}
      {season === 'love' && <HeartString />}
      {season === 'summer' && <DaisyString />}
      {season === 'autumn' && <MapleBranch />}
      {season === 'halloween' && <Web />}
      <View style={[s.head, top > 0 && { marginTop: top }]}>
        {/* сжимается обёртка: PressScale отдаёт flexShrink только внутреннему блоку, и длинное имя вытолкнуло бы «В сети» */}
        <View style={s.titleWrap}>
        <PressScale style={s.pcPick} scaleTo={0.97} hitSlop={8} onPress={onOpenPcs} accessibilityRole="button" accessibilityLabel={T('{0}, выбрать другой ПК', nameOf(conn))}>
        {named ? <View style={[s.stripe, { backgroundColor: colorOf(conn) }]} /> : null}
        <View style={s.titleWrap}>
          <Text ref={titleRef} style={s.title} numberOfLines={1}
                onTextLayout={(e) => setTitleW(e.nativeEvent.lines[0]?.width || 0)}>{nameOf(conn)}</Text>
          <SnowCap width={titleW} />
        </View>
        <View style={s.down}><Icon name="chevron" color={C.dim} size={18} /></View>
        </PressScale>
        </View>
        <Pressable style={s.dotRow} onPress={tapState} hitSlop={10}>
          <View style={[s.dot, { backgroundColor: online ? C.ok : C.dim }]} />
          <Text style={[s.dotText, { color: online ? C.ok : C.dim }]}>
            {online == null ? T('Подключаюсь') : online ? (away ? T('Через интернет') : T('В сети')) : T('Не в сети')}
          </Text>
        </Pressable>
      </View>

      <UpdateBanner />

      {(offAt && offAt > Date.now()) || status?.shutdown_when ? (
        <FadeIn style={s.timer}>
          <Image source={CATS.bye} style={s.timerCat} />
          <Text style={s.timerText}>
            {status?.shutdown_when
              ? (status.shutdown_when.when === 'game'
                ? T('ПК выключится, когда закроется {0}', status.shutdown_when.game) : T('ПК выключится, когда Steam докачает'))
              : T('ПК выключится в {0}', new Date(offAt).toLocaleTimeString(LOCALE, { hour: '2-digit', minute: '2-digit' }))}
          </Text>
          <PressScale style={s.timerBtn} onPress={cancelShutdown} scaleTo={0.92} accessibilityRole="button">
            <Text style={s.timerBtnText}>{T('Отменить')}</Text>
          </PressScale>
        </FadeIn>
      ) : null}

      {tiles.map((k) => <Fragment key={k}>{draw[k]()}</Fragment>)}

      <View onLayout={(e) => setEndY(e.nativeEvent.layout.y + e.nativeEvent.layout.height)}>
      <PressScale style={s.edit} onPress={onEdit} accessibilityRole="button">
        <Text style={s.editText}>{tiles.length ? T('Настроить главный экран') : T('Добавить плитки')}</Text>
      </PressScale>
      </View>
      {/* плиток на весь экран: котик ждёт в самом конце, если долистать */}
      {known && hasCat(season) && room < catRoom(season) && <View style={{ height: catRoom(season), marginBottom: -20 }}><PeekCat key={season} season={season} paused={!atEnd && room <= 14} /></View>}
     </ScrollView>
      <Toast text={toast} style={s.toast} textStyle={s.toastText} TextComponent={Text} />
      {shot && (
        <FadeIn style={[s.toast, s.shotBar]}>
          <Text style={[s.toastText, { flex: 1, textAlign: 'left' }]}>{T('Скриншот сохранён 📸')}</Text>
          <PressScale style={s.shotOpen} scaleTo={0.92} accessibilityRole="button"
                      onPress={() => { const u = shot; setShot(null); openInGallery(u).catch(() => showToast(T('Не получилось открыть галерею'))); }}>
            <Text style={s.shotOpenText}>{T('Открыть')}</Text>
          </PressScale>
        </FadeIn>
      )}
    </FadeIn>
  );
}

// Превью экрана: снимок при открытии и по обновлению (зашифрованным каналом), как data-URI.
// (Файлы из кэша Expo Go Android молча не открывал — проверено по логам.)
// Новый кадр кладётся поверх старого: пока он не загрузился, виден старый — без мигания.
function LivePreview({ conn, paused, tick }) {
  // два постоянных слоя-картинки: новый кадр грузится в задний, после загрузки задний выходит вперёд
  const [slots, setSlots] = useState([null, null]);
  const [front, setFront] = useState(-1);          // -1 — ещё ни одного кадра
  const backRef = useRef(0);

  useEffect(() => {
    if (paused) return undefined;   // свёрнуто или ПК не в сети — не дёргаем ПК скриншотами
    let alive = true;
    async function load() {
      try {
        const bytes = await screenShot(conn, 360);
        if (!alive) return;
        const uri = `data:image/jpeg;base64,${b64(bytes)}`;
        const back = backRef.current;
        setSlots((sl) => { const n = sl.slice(); n[back] = uri; return n; });
      } catch { /* экран блокировки / нет связи — попробуем позже */ }
      // сама не обновляется: только когда открыла главную / вернулась в приложение / потянула вниз
    }
    load();
    return () => { alive = false; };
  }, [conn, paused, tick]);

  function loaded(i) {
    if (i !== backRef.current) return;
    setFront(i);
    backRef.current = 1 - i;
  }

  return (
    <>
      {front < 0 && (
        <View style={s.previewEmpty}>
          <Icon name="monitor" color={C.dim} size={26} />
        </View>
      )}
      {[0, 1].map((i) => slots[i] && (
        <Image key={i} source={{ uri: slots[i] }} resizeMode="cover" fadeDuration={0} onLoad={() => loaded(i)}
               style={[s.shot, { zIndex: i === front ? 2 : 1 }]} />
      ))}
    </>
  );
}

function Btn({ icon, label, onPress, color = C.text, dim, wide }) {
  return (
    // ширина — снаружи: внутри нажимаемой области проценты считались бы от неё самой
    <View style={{ width: `${wide}%`, paddingHorizontal: 5 }}>
    <PressScale style={s.btnWrap} onPress={onPress} scaleTo={0.9} accessibilityRole="button" accessibilityLabel={label}>
      {({ pressed }) => (
        <>
          <View style={[s.btn, pressed && { backgroundColor: C.line }, dim && { opacity: 0.5 }]}>
            <Icon name={icon} color={color} />
          </View>
          <Text style={s.btnLabel} numberOfLines={1}>{label}</Text>
        </>
      )}
    </PressScale>
    </View>
  );
}

function Cell({ label, value, color }) {
  return (
    <View style={s.cell}>
      <Text style={s.cellLabel}>{label}</Text>
      <Text style={[s.cellValue, { color }]}>{value}</Text>
    </View>
  );
}

const s = StyleSheet.create({
  wrap: { flexGrow: 1, paddingHorizontal: 20, paddingTop: 8, paddingBottom: 20, gap: 14 },
  head: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 14, marginTop: 12, marginBottom: -2 },
  pcPick: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  stripe: { width: 4, height: 22, borderRadius: 2, marginRight: 4, marginTop: 4 },
  down: { transform: [{ rotate: '90deg' }], marginTop: 4 },
  titleWrap: { flexShrink: 1 },
  title: { fontFamily: F.black, fontSize: 26, color: C.text, flexShrink: 1 },
  dotRow: { flexShrink: 0, flexDirection: 'row', alignItems: 'center', gap: 7 },
  dot: { width: 9, height: 9, borderRadius: 5 },
  // includeFontPadding/lineHeight: у Nunito сверху лишний отступ — без этого текст ниже точки
  dotText: { fontFamily: F.bold, fontSize: 13, lineHeight: 16, includeFontPadding: false, textAlignVertical: 'center' },
  screenCard: { flexDirection: 'row', alignItems: 'center', gap: 14, padding: 10, paddingRight: 14, borderRadius: 24,
                backgroundColor: C.card, borderWidth: 1, borderColor: C.line },
  preview: { width: 132, height: 74, borderRadius: 16, backgroundColor: C.card2, overflow: 'hidden',
             alignItems: 'center', justifyContent: 'center' },
  screenInfo: { flex: 1, gap: 3 },
  screenTitle: { fontFamily: F.black, color: C.text, fontSize: 17 },
  screenSub: { fontFamily: F.medium, color: C.muted, fontSize: 13 },
  shot: { position: 'absolute', top: 0, left: 0, width: '100%', height: '100%' },
  timer: { flexDirection: 'row', alignItems: 'center', backgroundColor: C.alarm, borderColor: C.alarmLine, borderWidth: 1,
           borderRadius: 18, paddingLeft: 16, paddingRight: 6, paddingVertical: 6 },
  timerCat: { width: 34, height: 34, borderRadius: 12, marginLeft: -8, marginRight: 10 },
  timerText: { flex: 1, fontFamily: F.bold, color: C.danger, fontSize: 14 },
  timerBtn: { backgroundColor: C.danger, borderRadius: 14, paddingHorizontal: 14, paddingVertical: 8 },
  timerBtnText: { fontFamily: F.black, color: C.onDanger, fontSize: 13 },
  previewEmpty: { ...StyleSheet.absoluteFill, alignItems: 'center', justifyContent: 'center', gap: 8 },
  // отступы между кнопками — внутри них самих, поэтому ряд чуть шире остальных плиток
  btns: { flexDirection: 'row', flexWrap: 'wrap', rowGap: 12, marginHorizontal: -5 },
  btnWrap: { alignItems: 'center', gap: 7 },
  btn: { width: '100%', height: 76, borderRadius: 22, backgroundColor: C.card2, borderWidth: 1, borderColor: C.line,
         alignItems: 'center', justifyContent: 'center' },
  btnLabel: { fontFamily: F.bold, fontSize: 12, color: C.label },
  edit: { alignSelf: 'center', paddingHorizontal: 18, minHeight: 44, justifyContent: 'center' },
  editText: { fontFamily: F.bold, color: C.dim, fontSize: 14 },
  temps: { flexDirection: 'row', alignItems: 'center', backgroundColor: C.card, borderRadius: 22, borderWidth: 1,
           borderColor: C.line, paddingVertical: 14 },
  sep: { width: 1, alignSelf: 'stretch', backgroundColor: C.line },
  cell: { flex: 1, alignItems: 'center' },
  cellLabel: { fontFamily: F.regular, fontSize: 12.5, color: C.muted, marginBottom: 2 },
  cellValue: { fontFamily: F.black, fontSize: 24 },
  toast: { position: 'absolute', left: 20, right: 20, bottom: 16, backgroundColor: C.toast, borderRadius: 16,
           padding: 14, borderWidth: 1, borderColor: C.line },
  shotBar: { flexDirection: 'row', alignItems: 'center', gap: 10, paddingVertical: 8, paddingLeft: 16, paddingRight: 8 },
  shotOpen: { backgroundColor: C.accent, borderRadius: 12, paddingHorizontal: 14, paddingVertical: 8 },
  shotOpenText: { fontFamily: F.bold, color: '#fff', fontSize: 14 },
  toastText: { fontFamily: F.medium, color: C.text, fontSize: 14, textAlign: 'center' },
});
