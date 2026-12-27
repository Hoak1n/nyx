// Настройка главного экрана: какие плитки стоят, в каком порядке, и какие кнопки в ряду быстрых.
import { memo, useEffect, useRef, useState } from 'react';
import { Animated, BackHandler, PanResponder, ScrollView, StyleSheet, Text, View } from 'react-native';
import { BUTTONS, TILES } from './homeTiles';
import Icon from './icons';
import { T } from './lang';
import { FadeIn, PressScale } from './motion';
import { getPrefs, setPref, usePrefs } from './prefs';
import { Seg } from './SettingsScreen';
import { C, F } from './theme';

const ROW = 64;

export default function HomeEdit({ onBack }) {
  const { tiles, buttons, perRow } = usePrefs();
  const [dragging, setDragging] = useState(false);
  useEffect(() => {
    const sub = BackHandler.addEventListener('hardwareBackPress', () => { onBack(); return true; });
    return () => sub.remove();
  }, [onBack]);

  const rest = Object.keys(TILES).filter((k) => !tiles.includes(k));
  const flip = (k) => setPref({ buttons: buttons.includes(k) ? buttons.filter((x) => x !== k) : [...buttons, k] });

  return (
    <FadeIn style={{ flex: 1 }}>
      <ScrollView contentContainerStyle={s.page} showsVerticalScrollIndicator={false} scrollEnabled={!dragging}>
        <View style={s.head}>
          <PressScale style={s.back} scaleTo={0.88} onPress={onBack} accessibilityRole="button" accessibilityLabel={T('Назад')}>
            <Icon name="back" color={C.text} />
          </PressScale>
          <Text style={s.title}>{T('Главный экран')}</Text>
        </View>

        <Text style={s.section}>{T('На главной')}</Text>
        {tiles.length ? <Text style={s.hint}>{T('Потяни за полоски справа, чтобы поменять порядок')}</Text>
          : <Text style={s.hint}>{T('Пока пусто. Добавь плитки из списка ниже')}</Text>}
        <View style={{ height: tiles.length * ROW }}>
          {/* порядок самих элементов не меняем (только index): иначе Android при перестановке обрывает касание */}
          {Object.keys(TILES).filter((k) => tiles.includes(k)).map((k) => (
            <Row key={k} id={k} index={tiles.indexOf(k)} count={tiles.length} onDrag={setDragging} />
          ))}
        </View>

        {rest.length ? <Text style={s.section}>{T('Добавить')}</Text> : null}
        {rest.map((k) => (
          <PressScale key={k} style={[s.row, s.rowAdd]} scaleTo={0.98} onPress={() => setPref({ tiles: [...getPrefs().tiles, k] })}
                      accessibilityRole="button" accessibilityLabel={T('Добавить {0}', TILES[k].name)}>
            <Icon name={TILES[k].icon} color={C.accent2} />
            <View style={{ flex: 1 }}>
              <Text style={s.name}>{TILES[k].name}</Text>
              {TILES[k].about ? <Text style={s.about}>{TILES[k].about}</Text> : null}
            </View>
            <Text style={s.plus}>+</Text>
          </PressScale>
        ))}

        <Text style={s.section}>{T('Быстрые кнопки')}</Text>
        <Text style={s.hint}>{T('Стоят в том порядке, в котором их включить')}</Text>
        <View style={s.perRow}>
          <Text style={[s.name, { flex: 1 }]}>{T('Кнопок в ряду')}</Text>
          <View style={{ width: 130 }}><Seg items={[[3, '3'], [4, '4']]} value={perRow} onChange={(n) => setPref({ perRow: n })} /></View>
        </View>
        <View style={s.chips}>
          {Object.entries(BUTTONS).map(([k, b]) => {
            const n = buttons.indexOf(k) + 1;
            return (
              <PressScale key={k} style={[s.chip, n > 0 && s.chipOn]} scaleTo={0.94} onPress={() => flip(k)}
                          accessibilityRole="checkbox" accessibilityState={{ checked: n > 0 }} accessibilityLabel={b.name}>
                <Icon name={b.icon} size={18} color={n ? '#fff' : C.muted} />
                <Text style={[s.chipText, n > 0 && { color: '#fff' }]}>{b.name}</Text>
                {n ? <Text style={s.chipN}>{n}</Text> : null}
              </PressScale>
            );
          })}
        </View>
      </ScrollView>
    </FadeIn>
  );
}

function move(id, to) {
  const l = getPrefs().tiles.filter((k) => k !== id);
  l.splice(to, 0, id);
  setPref({ tiles: l });
}

// Строка сама едет на своё место; ту, что держат пальцем, ведёт палец.
const Row = memo(function Row({ id, index, count, onDrag }) {
  const y = useRef(new Animated.Value(index * ROW)).current;
  const [held, setHeld] = useState(false);
  const live = useRef({});
  Object.assign(live.current, { index, count });

  const settle = (i) => Animated.spring(y, { toValue: i * ROW, speed: 24, bounciness: 4, useNativeDriver: true }).start();
  useEffect(() => { if (!live.current.held) settle(index); }, [index]);   // eslint-disable-line react-hooks/exhaustive-deps

  const pan = useRef(null);
  if (!pan.current) {
    const drop = () => {
      live.current.held = false;
      setHeld(false);
      onDrag(false);
      settle(live.current.index);
    };
    pan.current = PanResponder.create({
      onStartShouldSetPanResponder: () => true,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: () => {
        const l = live.current;
        l.held = true;
        l.from = l.index * ROW;
        y.stopAnimation();
        setHeld(true);
        onDrag(true);
      },
      onPanResponderMove: (_, g) => {
        const l = live.current;
        const at = Math.max(-ROW / 3, Math.min((l.count - 1) * ROW + ROW / 3, l.from + g.dy));
        y.setValue(at);
        const to = Math.max(0, Math.min(l.count - 1, Math.round(at / ROW)));
        if (to !== l.index) { l.index = to; move(id, to); }
      },
      onPanResponderRelease: drop,
      onPanResponderTerminate: drop,
    });
  }

  const t = TILES[id];
  return (
    <Animated.View style={[s.slot, { zIndex: held ? 2 : 1, transform: [{ translateY: y }, { scale: held ? 1.03 : 1 }] }]}>
      <View style={[s.row, held && s.rowHeld]}>
        <PressScale style={s.remove} scaleTo={0.85} hitSlop={8} accessibilityRole="button" accessibilityLabel={T('Убрать {0}', t.name)}
                    onPress={() => setPref({ tiles: getPrefs().tiles.filter((k) => k !== id) })}>
          <Text style={s.removeText}>−</Text>
        </PressScale>
        <Icon name={t.icon} color={C.accent2} />
        <Text style={[s.name, { flex: 1 }]} numberOfLines={1}>{t.name}</Text>
        <View {...pan.current.panHandlers} style={s.grip} accessible accessibilityRole="adjustable" accessibilityLabel={T('Порядок: {0}', t.name)}
              accessibilityValue={{ text: `${index + 1}` }}
              accessibilityActions={[{ name: 'increment', label: T('ниже') }, { name: 'decrement', label: T('выше') }]}
              onAccessibilityAction={(e) => {
                const to = index + (e.nativeEvent.actionName === 'increment' ? 1 : -1);
                if (to >= 0 && to < count) move(id, to);
              }}>
          <Icon name="grip" color={C.dim} />
        </View>
      </View>
    </Animated.View>
  );
});

const s = StyleSheet.create({
  perRow: { flexDirection: 'row', alignItems: 'center', marginBottom: 12 },
  page: { padding: 20, paddingBottom: 40 },
  head: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  back: { width: 40, height: 40, borderRadius: 20, backgroundColor: C.card2, alignItems: 'center', justifyContent: 'center' },
  title: { fontFamily: F.black, fontSize: 26, color: C.text, marginVertical: 12 },
  section: { fontFamily: F.black, color: C.text, fontSize: 17, marginTop: 18, marginBottom: 4 },
  hint: { fontFamily: F.medium, color: C.dim, fontSize: 13, marginBottom: 10 },
  slot: { position: 'absolute', left: 0, right: 0, top: 0, height: ROW },
  row: { minHeight: ROW - 8, flexDirection: 'row', alignItems: 'center', gap: 12, paddingLeft: 12, borderRadius: 18,
         backgroundColor: C.card, borderWidth: 1, borderColor: C.line },
  rowHeld: { borderColor: C.accent, backgroundColor: C.card2 },
  rowAdd: { paddingVertical: 10, paddingHorizontal: 16, marginBottom: 8 },
  name: { fontFamily: F.bold, color: C.text, fontSize: 15 },
  about: { fontFamily: F.medium, color: C.dim, fontSize: 13, marginTop: 1 },
  plus: { fontFamily: F.black, color: C.accent2, fontSize: 24, lineHeight: 28 },
  remove: { width: 28, height: 28, borderRadius: 14, backgroundColor: '#3A1B2C', alignItems: 'center', justifyContent: 'center' },
  removeText: { fontFamily: F.black, color: C.danger, fontSize: 18, lineHeight: 22 },
  grip: { width: 56, height: '100%', alignItems: 'center', justifyContent: 'center' },
  chips: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  chip: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 44, paddingHorizontal: 14, borderRadius: 16,
          backgroundColor: C.card, borderWidth: 1, borderColor: C.line },
  chipOn: { backgroundColor: C.accent, borderColor: C.accent },
  chipText: { fontFamily: F.bold, color: C.muted, fontSize: 14 },
  chipN: { fontFamily: F.black, color: '#fff', fontSize: 13, opacity: 0.8 },
});
