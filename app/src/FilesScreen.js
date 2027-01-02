// «Ещё» → «Файлы»: отправить на ПК, забрать то, что перетащили в окно Nyx, и папки ПК.
import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Animated, BackHandler, Dimensions, Easing, Image, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { File } from 'expo-file-system';
import * as Clipboard from 'expo-clipboard';
import * as Sharing from 'expo-sharing';
import { api, pcFiles } from './api';
import Icon from './icons';
import { useDialog } from './dialog';
import { FadeIn, PressScale, Toast } from './motion';
import { useFileThumb, useOutThumb } from './pcImages';
import { C, DARK, F } from './theme';
import useFileSearch from './useFileSearch';
import usePoll, { keep } from './usePoll';
import { cancelUpload, dropFailed, listenUploads, sendFiles, startDownload, stopDownload, useDownload, useUploads } from './jobs';
import { cleanInbox, fmtSize, isMedia } from './transfer';
import { plainName } from './crypto';
import { nameOf, usePcs } from './pcs';
import { fromPc, plural, T } from './lang';
import { thrifty } from './remote';
import { mayDownload } from './traffic';

function Progress({ p, info }) {
  return (
    <>
      <View style={s.bar}><View style={[s.barFill, { width: `${Math.round(p * 100)}%` }]} /></View>
      {info ? <Text style={s.speed}>{info}</Text> : null}
    </>
  );
}

const extOf = (name) => { const i = name.lastIndexOf('.'); return i > 0 ? name.slice(i + 1, i + 6).toUpperCase() : ''; };

// превью как в проводнике (фото/видео — кадр, остальное — значок типа) + расширение в уголке
function Thumb({ uri, name, tile }) {
  const ext = extOf(name);
  return (
    <View style={tile ? s.tileThumb : s.thumb}>
      {uri ? <Image source={{ uri }} style={isMedia(name) ? (tile ? s.tileImg : s.thumbImg) : s.thumbIcon} fadeDuration={120} />
        : <Icon name="file" color={C.accent2} size={tile ? 30 : 22} />}
      {ext ? <View style={s.ext}><Text style={s.extText}>{ext}</Text></View> : null}
    </View>
  );
}
const PcThumb = ({ conn, root, path, size, mtime, name, tile }) => <Thumb uri={useFileThumb(conn, root, path, size, mtime)} name={name} tile={tile} />;
const OutThumb = ({ conn, id, name }) => <Thumb uri={useOutThumb(conn, id)} name={name} />;

// строка файла: скачать → сразу сохранить на телефон (фото/видео — в галерею, остальное — в «Загрузки»)
// go — счётчик «скачай меня» снаружи (выбрали несколько и нажали «Скачать»);
// selecting/selected/onSelect/onLongPress — режим выбора в «Папках ПК»
// id — ключ файла в jobs.js: само скачивание живёт там и не обрывается, если строка пропала с экрана
function FileRow({ id, name: raw, size, sub, fetchChunk, onToast, thumb, go = 0, selecting, selected, onSelect, onLongPress, tile, holdHint, onBusy }) {
  const name = plainName(raw);
  const state = useDownload(id);
  const ask = useDialog();
  // «скачалось»: строка вспыхивает, галочка выпрыгивает пружинкой
  const flash = useRef(new Animated.Value(0)).current;
  const pop = useRef(new Animated.Value(1)).current;
  const was = useRef(state);
  useEffect(() => {
    const old = was.current;
    was.current = state;
    if (old === state) return;
    if (state.error && state.error !== old.error) onToast(state.error);
    if (!state.file || old.file) return;
    if (state.where) onToast(T('Сохранено {0}', state.where));
    flash.setValue(1); pop.setValue(0);
    Animated.parallel([
      Animated.timing(flash, { toValue: 0, duration: 1100, easing: Easing.out(Easing.quad), useNativeDriver: true }),
      Animated.spring(pop, { toValue: 1, friction: 4, tension: 140, useNativeDriver: true }),
    ]).start();
  }, [state, onToast, flash, pop]);
  const get = async () => {
    const paid = thrifty();
    if (await mayDownload(ask, size)) startDownload(id, { name, size, fetchChunk, paid });
  };
  const stop = () => stopDownload(id);
  // «скачай» снаружи — только на изменение, не при появлении строки
  const lastGo = useRef(go);
  useEffect(() => {
    if (go !== lastGo.current) { lastGo.current = go; if (go) get(); }
  }, [go]);   // eslint-disable-line react-hooks/exhaustive-deps
  const share = () => Sharing.shareAsync(state.file.uri, { dialogTitle: name }).catch(() => {});
  const working = state.p != null || !!state.queued;
  useEffect(() => {
    if (!working || !onBusy) return undefined;
    onBusy(true);
    return () => onBusy(false);
  }, [working, onBusy]);
  const flashView = <Animated.View pointerEvents="none" style={[StyleSheet.absoluteFill, s.flash, { opacity: flash }]} />;
  const done = state.file && (
    <Animated.View style={{ transform: [{ scale: pop.interpolate({ inputRange: [0, 1], outputRange: [0.3, 1] }) }] }}>
      {tile ? <View style={s.tileDone}><Text style={s.checkMark}>✓</Text></View>
        : <PressScale style={s.small} onPress={share}><Text style={s.smallText}>{T('Открыть')}</Text></PressScale>}
    </Animated.View>
  );
  if (tile) {
    // плитка (фото-папки): тап — скачать (или выбрать), зажать — выбор нескольких
    return (
      <PressScale style={[s.tile, selected && s.rowSel]} scaleTo={0.95} onLongPress={onLongPress} delayLongPress={350}
                  onPress={selecting ? onSelect : working ? stop : state.file ? share : get}
                  accessibilityRole="button" accessibilityLabel={name}>
        {thumb}
        {flashView}
        {state.p != null && <View style={s.tileBar}><Progress p={state.p} /></View>}
        {state.queued && <View style={s.tileBadge}><Text style={s.tileBadgeText}>{T('в очереди')}</Text></View>}
        {selecting ? <View style={[s.check, s.tileCheck, selected && s.checkOn]}>{selected && <Text style={s.checkMark}>✓</Text>}</View>
          : state.file ? <View style={s.tileCheck}>{done}</View> : null}
      </PressScale>
    );
  }
  return (
    <PressScale style={[s.row, selected && s.rowSel]} scaleTo={0.98} disabled={!selecting && !onLongPress} accessibilityHint={holdHint}
                onPress={selecting ? onSelect : undefined} onLongPress={onLongPress} delayLongPress={350}>
      {flashView}
      {thumb}
      <View style={{ flex: 1 }}>
        <Text style={s.name} numberOfLines={2}>{name}</Text>
        {state.p != null ? <Progress p={state.p} info={state.info} />
          : <Text style={[s.sub, state.where && { color: C.ok }, state.error && { color: C.danger }]}>
              {state.queued ? T('в очереди…') : state.error ? state.error : state.where ? T('✓ Сохранено {0}', state.where) : [fmtSize(size), sub].filter(Boolean).join(' · ')}
            </Text>}
      </View>
      {selecting ? (
        <View style={[s.check, selected && s.checkOn]}>{selected && <Text style={s.checkMark}>✓</Text>}</View>
      ) : working ? (
        <PressScale style={s.iconBtn} scaleTo={0.9} onPress={stop}
                    accessibilityRole="button" accessibilityLabel={T('Отменить {0}', name)}>
          <Text style={s.cancelX}>✕</Text>
        </PressScale>
      ) : state.file ? done : (
        <PressScale style={s.iconBtn} scaleTo={0.9} onPress={get} accessibilityRole="button" accessibilityLabel={T('Скачать {0}', name)}>
          <Icon name="download" color={C.text} size={20} />
        </PressScale>
      )}
    </PressScale>
  );
}

// строка папки ПК: перерисовывается, только если изменилась она сама
export const PcFile = memo(function PcFile({ conn, root, path, it, tile, go, selecting, selected, onToggle, onToast, sub, onHold, onBusy }) {
  const toggle = onToggle && (() => onToggle(it.name));
  return (
    <FileRow id={`${root}/${path}|${it.size}|${it.mtime}`} name={it.name} size={it.size} onToast={onToast} go={go} tile={tile} onBusy={onBusy}
             selecting={selecting} selected={selected} onSelect={toggle} onLongPress={onHold ? () => onHold(it) : toggle} sub={sub}
             holdHint={onHold ? T('Удерживай, чтобы открыть папку файла') : undefined}
             thumb={<PcThumb conn={conn} root={root} path={path} size={it.size} mtime={it.mtime} name={it.name} tile={tile} />}
             fetchChunk={(off) => api.fileGet(conn, root, path, off)} />
  );
});

// найденное: папку — открыть, файл — скачать сразу; зажать файл — открыть его папку
const parent = (p) => p.split('/').slice(0, -1).join('/');
function Found({ conn, found, limit, onOpen, onToast }) {
  const { items, busy, more, error, retry } = found;
  const openParent = useCallback((it) => onOpen(it, parent(it.path)), [onOpen]);
  if (!items) return null;
  return (
    <>
      <Text style={s.tip} accessibilityLiveRegion="polite">
        {busy ? T('Ищу на ПК…') : error ? error : !items.length ? T('Ничего не нашлось. Проверь название или введи только его часть')
          : more ? T('Показаны первые {0}. Напиши название точнее', items.length) : T('Найдено: {0}. Зажми файл, чтобы открыть его папку', items.length)}
      </Text>
      {busy && items.length > 0 && <Text style={s.tip}>{T('Уже найдено: {0}', items.length)}</Text>}
      {!!error && <PressScale style={[s.small, { alignSelf: 'flex-start' }]} onPress={retry}><Text style={s.smallText}>{T('Искать снова')}</Text></PressScale>}
      {items.slice(0, limit).map((it) => {
        const where = [fromPc(it.label), parent(it.path)].filter(Boolean).join(' / ');
        return it.dir ? (
          <PressScale key={`${it.root}/${it.path}`} style={s.row} scaleTo={0.98} onPress={() => onOpen(it, it.path)} accessibilityRole="button">
            <View style={s.thumb}><Icon name="folder" color={C.accent2} size={22} /></View>
            <View style={{ flex: 1 }}>
              <Text style={s.name} numberOfLines={2}>{plainName(it.name)}</Text>
              <Text style={s.sub} numberOfLines={2}>{where}</Text>
            </View>
            <Icon name="chevron" color={C.dim} size={18} />
          </PressScale>
        ) : <PcFile key={`${it.root}/${it.path}`} conn={conn} root={it.root} path={it.path} it={it} go={0} onToast={onToast} sub={where} onHold={openParent} />;
      })}
    </>
  );
}

const PAGE = 60;    // столько строк показываем сразу; докрутили до конца — ещё столько же (в папке бывает 2000 файлов)

// more — сюда кладём «покажи ещё»: зовёт прокрутка экрана
const Browser = memo(function Browser({ conn, onToast, top, more }) {
  const [roots, setRoots] = useState(null);
  const [why, setWhy] = useState('');               // почему папок нет: ПК не ответил или запретил
  const [at, setAt] = useState(null);          // { root, label, path, home } — home: сюда пришли из поиска, «назад» вернёт к находкам
  const [canSearch, setCanSearch] = useState(false);   // старый Nyx на ПК искать не умеет
  const [q, setQ] = useState('');
  const found = useFileSearch(conn, q);
  const [items, setItems] = useState(null);
  const [sel, setSel] = useState(null);         // null — обычный режим; Set имён — выбор нескольких
  const [go, setGo] = useState({});             // имя → счётчик «скачай»
  const [limit, setLimit] = useState(PAGE);
  const [grid, setGrid] = useState(null);       // null — решаем сами: в папке в основном фото/видео → плитка
  useEffect(() => { setSel(null); setGrid(null); setGo({}); setLimit(PAGE); }, [at, q]);
  const total = (at ? items : found.items)?.length || 0;
  const open = useCallback((it, path) => setAt({ root: it.root, label: fromPc(it.label), path, home: path }), []);
  useEffect(() => {
    more.current = () => setLimit((l) => (l < total ? l + PAGE : l));
    return () => { more.current = null; };
  }, [more, total]);
  const toggle = useCallback((name) => setSel((cur) => {
    const n = new Set(cur || []);
    if (n.has(name)) n.delete(name); else n.add(name);
    return n.size ? n : null;
  }), []);
  // ПК спал или запретил — спрашиваем снова сами, пока не получится
  usePoll(useCallback(async (on) => {
    try {
      const r = await api.fileRoots(conn);
      if (on()) { setRoots(r.roots); setCanSearch(!!r.search); setWhy(''); }
      return true;
    } catch (e) {
      if (on()) { setRoots((old) => old || []); setWhy(e.message); }
      return false;
    }
  }, [conn]), 0);
  useEffect(() => {
    if (!at) return undefined;
    let dead = false, timer = null, told = false;     // ответ старой папки не должен затереть новую
    setItems(null);
    const load = () => api.fileList(conn, at.root, at.path).then((r) => !dead && setItems(r.items), (e) => {
      if (dead) return;
      if (!told) onToast(e.message);
      told = true;
      if (e.kind === 'offline') timer = setTimeout(load, 4000);      // ПК молчит — это не «пусто»
      else setItems([]);
    });
    load();
    return () => { dead = true; clearTimeout(timer); };
  }, [conn, at, onToast]);
  const up = useCallback(() => setAt((a) => {
    if (!a || a.home === a.path) return null;                     // пришли из поиска — назад к находкам
    const parts = a.path.split('/').filter(Boolean);
    return parts.length ? { ...a, path: parts.slice(0, -1).join('/') } : null;
  }), []);
  // системная «назад»: снять выбор → папкой выше (или к находкам) → стереть поиск → и только потом закрыть «Файлы»
  const deep = !!(sel || at || q);
  useEffect(() => {
    if (!deep) return undefined;
    const h = BackHandler.addEventListener('hardwareBackPress', () => { if (sel) setSel(null); else if (at) up(); else setQ(''); return true; });
    return () => h.remove();
  }, [deep, sel, at, up]);
  if (!at) {
    return (
      <View style={s.list}>
        {canSearch && (
          <View style={s.searchBox}>
            <Icon name="search" color={C.dim} size={20} />
            <TextInput style={s.search} value={q} onChangeText={setQ} placeholder={T('Найти файл на ПК')} placeholderTextColor={C.dim}
                       autoCorrect={false} autoCapitalize="none" returnKeyType="search" maxLength={100} accessibilityLabel={T('Найти файл на ПК')} />
            {!!q && (
              <PressScale style={s.searchX} scaleTo={0.9} onPress={() => setQ('')} accessibilityRole="button" accessibilityLabel={T('Очистить поиск')}>
                <Text style={s.cancelX}>✕</Text>
              </PressScale>
            )}
          </View>
        )}
        {found.on ? <Found conn={conn} found={found} limit={limit} onOpen={open} onToast={onToast} /> : top}
        {(found.on ? [] : roots || []).map((r, i, all) => (
          <View key={r.id}>
            {r.drive && !all[i - 1]?.drive && <Text style={s.section}>{T('Диски')}</Text>}
          <PressScale style={s.row} scaleTo={0.98} onPress={() => setAt({ root: r.id, label: fromPc(r.name), path: '' })}>
            <Icon name={r.drive ? 'drive' : 'folder'} color={C.accent2} size={22} />
            <Text style={[s.name, { flex: 1 }]}>{fromPc(r.name)}</Text>
            <Icon name="chevron" color={C.dim} size={18} />
          </PressScale>
          </View>
        ))}
        {why && !found.on ? <Text style={s.empty}>{why}</Text> : null}
        {roots === null && <Text style={s.empty}>{T('Загружаю…')}</Text>}
      </View>
    );
  }
  const files = (items || []).filter((it) => !it.dir);
  const media = files.filter((it) => isMedia(it.name)).length;
  const asGrid = grid ?? (files.length >= 4 && media / files.length >= 0.6);
  const tileW = Math.floor((Dimensions.get('window').width - 40 - 16) / 3);
  const pathOf = (it) => (at.path ? `${at.path}/${it.name}` : it.name);
  // показываем по порядку: папки, плитка фото и видео, остальные файлы — всего не больше limit
  const dirs = (items || []).filter((it) => it.dir);
  const tiles = files.filter((it) => asGrid && isMedia(it.name));
  const lines = files.filter((it) => !asGrid || !isMedia(it.name));
  const left = Math.max(0, limit - dirs.length);
  const shown = [[true, tiles.slice(0, left)], [false, lines.slice(0, Math.max(0, left - tiles.length))]];
  const downloadSel = () => {
    setGo((g) => { const n = { ...g }; for (const k of sel) n[k] = (n[k] || 0) + 1; return n; });
    onToast(T('Скачиваю: {0}', sel.size));
    setSel(null);
  };
  return (
    <View style={s.list}>
      {sel ? (
        <View style={s.selBar}>
          <Text style={[s.name, { flex: 1 }]}>{T('Выбрано: {0}', sel.size)}</Text>
          <PressScale style={s.small} onPress={() => setSel(null)}><Text style={s.smallText}>{T('Отмена')}</Text></PressScale>
          <PressScale style={[s.small, { backgroundColor: C.accent }]} onPress={downloadSel}>
            <Text style={[s.smallText, { color: '#fff' }]}>{T('Скачать')}</Text>
          </PressScale>
        </View>
      ) : items && items.some((it) => !it.dir) ? (
        <Text style={s.tip}>{T('Зажми файл, чтобы выбрать несколько')}</Text>
      ) : null}
      <PressScale style={s.row} scaleTo={0.98} onPress={up}>
        <Icon name="back" color={C.text} size={20} />
        <Text style={[s.name, { flex: 1 }]} numberOfLines={1}>{at.label}{at.path ? ` / ${at.path}` : ''}</Text>
        {media > 0 && (
          <PressScale style={s.viewBtn} scaleTo={0.9} onPress={() => { setSel(null); setGrid(!asGrid); }} accessibilityRole="button"
                      accessibilityLabel={asGrid ? T('Показать списком') : T('Показать плиткой')}>
            <Text style={s.smallText}>{asGrid ? '☰' : '▦'}</Text>
          </PressScale>
        )}
      </PressScale>
      {items === null && <Text style={s.empty}>{T('Загружаю…')}</Text>}
      {items && !items.length && <Text style={s.empty}>{T('Пусто')}</Text>}
      {dirs.slice(0, limit).map((it) => (
        <PressScale key={`d${it.name}`} style={s.row} scaleTo={0.98} onPress={() => setAt({ ...at, path: pathOf(it) })}>
          <Icon name="folder" color={C.accent2} size={22} />
          <Text style={[s.name, { flex: 1 }]} numberOfLines={2}>{plainName(it.name)}</Text>
          <Icon name="chevron" color={C.dim} size={18} />
        </PressScale>
      ))}
      {/* плитка — только для фото и видео; архивы, exe, документы остаются строками */}
      {shown.map(([tile, list]) => list.length > 0 && (
          <View key={tile ? 'grid' : 'rows'} style={tile ? s.grid : null}>
            {list.map((it) => (
              <View key={`f${it.name}`} style={tile ? { width: tileW, height: tileW } : { marginBottom: 8 }}>
                <PcFile conn={conn} root={at.root} path={pathOf(it)} it={it} tile={tile} go={go[it.name] || 0}
                        selecting={!!sel} selected={!!sel?.has(it.name)} onToggle={toggle} onToast={onToast} />
              </View>
            ))}
          </View>
        ))}
    </View>
  );
});

const sameNames = (a, b) => a.length === b.length && a.every((x, i) => x.key === b[i].key);

// incoming — прислали через «Поделиться» (share.js); onIncoming() — забрали
export default function FilesScreen({ conn, onBack, incoming, onIncoming }) {
  const [tab, setTab] = useState('pc');               // 'pc' — папки ПК; 'phone' — отправка с телефона
  const [inOutbox, setInOutbox] = useState(false);    // открыта папка «Для телефона»
  const [outbox, setOutbox] = useState(null);
  const [picked, setPicked] = useState([]);           // [{ key, file, name, size }] — выбрали, ещё не отправили
  const { waiting, items: sending, failed } = useUploads();   // ждём «Принять» на ПК; что сейчас отправляется; что не вышло
  const ask = useDialog();
  const [toast, setToast] = useState('');
  const toastTimer = useRef(null);
  const onToast = useCallback((t) => {
    setToast(t); clearTimeout(toastTimer.current); toastTimer.current = setTimeout(() => setToast(''), 2600);
  }, []);
  useEffect(() => {
    cleanInbox();
    const off = listenUploads(onToast);
    return () => { off(); clearTimeout(toastTimer.current); };
  }, [onToast]);
  useEffect(() => {
    const sub = BackHandler.addEventListener('hardwareBackPress', () => {
      if (tab === 'pc' && inOutbox) { setInOutbox(false); return true; }
      onBack(); return true;
    });
    return () => sub.remove();
  }, [onBack, tab, inOutbox]);
  // «Для телефона» — обновляем, пока экран открыт: перетащила файл в окно Nyx и нажала «Отправить» — через пару секунд он тут
  usePoll(useCallback(async (on) => {
    try { const r = await api.fileOutbox(conn); if (on()) setOutbox(keep(r.items)); return true; }
    catch { if (on()) setOutbox((o) => o ?? []); return false; }
  }, [conn]), tab === 'pc' ? 3000 : 10000);
  const more = useRef(null);
  const onScroll = useCallback(({ nativeEvent: { layoutMeasurement: a, contentOffset: b, contentSize: c } }) => {
    if (b.y + a.height > c.height - a.height) more.current?.();      // до конца меньше экрана — показываем ещё
  }, []);

  // буфер обмена: только текст (ссылки, адреса). Показываем начало — чтобы было видно, что ушло.
  const short = (t) => (t.length > 40 ? `${t.slice(0, 40).replace(/\s+/g, ' ')}…` : t.replace(/\s+/g, ' '));
  const clipToPc = async () => {
    let text = '';
    try { text = await Clipboard.getStringAsync(); } catch { /* */ }
    if (!text) { onToast(T('На телефоне ничего не скопировано')); return; }
    api.clipSet(conn, text).then(() => onToast(T('На ПК: «{0}» — вставь Ctrl+V', short(text))), (e) => onToast(e.message));
  };
  // меню буфера: видно, что сейчас скопировано на ПК, и две стрелки — туда и обратно
  const clipMenu = async () => {
    let pcText = null;
    try { pcText = (await api.clipGet(conn)).text || ''; } catch (e) {
      if (e.kind === 'denied') { onToast(e.message); return; }        // остальное — покажем без превью
    }
    const k = await ask({
      title: T('Буфер обмена'),
      text: pcText == null ? T('ПК не ответил — но попробовать можно.')
        : pcText ? T('Сейчас на ПК скопировано:\n«{0}»', pcText.length > 120 ? `${pcText.slice(0, 120)}…` : pcText)
          : T('На ПК сейчас не скопировано текста.'),
      buttons: [
        { key: 'to', text: T('Мой текст → на ПК'), primary: true },
        ...(pcText ? [{ key: 'from', text: T('С ПК → на телефон') }] : []),
        { key: 'no', text: T('Закрыть') },
      ],
    });
    if (k === 'to') clipToPc();
    if (k === 'from') {
      try { await Clipboard.setStringAsync(pcText); onToast(T('Скопировано: «{0}»', short(pcText))); } catch (e) { onToast(e.message || T('Не получилось')); }
    }
  };

  // «+ Выбрать файлы»: только складываем в список, ничего не отправляем
  const pick = async () => {
    // свой выбор файлов expo-file-system: он сразу даёт право читать файл (у document-picker в Expo Go его нет)
    let res;
    try { res = await File.pickFileAsync({ multipleFiles: true }); } catch (e) { onToast(e.message || T('Не получилось выбрать файл')); return; }
    if (res.canceled || !res.result?.length) return;
    // размер узнаём сразу: ровно его ПК и подтвердит
    const sizeOf = (f) => { try { return f.size > 0 ? f.size : (new File(f.uri).size || 0); } catch { return 0; } };
    const add = res.result.map((file, i) => ({ key: `${Date.now()}-${i}`, file, name: file.name || 'file', size: sizeOf(file) }));
    setPicked((l) => {
      const seen = new Set(l.map((x) => `${x.name}|${x.size}`));
      const n = [...l, ...add.filter((x) => !seen.has(`${x.name}|${x.size}`))];
      return n.length > 50 ? (onToast(T('За раз — не больше 50 файлов')), n.slice(0, 50)) : n;
    });
  };

  // «Отправить на ПК»: подтверждаем на телефоне → ждём «Принять» на ПК → отправляем ровно эти файлы
  const sendBusy = useRef(false);
  const send = () => sendNow(picked);
  const sendNow = async (jobs, again) => {
    if (!jobs.length || waiting || sendBusy.current) return;
    sendBusy.current = true;
    try { await sendJobs(jobs, again); } finally { sendBusy.current = false; }
  };
  const { list } = usePcs();
  const toPc = list.length > 1 ? `${T('ПК: {0}', nameOf(conn))}\n` : '';        // ПК несколько — пишем, на какой
  // again — «Повторить»: эти файлы уже подтверждали, спрашиваем, только если уйдёт трафик
  const sendJobs = async (jobs, again) => {
    const total = jobs.reduce((a, j) => a + j.size, 0), paid = thrifty();
    const k = again && !paid ? 'ok' : await ask({
      title: T('Отправить {0} {1} на ПК?', jobs.length, plural(jobs.length, T('файл'), T('файла'), T('файлов'))),
      text: toPc + (paid ? `${T('Телефон на мобильном интернете — уйдёт трафик.')}\n` : '') + (pcFiles.auto_accept ? T('Всего {0}. ПК примет их без вопроса.', fmtSize(total)) : T('Всего {0}. На ПК всплывёт окно Nyx — там нужно нажать «Принять».', fmtSize(total))),
      buttons: [{ key: 'no', text: T('Отмена') }, { key: 'ok', text: T('Отправить'), primary: true }],
    });
    if (k !== 'ok') return;
    await sendFiles(conn, jobs, () => {
      sendBusy.current = false;         // ПК принял: пока эти едут, можно отправить ещё или повторить
      setPicked((l) => (sameNames(l, jobs) ? [] : l.filter((x) => !jobs.some((j) => j.key === x.key))));
    }, paid);
  };

  useEffect(() => {
    if (!incoming) return;
    onIncoming();
    const { text, files, lost } = incoming;
    (async () => {
      if (text) {
        const k = await ask({
          title: T('Скопировать на ПК?'), text: `${toPc}«${text.length > 200 ? `${text.slice(0, 200)}…` : text}»`,
          buttons: [{ key: 'no', text: T('Отмена') }, { key: 'ok', text: T('Скопировать'), primary: true }],
        });
        if (k === 'ok') api.clipSet(conn, text).then(() => onToast(T('На ПК: «{0}» — вставь Ctrl+V', short(text))), (e) => onToast(e.message));
        return;
      }
      if (lost > 0) onToast(files.length ? T('Не получилось прочитать файлов: {0}', lost) : T('Не получилось прочитать файл'));
      if (!files.length) return;
      // к тому, что уже выбрано и ещё не отправлено
      const all = [...picked, ...files], jobs = all.slice(0, 50);
      if (all.length > 50) onToast(T('За раз — не больше 50 файлов'));
      setTab('phone');
      setPicked(jobs);
      if (waiting || sendBusy.current) return;         // ПК ещё не ответил про прошлые — эти подождут в списке
      // принимает ли ПК без вопроса — от этого зависит, что написать
      if (pcFiles.auto_accept === undefined) await api.fileRoots(conn).catch(() => {});
      await sendNow(jobs);
    })();
  }, [incoming]);   // eslint-disable-line react-hooks/exhaustive-deps

  const fresh = (outbox || []).filter((f) => !f.got).length;
  const outboxEntry = useMemo(() => (
    <PressScale style={[s.row, s.rowFeature]} scaleTo={0.98} onPress={() => setInOutbox(true)}>
      <Icon name="download" color={C.accent2} size={22} />
      <View style={{ flex: 1 }}>
        <Text style={s.name}>{T('Для телефона')}</Text>
        <Text style={s.sub}>{T('Что перетащили в окно Nyx на ПК')}</Text>
      </View>
      {fresh > 0 && <View style={s.badge}><Text style={s.badgeText}>{fresh}</Text></View>}
      <Icon name="chevron" color={C.dim} size={18} />
    </PressScale>
  ), [fresh]);

  return (
    <FadeIn style={{ flex: 1 }}>
      <ScrollView contentContainerStyle={s.page} showsVerticalScrollIndicator={false} onScroll={onScroll} scrollEventThrottle={100} keyboardShouldPersistTaps="handled">
        <View style={s.head}>
          <PressScale style={s.back} scaleTo={0.88} onPress={onBack} accessibilityRole="button" accessibilityLabel={T('Назад')}>
            <Icon name="back" color={C.text} />
          </PressScale>
          <Text style={[s.title, { flex: 1 }]}>{T('Файлы')}</Text>
          <PressScale style={s.back} scaleTo={0.88} onPress={clipMenu} accessibilityRole="button" accessibilityLabel={T('Буфер обмена')}>
            <Icon name="clipboard" color={C.accent2} />
          </PressScale>
          <PressScale style={s.back} scaleTo={0.88} accessibilityRole="button" accessibilityLabel={T('Открыть на ПК папку с файлами от телефона')}
                      onPress={() => api.openInbox(conn).then((r) => onToast(T('На ПК открыта папка {0}', fromPc(r?.to || 'Загрузки\\Nyx'))), (e) => onToast(e.message))}>
            <Icon name="folder" color={C.accent2} />
          </PressScale>
        </View>

        <View style={s.seg}>
          {[['pc', T('ПК')], ['phone', T('Телефон')]].map(([k, label]) => (
            <PressScale key={k} style={[s.segItem, tab === k && s.segOn]} scaleTo={0.95} onPress={() => setTab(k)}
                        accessibilityRole="tab" accessibilityState={{ selected: tab === k }}>
              <Text style={[s.segText, tab === k && { color: '#fff' }]}>{label}</Text>
            </PressScale>
          ))}
        </View>

        {tab === 'pc' ? (inOutbox ? (
          <View style={s.list}>
            <PressScale style={s.row} scaleTo={0.98} onPress={() => setInOutbox(false)}>
              <Icon name="back" color={C.text} size={20} />
              <Text style={[s.name, { flex: 1 }]}>{T('Для телефона')}</Text>
            </PressScale>
            {outbox === null && <Text style={s.empty}>{T('Загружаю…')}</Text>}
            {outbox && !outbox.length && (
              <View style={s.emptyBox}>
                <Icon name="laptop" color={C.accent2} size={34} />
                <Text style={s.emptyTitle}>{T('Пока пусто')}</Text>
                <Text style={s.emptySub}>{T('Перетащи файл в окно Nyx на компьютере и нажми «Отправить» — он появится тут')}</Text>
              </View>
            )}
            {(outbox || []).map((f) => (
              <FileRow key={f.id} id={`out/${f.id}`} name={f.name} size={f.size} onToast={onToast} sub={f.got ? T('уже скачан') : null}
                       thumb={<OutThumb conn={conn} id={f.id} name={f.name} />}
                       fetchChunk={(off) => api.fileOutGet(conn, f.id, off)} />
            ))}
          </View>
        ) : <Browser conn={conn} onToast={onToast} top={outboxEntry} more={more} />) : (
          <View style={s.list}>
            {sending.map((x) => (
              <View key={x.key} style={s.row}>
                <View style={s.thumb}><Icon name="upload" color={C.accent2} size={22} /></View>
                <View style={{ flex: 1 }}>
                  <Text style={s.name} numberOfLines={1}>{x.name}</Text>
                  {x.queued ? <Text style={s.sub}>{T('в очереди…')}</Text> : <Progress p={x.p} info={x.info || T('Отправляю на ПК…')} />}
                </View>
                <PressScale style={s.iconBtn} scaleTo={0.9} accessibilityRole="button" accessibilityLabel={T('Отменить {0}', x.name)}
                            onPress={() => cancelUpload(x.key)}>
                  <Text style={s.cancelX}>✕</Text>
                </PressScale>
              </View>
            ))}
            {waiting && (
              <View style={[s.row, s.rowFeature]}>
                <Icon name="laptop" color={C.accent2} size={22} />
                <View style={{ flex: 1 }}>
                  <Text style={s.name}>{T('Ждём подтверждения на ПК…')}</Text>
                  <Text style={s.sub}>{pcFiles.auto_accept ? T('ПК принимает файлы без вопроса') : T('В окне Nyx нажми «Принять»')}</Text>
                </View>
              </View>
            )}
            {failed.map((x) => (
              <View key={x.key} style={s.row}>
                <Thumb uri={isMedia(x.name) ? x.file.uri : null} name={x.name} />
                <View style={{ flex: 1 }}>
                  <Text style={s.name} numberOfLines={1}>{x.name}</Text>
                  <Text style={[s.sub, { color: C.danger }]} numberOfLines={2}>{x.error}</Text>
                </View>
                {!waiting && (
                  <PressScale style={s.iconBtn} scaleTo={0.9} accessibilityRole="button" accessibilityLabel={T('Убрать {0}', x.name)}
                              onPress={() => dropFailed(x.key)}>
                    <Text style={s.cancelX}>✕</Text>
                  </PressScale>
                )}
              </View>
            ))}
            {failed.length > 0 && !waiting && (
              <PressScale style={[s.row, s.again]} scaleTo={0.98} onPress={() => sendNow(failed, true)} accessibilityRole="button">
                <Icon name="refresh" color={C.accent2} size={20} />
                <Text style={s.name}>{failed.length > 1 ? T('Повторить ({0})', failed.length) : T('Повторить')}</Text>
              </PressScale>
            )}
            {picked.map((x) => (
              <View key={x.key} style={s.row}>
                <Thumb uri={isMedia(x.name) ? x.file.uri : null} name={x.name} />
                <View style={{ flex: 1 }}>
                  <Text style={s.name} numberOfLines={2}>{x.name}</Text>
                  <Text style={s.sub}>{fmtSize(x.size)}</Text>
                </View>
                {!waiting && (
                  <PressScale style={s.iconBtn} scaleTo={0.9} accessibilityRole="button" accessibilityLabel={T('Убрать {0}', x.name)}
                              onPress={() => setPicked((l) => l.filter((y) => y.key !== x.key))}>
                    <Text style={s.cancelX}>✕</Text>
                  </PressScale>
                )}
              </View>
            ))}
            {!waiting && (
              <PressScale style={[s.row, s.addRow]} scaleTo={0.98} onPress={pick} accessibilityRole="button">
                <Text style={s.addPlus}>+</Text>
                <Text style={[s.name, { flex: 1 }]}>{picked.length ? T('Добавить ещё') : T('Выбрать файлы')}</Text>
              </PressScale>
            )}
            {!picked.length && !sending.length && !failed.length && !waiting && (
              <Text style={s.emptySub}>{pcFiles.auto_accept ? T('Выбери файлы, проверь список и нажми «Отправить на ПК».') : T('Выбери файлы, проверь список и нажми «Отправить на ПК». На компьютере их нужно будет принять.')}</Text>
            )}
          </View>
        )}
      </ScrollView>
      {tab === 'phone' && picked.length > 0 && !waiting && (
        <View style={s.bottom}>
          <PressScale style={s.sendBtn} scaleTo={0.97} onPress={send} accessibilityRole="button">
            <Icon name="upload" color="#fff" />
            <Text style={s.sendText}>{T('Отправить на ПК ({0})', picked.length)}</Text>
          </PressScale>
        </View>
      )}
      <Toast text={toast} style={s.toast} textStyle={s.toastText} TextComponent={Text} />
    </FadeIn>
  );
}

const s = StyleSheet.create({
  page: { padding: 20, paddingBottom: 100 },
  bottom: { position: 'absolute', left: 20, right: 20, bottom: 12 },
  emptyBox: { alignItems: 'center', gap: 8, paddingVertical: 40, paddingHorizontal: 20 },
  emptyTitle: { fontFamily: F.black, color: C.text, fontSize: 17, textAlign: 'center' },
  emptySub: { fontFamily: F.medium, color: C.dim, fontSize: 14, textAlign: 'center', lineHeight: 20 },
  head: { flexDirection: 'row', alignItems: 'center', gap: 12, marginBottom: 14 },
  back: { width: 40, height: 40, borderRadius: 20, backgroundColor: C.card2, alignItems: 'center', justifyContent: 'center' },
  title: { fontFamily: F.black, fontSize: 26, color: C.text },
  sendBtn: { flexDirection: 'row', alignItems: 'center', justifyContent: 'center', gap: 10, height: 56, borderRadius: 20,
             backgroundColor: C.accent },
  sendText: { fontFamily: F.black, color: '#fff', fontSize: 16 },
  link: { alignSelf: 'center', paddingVertical: 12 },
  linkText: { fontFamily: F.bold, color: C.accent2, fontSize: 14 },
  seg: { flexDirection: 'row', gap: 6, padding: 4, borderRadius: 16, backgroundColor: C.seg },
  segItem: { flex: 1, paddingVertical: 9, borderRadius: 12, alignItems: 'center' },
  segOn: { backgroundColor: C.accent },
  segText: { fontFamily: F.bold, color: C.muted, fontSize: 14 },
  list: { marginTop: 12, gap: 8 },
  row: { flexDirection: 'row', alignItems: 'center', gap: 12, padding: 12, borderRadius: 18, backgroundColor: C.card,
         borderWidth: 1, borderColor: C.line },
  name: { fontFamily: F.bold, color: C.text, fontSize: 15 },
  sub: { fontFamily: F.medium, color: C.dim, fontSize: 12, marginTop: 2 },
  acts: { gap: 6 },
  small: { paddingHorizontal: 12, paddingVertical: 7, borderRadius: 12, backgroundColor: C.card2 },
  smallText: { fontFamily: F.bold, color: C.text, fontSize: 12, textAlign: 'center' },
  iconBtn: { width: 40, height: 40, borderRadius: 20, backgroundColor: C.card2, alignItems: 'center', justifyContent: 'center' },
  bar: { height: 5, borderRadius: 3, backgroundColor: C.line, marginTop: 6, overflow: 'hidden' },
  barFill: { height: 5, borderRadius: 3, backgroundColor: C.accent2 },
  empty: { fontFamily: F.medium, color: C.dim, fontSize: 14, lineHeight: 20, padding: 6 },
  toast: { position: 'absolute', left: 20, right: 20, bottom: 84, backgroundColor: C.toast, borderRadius: 16,
           paddingVertical: 12, paddingHorizontal: 16, borderWidth: 1, borderColor: C.line },
  toastText: { fontFamily: F.medium, color: C.text, fontSize: 14, textAlign: 'center' },
  thumb: { width: 48, height: 48, borderRadius: 12, backgroundColor: C.card2, alignItems: 'center', justifyContent: 'center',
           overflow: 'hidden' },
  thumbImg: { width: 48, height: 48 },
  thumbIcon: { width: 38, height: 38, resizeMode: 'contain' },
  ext: { position: 'absolute', right: 2, bottom: 2, paddingHorizontal: 4, borderRadius: 5, backgroundColor: 'rgba(10,7,19,0.85)' },
  extText: { fontFamily: F.black, color: DARK.text, fontSize: 8 },
  clip: { flexDirection: 'row', alignItems: 'center', gap: 8, padding: 10, paddingLeft: 16, borderRadius: 18,
          backgroundColor: C.card, borderWidth: 1, borderColor: C.line, marginBottom: 12 },
  clipTitle: { flex: 1, fontFamily: F.bold, color: C.text, fontSize: 15 },
  clipBtn: { flexDirection: 'row', alignItems: 'center', gap: 6, paddingHorizontal: 12, paddingVertical: 9, borderRadius: 12,
             backgroundColor: C.card2 },
  flash: { backgroundColor: C.ok, borderRadius: 18, opacity: 0 },
  grid: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  tile: { width: '100%', height: '100%', borderRadius: 16, overflow: 'hidden', backgroundColor: C.card,
          borderWidth: 1, borderColor: C.line },
  tileThumb: { flex: 1, alignItems: 'center', justifyContent: 'center' },
  tileImg: { width: '100%', height: '100%' },
  tileBar: { position: 'absolute', left: 8, right: 8, bottom: 8 },
  tileBadge: { position: 'absolute', left: 6, bottom: 6, paddingHorizontal: 6, paddingVertical: 2, borderRadius: 8,
               backgroundColor: 'rgba(10,7,19,0.85)' },
  tileBadgeText: { fontFamily: F.bold, color: DARK.text, fontSize: 10 },
  tileCheck: { position: 'absolute', top: 6, right: 6 },
  tileDone: { width: 26, height: 26, borderRadius: 13, backgroundColor: C.ok, alignItems: 'center', justifyContent: 'center' },
  viewBtn: { width: 34, height: 34, borderRadius: 12, backgroundColor: C.card2, alignItems: 'center', justifyContent: 'center' },
  section: { fontFamily: F.bold, color: C.dim, fontSize: 13, marginTop: 10, marginBottom: 8, marginLeft: 4 },
  rowFeature: { borderColor: C.accent },
  badge: { minWidth: 22, height: 22, borderRadius: 11, paddingHorizontal: 6, backgroundColor: C.accent, alignItems: 'center', justifyContent: 'center' },
  badgeText: { color: '#fff', fontFamily: F.black, fontSize: 12 },
  again: { justifyContent: 'center', borderColor: C.accent2 },
  addRow: { borderStyle: 'dashed', borderColor: C.accent2, justifyContent: 'center' },
  addPlus: { color: C.accent2, fontFamily: F.black, fontSize: 24, width: 46, textAlign: 'center' },
  rowSel: { borderColor: C.accent, backgroundColor: C.picked },
  check: { width: 26, height: 26, borderRadius: 13, borderWidth: 2, borderColor: C.dim, alignItems: 'center', justifyContent: 'center' },
  checkOn: { backgroundColor: C.accent, borderColor: C.accent },
  checkMark: { color: '#fff', fontFamily: F.black, fontSize: 14 },
  cancelX: { color: C.text, fontFamily: F.black, fontSize: 16 },
  speed: { fontFamily: F.medium, color: C.dim, fontSize: 11, marginTop: 4 },
  selBar: { flexDirection: 'row', alignItems: 'center', gap: 8, padding: 10, paddingLeft: 14, borderRadius: 18,
            backgroundColor: C.card2, borderWidth: 1, borderColor: C.accent },
  searchBox: { flexDirection: 'row', alignItems: 'center', gap: 10, height: 50, borderRadius: 18, paddingLeft: 14, paddingRight: 5, backgroundColor: C.card,
               borderWidth: 1, borderColor: C.line },
  search: { flex: 1, height: 48, color: C.text, fontFamily: F.medium, fontSize: 15 },
  searchX: { width: 40, height: 40, alignItems: 'center', justifyContent: 'center' },
  tip: { fontFamily: F.medium, color: C.dim, fontSize: 12, paddingHorizontal: 4 },
  hint: { fontFamily: F.medium, color: C.dim, fontSize: 12, marginTop: 16, lineHeight: 17 },
});
