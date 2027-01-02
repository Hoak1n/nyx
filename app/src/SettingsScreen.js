// «Ещё» → «Настройки». Всё меняется сразу, кнопки «Сохранить» нет.
import { useEffect, useRef, useState } from 'react';
import { Animated, BackHandler, ScrollView, StyleSheet, Text, View } from 'react-native';
import { canLock, confirmOwner } from './AppLock';
import { askPermission } from './alerts';
import Icon from './icons';
import { cameBack, langPref, setLang, setTheme, T } from './lang';
import { FadeIn, PressScale } from './motion';
import { setPref, usePrefs } from './prefs';
import { useSaver } from './saver';
import { loadPref, savePref } from './storage';
import { C, F } from './theme';
import { hasWidget } from './widget';
import WidgetCats from './WidgetCats';
import { UpdateRow } from './UpdateCard';
import { hasPassword } from './unlock';
import UnlockPage from './UnlockPage';

const SAVER = [['off', T('Выкл')], ['on', T('Вкл')], ['auto', T('Авто')]];
// имя языка — на нём самом: так его найдёт и тот, кто не читает на текущем
const LANGS = [['auto', T('Авто')], ['ru', 'Русский'], ['en', 'English']];
const FPS = [[0, T('Авто')], [15, '15'], [30, '30'], [60, '60']];
const QUALITY = [[0, T('Экономно')], [1, T('Обычно')], [2, T('Чётче')]];
const TOUCH = [['pad', T('Тачпад')], ['touch', T('Касание')]];
const THEMES = [['dark', T('Тёмная')], ['light', T('Светлая')]];
const DECOR = [['all', T('Весь год')], ['days', T('Праздники')], ['off', T('Нет')]];
const SPEEDS = [1.1, 1.6, 2.2, 3, 4];

let wasBack = false;

export default function SettingsScreen({ conn, onBack, onEditHome, alertsOn, setAlertsOn, plugins }) {
  const p = usePrefs();
  const { mode, setMode } = useSaver();
  const [fps, setFps] = useState(0);
  // язык только что сменили — показываем то же место, где его переключали
  const page = useRef(null), back = useRef(cameBack === 'lang' && !wasBack);
  const [look, setLook] = useState(cameBack === 'look' && !wasBack);       // раздел «Визуал»
  const [unlock, setUnlock] = useState(false);     // раздел «Разблокировка ПК»
  const toLang = () => { if (back.current) { back.current = false; wasBack = true; page.current?.scrollToEnd({ animated: false }); } };
  const [lockText, setLockText] = useState('');
  const [lang, pickLang] = useState(langPref);
  const changeLang = (k) => { if (k !== lang) { pickLang(k); setLang(k).catch(() => pickLang(lang)); } };
  useEffect(() => { loadPref('fps', 0).then((v) => setFps(v === 15 || v === 30 || v === 60 ? v : 0)); }, []);

  async function setLock(on) {
    setLockText('');
    if (on && !(await canLock())) { setLockText(T('Сначала включи отпечаток или код в настройках телефона')); return; }
    // выключить замок тоже может только хозяин телефона
    if (await confirmOwner(on ? T('Включить вход по отпечатку') : T('Выключить вход по отпечатку'))) setPref({ appLock: on });
  }
  async function setSteam(on) {
    if (!on || await askPermission().catch(() => false)) setPref({ steamDone: on });
  }
  async function setPluginNotes(on) {
    if (!on || await askPermission().catch(() => false)) setPref({ pluginNotes: on });
  }
  useEffect(() => {
    if (!look) return undefined;
    wasBack = true;
    const sub = BackHandler.addEventListener('hardwareBackPress', () => { setLook(false); return true; });
    return () => sub.remove();
  }, [look]);
  if (unlock) return <UnlockPage conn={conn} onBack={() => setUnlock(false)} />;
  if (look) return <Look p={p} onBack={() => setLook(false)} />;
  const speed = SPEEDS.reduce((best, v, i) => (Math.abs(v - p.sens) < Math.abs(SPEEDS[best] - p.sens) ? i : best), 0);

  return (
    <FadeIn style={{ flex: 1 }}>
      <ScrollView ref={page} contentContainerStyle={s.page} showsVerticalScrollIndicator={false} onContentSizeChange={toLang}>
        <Head title={T('Настройки')} onBack={onBack} />

        <Card title={T('Главный экран')}>
          <PressScale style={s.row} scaleTo={0.98} onPress={onEditHome} accessibilityRole="button">
            <View style={{ flex: 1 }}><Text style={s.name}>{T('Плитки и кнопки')}</Text><Text style={s.sub}>{T('Что стоит на главной и в каком порядке')}</Text></View>
            <Icon name="chevron" color={C.dim} size={20} />
          </PressScale>
          <Go text={T('Визуал')} sub={hasWidget ? T('Тема, украшения и кот на виджете') : T('Тема и украшения')} onPress={() => setLook(true)} />
          <Toggle text={T('«Ещё» всегда с начала')} sub={T('Иначе вкладка помнит, что на ней было открыто')} value={p.moreFresh} onChange={(moreFresh) => setPref({ moreFresh })} />
          <Toggle text={T('Вибрация при нажатии')} value={p.haptic} onChange={(haptic) => setPref({ haptic })} />
        </Card>

        <Card title={T('Экран ПК')}>
          <Label text={T('Плавность, кадров в секунду')} />
          <Seg items={FPS} value={fps} onChange={(v) => { setFps(v); savePref('fps', v); }} />
          <Label text={T('Качество картинки')} sub={T('Чётче — больше трафика и расход батареи')} />
          <Seg items={QUALITY} value={p.quality} onChange={(quality) => setPref({ quality })} />
          <Label text={T('Управление при открытии')} />
          <Seg items={TOUCH} value={p.touch} onChange={(touch) => setPref({ touch })} />
          <Stepper text={T('Скорость тачпада')} value={`${speed + 1}`} canDown={speed > 0} canUp={speed < SPEEDS.length - 1}
                   onStep={(d) => setPref({ sens: SPEEDS[speed + d] })} />
          <Toggle text={T('Погашенный экран включает только телефон')} sub={T('От мышки и клавиатуры он сразу погаснет снова. Запасной способ: подержать Esc 3 секунды')}
                  value={p.darkHold} onChange={(darkHold) => setPref({ darkHold })} />
        </Card>

        <Card title={T('Уведомления')}>
          <Toggle text={T('Перегрев ПК')} sub={T('Если жарко дольше минуты')} value={!!alertsOn} disabled={alertsOn == null} onChange={setAlertsOn} />
          {alertsOn ? [['heatCpu', T('Процессор от')], ['heatGpu', T('Видеокарта от')]].map(([k, text]) => (
            <Stepper key={k} text={text} value={`${p[k]}°`} canDown={p[k] > 60} canUp={p[k] < 105} onStep={(d) => setPref({ [k]: p[k] + d })} />
          )) : null}
          <Toggle text={T('Steam докачал игру')} sub={T('Открой Nyx, пока идёт загрузка: в уведомлении будет её ход, а о готовой игре узнаешь сразу')} value={p.steamDone} onChange={setSteam} />
          {plugins ? <Toggle text={T('Плагины ПК')} value={p.pluginNotes} onChange={setPluginNotes} /> : null}
        </Card>

        <Card title={T('Защита')}>
          <Toggle text={T('Вход по отпечатку')} sub={lockText || T('При запуске и если Nyx был свёрнут больше минуты')} warn={!!lockText}
                  value={p.appLock} onChange={setLock} />
          {p.appLock && hasWidget ? <Text style={s.sub}>{T('Виджет и кнопка в шторке работают и без отпечатка: показывают только температуру и умеют только блокировать')}</Text> : null}
          <Go text={T('Разблокировка ПК')} sub={hasPassword(conn) ? T('Включена') : T('Открывать запертый ПК по отпечатку')} onPress={() => setUnlock(true)} />
          <Toggle text={T('Спрашивать перед сном')} value={p.askSleep} onChange={(askSleep) => setPref({ askSleep })} />
          <Toggle text={T('Спрашивать перед блокировкой')} value={p.askLock} onChange={(askLock) => setPref({ askLock })} />
        </Card>

        <Card title={T('Экономия батареи')}><Seg items={SAVER} value={mode} onChange={setMode} /></Card>
        <Card title={T('Язык приложения')}>
          <Seg items={LANGS} value={lang} onChange={changeLang} />
        </Card>
        <Card title={T('Обновления')}>
          <UpdateRow />
          <Toggle text={T('Проверять раз в день')} sub={T('Приложение спрашивает у GitHub, вышла ли новая версия')} value={p.appUpdate} onChange={(appUpdate) => setPref({ appUpdate })} />
        </Card>
      </ScrollView>
    </FadeIn>
  );
}

// «Настройки» → «Визуал»
function Look({ p, onBack }) {
  const [theme, pick] = useState(p.theme);
  const change = (k) => { if (k !== theme) { pick(k); setTheme(k).catch(() => pick(theme)); } };
  return (
    <FadeIn style={{ flex: 1 }}>
      <ScrollView contentContainerStyle={s.page} showsVerticalScrollIndicator={false}>
        <Head title={T('Визуал')} onBack={onBack} />
        <Card title={T('Тема')}><Seg items={THEMES} value={theme} onChange={change} /></Card>
        <Card title={T('Украшения')}>
          <Text style={s.sub}>{T('Фон и котик меняются сами по дате. «Праздники» — только Новый год, 14 февраля и Хэллоуин')}</Text>
          <Seg items={DECOR} value={p.decor} onChange={(decor) => setPref({ decor })} />
        </Card>
        {hasWidget ? (
          <Card title={T('Кот на виджете')}><WidgetCats value={p.widgetCat} onChange={(widgetCat) => setPref({ widgetCat })} /></Card>
        ) : null}
      </ScrollView>
    </FadeIn>
  );
}

export const Head = ({ title, onBack }) => (
  <View style={s.head}>
    <PressScale style={s.back} scaleTo={0.88} onPress={onBack} accessibilityRole="button" accessibilityLabel={T('Назад')}>
      <Icon name="back" color={C.text} />
    </PressScale>
    <Text style={s.title}>{title}</Text>
  </View>
);
export const Card = ({ title, children }) => <View style={s.card}><Text style={s.cardTitle}>{title}</Text>{children}</View>;
const Go = ({ text, sub, onPress }) => (
  <PressScale style={s.row} scaleTo={0.98} onPress={onPress} accessibilityRole="button">
    <View style={{ flex: 1 }}><Text style={s.name}>{text}</Text><Text style={s.sub}>{sub}</Text></View>
    <Icon name="chevron" color={C.dim} size={20} />
  </PressScale>
);
const Label = ({ text, sub }) => <View style={s.label}><Text style={s.name}>{text}</Text>{sub ? <Text style={s.sub}>{sub}</Text> : null}</View>;

export function Seg({ items, value, onChange }) {
  return (
    <View style={s.seg}>
      {items.map(([k, label]) => (
        <PressScale key={k} style={[s.segItem, value === k && s.segOn]} scaleTo={0.94} onPress={() => onChange(k)}
                    accessibilityRole="radio" accessibilityState={{ selected: value === k }}>
          <Text style={[s.segText, value === k && { color: '#fff' }]} numberOfLines={1} adjustsFontSizeToFit>{label}</Text>
        </PressScale>
      ))}
    </View>
  );
}

// свой, а не системный: у того кружок больше дорожки и размер не меняется
function Switch({ value, disabled, onChange, label }) {
  const x = useRef(new Animated.Value(value ? 1 : 0)).current;
  const { still } = useSaver();
  useEffect(() => {
    if (still) x.setValue(value ? 1 : 0);
    else Animated.timing(x, { toValue: value ? 1 : 0, duration: 160, useNativeDriver: true }).start();
  }, [x, value, still]);
  return (
    <PressScale style={[s.track, disabled && { opacity: 0.4 }]} scaleTo={0.94} hitSlop={12} disabled={disabled} onPress={() => onChange(!value)}
                accessibilityRole="switch" accessibilityLabel={label} accessibilityState={{ checked: !!value, disabled: !!disabled }}>
      <Animated.View style={[StyleSheet.absoluteFill, s.trackOn, { opacity: x }]} />
      <Animated.View style={[s.thumb, { transform: [{ translateX: x.interpolate({ inputRange: [0, 1], outputRange: [0, 18] }) }] }]} />
    </PressScale>
  );
}

function Toggle({ text, sub, warn, value, disabled, onChange }) {
  return (
    <View style={s.row}>
      <View style={{ flex: 1 }}>
        <Text style={s.name}>{text}</Text>
        {sub ? <Text style={[s.sub, warn && { color: C.danger }]}>{sub}</Text> : null}
      </View>
      <Switch value={value} disabled={disabled} onChange={onChange} label={text} />
    </View>
  );
}

function Stepper({ text, value, canDown, canUp, onStep }) {
  const btn = (d, on, sign, label) => (
    <PressScale style={[s.step, !on && { opacity: 0.35 }]} disabled={!on} scaleTo={0.85} onPress={() => onStep(d)} hitSlop={6}
                accessibilityRole="button" accessibilityLabel={`${text}: ${label}`}><Text style={s.stepText}>{sign}</Text></PressScale>
  );
  return (
    <View style={s.row}>
      <Text style={[s.name, { flex: 1 }]}>{text}</Text>
      {btn(-1, canDown, '−', T('меньше'))}
      <Text style={s.value} accessibilityLiveRegion="polite">{value}</Text>
      {btn(1, canUp, '+', T('больше'))}
    </View>
  );
}

const s = StyleSheet.create({
  track: { width: 42, height: 24, borderRadius: 12, padding: 4, backgroundColor: C.track },
  trackOn: { borderRadius: 12, backgroundColor: C.accent },
  thumb: { width: 16, height: 16, borderRadius: 8, backgroundColor: '#fff' },
  page: { padding: 20, paddingBottom: 28, gap: 16 },
  head: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  back: { width: 40, height: 40, borderRadius: 20, backgroundColor: C.card2, alignItems: 'center', justifyContent: 'center' },
  title: { fontFamily: F.black, fontSize: 26, color: C.text, marginVertical: 12 },
  card: { padding: 16, borderRadius: 22, backgroundColor: C.card, borderWidth: 1, borderColor: C.line, gap: 10 },
  cardTitle: { fontFamily: F.black, color: C.text, fontSize: 17 },
  label: { marginTop: 4 },
  row: { flexDirection: 'row', alignItems: 'center', gap: 12, minHeight: 44 },
  name: { fontFamily: F.bold, color: C.text, fontSize: 15 },
  sub: { fontFamily: F.medium, color: C.dim, fontSize: 13, marginTop: 2 },
  value: { fontFamily: F.black, color: C.text, fontSize: 16, minWidth: 44, textAlign: 'center' },
  step: { width: 40, height: 40, borderRadius: 14, backgroundColor: C.card2, borderWidth: 1, borderColor: C.line, alignItems: 'center', justifyContent: 'center' },
  stepText: { fontFamily: F.black, color: C.accent2, fontSize: 20, lineHeight: 24 },
  seg: { flexDirection: 'row', gap: 6, padding: 4, borderRadius: 16, backgroundColor: C.seg },
  segItem: { flex: 1, paddingVertical: 9, paddingHorizontal: 4, borderRadius: 12, alignItems: 'center' },
  segOn: { backgroundColor: C.accent },
  segText: { fontFamily: F.bold, color: C.muted, fontSize: 14 },
});
