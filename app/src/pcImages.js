// Иконки программ и обложки игр с ПК. Грузим по одной (не душим ПК десятком запросов разом)
// и держим в памяти, пока приложение открыто: при повторном заходе во вкладку — мгновенно.
// «Картинки нет» (ПК так и ответил) запоминаем; сбой связи — нет, в следующий раз попробуем снова.
import { useEffect, useState } from 'react';
import { api } from './api';
import { b64 } from './crypto';

const cache = new Map();      // ключ → data URI | null (у ПК картинки нет)
const wanted = new Map();     // ключ → сколько экранов сейчас ждут эту картинку
let queue = Promise.resolve();
let misses = 0;               // ПК подряд не ответил: ждём, а не перебираем впустую всю очередь
const PAUSE_MS = 8000;

function fetchOnce(key, load, mime) {
  const job = queue.then(async () => {
    if (misses >= 2 && wanted.get(key)) await new Promise((r) => setTimeout(r, PAUSE_MS));
    if (cache.has(key)) return cache.get(key);
    if (!wanted.get(key)) return undefined;           // ушли с экрана — не грузим зря
    try {
      const uri = `data:${mime};base64,${b64(await load())}`;
      misses = 0;
      cache.set(key, uri);
      if (cache.size > 500) cache.delete(cache.keys().next().value);   // превью файлов много — старые выкидываем
      return uri;
    } catch (e) {
      misses = e?.kind === 'offline' ? misses + 1 : 0;
      if (e?.status === 404) cache.set(key, null);
      return null;
    }
  });
  queue = job.catch(() => {});
  return job;
}

function usePcImage(key, load, mime, on = true) {
  const [uri, setUri] = useState(() => cache.get(key) ?? null);
  useEffect(() => {
    if (!on) { setUri(null); return undefined; }
    let alive = true;
    setUri(cache.get(key) ?? null);
    wanted.set(key, (wanted.get(key) || 0) + 1);
    if (!cache.has(key)) fetchOnce(key, load, mime).then((u) => { if (alive && u !== undefined) setUri(u); });
    return () => {
      alive = false;
      const n = (wanted.get(key) || 1) - 1;
      if (n) wanted.set(key, n); else wanted.delete(key);
    };
  }, [key]);   // eslint-disable-line react-hooks/exhaustive-deps
  return uri;
}

// в ключе — номер ПК: после подключения к другому ПК не покажем чужие иконки
const pc = (conn) => conn.pcId || conn.host;
export const useAppIcon = (conn, id) => usePcImage(`${pc(conn)}:i:${id}`, () => api.appIcon(conn, id), 'image/png');
// превью файла с ПК: кэш по пути+размеру+времени — изменился файл → новая картинка
export const useFileThumb = (conn, root, path, size, mtime) => usePcImage(`${pc(conn)}:f:${root}:${path}:${size}:${mtime}`,
  () => api.fileThumb(conn, root, path), 'image/png');
export const useOutThumb = (conn, id) => usePcImage(`${pc(conn)}:o:${id}`, () => api.fileOutThumb(conn, id), 'image/png');
export const usePluginThumb = (conn, id, key) => usePcImage(`${pc(conn)}:p:${id}:${key}`, () => api.pluginThumb(conn, id, key), 'image/jpeg');
export const useMediaArt = (conn, key) => usePcImage(`${pc(conn)}:m:${key || ''}`, () => api.mediaArt(conn, key), 'image/jpeg', !!key);
export const useGameCover = (conn, id) => usePcImage(`${pc(conn)}:g:${id}`, () => api.gameCover(conn, id), 'image/jpeg');
