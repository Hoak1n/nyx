// Страница экрана ПК лежит строкой, поэтому ни сборка, ни ESLint ошибок в ней не видят. Собираем её целиком, как на телефоне,
// и запускаем на заглушках: должна сообщить приложению «ready» и открыть поток после nyxStart. Зовётся из build-apk.sh.
const fs = require('fs'), path = require('path'), vm = require('vm');
const src = (f) => fs.readFileSync(path.join(__dirname, '../src', f), 'utf8').replace(/\r/g, '');
const nacl = new Function(src('naclSource.js').replace('export default', 'return'))();
const page = src('screenPage.js').replace(/^import .*$/gm, '').replace('export default HTML;', 'return HTML;');
const html = new Function('NACL', 'T', page)(nacl, (x) => x);
const posts = [], urls = [], hands = {};
const el = () => new Proxy({ style: {}, classList: { add() {}, remove() {}, toggle() {} }, getContext: () => ({ drawImage() {} }), width: 1920, height: 1080,
  addEventListener: (k, f) => { hands[k] = f; }, appendChild() {}, remove() {} }, {});
class WS { constructor(u) { urls.push(u); this.readyState = 0; } close() {} send() {} }
const w = { document: { getElementById: el, createElement: el, body: el() }, innerWidth: 400, innerHeight: 800, isSecureContext: true, navigator: {}, atob, btoa,
  addEventListener() {}, setTimeout: () => 0, clearTimeout() {}, setInterval: () => 0, clearInterval() {}, requestAnimationFrame() {}, WebSocket: WS, TextEncoder, TextDecoder,
  crypto: globalThis.crypto, console, ReactNativeWebView: { postMessage: (m) => posts.push(JSON.parse(m).type) } };
w.window = w.self = w;
vm.createContext(w);
for (const [, js] of html.matchAll(/<script>([\s\S]*?)<\/script>/g)) vm.runInContext(js, w);
w.nyxSetMode('pad'); w.nyxSetSens(2);
w.nyxStart('ws://pc/api/screen/ws', Buffer.alloc(32, 1).toString('base64'), 15, 1);
const t = (...p) => ({ preventDefault() {}, touches: p.map(([clientX, clientY]) => ({ clientX, clientY })) });
hands.touchstart(t([9, 9])); hands.touchstart(t([9, 9], [60, 9])); hands.touchmove(t([10, 10], [61, 9])); hands.touchend(t()); hands.touchcancel(t());
if (!posts.includes('ready') || urls.length !== 1) throw new Error('страница экрана не запускается');
console.log('страница экрана: в порядке');
