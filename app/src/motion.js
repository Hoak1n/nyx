// Плавные анимации Nyx: появление экранов, нажатие кнопок, всплывающие сообщения.
// Всё на встроенном Animated с useNativeDriver — анимация идёт в нативном потоке и не дёргается.
import * as Haptics from 'expo-haptics';
import { useEffect, useRef } from 'react';
import { Animated, Easing, Pressable, StyleSheet } from 'react-native';
import { getPrefs } from './prefs';

const EASE_OUT = Easing.out(Easing.cubic);

// Экран/вкладка мягко проявляется и чуть всплывает при каждом открытии.
export function FadeIn({ children, style, delay = 0, distance = 10 }) {
  const v = useRef(new Animated.Value(0)).current;
  useEffect(() => {
    Animated.timing(v, { toValue: 1, duration: 260, delay, easing: EASE_OUT, useNativeDriver: true }).start();
  }, [v, delay]);
  return (
    <Animated.View style={[style, {
      opacity: v,
      transform: [{ translateY: v.interpolate({ inputRange: [0, 1], outputRange: [distance, 0] }) }],
    }]}>
      {children}
    </Animated.View>
  );
}

// Кнопка, которая слегка «вжимается» при нажатии и пружинит обратно.
export function PressScale({ children, style, onPress, disabled, scaleTo = 0.94, ...rest }) {
  const v = useRef(new Animated.Value(1)).current;
  const press = onPress && ((e) => {
    if (getPrefs().haptic) Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Light).catch(() => {});
    onPress(e);
  });
  const to = (value) => Animated.spring(v, { toValue: value, speed: 40, bounciness: value === 1 ? 8 : 0, useNativeDriver: true }).start();
  // flex (если задан) нужен самой нажимаемой области, иначе кнопки в ряду схлопнутся
  const flat = typeof style === 'function' ? null : StyleSheet.flatten(style);
  // а внутреннему блоку flex убираем: иначе он растягивается по высоте в 0 и всё съезжает
  // так же наружу — позиционирование: кнопка поверх картинки (position: absolute) иначе
  // окажется внутри обычной раскладки и уедет под соседей
  const LIFT = ['flex', 'position', 'left', 'right', 'top', 'bottom', 'zIndex'];
  const lifted = flat ? Object.fromEntries(LIFT.filter((k) => flat[k] != null).map((k) => [k, flat[k]])) : {};
  const outer = Object.keys(lifted).length ? lifted : null;
  const inner = outer ? { ...flat, ...Object.fromEntries(Object.keys(lifted).map((k) => [k, undefined])) } : style;
  return (
    <Pressable style={outer} onPress={press} disabled={disabled} onPressIn={() => to(scaleTo)} onPressOut={() => to(1)} {...rest}>
      {(state) => (
        <Animated.View style={[typeof style === 'function' ? style(state) : inner, { transform: [{ scale: v }] }]}>
          {typeof children === 'function' ? children(state) : children}
        </Animated.View>
      )}
    </Pressable>
  );
}

// Всплывающее сообщение снизу: выезжает, держится, уезжает.
export function Toast({ text, style, textStyle, TextComponent }) {
  const v = useRef(new Animated.Value(0)).current;
  const shown = useRef('');
  if (text) shown.current = text;
  useEffect(() => {
    Animated.timing(v, { toValue: text ? 1 : 0, duration: text ? 240 : 200, easing: EASE_OUT, useNativeDriver: true }).start();
  }, [text, v]);
  return (
    <Animated.View pointerEvents="none" style={[style, {
      opacity: v,
      transform: [{ translateY: v.interpolate({ inputRange: [0, 1], outputRange: [24, 0] }) }],
    }]}>
      <TextComponent style={textStyle}>{shown.current}</TextComponent>
    </Animated.View>
  );
}
