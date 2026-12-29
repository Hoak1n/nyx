// Передача файлов кусками по зашифрованному каналу (api.js).
// Телефон → ПК: files/start → files/put (двоичные куски) → files/finish.
// ПК → телефон: куски files/get (папки ПК) или files/out_get («перетащили в окно Nyx»),
// пишем в папку приложения «Nyx». Ничего не открываем сами — только по нажатию.
import { Directory, File, FileMode, Paths } from 'expo-file-system';
import { Asset, requestPermissionsAsync } from 'expo-media-library';
import { api } from './api';
import { plainName } from './crypto';
import { loadPref, savePref } from './storage';
import { T } from './lang';

export function inboxDir() {
  const d = new Directory(Paths.document, 'Nyx');
  if (!d.exists) d.create({ intermediates: true });
  return d;
}

// Wi-Fi моргнул — передачу не бросаем: ПК помнит, сколько уже дошло, и продолжаем с этого места
const PAUSES = [1000, 2000, 4000, 8000, 15000];
async function again(fn, cancelled, guard) {
  for (let i = 0; ; i++) {
    guard?.();
    try { return await fn(); } catch (e) {
      if (e.kind !== 'offline' || i >= PAUSES.length) throw e;
    }
    for (let t = 0; t < PAUSES[i]; t += 250) {
      if (cancelled?.()) throw new Error('cancel');
      await new Promise((r) => setTimeout(r, 250));
    }
  }
}

// имя для телефона: без слэшей и служебных символов, не перезаписываем — «имя (1).ext»
function freeFile(dir, name) {
  const clean = (plainName(name) || 'file').replace(/[\\/:*?"<>|\x00-\x1f]/g, '_').replace(/^\.+/, '').slice(0, 150) || 'file';
  const dot = clean.lastIndexOf('.');
  const stem = dot > 0 ? clean.slice(0, dot) : clean, ext = dot > 0 ? clean.slice(dot) : '';
  let f = new File(dir, clean);
  for (let i = 1; f.exists; i++) f = new File(dir, `${stem} (${i})${ext}`);
  return f;
}

// Куски по порядку, но следующие просим заранее: иначе между кусками Wi-Fi простаивает.
// Длину куска выбирает ПК — узнаём её по первому. Вышло иначе — лишнее выбрасываем и просим с нужного места.
const AHEAD = 3;
function ahead(size, fetchChunk, cancelled, guard) {
  let step = 0, next = 0, line = [];
  return async (off) => {
    if (!line.length) next = off;
    while (next < size && line.length < (step ? AHEAD : 1)) {
      const at = next;
      const p = again(() => fetchChunk(at), cancelled, guard);
      p.catch(() => {});              // ошибку увидим, когда дойдёт очередь
      line.push(p);
      next += step || size;
    }
    const chunk = await line.shift();
    const n = chunk?.length || 0;
    if (!step) { step = n; next = off + n; }
    else if (n !== Math.min(step, size - off)) { line = []; next = off + n; }
    return chunk;
  };
}

// fetchChunk(offset) → Uint8Array; onProgress(0..1); cancelled() → true — прервать
export async function download({ name, size, fetchChunk, onProgress, cancelled, guard }) {
  const file = freeFile(inboxDir(), name);
  file.create();
  const h = file.open(FileMode.WriteOnly);
  try {
    let off = 0;
    const get = ahead(size, fetchChunk, cancelled, guard);
    while (off < size) {
      if (cancelled?.()) throw new Error('cancel');
      const chunk = await get(off);
      if (!chunk?.length) throw new Error(T('Файл на ПК изменился или пропал'));
      await h.writeBytes(chunk);
      off += chunk.length;
      onProgress?.(Math.min(1, off / size));
    }
  } catch (e) {
    try { h.close(); } catch { /* */ }
    try { file.delete(); } catch { /* недокачанное не оставляем */ }
    throw e;
  }
  h.close();
  return file;
}

export async function upload(conn, { file, uri, name, size, offer }, { onProgress, cancelled, guard }) {
  const src = file || new File(uri);          // File из выбора файлов уже несёт право на чтение
  if (!(size > 0) && !offer) size = src.size;       // выбор файла не всегда знает размер (с offer — как подтвердили)
  if (!(size >= 0)) throw new Error(T('Не получилось узнать размер файла'));
  const start = await again(() => api.fileStart(conn, name, size, src.type || null, offer), cancelled, guard);
  const h = src.open(FileMode.ReadOnly);
  try {
    let off = 0, stuck = 0;
    while (off < size) {
      if (cancelled?.()) throw new Error('cancel');
      if (stuck > 3) throw new Error(T('ПК не принимает файл — попробуй ещё раз'));
      h.offset = off;
      const chunk = await h.readBytes(start.chunk);
      if (!chunk.length) throw new Error(T('Не получилось прочитать файл'));
      const r = await again(() => api.filePut(conn, start.id, off, chunk), cancelled, guard);
      stuck = r.got > off ? 0 : stuck + 1;
      off = r.got;                                // ПК говорит, сколько у него уже есть
      onProgress?.(Math.min(1, off / size));
    }
    h.close();
    let tries = 0;
    return await again(() => { tries++; return api.fileFinish(conn, start.id); }, cancelled).catch((e) => {
      // ответ на прошлую попытку потерялся — файл, скорее всего, уже на месте, но точно мы не знаем
      throw tries > 1 && e.status === 404 ? new Error(T('Связь оборвалась в самом конце — проверь, есть ли файл на ПК')) : e;
    });
  } catch (e) {
    try { h.close(); } catch { /* */ }
    api.fileCancel(conn, start.id).catch(() => {});
    throw e;
  }
}

// Сохранить скачанное на телефон: фото и видео — в галерею, остальное — в папку,
// которую выбрали один раз (обычно «Загрузки»). Возвращает, куда сохранили.
export async function saveToPhone(file, name, { repick = false } = {}) {
  if (isMedia(name)) {
    const perm = await requestPermissionsAsync(true);
    if (!perm.granted) throw new Error(T('Нет доступа к галерее — разреши в настройках телефона'));
    await Asset.create(file.uri);
    return T('в галерею');
  }
  let uri = repick ? null : await loadPref('saveDir', null);
  let dir = null;
  if (uri) { try { dir = new Directory(uri); if (!dir.exists) dir = null; } catch { dir = null; } }
  if (!dir) {
    try { dir = await Directory.pickDirectoryAsync(); }   // один раз: «куда сохранять файлы с ПК»
    catch { throw new Error('cancel'); }                  // при отмене выбор папки бросает ошибку
    if (!dir) throw new Error('cancel');
    savePref('saveDir', dir.uri);
  }
  let out;
  try {
    // без типа (null) Android счёл бы файл текстом и дописал «.txt»: «архив.zip.txt»
    out = dir.createFile(plainName(name) || 'file', 'application/octet-stream');
  } catch (e) {
    if (!repick) return saveToPhone(file, name, { repick: true });   // доступ к папке пропал — спросим снова
    throw e;
  }
  const src = file.open(FileMode.ReadOnly), dst = out.open(FileMode.WriteOnly);
  try {
    for (;;) {
      const chunk = await src.readBytes(1024 * 1024);
      if (!chunk.length) break;
      await dst.writeBytes(chunk);
    }
  } catch (e) {
    try { dst.close(); } catch { /* */ }
    try { out.delete(); } catch { /* обрезанный файл в «Загрузках» не оставляем */ }
    throw e;
  } finally {
    try { src.close(); } catch { /* */ }
    try { dst.close(); } catch { /* */ }
  }
  return T('в папку «{0}»', decodeURIComponent(dir.uri).split(/[/:]/).filter(Boolean).pop() || T('Загрузки'));
}

// старые копии в папке приложения (уже сохранены в галерею/«Загрузки») — убираем через сутки
export function cleanInbox() {
  try {
    const day = Date.now() - 24 * 3600e3;
    for (const f of inboxDir().list()) {
      if (f instanceof File && (f.modificationTime ?? Date.now()) < day) f.delete();
    }
  } catch { /* не страшно */ }
}

export const fmtSize = (b) => (b == null ? '' : b < 1024 ** 2 ? T('{0} КБ', Math.max(1, Math.round(b / 1024)))
  : b < 1024 ** 3 ? T('{0} МБ', (b / 1024 ** 2).toFixed(1)) : T('{0} ГБ', (b / 1024 ** 3).toFixed(2)));

export const isMedia = (name) => /\.(jpe?g|png|gif|webp|heic|mp4|mov|mkv|webm)$/i.test(name || '');
