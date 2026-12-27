// Экран плагина ПК. Рисуем то, что ПК прислал (заголовок, прогресс, цифры, кнопки, списки),
// ничего не зная о самом плагине — так личные плагины не попадают в код приложения.
import { useCallback, useEffect, useRef, useState } from 'react';
import { BackHandler, Image, ScrollView, StyleSheet, Text, View } from 'react-native';
import { api } from './api';
import Icon from './icons';
import { useDialog } from './dialog';
import { FadeIn, PressScale, Toast } from './motion';
import { usePluginThumb } from './pcImages';
import usePoll, { keep } from './usePoll';
import { C, F } from './theme';
import { fromPc, T } from './lang';

const TONE = { ok: C.ok, busy: C.accent2, warn: C.warn, error: C.danger, off: C.dim, muted: C.dim };
const EVERY_MS = 3000;

function Thumb({ conn, pid, k }) {
  const uri = usePluginThumb(conn, pid, k);
  return (
    <View style={s.thumb}>
      {uri ? <Image source={{ uri }} style={s.thumbImg} fadeDuration={120} /> : <Icon name="box" color={C.dim} size={20} />}
    </View>
  );
}

export default function PluginScreen({ conn, plugin, onBack }) {
  const [st, setSt] = useState(null);
  const [err, setErr] = useState('');
  const [busy, setBusy] = useState(null);          // id нажатой кнопки — пока ПК отвечает
  const [toast, setToast] = useState('');
  const toastTimer = useRef(null);
  const ask = useDialog();
  const onToast = useCallback((t) => {
    setToast(t); clearTimeout(toastTimer.current); toastTimer.current = setTimeout(() => setToast(''), 2800);
  }, []);

  useEffect(() => {
    const sub = BackHandler.addEventListener('hardwareBackPress', () => { onBack(); return true; });
    return () => sub.remove();
  }, [onBack]);

  const load = useCallback(async (alive = () => true) => {
    try {
      const r = await api.pluginStatus(conn, plugin.id);
      if (alive()) { setSt(keep(r)); setErr(''); }
      return true;
    } catch (e) { if (alive()) setErr(e.message || T('ПК не ответил')); return false; }
  }, [conn, plugin.id]);
  const repoll = usePoll(load, EVERY_MS);          // свёрнутое приложение ПК не спрашивает
  useEffect(() => () => clearTimeout(toastTimer.current), []);

  const run = async (a, args) => {
    if (busy) return;
    if (a.confirm) {
      const k = await ask({ title: a.label, text: a.confirm,
        buttons: [{ key: 'no', text: T('Отмена') }, { key: 'ok', text: T('Да'), primary: !a.danger, danger: !!a.danger }] });
      if (k !== 'ok') return;
    }
    setBusy(a.id + (args?.key || ''));
    try {
      const r = await api.pluginAction(conn, plugin.id, a.id, args || {});
      if (r?.message) onToast(r.ok === false ? `✖ ${fromPc(r.message)}` : fromPc(r.message));
    } catch (e) { onToast(e.message || T('Не получилось')); }
    setBusy(null);
    if (await load()) repoll();
  };

  const title = st?.title || plugin.title;
  const p = st?.progress;
  return (
    <FadeIn style={{ flex: 1 }}>
      <ScrollView contentContainerStyle={s.page} showsVerticalScrollIndicator={false}>
        <View style={s.head}>
          <PressScale style={s.back} scaleTo={0.88} onPress={onBack} accessibilityRole="button" accessibilityLabel={T('Назад')}>
            <Icon name="back" color={C.text} />
          </PressScale>
          <Text style={[s.title, { flex: 1 }]} numberOfLines={1}>{title}</Text>
        </View>

        {!st && !err && <Text style={s.dim}>{T('Загружаю…')}</Text>}
        {err ? <Text style={[s.dim, { color: C.danger }]}>{err}</Text> : null}

        {st && (
          <View style={s.card}>
            <View style={s.stateRow}>
              <View style={[s.dot, { backgroundColor: TONE[st.state] || C.dim }]} />
              <Text style={s.subtitle}>{fromPc(st.subtitle || '')}</Text>
            </View>
            {p && p.total > 0 && (
              <>
                <View style={s.bar}><View style={[s.barFill, { width: `${Math.min(100, Math.round((p.value / p.total) * 100))}%` }]} /></View>
                {p.text ? <Text style={s.dim} numberOfLines={2}>{p.text}</Text> : null}
              </>
            )}
            {st.stats?.length > 0 && (
              <View style={s.stats}>
                {st.stats.map((x) => (
                  <View key={x.label} style={s.stat}>
                    <Text style={[s.statVal, x.tone && { color: TONE[x.tone] }]}>{x.value}</Text>
                    <Text style={s.statLabel}>{x.label}</Text>
                  </View>
                ))}
              </View>
            )}
            {st.actions?.map((a) => (
              <PressScale key={a.id} scaleTo={0.97} onPress={() => run(a)} accessibilityRole="button"
                          style={[s.btn, a.primary && s.btnPrimary, a.danger && s.btnDanger, busy && { opacity: 0.6 }]}>
                <Text style={[s.btnText, (a.primary || a.danger) && { color: '#fff' }]}>{busy === a.id ? '…' : a.label}</Text>
              </PressScale>
            ))}
          </View>
        )}

        {st?.sections?.map((sec) => sec.items?.length > 0 && (
          <View key={sec.title} style={{ marginTop: 18 }}>
            <Text style={s.section}>{sec.title} · {sec.items.length}</Text>
            {sec.items.map((it) => (
              <View key={it.key} style={s.row}>
                {it.thumb ? <Thumb conn={conn} pid={plugin.id} k={it.key} /> : null}
                <View style={{ flex: 1 }}>
                  <Text style={s.name} numberOfLines={2}>{it.title}</Text>
                  <Text style={[s.sub, { color: TONE[it.tone] || C.dim }]} numberOfLines={3}>{it.sub}</Text>
                </View>
                {it.actions?.map((a) => (
                  <PressScale key={a.id} style={s.small} scaleTo={0.92} onPress={() => run(a, { key: it.key })}>
                    <Text style={s.smallText}>{busy === a.id + it.key ? '…' : a.label}</Text>
                  </PressScale>
                ))}
              </View>
            ))}
          </View>
        ))}
      </ScrollView>
      <Toast text={toast} style={s.toast} textStyle={s.toastText} TextComponent={Text} />
    </FadeIn>
  );
}

const s = StyleSheet.create({
  page: { padding: 20, paddingBottom: 60 },
  head: { flexDirection: 'row', alignItems: 'center', gap: 12, marginBottom: 14 },
  back: { width: 40, height: 40, borderRadius: 20, backgroundColor: C.card2, alignItems: 'center', justifyContent: 'center' },
  title: { fontFamily: F.black, fontSize: 26, color: C.text },
  card: { padding: 16, borderRadius: 22, backgroundColor: C.card, borderWidth: 1, borderColor: C.line, gap: 12 },
  stateRow: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  dot: { width: 10, height: 10, borderRadius: 5 },
  subtitle: { flex: 1, fontFamily: F.bold, color: C.text, fontSize: 16 },
  bar: { height: 8, borderRadius: 4, backgroundColor: C.line, overflow: 'hidden' },
  barFill: { height: 8, borderRadius: 4, backgroundColor: C.accent2 },
  stats: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  stat: { flexGrow: 1, minWidth: '40%', padding: 12, borderRadius: 16, backgroundColor: C.card2 },
  statVal: { fontFamily: F.black, color: C.text, fontSize: 22 },
  statLabel: { fontFamily: F.medium, color: C.dim, fontSize: 12 },
  btn: { paddingVertical: 14, borderRadius: 16, backgroundColor: C.card2, alignItems: 'center' },
  btnPrimary: { backgroundColor: C.accent },
  btnDanger: { backgroundColor: '#5A2330' },
  btnText: { fontFamily: F.black, color: C.text, fontSize: 15 },
  section: { fontFamily: F.bold, color: C.dim, fontSize: 13, marginBottom: 8, marginLeft: 4 },
  row: { flexDirection: 'row', alignItems: 'center', gap: 12, padding: 12, borderRadius: 18, backgroundColor: C.card,
         borderWidth: 1, borderColor: C.line, marginBottom: 8 },
  thumb: { width: 48, height: 48, borderRadius: 12, backgroundColor: C.card2, alignItems: 'center', justifyContent: 'center', overflow: 'hidden' },
  thumbImg: { width: '100%', height: '100%' },
  name: { fontFamily: F.bold, color: C.text, fontSize: 14 },
  sub: { fontFamily: F.medium, fontSize: 12, marginTop: 2 },
  small: { paddingHorizontal: 10, paddingVertical: 7, borderRadius: 12, backgroundColor: C.card2 },
  smallText: { fontFamily: F.bold, color: C.text, fontSize: 12, textAlign: 'center' },
  dim: { fontFamily: F.medium, color: C.dim, fontSize: 13 },
  toast: { position: 'absolute', left: 20, right: 20, bottom: 30, backgroundColor: '#241B3B', borderRadius: 16,
           paddingVertical: 12, paddingHorizontal: 16 },
  toastText: { fontFamily: F.medium, color: C.text, fontSize: 14, textAlign: 'center' },
});
