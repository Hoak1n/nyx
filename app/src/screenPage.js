// Страница экрана ПК для WebView. Живёт внутри приложения (не грузится с ПК),
// поэтому её код в сети подменить нельзя. Кадры (H.264 с видеокарты ПК или JPEG) приходят зашифрованными по WebSocket,
// жесты мыши уходят тоже зашифрованными — ключом сессии, который знают только телефон и ПК.
import NACL from './naclSource';
import { T } from './lang';

const CSS = `
  html,body{margin:0;height:100%;background:#05030a;overflow:hidden;touch-action:none;-webkit-user-select:none;user-select:none}
  #scr{position:absolute;left:0;top:0;pointer-events:none;opacity:0;transition:opacity .35s ease}
  #scr.on{opacity:1}
  /* лапка: точка нажатия — кончик самого верхнего пальца */
  #cur{position:absolute;left:0;top:0;width:11px;height:13.3px;margin:0 0 0 -6.8px;pointer-events:none;display:none;will-change:transform}
  #cur svg{display:block;width:100%;height:100%;overflow:visible;transform-origin:61.5% 2%;transform:rotate(-24deg);transition:transform .12s ease-out}
  #cur.tap svg{transform:rotate(-24deg) scale(.74)}
  #pad{position:absolute;inset:0}
  #msg{position:absolute;left:50%;top:50%;transform:translate(-50%,-50%);color:#A99CC9;font:600 15px system-ui,sans-serif;text-align:center;transition:opacity .3s}
  .ripple{position:absolute;width:44px;height:44px;margin:-22px 0 0 -22px;border-radius:50%;border:2px solid #E879F9;
          pointer-events:none;animation:rp .45s ease-out forwards}
  .ripple.r{border-color:#7CF0BD}
  @keyframes rp{from{transform:scale(.4);opacity:1}to{transform:scale(1.4);opacity:0}}
`;

const JS = String.raw`
// Два режима:
//   pad   — тачпад: палец двигает курсор, тап = клик, два пальца = прокрутка / тап двумя = правый клик,
//           долгое нажатие и вести или тап и сразу ещё раз с движением = перетаскивание, выделение;
//   touch — касание: курсор прыгает туда, куда ткнула; ведёшь палец = перетаскивание, долгое = правый клик.
const scr = document.getElementById('scr'), cur = document.getElementById('cur'), pad = document.getElementById('pad'), msg = document.getElementById('msg');
let mode = 'pad', sens = 2.2, ws = null, key = null, wsUrl = null, seq = 0, retry = null;
const g = scr.getContext('2d', { alpha: false });
const post = (o) => window.ReactNativeWebView && window.ReactNativeWebView.postMessage(JSON.stringify(o));
window.nyxSetMode = (m) => { mode = m; };
window.nyxSetSens = (s) => { sens = s; };

function unb64(s) { const b = atob(s), u = new Uint8Array(b.length); for (let i = 0; i < b.length; i++) u[i] = b.charCodeAt(i); return u; }
function status(ok, text) {
  if (text) msg.textContent = text;
  if (ok) shut = false;                      // снова закроют — снова скажем
  if (ok === shown) return;                  // кадров 60 в секунду — приложению сообщаем только перемены
  shown = ok;
  scr.classList.toggle('on', ok); msg.style.opacity = ok ? 0 : 1;
  placeCursor();
  post({ type: 'video', ok });
}

let shown = null;

// ---------- картинка ----------
// холст растягиваем под экран телефона с сохранением пропорций; box — где он лежит
let box = { x: 0, y: 0, w: 1, h: 1 };
function layout() {
  const k = Math.min(innerWidth / scr.width, innerHeight / scr.height), w = scr.width * k, h = scr.height * k;
  box = { x: (innerWidth - w) / 2, y: (innerHeight - h) / 2, w, h };
  scr.style.width = w + 'px'; scr.style.height = h + 'px'; scr.style.transform = 'translate(' + box.x + 'px,' + box.y + 'px)';
  placeCursor();
}
addEventListener('resize', layout);
function draw(src, w, h) {
  if (scr.width !== w || scr.height !== h) { scr.width = w; scr.height = h; layout(); }
  g.drawImage(src, 0, 0, w, h);
  gotFrame = true; fails = 0; drawn++;
  status(true);
}
// курсор ПК присылает отдельно от видео — он не ждёт, пока сожмётся кадр
let cx = 0, cy = 0, cOn = false;
function placeCursor() {
  cur.style.display = cOn && shown ? 'block' : 'none';
  cur.style.transform = 'translate(' + (box.x + cx * box.w) + 'px,' + (box.y + cy * box.h) + 'px)';
}

// JPEG: старый Nyx или ПК без аппаратного кодировщика
let busy = false;
function showJpeg(bytes) {
  if (busy) return;                          // телефон не успевает рисовать — пропускаем кадр, задержки не копим
  busy = true;
  createImageBitmap(new Blob([bytes], { type: 'image/jpeg' }))
    .then((b) => { draw(b, b.width, b.height); b.close(); }).catch(() => {}).finally(() => { busy = false; });
}

// H.264: декодер телефона (WebCodecs). Каждый показанный кадр подтверждаем — по этому ПК понимает,
// успевают ли сеть и телефон, и сам снижает качество вместо того, чтобы копить задержку.
let dec = null, needKey = true, drawn = 0, waiting = 0;
let newest = -1, output = -1, holdT = 0, keyAt = 0, keyTry = 0;   // последний отданный декодеру кадр и последний показанный
const canH264 = typeof VideoDecoder === 'function' && isSecureContext;
function dropDecoder() {
  if (dec) { const d = dec; dec = null; try { d.close(); } catch (e) { /* уже закрыт */ } }
  needKey = true; waiting = 0; newest = output = -1; clearTimeout(holdT); keyAt = Date.now();
}
// Многие декодеры держат последний кадр у себя, пока не придёт следующий. Подтверждаем его и так: иначе ПК
// ждал бы подтверждения, а телефон — кадра, и картинка застывала, хотя клики работали.
function held() {
  if (!dec || dec.decodeQueueSize || newest <= output || (output >= 0 && newest - output > 3)) return;
  send({ t: 'ack', n: newest });
  if (output >= 0) waiting = 0;              // декодер показывает — просто на кадр позади
}
// декодер три раза подряд не показал ни кадра — этот телефон такое видео не умеет, просим картинки
let misses = 0, noVideo = false;
function resync() {
  dropDecoder();
  if (++misses >= 3) { noVideo = true; misses = 0; if (ws) ws.close(); return; }
  send({ t: 'idr' });
}
// «avc1.42e01f» — из SPS ключевого кадра
function codecOf(d) {
  for (let i = 0; i + 6 < d.length; i++) {
    if (d[i] === 0 && d[i + 1] === 0 && d[i + 2] === 1 && (d[i + 3] & 31) === 7) {
      return 'avc1.' + [d[i + 4], d[i + 5], d[i + 6]].map((b) => b.toString(16).padStart(2, '0')).join('');
    }
  }
  return null;
}
function onVideo(isKey, n, data) {
  if (needKey && !isKey) return;
  if (needKey) {
    const codec = codecOf(data);
    if (!codec) return;
    dropDecoder();
    const mine = dec = new VideoDecoder({
      output: (f) => {
        if (mine === dec) { output = f.timestamp; waiting = output < newest ? Date.now() : 0; misses = 0; draw(f, f.displayWidth, f.displayHeight); send({ t: 'ack', n: f.timestamp }); }
        f.close();
      },
      error: () => { if (mine === dec) resync(); },
    });
    try {
      dec.configure({ codec, optimizeForLatency: true, hardwareAcceleration: 'no-preference',
        colorSpace: { primaries: 'bt709', transfer: 'bt709', matrix: 'bt709', fullRange: false } });
    } catch (e) { resync(); return; }
    needKey = false; keyTry = 0;
  }
  if (!waiting) waiting = Date.now();
  try { dec.decode(new EncodedVideoChunk({ type: isKey ? 'key' : 'delta', timestamp: n, data })); newest = n; clearTimeout(holdT); holdT = setTimeout(held, 120); }
  catch (e) { resync(); }
}

// ---------- соединение: кадры от ПК, команды к ПК ----------
let fps = 15, quality = 1;
// «Плавность»: 15, 30 или 60 кадров в секунду; на лету сообщаем ПК
window.nyxSetFps = (v) => { fps = v; if (ws && ws.readyState === 1) send({ t: 'fps', v }); };
// приложение свёрнуто — закрываем поток: ПК перестаёт снимать экран, телефон не тратит батарею
let fails = 0, gotFrame = false, keyStr = null, lastIn = 0, heard = 0, isV2 = false;
window.nyxStop = () => {
  letGo();
  clearTimeout(retry); clearInterval(watch); watch = 0;
  if (ws) { ws.onclose = null; ws.close(); ws = null; }
  dropDecoder();
  status(false, '${T('На паузе')}');
};
window.nyxStart = (url, keyB64, wantFps, wantQ) => {   // приложение даёт адрес потока, ключ сессии и плавность
  if (keyB64 !== keyStr) { keyStr = keyB64; key = unb64(keyB64); lastIn = 0; }
  wsUrl = url; fps = wantFps || 15; quality = wantQ ?? 1;
  clearTimeout(retry);
  if (ws) { ws.onclose = null; ws.close(); }
  watch = watch || setInterval(look, 1000);
  connect();
};

function connect() {
  dropDecoder(); isV2 = false; keyTry = 0; streaming = shut = false;
  ws = new WebSocket(wsUrl);
  ws.binaryType = 'arraybuffer';
  ws.onopen = () => send({ t: 'hello', fps, q: quality, v: 2, h264: canH264 && !noVideo });   // доказываем ПК, что знаем ключ сессии — тогда он шлёт кадры
  ws.onmessage = (e) => {
    const data = new Uint8Array(e.data);
    const frame = data.length > 40 && nacl.secretbox.open(data.subarray(24), data.subarray(0, 24), key);
    if (!frame) return;                      // не от нашего ПК — не показываем
    // без номера не показываем: такой кадр можно было бы записать и подсунуть потом
    if (frame.length < 9 || !'VCJSP'.includes(String.fromCharCode(frame[0]))) return;
    // вид (1), номер (8, растёт — старое сообщение не подсунуть), данные
    const v = new DataView(frame.buffer, frame.byteOffset, frame.length), id = v.getUint32(1) * 4294967296 + v.getUint32(5);
    if (id <= lastIn) return;
    lastIn = id; isV2 = true; heard = Date.now();
    const kind = String.fromCharCode(frame[0]);
    if (kind === 'V' && frame.length > 14) onVideo(frame[9] === 1, v.getUint32(10), frame.subarray(14));
    else if (kind === 'C') { cx = v.getUint16(9) / 65535; cy = v.getUint16(11) / 65535; cOn = frame[13] === 1; placeCursor(); }
    else if (kind === 'J') { cOn = false; showJpeg(frame.subarray(9)); }
    else if (kind === 'S') {
      const s = JSON.parse(new TextDecoder().decode(frame.subarray(9)));
      streaming = s.state === 'video';
      if (s.state !== 'locked') shut = false;
      if (s.state === 'locked') { dropDecoder(); if (!shut) { shut = true; post({ type: 'locked' }); } status(false, '${T('ПК заблокирован или ждёт ответа администратора')}'); }
      else if (s.state === 'wait') { dropDecoder(); status(false, '${T('Экран ПК переключается…')}'); }
      else if (s.state === 'video') post({ type: 'smooth' });
    }
  };
  ws.onclose = (e) => {
    status(false, '${T('Нет картинки, переподключаюсь…')}');
    // билет сгорел — приложение возьмёт новый. Подстраховка: 3 обрыва подряд без единого кадра — тоже
    fails = gotFrame ? 1 : fails + 1;
    gotFrame = false;
    if (e.code === 4401 || fails >= 3) { fails = 0; post({ type: 'expired' }); return; }
    retry = setTimeout(connect, 1500);
  };
}

// раз в секунду: ПК молчит дольше 7 с (новый Nyx подаёт голос каждые 2 с) — связь мёртвая, хотя обрыва не видно;
// кадры идут, а декодер 3 с ничего не показал — начинаем с ключевого кадра
let tick = 0, watch = 0, streaming = false, shut = false;   // shut — про замок приложению уже сказали
function look() {
  if (!ws || ws.readyState !== 1) return;
  if (isV2 && ++tick % 3 === 0) send({ t: 'hb' });     // «я тут»: на неподвижном экране подтверждать нечего
  if (isV2 && Date.now() - heard > 7000) ws.close();
  else if (waiting && Date.now() - waiting > 3000) resync();
  // ключевой кадр потерялся — просим ещё, всё реже: на слабой сети он просто долго идёт
  else if (streaming && needKey && Date.now() - keyAt > 2000 * (1 << Math.min(keyTry, 3))) { keyTry++; keyAt = Date.now(); send({ t: 'idr' }); }
}

// каждая команда: свой номер (растёт и между переподключениями), шифруем ключом сессии
const base = Date.now() * 1000;
function send(o) {
  if (!ws || ws.readyState !== 1 || !key) return;
  const nonce = nacl.randomBytes(24);
  const plain = new TextEncoder().encode(JSON.stringify({ i: base + (++seq), a: lastIn, ...o }));
  const box = nacl.secretbox(plain, nonce, key);
  const out = new Uint8Array(24 + box.length); out.set(nonce); out.set(box, 24);
  ws.send(out);
}

// движения копим и отправляем раз в кадр, чтобы не заваливать сеть
let accX = 0, accY = 0, accS = 0, rafOn = false;
function flush() {
  rafOn = false;
  if (accX || accY) { const dx = Math.round(accX), dy = Math.round(accY); if (dx || dy) { send({ t: 'move', dx, dy }); accX -= dx; accY -= dy; } }
  const notches = accS > 0 ? Math.floor(accS) : Math.ceil(accS);
  if (notches) { send({ t: 'scroll', dy: notches }); accS -= notches; }
}
const schedule = () => { if (!rafOn) { rafOn = true; requestAnimationFrame(flush); } };

// точка пальца → доля экрана ПК (с учётом чёрных полей вокруг картинки)
function toScreen(x, y) {
  return { x: Math.min(1, Math.max(0, (x - box.x) / box.w)), y: Math.min(1, Math.max(0, (y - box.y) / box.h)) };
}
// лапка «нажимает»: сжалась и отпустила; пока тянем зажатой кнопкой — остаётся сжатой
let tapT = 0;
function paw() { cur.classList.add('tap'); clearTimeout(tapT); if (!dragging) tapT = setTimeout(() => cur.classList.remove('tap'), 140); }
function pawUp() { clearTimeout(tapT); cur.classList.remove('tap'); }
function ripple(x, y, right) {
  paw();
  const d = document.createElement('div'); d.className = 'ripple' + (right ? ' r' : '');
  d.style.left = x + 'px'; d.style.top = y + 'px'; document.body.appendChild(d); setTimeout(() => d.remove(), 500);
}

// ---------- жесты ----------
let start = null, last = null, two = null, maxFingers = 0, moved = false, longTimer = null, dragging = false;
// тачпад: после тапа левая кнопка остаётся зажатой ещё HOLD_MS. Коснулись снова за это время: повели — выделяем
// тем же нажатием, отпустили — двойной клик. pressed — кнопка сейчас зажата тапом
let pressed = false, heldT = 0, again = false;
const DIST = 9, DIST2 = 14, TAP_MS = 300, TWO_MS = 450, LONG_MS = 450, HOLD_MS = 200;
const middle = (t) => ({ x: (t[0].clientX + t[1].clientX) / 2, y: (t[0].clientY + t[1].clientY) / 2 });
function letGo() { clearTimeout(heldT); if (pressed) { pressed = false; send({ t: 'up', b: 'left' }); } }

pad.addEventListener('touchstart', (e) => {
  e.preventDefault();
  const t = e.touches[0];
  maxFingers = Math.max(maxFingers, e.touches.length);
  if (e.touches.length === 1) {
    start = { x: t.clientX, y: t.clientY, time: Date.now() };
    last = { x: t.clientX, y: t.clientY };
    moved = false; dragging = false; two = null;
    clearTimeout(heldT);
    again = pressed && mode === 'pad';
    if (!again) letGo();
    clearTimeout(longTimer);
    longTimer = setTimeout(() => {
      if (moved || maxFingers > 1) return;
      if (navigator.vibrate) navigator.vibrate(18);
      if (mode === 'touch') {                         // касание: долгое = правый клик
        send({ t: 'abs', ...toScreen(start.x, start.y) }); send({ t: 'click', b: 'right' });
        ripple(start.x, start.y, true); start.used = true;
      } else {                                        // тачпад: долгое = зажать для перетаскивания
        dragging = true;
        if (again) pressed = again = false;              // кнопка уже зажата тапом
        else send({ t: 'down', b: 'left' });
        ripple(start.x, start.y);
      }
    }, LONG_MS);
  } else {
    clearTimeout(longTimer);
    if (!dragging) { letGo(); again = false; }
    const m = middle(e.touches);
    last = m;
    if (!two) two = { x: m.x, y: m.y, time: Date.now() };
  }
}, { passive: false });

pad.addEventListener('touchmove', (e) => {
  e.preventDefault();
  if (!start) return;
  if (e.touches.length >= 2) {                        // два пальца — прокрутка
    const m = middle(e.touches);
    // пальцы всегда чуть дрожат: пока сдвиг мал, это ещё не прокрутка, а нажатие двумя (правый клик)
    if (!two.scroll) { if (Math.hypot(m.x - two.x, m.y - two.y) < DIST2) return; two.scroll = true; moved = true; last = m; return; }
    accS += (last.y - m.y) / 28;   // палец вверх — страница вниз, как на телефоне
    last = m; schedule();
    return;
  }
  const t = e.touches[0];
  if (two && !dragging) return;                       // один из двух пальцев уже убрали — курсор не трогаем
  const dx = t.clientX - last.x, dy = t.clientY - last.y;
  if (!moved && Math.hypot(t.clientX - start.x, t.clientY - start.y) > DIST) {
    moved = true; clearTimeout(longTimer);
    if (again) { pressed = again = false; dragging = true; paw(); }     // тап и сразу повели — кнопка уже зажата
    else if (mode === 'touch' && !start.used) {       // касание: повели палец — тянем зажатой кнопкой
      send({ t: 'abs', ...toScreen(start.x, start.y) }); send({ t: 'down', b: 'left' }); dragging = true; paw();
    }
  }
  if (moved) {
    if (mode === 'touch') send({ t: 'abs', ...toScreen(t.clientX, t.clientY) });
    else {
      const speed = Math.hypot(dx, dy), accel = 1 + Math.min(1.6, speed / 18);   // быстрее ведёшь — дальше едет
      accX += dx * sens * accel; accY += dy * sens * accel; schedule();
    }
  }
  last = { x: t.clientX, y: t.clientY };
}, { passive: false });

pad.addEventListener('touchend', (e) => {
  e.preventDefault();
  if (e.touches.length > 0) {                         // ждём, пока уберут все пальцы
    last = e.touches.length > 1 ? middle(e.touches) : { x: e.touches[0].clientX, y: e.touches[0].clientY };
    return;
  }
  clearTimeout(longTimer);
  if (!start) return;
  const now = Date.now(), quick = now - start.time < TAP_MS;
  if (dragging) { flush(); send({ t: 'up', b: 'left' }); pawUp(); }
  else if (two) {
    if (!moved && !start.used && now - two.time < TWO_MS) {
      if (mode === 'touch') send({ t: 'abs', ...toScreen(two.x, two.y) });      // касание: меню — там, где нажали
      send({ t: 'click', b: 'right' }); ripple(two.x, two.y, true);
    }
  } else if (again) {
    letGo();
    if (quick) { send({ t: 'click', b: 'left' }); ripple(start.x, start.y); }     // второй тап — двойной клик
  } else if (!moved && !start.used && quick) {
    if (mode === 'touch') { send({ t: 'abs', ...toScreen(start.x, start.y) }); send({ t: 'click', b: 'left' }); }
    else { send({ t: 'down', b: 'left' }); pressed = true; heldT = setTimeout(letGo, HOLD_MS); }
    ripple(start.x, start.y);
  }
  start = two = null; maxFingers = 0; dragging = again = false;
}, { passive: false });

// Android забрал касание себе (шторка, жест «Назад») — отпускаем кнопку, иначе она осталась бы зажатой на ПК
pad.addEventListener('touchcancel', () => {
  clearTimeout(longTimer);
  if (dragging) { send({ t: 'up', b: 'left' }); pawUp(); }
  letGo();
  start = two = null; maxFingers = 0; dragging = again = moved = false;
});

layout();
post({ type: 'ready' });
`;

const HTML = `<!doctype html><html><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no">
<style>${CSS}</style></head><body>
<canvas id="scr" width="1920" height="1080"></canvas><div id="cur"><svg viewBox="-2 0 52 63"><defs><linearGradient id="paw-pink" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#FF7AF0"/><stop offset="1" stop-color="#B04BFF"/></linearGradient><g id="paw-body"><path d="M10 28h28l-3 14v15a3 3 0 0 1-3 3H16a3 3 0 0 1-3-3V42z"/><ellipse cx="24" cy="27" rx="19" ry="16"/><ellipse cx="9" cy="19" rx="6.500" ry="8"/><ellipse cx="18" cy="11" rx="7" ry="8.500"/><ellipse cx="30" cy="11" rx="7" ry="8.500"/><ellipse cx="39" cy="19" rx="6.500" ry="8"/></g></defs><use href="#paw-body" fill="#fff" stroke="#fff" stroke-width="5" stroke-linejoin="round"/><use href="#paw-body" fill="#1B0C36"/><g fill="url(#paw-pink)"><path d="M24 22c6 0 10.500 4.500 10.500 9 0 4-3.500 5.500-6 5.500-2 0-3-1-4.500-1s-2.500 1-4.500 1c-2.500 0-6-1.500-6-5.500 0-4.500 4.500-9 10.500-9z"/><ellipse cx="9" cy="19" rx="3.200" ry="4.400" transform="rotate(-14 9 19)"/><ellipse cx="18" cy="11" rx="3.500" ry="4.800"/><ellipse cx="30" cy="11" rx="3.500" ry="4.800"/><ellipse cx="39" cy="19" rx="3.200" ry="4.400" transform="rotate(14 39 19)"/></g></svg></div><div id="msg">${T('Подключаюсь к экрану…')}</div><div id="pad"></div>
<script>${NACL}</script><script>${JS}</script></body></html>`;

export default HTML;
