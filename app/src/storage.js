// Адрес ПК и ключ храним в защищённом хранилище телефона (Android Keystore),
// а не в обычных настройках: ключ даёт право выключать ПК.
import * as SecureStore from 'expo-secure-store';

const KEY = 'nyx_connection';

export async function loadConnection() {
  try {
    const raw = await SecureStore.getItemAsync(KEY);
    const c = raw ? JSON.parse(raw) : null;
    if (!c || typeof c !== 'object' || typeof c.host !== 'string') return null;
    for (const k of ['pcName', 'pcId']) if (typeof c[k] !== 'string') c[k] = '';
    return c;
  } catch {
    return null;
  }
}

export async function saveConnection(conn) {
  await SecureStore.setItemAsync(KEY, JSON.stringify(conn));
}

export async function clearConnection() {
  await SecureStore.deleteItemAsync(KEY);
}

// Мелкие настройки приложения (не секретные), например «Плавность» экрана
export async function loadPref(name, fallback) {
  try {
    const raw = await SecureStore.getItemAsync(`nyx_pref_${name}`);
    return raw == null ? fallback : JSON.parse(raw);
  } catch {
    return fallback;
  }
}

export function savePref(name, value) {
  return SecureStore.setItemAsync(`nyx_pref_${name}`, JSON.stringify(value)).catch(() => {});
}

// Обычные (не секретные) данные побольше — в файл приложения: у SecureStore предел ~2 КБ на значение.
export async function loadData(name, fallback) {
  try {
    const { File, Paths } = await import('expo-file-system');
    const f = new File(Paths.document, `nyx-${name}.json`);
    return f.exists ? JSON.parse(await f.text()) : fallback;
  } catch {
    return fallback;
  }
}

export async function saveData(name, value) {
  try {
    const { File, Paths } = await import('expo-file-system');
    const f = new File(Paths.document, `nyx-${name}.json`);
    if (!f.exists) f.create();
    f.write(JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}
