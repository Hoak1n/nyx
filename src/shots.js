// Скриншот экрана ПК — в галерею телефона (или «Поделиться», если галерея недоступна).
import { Directory, File, Paths } from 'expo-file-system';
import { Asset, requestPermissionsAsync } from 'expo-media-library';
import * as Sharing from 'expo-sharing';
import { startActivityAsync } from 'expo-intent-launcher';
import { T } from './lang';

// Старые версии складывали кадры превью в кэш (nyx-preview-*.jpg) — убираем, что осталось.
export function cleanOldPreviews() {
  try {
    for (const item of new Directory(Paths.cache).list()) {
      if (item instanceof File && /^(nyx-preview-\d+|Nyx_\d+_\d+)\.jpg$/.test(item.name)) item.delete();
    }
  } catch { /* не страшно */ }
}

export function removeFile(uri) {
  try { if (uri) new File(uri).delete(); } catch { /* уже нет */ }
}

const stamp = () => {
  const d = new Date();
  const p = (x) => String(x).padStart(2, '0');
  return `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}_${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}`;
};

// Скриншот в галерею. Если галерея недоступна (нет разрешения) — открываем «Поделиться».
// Возвращает { where: 'gallery' | 'shared', uri } — uri снимка в галерее (чтобы открыть его).
export async function saveScreenshot(bytes) {
  const f = new File(Paths.cache, `Nyx_${stamp()}.jpg`);
  f.writeSync(bytes);
  try {
    const perm = await requestPermissionsAsync(true);
    if (perm.granted) {
      const asset = await Asset.create(f.uri);
      removeFile(f.uri);
      // на Android id снимка — это content://-адрес: только такой можно отдать галерее
      // (file://-путь Android запрещает передавать другим приложениям)
      const uri = typeof asset.id === 'string' && asset.id.startsWith('content://') ? asset.id : null;
      return { where: 'gallery', uri };
    }
  } catch { /* например, Expo Go без доступа к галерее — ниже поделимся файлом */ }
  try {
    await Sharing.shareAsync(f.uri, { mimeType: 'image/jpeg', dialogTitle: T('Скриншот ПК') });
  } finally {
    removeFile(f.uri);   // копию уже забрали (или отказались) — временный файл не нужен
  }
  return { where: 'shared', uri: null };
}

// Открыть снимок в галерее телефона (там же «Изменить»)
export function openInGallery(uri) {
  return startActivityAsync('android.intent.action.VIEW', { data: uri, type: 'image/jpeg', flags: 1 /* право на чтение */ });
}
