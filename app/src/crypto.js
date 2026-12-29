// Шифрование телефон ↔ ПК (то же, что ../../src/crypto.rs): NaCl box = X25519 + XSalsa20-Poly1305.
// Ключ ПК телефон берёт из QR и дальше доверяет только ему; свой секретный ключ хранит в SecureStore.
import { requireOptionalNativeModule } from 'expo';
import * as ExpoCrypto from 'expo-crypto';
import nacl from 'tweetnacl';

// случайность — из системного генератора Android/iOS
nacl.setPRNG((x, n) => {
  const b = ExpoCrypto.getRandomBytes(n);
  for (let i = 0; i < n; i++) x[i] = b[i];
});

const B64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
const B64I = Object.fromEntries([...B64].map((c, i) => [c, i]));

export function b64(bytes) {
  let out = '';
  for (let i = 0; i < bytes.length; i += 3) {
    const n = (bytes[i] << 16) | ((bytes[i + 1] ?? 0) << 8) | (bytes[i + 2] ?? 0);
    out += B64[(n >> 18) & 63] + B64[(n >> 12) & 63]
      + (i + 1 < bytes.length ? B64[(n >> 6) & 63] : '=') + (i + 2 < bytes.length ? B64[n & 63] : '=');
  }
  return out;
}

export function unb64(s) {
  const clean = String(s).replace(/[^A-Za-z0-9+/]/g, '');
  const out = new Uint8Array(Math.floor((clean.length * 3) / 4));
  let o = 0;
  for (let i = 0; i < clean.length; i += 4) {
    const n = (B64I[clean[i]] << 18) | (B64I[clean[i + 1]] << 12) | ((B64I[clean[i + 2]] ?? 0) << 6) | (B64I[clean[i + 3]] ?? 0);
    if (o < out.length) out[o++] = (n >> 16) & 255;
    if (o < out.length) out[o++] = (n >> 8) & 255;
    if (o < out.length) out[o++] = n & 255;
  }
  return out;
}

// Без невидимых знаков: с U+202E внутри «photo…gpj.apk» выглядит как «photokpa.jpg»
export const plainName = (s) => String(s ?? '').replace(/[\u00ad\u061c\u180e\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]/g, '');

export function utf8(str) {
  const out = [];
  for (const ch of str) {
    let c = ch.codePointAt(0);
    if (c < 0x80) out.push(c);
    else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 63));
    else if (c < 0x10000) out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
    else out.push(0xf0 | (c >> 18), 0x80 | ((c >> 12) & 63), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
  }
  return Uint8Array.from(out);
}

export function fromUtf8(bytes, start = 0) {
  let s = '';
  for (let i = start; i < bytes.length;) {
    const b = bytes[i];
    let c;
    if (b < 0x80) { c = b; i += 1; }
    else if (b < 0xe0) { c = ((b & 31) << 6) | (bytes[i + 1] & 63); i += 2; }
    else if (b < 0xf0) { c = ((b & 15) << 12) | ((bytes[i + 1] & 63) << 6) | (bytes[i + 2] & 63); i += 3; }
    else { c = ((b & 7) << 18) | ((bytes[i + 1] & 63) << 12) | ((bytes[i + 2] & 63) << 6) | (bytes[i + 3] & 63); i += 4; }
    s += String.fromCodePoint(c);
  }
  return s;
}

// Короткий «отпечаток» ключа ПК — его видно и в окне Nyx, и на телефоне: совпали — ПК настоящий.
// SHA-512 ключа → первые 80 бит в base32 → «ABCD-EFGH-JKLM-NPQR» (то же считает ../../src/crypto.rs).
// Короче нельзя: ключ с таким же отпечатком из 40 бит можно подобрать за дни.
const FP_ALPHABET = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789';
export function fingerprint(pkB64) {
  const h = nacl.hash(unb64(pkB64));
  let bits = 0, val = 0, out = '';
  for (let i = 0; out.length < 16; i++) {
    val = ((val & 31) << 8) | h[i]; bits += 8;   // не больше 5 бит остатка: иначе переполнились бы 32 бита
    while (bits >= 5 && out.length < 16) { out += FP_ALPHABET[(val >> (bits - 5)) & 31]; bits -= 5; }
  }
  return out.match(/.{4}/g).join('-');
}

export function newKeyPair() {
  const kp = nacl.box.keyPair();
  return { pk: b64(kp.publicKey), sk: b64(kp.secretKey) };
}

export function publicFromSecret(skB64) {
  return b64(nacl.box.keyPair.fromSecretKey(unb64(skB64)).publicKey);
}

// Куски файлов и картинки шифрует modules/nyx-crypto: в JS процессор телефона не успевал за Wi-Fi (1,6 МБ/с).
// Формат тот же; в Expo Go модуля нет — тогда, как раньше, tweetnacl. Мелочь быстрее посчитать на месте.
const Native = requireOptionalNativeModule('NyxCrypto');
const BIG = 1024;

// общий ключ пары (телефон, ПК) — считаем один раз
const shared = new Map();
export function sharedKey(pcPkB64, skB64) {
  const id = `${pcPkB64}|${skB64}`;
  let k = shared.get(id);
  if (!k) {
    k = nacl.box.before(unb64(pcPkB64), unb64(skB64));
    if (shared.size > 8) shared.clear();
    shared.set(id, k);
  }
  return k;
}

export function seal(key, bytes) {
  const nonce = nacl.randomBytes(nacl.box.nonceLength);
  if (Native && bytes.length >= BIG) {
    try { return { nonce, box: Native.seal(key, nonce, bytes).subarray(24) }; } catch { /* посчитаем сами */ }
  }
  return { nonce, box: nacl.box.after(bytes, nonce, key) };
}

// для одного сообщения: ключ ПК — одноразовый, свой создаём тут же и нигде не храним
export function sealOnce(pcPkB64, bytes) {
  const kp = nacl.box.keyPair(), nonce = nacl.randomBytes(nacl.box.nonceLength);
  return { k: b64(kp.publicKey), n: b64(nonce), c: b64(nacl.box(bytes, nonce, unb64(pcPkB64), kp.secretKey)) };
}

// ответ ПК: nonce(24) + шифротекст → открытые байты или null (не от нашего ПК / испорчен)
export function open(key, data) {
  if (data.length < 24 + 16) return null;
  if (Native && data.length >= BIG) {
    try { return Native.open(key, data); } catch { /* посчитаем сами */ }
  }
  return nacl.box.open.after(data.subarray(24), data.subarray(0, 24), key);
}
