// Ползунок громкости: ведёшь пальцем — громкость на ПК меняется сразу. Палец двигает только сам ползунок
// (без перерисовки плитки), а на ПК уходит по одному запросу за раз и всегда с самым свежим значением.
import { memo, useEffect, useRef, useState } from 'react';
import { Animated, Easing, PanResponder, StyleSheet, Text, View } from 'react-native';
import { T } from './lang';
import { C, F, light } from './theme';

const KNOB = 20;

export default memo(function Volume({ value, muted, onSend, onError }) {
  const x = useRef(new Animated.Value(0)).current;
  const [w, setW] = useState(0);
  const [held, setHeld] = useState(null);          // процент под пальцем; null — не держат
  const live = useRef({ busy: false, next: null, dead: false }).current;
  Object.assign(live, { w, value, onSend, onError });
  const shown = held ?? value;

  useEffect(() => { live.dead = false; return () => { live.dead = true; }; }, [live]);
  // громкость сменили на ПК — ползунок плавно переезжает
  useEffect(() => {
    if (!w || held != null) return;
    Animated.timing(x, { toValue: (w * value) / 100, duration: 180, easing: Easing.out(Easing.quad), useNativeDriver: true }).start();
  }, [x, w, value, held]);

  const pan = useRef(null);
  if (!pan.current) {
    const push = async (v) => {
      live.next = v;
      if (live.busy) return;
      live.busy = true;
      try {
        while (live.next != null) { const n = live.next; live.next = null; await live.onSend(n); }
      } catch (e) { live.next = null; live.onError(e.message); }
      live.busy = false;
      if (!live.dead && !live.sliding) setHeld(null);
    };
    const to = (px) => {
      const at = Math.max(0, Math.min(live.w, px)), v = Math.round((at / live.w) * 100);
      x.stopAnimation();
      x.setValue(at);
      if (v !== live.last) { live.last = v; setHeld(v); push(v); }
    };
    live.to = to;
    const end = () => { live.sliding = false; if (!live.busy) setHeld(null); };
    // повели вбок — забираем палец себе, и прокрутка уже не отберёт; вверх-вниз — это прокрутка, громкость не трогаем
    pan.current = PanResponder.create({
      onMoveShouldSetPanResponderCapture: (_, g) => live.w > 0 && Math.abs(g.dx) > 4 && Math.abs(g.dx) > Math.abs(g.dy),
      onShouldBlockNativeResponder: () => true,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: (e) => { live.from = e.nativeEvent.locationX; live.last = null; live.sliding = true; to(live.from); },
      onPanResponderMove: (_, g) => to(live.from + g.dx),
      onPanResponderRelease: end,
      onPanResponderTerminate: end,
    });
    live.tap = {
      onStartShouldSetResponder: () => live.w > 0,
      onResponderGrant: (e) => { live.y = e.nativeEvent.pageY; },
      onResponderRelease: (e) => { if (Math.abs(e.nativeEvent.pageY - live.y) < 8) { live.last = null; to(e.nativeEvent.locationX); end(); } },
    };
  }
  // шаг для TalkBack — от того, что показано: ПК мог ещё не ответить на прошлый
  const step = (d) => { live.last = null; live.to((Math.max(0, Math.min(100, shown + d)) / 100) * live.w); };

  return (
    <>
      <View {...pan.current.panHandlers} style={s.wrap}>
      <View {...live.tap} style={s.hit} onLayout={(e) => setW(e.nativeEvent.layout.width)}
            accessible accessibilityRole="adjustable" accessibilityLabel={T('Громкость')} accessibilityValue={{ min: 0, max: 100, now: shown }}
            accessibilityActions={[{ name: 'increment' }, { name: 'decrement' }]}
            onAccessibilityAction={(e) => step(e.nativeEvent.actionName === 'increment' ? 5 : -5)}>
        <View style={s.bar} pointerEvents="none">
          <Animated.View style={[s.fill, { width: w, left: -w, transform: [{ translateX: x }] }, muted && held == null && { backgroundColor: C.dim }]} />
        </View>
        <Animated.View pointerEvents="none" style={[s.knob, { transform: [{ translateX: x }, { scale: held != null ? 1.2 : 1 }] }]} />
      </View>
      </View>
      <Text style={s.text}>{shown}%</Text>
    </>
  );
});

const s = StyleSheet.create({
  wrap: { flex: 1 },
  hit: { height: 44, justifyContent: 'center' },
  bar: { height: 8, borderRadius: 4, backgroundColor: C.line, overflow: 'hidden' },
  fill: { position: 'absolute', top: 0, bottom: 0, borderRadius: 4, backgroundColor: C.accent },
  knob: { position: 'absolute', left: -KNOB / 2, width: KNOB, height: KNOB, borderRadius: KNOB / 2, backgroundColor: light ? C.accent : '#fff' },
  text: { fontFamily: F.bold, color: C.muted, fontSize: 13, minWidth: 44, textAlign: 'right' },
});
