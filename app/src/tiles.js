// Плитки главного экрана. Каждая спрашивает у ПК только своё и только пока стоит на открытой главной.
import { memo, useCallback, useEffect, useRef, useState } from 'react';
import { Image, StyleSheet, Text, View } from 'react-native';
import { api } from './api';
import { AppIcon, Cover } from './AppsScreen';
import NyxCat from './NyxCat';
import { MiniChart, SERIES } from './charts';
import { useDialog } from './dialog';
import { PcFile } from './FilesScreen';
import Icon from './icons';
import { fromPc, T } from './lang';
import { PressScale } from './motion';
import { useMediaArt } from './pcImages';
import { getPrefs } from './prefs';
import { useLeaveFiles } from './PcSheet';
import { colorOf, iconOf, picOf } from './pcLook';
import { idOf, listName, nameOf, usePcs } from './pcs';
import { useOnline } from './pcsOnline';
import { seenText } from './seen';
import { loadData, saveData } from './storage';
import { C, F, tempColor } from './theme';
import usePoll, { keep } from './usePoll';
import Volume from './Volume';

const deg = (v) => (v == null ? '—' : `${Math.round(v)}°`);

function Tile({ title, children, right }) {
  return (
    <View style={s.tile}>
      {title ? <View style={s.head}><Text style={s.title}>{title}</Text>{right}</View> : null}
      {children}
    </View>
  );
}
const Note = ({ text }) => <Text style={s.note}>{text}</Text>;
const Off = ({ title }) => <Tile title={title}><Note text={T('Это выключено в настройках Nyx на ПК')} /></Tile>;

// данные для плитки: { data, error }
function useTile(load, every, on = true) {
  const [st, setSt] = useState({ data: null, error: '' });
  usePoll(useCallback(async (alive) => {
    try {
      const data = await load();
      if (alive()) setSt(keep({ data, error: '' }));
      return true;
    } catch (e) {
      if (alive()) setSt((o) => (o.data ? o : { data: null, error: e.message }));
      return false;
    }
  }, [load]), every, on);
  return st;
}

// ---------- котик: по нему видно, как дела у ПК ----------
const PETS = [T('Мур-р-р'), T('Ещё!'), T('Вот тут чеши'), T('Мяу')];
function mood(online, st) {
  if (online === false) return ['sleep', T('Спит вместе с ПК')];
  if (online == null || !st) return ['side', T('Ищет ПК…')];
  const p = getPrefs();
  if (st.cpu?.temp >= p.heatCpu || st.gpu?.temp >= p.heatGpu) return ['cross', T('Ой, ПК горячий!')];
  if (st.game) return ['wow', T('Болеет за тебя')];
  if (st.cpu?.load >= 70) return ['side', T('ПК усердно работает')];
  return ['calm', T('Всё спокойно')];
}
export const CatTile = memo(function CatTile({ online, status }) {
  const [pet, setPet] = useState('');
  const timer = useRef(null);
  useEffect(() => () => clearTimeout(timer.current), []);
  const [img, text] = mood(online, status);
  const asleep = img === 'sleep';
  const stroke = () => {
    setPet((old) => { const l = PETS.filter((x) => x !== old); return l[Math.floor(Math.random() * l.length)]; });
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setPet(''), 2500);
  };
  return (
    <PressScale style={[s.tile, s.row]} scaleTo={0.96} onPress={stroke} accessibilityRole="button" accessibilityLabel={T('Погладить котика')}>
      <View style={s.cat}><NyxCat pose={pet && !asleep ? 'happy' : img} size={76} /></View>
      <View style={{ flex: 1 }}>
        <Text style={s.big}>{pet ? (asleep ? T('Мурчит во сне') : pet) : text}</Text>
        <Text style={s.sub}>{T('Нажми, чтобы погладить')}</Text>
      </View>
    </PressScale>
  );
});

// ---------- музыка ----------
export const MusicTile = memo(function MusicTile({ conn, media, off, onToast }) {
  const { m, error, send: ask } = media;
  const art = useMediaArt(conn, m?.art);
  const send = (what) => ask(what, undefined, m?.own).catch((e) => onToast(e.message));
  const own = m?.own, vol = m?.volume;
  const setVol = useCallback((v) => ask('volume', v, own), [ask, own]);

  if (off) return <Off title={T('Музыка')} />;
  if (!m) return <Tile title={T('Музыка')}><Note text={error || T('Загружаю…')} /></Tile>;
  const btn = (icon, label, onPress, on = true) => (
    <PressScale style={[s.round, !on && { opacity: 0.35 }]} scaleTo={0.86} disabled={!on} onPress={onPress} hitSlop={4}
                accessibilityRole="button" accessibilityLabel={label}><Icon name={icon} color={C.text} size={20} /></PressScale>
  );
  return (
    <Tile>
      <PressScale style={s.row} scaleTo={0.98} disabled={!m.title} onPress={() => ask('show').then(() => onToast(T('Плеер открыт на ПК')), (e) => onToast(e.message))}
                  accessibilityRole="button" accessibilityLabel={T('Открыть плеер на ПК')}>
        <View style={s.art}>{art ? <Image source={{ uri: art }} style={StyleSheet.absoluteFill} /> : <Icon name="music" color={C.dim} />}</View>
        <View style={{ flex: 1 }}>
          <Text style={s.big} numberOfLines={1}>{m.title || T('Ничего не играет')}</Text>
          {m.artist ? <Text style={s.sub} numberOfLines={1}>{m.artist}</Text> : null}
        </View>
      </PressScale>
      {m.title ? (
        <View style={s.controls}>
          {btn('prev', T('Предыдущий трек'), () => send('prev'), !!m.prev)}
          <PressScale style={[s.round, s.playBtn]} scaleTo={0.88} onPress={() => send('play')} accessibilityRole="button"
                      accessibilityLabel={m.playing ? T('Пауза') : T('Играть')}>
            <Icon name={m.playing ? 'pause' : 'play'} color="#fff" />
          </PressScale>
          {btn('next', T('Следующий трек'), () => send('next'), !!m.next)}
        </View>
      ) : null}
      {/* ничего не играет или на ПК старый Nyx — ползунок меняет звук всего ПК, об этом и пишем */}
      {vol != null && !m.own && <Text style={s.sub}>{T('Громкость всего ПК')}</Text>}
      {vol != null && (
        <View style={s.row}>
          {btn(m.muted ? 'mute' : 'sound', m.muted ? T('Включить звук') : T('Без звука'), () => send('mute'))}
          <Volume value={vol} muted={m.muted} onSend={setVol} onError={onToast} />
        </View>
      )}
    </Tile>
  );
});

// ---------- сейчас в игре ----------
const playTime = (min) => (min < 60 ? T('{0} мин', min) : T('{0} ч {1} мин', Math.floor(min / 60), min % 60));
const hours = (min) => (min < 600 ? playTime(min) : T('{0} ч', Math.round(min / 60)));
export const GameTile = memo(function GameTile({ conn, status }) {
  const g = status?.game;
  if (status && g === undefined) return <Tile title={T('Сейчас в игре')}><Note text={T('Обнови Nyx на ПК, чтобы это заработало')} /></Tile>;
  if (!g) return <Tile title={T('Сейчас в игре')}><Note text={T('Игра Steam не запущена')} /></Tile>;
  return (
    <View style={[s.tile, s.row]}>
      <Cover conn={conn} game={{ id: g.id || 0, name: g.name }} style={s.cover} />
      <View style={{ flex: 1, gap: 4 }}>
        <Text style={s.sub}>{T('Сейчас в игре')}</Text>
        <Text style={s.big} numberOfLines={2}>{g.name}</Text>
        <Text style={s.sub}>{T('Этот раз')} <Text style={s.num}>{playTime(g.mins)}</Text></Text>
        {g.today > g.mins ? <Text style={s.sub}>{T('За сегодня')} <Text style={s.num}>{playTime(g.today)}</Text></Text> : null}
        {g.total != null ? <Text style={s.sub}>{T('Всего')} <Text style={s.num}>{hours(g.total + g.mins)}</Text></Text> : null}
      </View>
    </View>
  );
});

// ---------- любимые игры и программы ----------
export const FAVS_MAX = 8;
export const favsOf = (conn) => listName(conn, 'favs');
export const loadFavs = (conn) => loadData(favsOf(conn), []).then((l) => (Array.isArray(l) ? l : []));
export const FavsTile = memo(function FavsTile({ conn, off, onToast, onAdd }) {
  const ask = useDialog();
  const [favs, setFavs] = useState(null);
  useEffect(() => { loadFavs(conn).then(setFavs); }, []);   // eslint-disable-line react-hooks/exhaustive-deps
  const open = async (f) => {
    if (off) { onToast(T('Это выключено в настройках Nyx на ПК')); return; }
    try { onToast(fromPc((await (f.game ? api.launchGame(conn, f.id) : api.openApp(conn, f.id))).message)); } catch (e) { onToast(e.message); }
  };
  const remove = async (f) => {
    const k = await ask({ title: T('Убрать {0}?', f.name), text: T('Из списка на телефоне. С ПК ничего не удалится.'),
      buttons: [{ key: 'no', text: T('Оставить') }, { key: 'yes', text: T('Убрать'), danger: true }] });
    if (k !== 'yes') return;
    const next = favs.filter((x) => x !== f);
    setFavs(next);
    if (!await saveData(favsOf(conn), next)) onToast(T('Не получилось сохранить список'));
  };
  return (
    <Tile title={T('Любимое')}>
      {favs && !favs.length ? <Note text={T('Добавь игры и программы, которые запускаешь чаще всего')} /> : null}
      <View style={s.favs}>
        {(favs || []).map((f) => (
          <View key={`${f.game ? 'g' : 'a'}${f.id}`} style={s.favSlot}>
          <PressScale style={[s.fav, off && { opacity: 0.5 }]} scaleTo={0.92} onPress={() => open(f)}
                      onLongPress={() => remove(f)} delayLongPress={380} accessibilityRole="button" accessibilityLabel={T('Открыть {0}', f.name)}
                      accessibilityHint={T('Долгое нажатие — убрать')}>
            <View style={s.favPic}>{f.game ? <Cover conn={conn} game={{ id: f.id, name: '' }} style={s.favCover} /> : <AppIcon conn={conn} id={f.id} size={44} />}</View>
            <Text style={s.favName} numberOfLines={1}>{f.name}</Text>
          </PressScale>
          </View>
        ))}
        {favs && favs.length < FAVS_MAX && (
          <View style={s.favSlot}>
          <PressScale style={s.fav} scaleTo={0.92} onPress={onAdd} accessibilityRole="button" accessibilityLabel={T('Добавить игру или программу')}>
            <View style={[s.favPic, s.favAdd]}><Text style={s.plus}>+</Text></View>
            <Text style={s.favName}>{T('Добавить')}</Text>
          </PressScale>
          </View>
        )}
      </View>
    </Tile>
  );
});

// ---------- температура за час ----------
export const ChartTile = memo(function ChartTile({ conn, onOpen }) {
  const { data, error } = useTile(useCallback(() => api.history(conn, 3600), [conn]), 60e3);
  const [w, setW] = useState(0);
  const last = (l) => l?.[l.length - 1];
  return (
    <PressScale style={s.tile} scaleTo={0.98} onPress={onOpen} accessibilityRole="button" accessibilityLabel={T('График температуры, открыть «Систему»')}>
      <View style={s.head}>
        <Text style={s.title}>{T('Температура за час')}</Text>
        <View style={s.temps}>
          {data ? SERIES.map((x) => (
            <View key={x.key} style={s.legend}>
              <View style={[s.dot, { backgroundColor: x.color }]} />
              <Text style={s.sub}>{x.name} <Text style={s.num}>{deg(last(data[x.key]))}</Text></Text>
            </View>
          )) : null}
        </View>
      </View>
      <View onLayout={(e) => setW(e.nativeEvent.layout.width)}>
        {data && w ? <MiniChart data={data} width={w} height={84} /> : <Note text={error || T('Загружаю…')} />}
      </View>
    </PressScale>
  );
});

// ---------- память и диски ----------
const GB = 1024 ** 3;
const size = (b) => (b >= 1000 * GB ? T('{0} ТБ', (b / GB / 1024).toFixed(1)) : T('{0} ГБ', Math.round(b / GB)));
function Meter({ name, part, text }) {
  const full = part >= 0.9;
  return (
    <View style={s.meter} accessible accessibilityLabel={`${name}: ${text}`}>
      <View style={s.head}><Text style={s.sub}>{name}</Text><Text style={[s.sub, { color: full ? C.warn : C.text }]}>{text}</Text></View>
      <View style={s.bar}><View style={[s.fill, { width: `${Math.round(Math.min(1, part) * 100)}%` }, full && { backgroundColor: C.warn }]} /></View>
    </View>
  );
}
export const StorageTile = memo(function StorageTile({ conn, status }) {
  const { data, error } = useTile(useCallback(() => api.disks(conn), [conn]), 60e3);
  const mem = status?.memory;
  return (
    <Tile title={T('Память и диски')}>
      {mem?.total_gb ? <Meter name={T('Оперативная память')} part={mem.used_gb / mem.total_gb}
                              text={T('занято {0} из {1} ГБ', Math.round(mem.used_gb), Math.round(mem.total_gb))} /> : null}
      {(data?.disks || []).map((d) => (
        <Meter key={d.name} name={fromPc(d.name)} part={1 - d.free / d.total} text={T('свободно {0} из {1}', size(d.free), size(d.total))} />
      ))}
      {!data ? <Note text={error || T('Загружаю…')} /> : null}
    </Tile>
  );
});

// ---------- последние файлы ----------
export const RecentTile = memo(function RecentTile({ conn, off, onToast, onOpenFiles }) {
  const { data, error } = useTile(useCallback(() => api.recentFiles(conn), [conn]), 60e3, !off);
  const shown = useRef([]);
  const [loading, setLoading] = useState(0);
  const onBusy = useCallback((b) => setLoading((n) => Math.max(0, n + (b ? 1 : -1))), []);
  if (off) return <Off title={T('Последние файлы')} />;
  if (!loading) shown.current = (data?.items || []).slice(0, 4);     // пока файл качается, список не двигаем: строка исчезла бы вместе с загрузкой
  const items = shown.current;
  return (
    <Tile title={T('Последние файлы')} right={
      <PressScale onPress={onOpenFiles} hitSlop={10} accessibilityRole="button"><Text style={s.link}>{T('Все файлы')}</Text></PressScale>}>
      {!data ? <Note text={error || T('Загружаю…')} /> : null}
      {data && !items.length ? <Note text={T('Свежих файлов нет')} /> : null}
      {items.map((it) => <PcFile key={`${it.root}/${it.path}`} conn={conn} root={it.root} path={it.path} it={it} go={0} onToast={onToast} onBusy={onBusy} />)}
    </Tile>
  );
});

// ---------- мои ПК ----------
export const PcsTile = memo(function PcsTile({ onPick, onOpenPcs }) {
  const { list, active } = usePcs();
  const online = useOnline(list, active, 20e3, 10 * 60e3);
  const leaveFiles = useLeaveFiles();
  const pick = async (id) => { if (id !== active && await leaveFiles()) onPick(id); };
  return (
    <Tile title={T('Мои ПК')} right={
      <PressScale onPress={onOpenPcs} hitSlop={10} accessibilityRole="button"><Text style={s.link}>{T('Изменить')}</Text></PressScale>}>
      {list.map((c) => {
        const id = idOf(c), on = id === active, live = online[id];
        const about = c.needsKey ? T('Нужно подключиться заново') : live === undefined ? T('Проверяю…') : live ? T('В сети') : seenText(c) || T('Не в сети');
        return (
          <PressScale key={id} style={[s.pc, on && { borderColor: colorOf(c) }]} scaleTo={0.98} onPress={() => pick(id)} accessibilityRole="button"
                      accessibilityState={{ selected: on }} accessibilityLabel={`${nameOf(c)}, ${about}`}>
            <Icon name={picOf(iconOf(c))} color={colorOf(c)} size={26} />
            <View style={{ flex: 1 }}>
              <Text style={s.pcName} numberOfLines={1}>{nameOf(c)}</Text>
              <Text style={[s.sub, { color: live ? C.ok : C.dim }]} numberOfLines={1}>{about}</Text>
            </View>
            {live ? [['cpu', T('ЦП')], ['gpu', T('ГП')]].map(([k, text]) => (live[k] == null ? null : (
              <View key={k} style={s.pcTemp}><Text style={s.sub}>{text}</Text><Text style={[s.big, { color: tempColor(live[k], k) }]}>{live[k]}°</Text></View>
            ))) : null}
          </PressScale>
        );
      })}
      {list.length < 2 ? <Note text={T('Добавь второй ПК, и он появится здесь')} /> : null}
    </Tile>
  );
});

const s = StyleSheet.create({
  pc: { flexDirection: 'row', alignItems: 'center', gap: 12, paddingVertical: 10, paddingHorizontal: 12, borderRadius: 16, borderWidth: 1, borderColor: C.line, backgroundColor: C.card2 },
  pcName: { fontFamily: F.bold, color: C.text, fontSize: 15 },
  pcTemp: { alignItems: 'center', minWidth: 38 },
  tile: { backgroundColor: C.card, borderRadius: 22, borderWidth: 1, borderColor: C.line, padding: 14, gap: 10 },
  head: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 10 },
  title: { fontFamily: F.black, color: C.text, fontSize: 16, flexShrink: 1 },
  row: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  big: { fontFamily: F.black, color: C.text, fontSize: 16 },
  sub: { fontFamily: F.medium, color: C.muted, fontSize: 13 },
  num: { fontFamily: F.black, color: C.text },
  note: { fontFamily: F.medium, color: C.dim, fontSize: 14 },
  link: { fontFamily: F.bold, color: C.accent2, fontSize: 14 },
  cat: { width: 72, alignItems: 'center' },
  art: { width: 56, height: 56, borderRadius: 14, overflow: 'hidden', backgroundColor: C.card2, alignItems: 'center', justifyContent: 'center' },
  controls: { flexDirection: 'row', alignItems: 'center', justifyContent: 'center', gap: 18 },
  round: { width: 44, height: 44, borderRadius: 22, backgroundColor: C.card2, alignItems: 'center', justifyContent: 'center' },
  playBtn: { width: 54, height: 54, borderRadius: 27, backgroundColor: C.accent },
  bar: { height: 8, borderRadius: 4, backgroundColor: C.line, overflow: 'hidden' },
  fill: { height: '100%', borderRadius: 4, backgroundColor: C.accent },
  cover: { width: 72, height: 108, borderRadius: 12 },
  temps: { flexDirection: 'row', gap: 14 },
  legend: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  dot: { width: 8, height: 8, borderRadius: 4 },
  meter: { gap: 6 },
  favs: { flexDirection: 'row', flexWrap: 'wrap', rowGap: 12 },
  favSlot: { width: '25%', paddingHorizontal: 3 },
  fav: { alignItems: 'center', gap: 6 },
  favPic: { width: 56, height: 56, alignItems: 'center', justifyContent: 'center' },
  favCover: { width: 40, height: 56, borderRadius: 8, padding: 0 },
  favAdd: { borderRadius: 18, borderWidth: 1, borderStyle: 'dashed', borderColor: C.dim },
  favName: { fontFamily: F.bold, color: C.label, fontSize: 12, textAlign: 'center' },
  plus: { fontFamily: F.black, color: C.accent2, fontSize: 24, lineHeight: 28 },
});
