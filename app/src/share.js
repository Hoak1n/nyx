// «Поделиться» → Nyx: что прислало другое приложение телефона. Файлы expo-sharing копирует в свою папку и стирает их
// вместе со следующим «Поделиться», поэтому сразу забираем к себе: отправка может идти долго.
import { requireOptionalNativeModule } from 'expo';
import { Directory, File, Paths } from 'expo-file-system';
import * as Sharing from 'expo-sharing';

const Native = requireOptionalNativeModule('NyxWatch');       // в Expo Go его нет
const KEEP = 'nyx-share';
const isText = (x) => x.shareType === 'text' || x.shareType === 'url';
const uriOf = (u) => u.replace(/^file:\/(?!\/)/, 'file:///');        // Java пишет file:/data/…
const raw = () => { try { return Sharing.getSharedPayloads(); } catch { return []; } };
const clear = () => { try { Sharing.clearSharedPayloads(); } catch { /* нечего стирать */ } };

// Nyx только запустили: прошлые отправки уже оборвались, их копии не нужны
try { const d = new Directory(Paths.cache, KEEP); if (d.exists) d.delete(); } catch { /* уберёт Android */ }

let n = 0;
/** to — номер ПК, если выбрали прямо его. { text, to } | { files: [{ key, file, name, size, temp }], to, lost — сколько не прочиталось, more — пока читали, прислали ещё } | null — ничего не присылали. */
export async function takeShared() {
  const got = raw();
  if (!got.length) return null;
  // Nyx открыли из списка недавних: Android повторяет старое «Поделиться», а с ним уже разобрались
  if (Native?.fromHistory?.()) { clear(); return null; }
  const to = Native?.sharedTo?.() || null;
  // ссылки не «раскрываем»: getResolvedSharedPayloadsAsync пошёл бы по ним в интернет
  if (got.every(isText)) {
    clear();
    const text = got.map((x) => x.value).join('\n').trim();
    return text ? { text, to } : null;
  }
  const files = [];
  let all = [];
  try { all = (await Sharing.getResolvedSharedPayloadsAsync()).filter((x) => !isText(x)); } catch { /* скажем, что не вышло */ }
  for (const x of all) {
    try {
      const file = new File(uriOf(x.contentUri)), key = `share-${Date.now()}-${++n}`;
      if (!file.exists) continue;
      const dir = new Directory(Paths.cache, KEEP, key);
      dir.create({ intermediates: true });
      const mine = new File(dir, file.name);
      file.moveSync(mine);
      files.push({ key, file: mine, name: mine.name, size: mine.size || 0, temp: true });
    } catch { /* этот не прочитался */ }
  }
  // большой файл копируется долго, за это время могли прислать ещё — новое не стираем
  const more = JSON.stringify(raw()) !== JSON.stringify(got);
  if (!more) clear();
  return { files, to, lost: got.filter((x) => !isText(x)).length - files.length, more };
}

/** Отправили — копия больше не нужна. */
export function dropTemp(job) {
  if (!job.temp) return;
  try { job.file.parentDirectory.delete(); } catch { /* уберём при следующем запуске */ }
}
