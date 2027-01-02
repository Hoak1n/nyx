// Список ПК: выезжает снизу по нажатию на имя ПК на главной. Выбрать, добавить, изменить имя, значок и цвет, запереть, сделать основным, отключиться.
import { useEffect, useRef, useState } from 'react';
import { ActivityIndicator, Animated, Easing, Modal, Pressable, ScrollView, StyleSheet, Text, TextInput, useWindowDimensions, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { useShut } from './AppLock';
import { api } from './api';
import { useDialog } from './dialog';
import Icon from './icons';
import { moving } from './jobs';
import { fromPc, T } from './lang';
import { PressScale } from './motion';
import { colorKey, colorOf, iconOf, paintOf, picOf, PC_COLORS, PC_ICONS } from './pcLook';
import { idOf, nameOf, setMainPc, stylePc, usePcs } from './pcs';
import { useOnline } from './pcsOnline';
import { getPrefs } from './prefs';
import { seenText } from './seen';
import { C, F, tempColor } from './theme';
import { hasWidget } from './widget';

// файлы едут к выбранному ПК; к другому ПК они не поедут, поэтому сначала спрашиваем
export function useLeaveFiles() {
  const ask = useDialog();
  return async () => !moving() || await ask({
    title: T('Остановить передачу файлов?'), text: T('Файлы ещё передаются. Если выбрать другой ПК, передача прервётся.'),
    buttons: [{ key: 'no', text: T('Не надо') }, { key: 'yes', text: T('Остановить'), danger: true }],
  }) === 'yes';
}

/** onPick(id), onAdd(), onRemove(id) — дело App: там же закрываются экраны прежнего ПК. */
export default function PcSheet({ onClose, onPick, onAdd, onRemove }) {
  const { list, active, main } = usePcs();
  const online = useOnline(list, active);
  const ask = useDialog();
  const shut = useShut();
  const { height } = useWindowDimensions();
  const { bottom } = useSafeAreaInsets();
  const [open, setOpen] = useState('');            // у какого ПК раскрыты действия
  const [edit, setEdit] = useState(null);          // { id, own, text, icon, color } — меняем имя, значок и цвет
  const [said, setSaid] = useState(null);          // { id, text } — чем кончилась блокировка
  const saidT = useRef(null);
  useEffect(() => () => clearTimeout(saidT.current), []);
  const v = useRef(new Animated.Value(0)).current;
  useEffect(() => { Animated.timing(v, { toValue: 1, duration: 240, easing: Easing.out(Easing.cubic), useNativeDriver: true }).start(); }, [v]);
  const close = (then) => Animated.timing(v, { toValue: 0, duration: 150, easing: Easing.in(Easing.quad), useNativeDriver: true }).start(() => { onClose(); then?.(); });

  const many = list.length > 1;
  const leaveFiles = useLeaveFiles();
  const pick = async (id) => {
    if (id === active) { close(); return; }
    if (await leaveFiles()) close(() => onPick(id));
  };
  const add = async () => { if (await leaveFiles()) close(onAdd); };
  const remove = async (c) => {
    const k = await ask({
      title: T('Отключиться от {0}?', nameOf(c)), text: T('ПК пропадёт из списка. Чтобы вернуть его, подключись заново.'),
      buttons: [{ key: 'no', text: T('Не надо') }, { key: 'yes', text: T('Отключиться'), danger: true }],
    });
    if (k !== 'yes') return;
    setOpen('');
    if (idOf(c) === active) close(() => onRemove(idOf(c))); else onRemove(idOf(c));
  };
  const say = (id, text) => {
    setSaid({ id, text });
    clearTimeout(saidT.current);
    saidT.current = setTimeout(() => setSaid(null), 4000);
  };
  // запереть другой ПК, не переключаясь на него
  const lock = async (c) => {
    if (getPrefs().askLock && await ask({
      title: T('Заблокировать {0}?', nameOf(c)), buttons: [{ key: 'no', text: T('Не надо') }, { key: 'yes', text: T('Блок'), primary: true }],
    }) !== 'yes') return;
    setOpen('');
    say(idOf(c), T('Блокирую…'));
    try { await api.lock(c); say(idOf(c), T('ПК заблокирован')); } catch (e) { say(idOf(c), fromPc(e.message)); }
  };
  const save = () => { stylePc(edit.id, { name: edit.text.trim() === edit.own ? '' : edit.text, icon: edit.icon, color: edit.color }); setEdit(null); setOpen(''); };

  const about = (c) => {
    const id = idOf(c);
    if (c.needsKey) return T('Нужно подключиться заново');
    if (online[id] === undefined) return T('Проверяю…');
    if (online[id]) return T('В сети');
    return seenText(c) || (c.remoteId && id !== active ? T('Не виден в этой сети') : T('Не в сети'));
  };

  if (shut) return null;                 // вход закрыт: под замком имён ПК не показываем
  return (
    <Modal transparent visible statusBarTranslucent navigationBarTranslucent animationType="none" onRequestClose={() => (edit ? setEdit(null) : close())}>
      <Animated.View style={[s.shade, { opacity: v }]}>
        <Pressable style={StyleSheet.absoluteFill} onPress={() => (edit ? setEdit(null) : close())} accessibilityLabel={T('Закрыть')} />
      </Animated.View>
      {edit ? (
        // вверху экрана: клавиатура его не закроет
        <View style={s.top} pointerEvents="box-none">
          <View style={s.card} accessibilityViewIsModal>
            <Text style={s.title}>{T('Имя, значок и цвет')}</Text>
            <TextInput style={s.input} value={edit.text} onChangeText={(text) => setEdit({ ...edit, text })} selectTextOnFocus maxLength={40} accessibilityLabel={T('Имя ПК')}
                       placeholder={edit.own} placeholderTextColor={C.dim} returnKeyType="done" onSubmitEditing={save} />
            <Text style={s.hint}>{T('Видно только на этом телефоне. Оставь пустым, чтобы вернуть имя из Windows.')}</Text>
            <View style={s.choice}>
              {PC_ICONS.map((k) => (
                <PressScale key={k} style={[s.icon, edit.icon === k && { borderColor: paintOf(edit.color) }]} scaleTo={0.92} onPress={() => setEdit({ ...edit, icon: k })}
                            accessibilityRole="radio" accessibilityState={{ checked: edit.icon === k }} accessibilityLabel={k === 'laptop' ? T('Ноутбук') : T('Обычный ПК')}>
                  <Icon name={picOf(k)} color={edit.icon === k ? paintOf(edit.color) : C.dim} size={32} />
                </PressScale>
              ))}
            </View>
            <View style={s.colors}>
              {PC_COLORS.map((k, i) => (
                <PressScale key={k} style={[s.ring, edit.color === k && { borderColor: C.text }]} scaleTo={0.88} hitSlop={4} onPress={() => setEdit({ ...edit, color: k })}
                            accessibilityRole="radio" accessibilityState={{ checked: edit.color === k }} accessibilityLabel={T('Цвет {0}', i + 1)}>
                  <View style={[s.paint, { backgroundColor: paintOf(k) }]} />
                </PressScale>
              ))}
            </View>
            <View style={[s.acts, { paddingHorizontal: 0, paddingBottom: 0, justifyContent: 'flex-end' }]}>
              <Act text={T('Отмена')} onPress={() => setEdit(null)} />
              <Act text={T('Сохранить')} main onPress={save} />
            </View>
          </View>
        </View>
      ) : (
        <Animated.View style={[s.sheet, { paddingBottom: bottom + 16, transform: [{ translateY: v.interpolate({ inputRange: [0, 1], outputRange: [320, 0] }) }] }]}
                       accessibilityViewIsModal>
          <View style={s.grip} />
          <Text style={s.title}>{T('Мои ПК')}</Text>
          <ScrollView style={{ maxHeight: height * 0.55, flexGrow: 0 }} contentContainerStyle={{ gap: 10 }} showsVerticalScrollIndicator={false}>
            {list.map((c) => {
              const id = idOf(c), on = id === active, live = online[id];
              return (
                <View key={id} style={[s.pc, on && { borderColor: colorOf(c) }]}>
                  <View style={s.row}>
                    <PressScale style={s.pick} scaleTo={0.98} onPress={() => pick(id)} accessibilityRole="button" accessibilityState={{ selected: on }}
                                accessibilityLabel={`${nameOf(c)}, ${about(c)}`}>
                      <View style={[s.pic, { backgroundColor: `${colorOf(c)}1F` }]}><Icon name={picOf(iconOf(c))} color={colorOf(c)} size={28} /></View>
                      <View style={{ flex: 1 }}>
                        <View style={s.head}>
                          <Text style={s.name} numberOfLines={1}>{nameOf(c)}</Text>
                          {many && id === main ? <Text style={s.tag}>{T('Основной')}</Text> : null}
                        </View>
                        <View style={s.state}>
                          {live === undefined && !c.needsKey ? <ActivityIndicator size={10} color={C.dim} /> : <View style={[s.dot, { backgroundColor: live ? C.ok : C.dim }]} />}
                          <Text style={[s.sub, live && { color: C.ok }]} numberOfLines={1}>{said?.id === id ? said.text : about(c)}</Text>
                          {/* у выбранного температуры и так на главной */}
                          {live && !on && said?.id !== id ? [['cpu', T('ЦП')], ['gpu', T('ГП')]].map(([k, text]) => (live[k] == null ? null : (
                            <Text key={k} style={s.temp}>{text} <Text style={[s.deg, { color: tempColor(live[k], k) }]}>{live[k]}°</Text></Text>
                          ))) : null}
                        </View>
                      </View>
                    </PressScale>
                    <PressScale style={s.more} scaleTo={0.88} hitSlop={6} onPress={() => setOpen(open === id ? '' : id)} accessibilityRole="button"
                                accessibilityState={{ expanded: open === id }} accessibilityLabel={T('Действия: {0}', nameOf(c))}>
                      <Icon name="more" color={C.muted} />
                    </PressScale>
                  </View>
                  {open === id ? (
                    <View style={s.acts}>
                      <Act text={T('Изменить')} onPress={() => setEdit({ id, text: nameOf(c), own: nameOf({ pcName: c.pcName }), icon: iconOf(c), color: colorKey(c) })} />
                      {live && !on ? <Act text={T('Заблокировать')} onPress={() => lock(c)} /> : null}
                      {many && id !== main ? <Act text={T('Сделать основным')} onPress={() => { setMainPc(id); setOpen(''); }} /> : null}
                      <Act text={T('Отключиться')} danger onPress={() => remove(c)} />
                    </View>
                  ) : null}
                </View>
              );
            })}
          </ScrollView>
          {many && hasWidget ? <Text style={s.hint}>{T('Виджет и кнопка в шторке всегда работают с основным ПК.')}</Text> : null}
          <PressScale style={s.add} scaleTo={0.97} onPress={add} accessibilityRole="button" accessibilityLabel={T('Добавить ПК')}>
            <Text style={s.plus}>+</Text><Text style={s.addText}>{T('Добавить ПК')}</Text>
          </PressScale>
        </Animated.View>
      )}
    </Modal>
  );
}

function Act({ text, onPress, main, danger }) {
  return (
    <PressScale style={[s.act, main && { backgroundColor: C.accent, borderColor: C.accent }]} scaleTo={0.95} onPress={onPress} accessibilityRole="button">
      <Text style={[s.actText, main && { color: '#fff' }, danger && { color: C.danger }]}>{text}</Text>
    </PressScale>
  );
}

const s = StyleSheet.create({
  shade: { ...StyleSheet.absoluteFill, backgroundColor: 'rgba(5,3,12,0.72)' },
  sheet: { position: 'absolute', left: 0, right: 0, bottom: 0, backgroundColor: C.card, borderTopLeftRadius: 28, borderTopRightRadius: 28,
           borderWidth: 1, borderBottomWidth: 0, borderColor: C.line, paddingHorizontal: 18, paddingTop: 10, gap: 14 },
  grip: { alignSelf: 'center', width: 40, height: 4, borderRadius: 2, backgroundColor: C.line },
  title: { fontFamily: F.black, fontSize: 20, color: C.text },
  pc: { backgroundColor: C.card2, borderRadius: 20, borderWidth: 1, borderColor: C.line },
  row: { flexDirection: 'row', alignItems: 'center' },
  pick: { flex: 1, flexDirection: 'row', alignItems: 'center', gap: 13, paddingVertical: 11, paddingLeft: 12 },
  more: { width: 50, height: 50, alignItems: 'center', justifyContent: 'center' },
  head: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  name: { flexShrink: 1, fontFamily: F.bold, fontSize: 16, color: C.text },
  state: { flexDirection: 'row', alignItems: 'center', gap: 6, marginTop: 2 },
  dot: { width: 8, height: 8, borderRadius: 4 },
  sub: { fontFamily: F.medium, fontSize: 13, color: C.dim, flexShrink: 1 },
  pic: { width: 46, height: 46, borderRadius: 14, alignItems: 'center', justifyContent: 'center' },
  temp: { fontFamily: F.medium, fontSize: 13, color: C.muted, marginLeft: 3 },
  deg: { fontFamily: F.black },
  choice: { flexDirection: 'row', flexWrap: 'wrap', gap: 10 },
  colors: { flexDirection: 'row', justifyContent: 'space-between' },      // все шесть в один ряд и на узком экране
  icon: { width: 64, height: 56, borderRadius: 16, borderWidth: 2, borderColor: C.line, backgroundColor: C.card2, alignItems: 'center', justifyContent: 'center' },
  ring: { width: 40, height: 40, borderRadius: 20, borderWidth: 2, borderColor: 'transparent', alignItems: 'center', justifyContent: 'center' },
  paint: { width: 28, height: 28, borderRadius: 14 },
  tag: { fontFamily: F.bold, fontSize: 11, color: C.accent2, borderWidth: 1, borderColor: C.line, borderRadius: 8, paddingHorizontal: 7, paddingVertical: 1 },
  acts: { flexDirection: 'row', flexWrap: 'wrap', gap: 8, paddingHorizontal: 12, paddingBottom: 12 },
  act: { borderRadius: 14, borderWidth: 1, borderColor: C.line, backgroundColor: C.card, paddingHorizontal: 14, paddingVertical: 11 },
  actText: { fontFamily: F.bold, fontSize: 14, color: C.text },
  hint: { fontFamily: F.medium, fontSize: 13, lineHeight: 18, color: C.dim },
  add: { flexDirection: 'row', alignItems: 'center', justifyContent: 'center', gap: 8, height: 54, borderRadius: 20, borderWidth: 1, borderColor: C.line, backgroundColor: C.card2 },
  plus: { fontFamily: F.black, fontSize: 20, color: C.accent2 },
  addText: { fontFamily: F.bold, fontSize: 15, color: C.text },
  top: { position: 'absolute', left: 0, right: 0, top: 90, paddingHorizontal: 24 },
  card: { backgroundColor: C.card, borderRadius: 26, borderWidth: 1, borderColor: C.line, padding: 20, gap: 12 },
  input: { backgroundColor: C.card2, borderColor: C.line, borderWidth: 1, borderRadius: 16, color: C.text, fontFamily: F.medium, fontSize: 16, paddingHorizontal: 16, paddingVertical: 13 },
});
