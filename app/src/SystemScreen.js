// Вкладка «Система»: сводка (процессор, видеокарта, память, диск) и диспетчер задач —
// ровные колонки «Название | ЦП | Память», нажатие на заголовок сортирует по нему.
// Обновляется раз в 3 с, только пока вкладка открыта и приложение на экране.
import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { BackHandler, Dimensions, RefreshControl, ScrollView, StyleSheet, Text, View } from 'react-native';
import { api } from './api';
import { useDialog } from './dialog';
import Icon from './icons';
import { FadeIn, PressScale, Toast } from './motion';
import usePoll from './usePoll';
import { useSaver } from './saver';
import { C, F, tempColor } from './theme';
import { fmtVal, GHZ, LineChart, SERIES, Sparkline } from './charts';
import { fromPc, LANG, plural, T } from './lang';
import { FansTile } from './tiles';

const POLL_MS = 3000;
const SAVER_POLL_MS = 8000;

const fmtMem = (mb) => (mb >= 1024 ? T('{0} ГБ', (mb / 1024).toFixed(1)) : T('{0} МБ', mb));
const loadColor = (v) => (v >= 80 ? C.danger : v >= 50 ? C.warn : C.text);
const pct = (v) => (v == null ? '—' : `${Math.round(v)}%`);
const deg = (v) => (v == null ? '—' : `${Math.round(v)}°`);

function Stat({ label, value, sub, color }) {
  return (
    <View style={s.stat}>
      <Text style={s.statLabel}>{label}</Text>
      <Text style={[s.statValue, color && { color }]} numberOfLines={1}>{value}</Text>
      {sub ? <Text style={s.statSub} numberOfLines={1}>{sub}</Text> : null}
    </View>
  );
}

const PAGE = 40;        // во «Всё» бывает полторы сотни строк — рисуем частями
const SORTS = [['name', T('Название')], ['cpu', T('ЦП')], ['gpu', T('ГП')], ['mem', T('Память')]];
const COL = { name: 'colName', cpu: 'colCpu', gpu: 'colGpu', mem: 'colMem' };
const fmtPct = (v) => `${(v ?? 0).toFixed((v ?? 0) < 10 ? 1 : 0)}%`;

const Row = memo(function Row({ app, onPress }) {
  return (
    <PressScale style={s.row} scaleTo={0.98} onPress={() => onPress(app)}
                accessibilityRole="button" accessibilityLabel={T('{0}, процессор {1}%, видеокарта {2}%, память {3}', app.name, app.cpu, app.gpu ?? 0, fmtMem(app.mem_mb))}>
      {/* название переносится на 2 строки, цифры — по центру строки */}
      <View style={s.colName}>
        <Text style={s.rowName} numberOfLines={2}>{app.name}</Text>
        {app.count > 1 && <Text style={s.rowSub}>{T('{0} процессов', app.count)}</Text>}
      </View>
      <Text style={[s.colCpu, s.rowNum, { color: loadColor((app.cpu ?? 0) * 2) }]}>{fmtPct(app.cpu)}</Text>
        <Text style={[s.colGpu, s.rowNum, { color: loadColor(app.gpu ?? 0) }]}>{fmtPct(app.gpu)}</Text>
      <Text style={[s.colMem, s.rowNum]}>{fmtMem(app.mem_mb)}</Text>
    </PressScale>
  );
}, (a, b) => a.onPress === b.onPress && ['exe', 'name', 'count', 'cpu', 'gpu', 'mem_mb'].every((k) => a.app[k] === b.app[k]));

const RANGES = [[600, T('10 мин')], [3600, T('1 час')], [21600, T('6 ч')], [86400, T('24 ч')]];
const METRICS = [['temp', T('Температура')], ['load', T('Нагрузка')], ['clock', T('Частота')]];
const UNITS = { temp: '°', load: '%', clock: GHZ };
const times = (n) => (LANG === 'en' ? (n === 1 ? 'time' : 'times') : plural(n, T('раз'), T('раза'), T('раз')));

function Seg({ items, value, onChange }) {
  return (
    <View style={s.seg}>
      {items.map(([v, label]) => (
        <PressScale key={label} style={[s.segItem, value === v && s.segOn]} scaleTo={0.94} onPress={() => onChange(v)}
                    accessibilityRole="radio" accessibilityState={{ selected: value === v }}>
          <Text style={[s.segText, value === v && { color: '#fff' }]}>{label}</Text>
        </PressScale>
      ))}
    </View>
  );
}

function Graphs({ conn, onBack }) {
  const [range, setRange] = useState(600);
  const [metric, setMetric] = useState('temp');
  const [hist, setHist] = useState(null);
  useEffect(() => {
    const sub = BackHandler.addEventListener('hardwareBackPress', () => { onBack(); return true; });
    return () => sub.remove();
  }, [onBack]);
  // свой запрос под выбранный период; ПК сам сжимает длинный период до ≤360 точек
  usePoll(useCallback(async (alive) => {
    const h = await api.history(conn, range);
    if (alive()) setHist(h);
  }, [conn, range]), range <= 3600 ? 10000 : 60000);
  const t = hist?.range === range ? hist.t : [];
  const unit = UNITS[metric];
  const series = useMemo(() => SERIES.map((sr) => ({
    ...sr, values: (hist?.range === range && hist[metric === 'temp' ? sr.key : `${sr.key}_${metric}`]) || [],
  })), [hist, metric, range]);
  const thr = hist?.range === range ? hist.throttle : null;
  const thrText = thr && (thr.cpu || thr.gpu)
    ? T('Сбрасывал частоту от перегрева: {0}', [thr.cpu && T('ЦП {0} {1}', thr.cpu, times(thr.cpu)), thr.gpu && T('ГП {0} {1}', thr.gpu, times(thr.gpu))].filter(Boolean).join(', '))
    : null;
  const width = Dimensions.get('window').width - 40 - 24;
  const stats = (vals) => {
    const nums = vals.filter((v) => v != null);
    return nums.length ? { now: nums[nums.length - 1], max: Math.max(...nums), min: Math.min(...nums),
                           avg: nums.reduce((a, b) => a + b, 0) / nums.length } : null;
  };
  return (
    <FadeIn style={{ flex: 1 }}>
      <ScrollView contentContainerStyle={s.page} showsVerticalScrollIndicator={false}>
        <View style={s.graphHead}>
          <PressScale style={s.back} scaleTo={0.88} onPress={onBack} accessibilityRole="button" accessibilityLabel={T('Назад')}>
            <Icon name="back" color={C.text} />
          </PressScale>
          <Text style={[s.title, { marginVertical: 0 }]}>{T('Графики')}</Text>
        </View>
        <View style={s.graphCtl}>
          <Seg items={METRICS} value={metric} onChange={setMetric} />
          <Seg items={RANGES} value={range} onChange={setRange} />
        </View>
        <View style={s.chartCard}>
          <View style={s.legend}>
            {series.map((sr) => (
              <View key={sr.key} style={s.legendItem}>
                <View style={[s.legendDot, { backgroundColor: sr.color }]} />
                <Text style={s.legendText}>{sr.key === 'cpu' ? T('Процессор') : T('Видеокарта')}</Text>
              </View>
            ))}
          </View>
          <LineChart t={t} series={series} unit={unit} width={width}
                     games={hist?.range === range ? hist.games : []} />
          {thrText && <Text style={s.thr}>{thrText}</Text>}
        </View>
        <Text style={s.hint}>{T('Веди пальцем по графику — покажет время и значения. Фиолетовая полоса — запущенная игра.')}</Text>
        <View style={[s.grid, { marginTop: 14 }]}>
          {series.map((sr) => {
            const st = stats(sr.values);
            return (
              <View key={sr.key} style={s.stat}>
                <Text style={s.statLabel}>{sr.key === 'cpu' ? T('Процессор') : T('Видеокарта')}</Text>
                <Text style={s.statValue}>{st ? fmtVal(st.now, unit) : '—'}</Text>
                <Text style={s.statSub}>{st ? (metric === 'clock' ? T('мин {0} · сред {1}', fmtVal(st.min, unit), fmtVal(st.avg, unit))
                  : T('макс {0} · сред {1}', fmtVal(st.max, unit), fmtVal(st.avg, unit))) : T('нет данных')}</Text>
              </View>
            );
          })}
        </View>
      </ScrollView>
    </FadeIn>
  );
}

export default function SystemScreen({ conn, onAuthError }) {
  const [st, setSt] = useState(null);
  const [hist, setHist] = useState(null);
  const [graphs, setGraphs] = useState(false);
  const [apps, setApps] = useState(null);
  const [failed, setFailed] = useState(false);
  const [all, setAll] = useState(false);
  const [limit, setLimit] = useState(PAGE);
  const [sort, setSort] = useState('cpu');
  const [toast, setToast] = useState('');
  const [refreshing, setRefreshing] = useState(false);
  const toastTimer = useRef(null);
  const { on: saver } = useSaver();
  const ask = useDialog();

  useEffect(() => () => clearTimeout(toastTimer.current), []);
  const showToast = useCallback((t) => {
    setToast(t);
    clearTimeout(toastTimer.current);
    toastTimer.current = setTimeout(() => setToast(''), 2600);
  }, []);

  const load = useCallback(async () => {
    try {
      const [status, list] = await Promise.all([api.status(conn), api.apps(conn)]);
      setSt(status);
      setApps(list.apps);
      setFailed(false);
      return true;
    } catch (e) {
      if (e.kind === 'auth') onAuthError(); else setFailed(true);
      return false;
    }
  }, [conn, onAuthError]);

  const repoll = usePoll(load, saver ? SAVER_POLL_MS : POLL_MS, !graphs);      // под «Графиками» диспетчер не виден — не спрашиваем

  const closeGraphs = useCallback(() => setGraphs(false), []);
  // мини-график на карточке: последние 10 минут (пока открыты «Графики», они грузят своё)
  usePoll(useCallback(async (alive) => {
    const h = await api.history(conn);
    if (alive()) setHist(h);
  }, [conn]), 10000, !graphs);
  const spark = useMemo(() => (hist?.cpu || []).slice(-60), [hist]);

  async function refresh() {
    setRefreshing(true);
    if (await load()) repoll();
    setRefreshing(false);
  }

  const askKill = useCallback(async (app) => {
    const k = await ask({
      title: T('Закрыть {0}?', app.name),
      text: T('Несохранённое в этой программе пропадёт.'),
      buttons: [{ key: 'no', text: T('Не надо') }, { key: 'yes', text: T('Закрыть'), danger: true }],
    });
    if (k !== 'yes') return;
    try {
      showToast(fromPc((await api.killApp(conn, app.exe)).message));
      setApps((list) => list && list.filter((a) => a.exe !== app.exe));
    } catch (e) {
      if (e.kind === 'auth') onAuthError(); else showToast(e.message);
    }
  }, [ask, conn, showToast, onAuthError]);

  let rows = apps ? (all ? apps : apps.filter((a) => a.window)) : [];
  rows = rows.slice().sort(
    sort === 'name' ? (a, b) => a.name.localeCompare(b.name, LANG)
      : sort === 'mem' ? (a, b) => b.mem_mb - a.mem_mb
      : sort === 'gpu' ? (a, b) => (b.gpu ?? 0) - (a.gpu ?? 0) || b.cpu - a.cpu
        : (a, b) => b.cpu - a.cpu || b.mem_mb - a.mem_mb,
  );

  const rest = rows.length - limit;

  const cpu = st?.cpu, gpu = st?.gpu, mem = st?.memory;
  if (graphs) return <Graphs conn={conn} onBack={closeGraphs} />;
  return (
    <FadeIn style={{ flex: 1 }}>
      <ScrollView contentContainerStyle={s.page} showsVerticalScrollIndicator={false}
                  refreshControl={<RefreshControl refreshing={refreshing} onRefresh={refresh}
                                                  colors={[C.accent]} progressBackgroundColor={C.card} />}>
        <Text style={s.title}>{T('Система')}</Text>

        <View style={s.grid}>
          <Stat label={T('Процессор')} value={deg(cpu?.temp)} color={cpu?.temp != null ? tempColor(cpu.temp) : null}
                sub={T('нагрузка {0}', pct(cpu?.load))} />
          <Stat label={T('Видеокарта')} value={deg(gpu?.temp)} color={gpu?.temp != null ? tempColor(gpu.temp) : null}
                sub={gpu?.load != null ? T('нагрузка {0}', pct(gpu.load)) : T('нет данных')} />
          <Stat label={T('Память')} value={mem ? T('{0} ГБ', mem.used_gb) : '—'} sub={mem ? T('из {0} ГБ', mem.total_gb) : ''}
                color={mem ? loadColor(mem.percent) : null} />
          <PressScale style={s.stat} scaleTo={0.97} onPress={() => setGraphs(true)} accessibilityRole="button"
                      accessibilityLabel={T('Графики температур')}>
            <Text style={s.statLabel}>{T('Графики')}</Text>
            <View style={{ height: 34, justifyContent: 'center', marginVertical: 2 }}>
              <Sparkline values={spark} color={SERIES[0].color} width={120} height={30} />
            </View>
            <Text style={s.statSub}>{T('температура ›')}</Text>
          </PressScale>
        </View>

        {st?.fans ? <View style={{ marginTop: 10 }}><FansTile conn={conn} status={st} off={!!st.denied?.includes('power')} onToast={showToast} onDone={load} /></View> : null}

        <View style={s.taskHead}>
          <Text style={s.section}>{T('Диспетчер задач')}</Text>
          <View style={s.seg}>
            {[[false, T('Программы')], [true, T('Всё')]].map(([v, label]) => (
              <PressScale key={label} style={[s.segItem, all === v && s.segOn]} scaleTo={0.94} onPress={() => { setAll(v); setLimit(PAGE); }}
                          accessibilityRole="radio" accessibilityState={{ selected: all === v }}>
                <Text style={[s.segText, all === v && { color: '#fff' }]}>{label}</Text>
              </PressScale>
            ))}
          </View>
        </View>

        <View style={s.table}>
          <View style={[s.row, s.headRow]}>
            {SORTS.map(([k, label]) => (
              <PressScale key={k} scaleTo={0.94} onPress={() => setSort(k)} accessibilityRole="button"
                          accessibilityState={{ selected: sort === k }} accessibilityLabel={T('Сортировать: {0}', label)}
                          style={s[COL[k]]}>
                <Text style={[s.head, k !== 'name' && { textAlign: 'right' }, sort === k && s.headOn]}>
                  {label}{sort === k ? (k === 'name' ? ' ↑' : ' ↓') : ''}
                </Text>
              </PressScale>
            ))}
          </View>
          {!apps && <Text style={s.empty}>{failed ? T('ПК не отвечает') : T('Загружаю…')}</Text>}
          {apps && rows.length === 0 && <Text style={s.empty}>{T('Открытых программ нет')}</Text>}
          {rows.slice(0, limit).map((a) => <Row key={a.exe} app={a} onPress={askKill} />)}
          {rest > 0 && (
            <PressScale scaleTo={0.97} onPress={() => setLimit((l) => l + PAGE)} accessibilityRole="button">
              <Text style={[s.empty, { color: C.accent2 }]}>{T('Показать ещё {0}', Math.min(rest, PAGE))}</Text>
            </PressScale>
          )}
        </View>
        <Text style={s.hint}>{T('Нажми на программу, чтобы закрыть её.')}</Text>
      </ScrollView>
      <Toast text={toast} style={s.toast} textStyle={s.toastText} TextComponent={Text} />
    </FadeIn>
  );
}

const s = StyleSheet.create({
  page: { padding: 20, paddingBottom: 40 },
  title: { fontFamily: F.black, fontSize: 26, color: C.text, marginVertical: 12 },
  grid: { flexDirection: 'row', flexWrap: 'wrap', gap: 10 },
  stat: { flexGrow: 1, flexBasis: '45%', backgroundColor: C.card, borderRadius: 22, borderWidth: 1, borderColor: C.line,
          paddingVertical: 14, paddingHorizontal: 16, gap: 2 },
  statLabel: { fontFamily: F.medium, color: C.muted, fontSize: 13 },
  statValue: { fontFamily: F.black, color: C.text, fontSize: 26 },
  statSub: { fontFamily: F.medium, color: C.dim, fontSize: 12 },
  taskHead: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', marginTop: 24, marginBottom: 10 },
  section: { fontFamily: F.black, color: C.text, fontSize: 19 },
  seg: { flexDirection: 'row', gap: 3, padding: 3, borderRadius: 13, backgroundColor: C.seg },
  segItem: { paddingVertical: 6, paddingHorizontal: 12, borderRadius: 10 },
  segOn: { backgroundColor: C.accent },
  segText: { fontFamily: F.bold, color: C.muted, fontSize: 13 },
  table: { backgroundColor: C.card, borderRadius: 22, borderWidth: 1, borderColor: C.line, overflow: 'hidden' },
  row: { flexDirection: 'row', alignItems: 'center', paddingHorizontal: 16, paddingVertical: 11,
         borderBottomWidth: StyleSheet.hairlineWidth, borderBottomColor: C.line },
  headRow: { flexDirection: 'row', alignItems: 'center', paddingVertical: 10, backgroundColor: C.card2 },
  colName: { flex: 1, paddingRight: 8 },
  colCpu: { width: 52 },
  colGpu: { width: 52 },
  colMem: { width: 70 },
  head: { fontFamily: F.bold, color: C.dim, fontSize: 13 },
  headOn: { color: C.accent2 },
  rowName: { fontFamily: F.bold, color: C.text, fontSize: 15, lineHeight: 19 },
  rowSub: { fontFamily: F.medium, color: C.dim, fontSize: 12, marginTop: 1 },
  rowNum: { textAlign: 'right', fontFamily: F.bold, fontSize: 14, color: C.muted },
  empty: { fontFamily: F.medium, color: C.dim, fontSize: 14, textAlign: 'center', padding: 22 },
  hint: { fontFamily: F.medium, color: C.dim, fontSize: 12, marginTop: 8, marginLeft: 4 },
  graphHead: { flexDirection: 'row', alignItems: 'center', gap: 12, marginVertical: 12 },
  back: { width: 40, height: 40, borderRadius: 20, backgroundColor: C.card2, alignItems: 'center', justifyContent: 'center' },
  graphCtl: { gap: 8, marginBottom: 12, alignItems: 'flex-start' },
  thr: { fontFamily: F.bold, color: C.warn, fontSize: 13, paddingHorizontal: 4 },
  chartCard: { backgroundColor: C.card, borderRadius: 22, borderWidth: 1, borderColor: C.line, padding: 12, gap: 8 },
  legend: { flexDirection: 'row', gap: 16, paddingLeft: 4 },
  legendItem: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  legendDot: { width: 10, height: 10, borderRadius: 5 },
  legendText: { fontFamily: F.bold, color: C.text, fontSize: 13 },
  toast: { position: 'absolute', left: 20, right: 20, bottom: 16, backgroundColor: C.toast, borderRadius: 16,
           paddingVertical: 12, paddingHorizontal: 16, borderWidth: 1, borderColor: C.line },
  toastText: { fontFamily: F.medium, color: C.text, fontSize: 14, textAlign: 'center' },
});
