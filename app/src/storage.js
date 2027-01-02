import * as SecureStore from 'expo-secure-store';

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
