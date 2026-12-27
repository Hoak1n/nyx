// true, пока приложение на экране; false — свёрнуто. Опросы ПК на это время ставим на паузу,
// чтобы не тратить батарею и трафик.
import { useEffect, useState } from 'react';
import { AppState } from 'react-native';

export default function useAppActive() {
  const [active, setActive] = useState(AppState.currentState === 'active');
  useEffect(() => {
    const sub = AppState.addEventListener('change', (s) => setActive(s === 'active'));
    return () => sub.remove();
  }, []);
  return active;
}
