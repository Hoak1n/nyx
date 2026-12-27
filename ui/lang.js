// ---------- язык ----------
// В коде остаётся русский текст: T('Версия {0}', v). LANG и EN (словарь, для русского пустой) подставляет Nyx.
const LOCALE = LANG === 'en' ? 'en-GB' : 'ru-RU', CYR = /[А-Яа-яЁё]/;
const fill = (s, a) => (a.length ? s.replace(/\{(\d)\}/g, (_, i) => a[i] ?? '') : s);
const T = (ru, ...a) => fill(EN[ru] ?? ru, a);
// готовый текст от Nyx («Открыта программа Steam»): вся фраза целиком, иначе подходящий шаблон
// «Документы\\Работа», «Диск D:\\Игры»: переводится только имя корневой папки
const folder = (x) => { const [root, ...rest] = x.split('\\'); return [fromPc(root), ...rest].join('\\'); };
let rules = null;
const fromPc = (text) => {
  if (LANG !== 'en' || !CYR.test(text)) return text;
  if (EN[text]) return EN[text];
  if (text.endsWith(' и др.')) return text.replace(/ и др\.$/, EN[' и др.']);          // адреса чужих устройств
  rules ||= Object.keys(EN).filter((k) => /\{\d\}/.test(k) && /[А-Яа-яЁё]{3}/.test(k)).sort((a, b) => b.length - a.length)
    .map((k) => [new RegExp(`^${k.split(/\{\d\}/).map((x) => x.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('([\\s\\S]*?)')}$`), k]);
  for (const [re, k] of rules) { const m = re.exec(text); if (m) return fill(EN[k], m.slice(1).map(/папк|Скачан/.test(k) ? folder : (x) => EN[x] ?? x)); }
  return text;
};
document.documentElement.lang = LANG;
if (LANG === 'en') {
  document.title = T(document.title);
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
  for (let n; (n = walk.nextNode());) {
    if (n.nodeType === 3) { const t = n.data.trim(); if (EN[t]) n.data = n.data.replace(t, () => EN[t]); continue; }
    for (const a of ['title', 'aria-label', 'placeholder', 'alt']) { const v = n.getAttribute(a); if (v && EN[v]) n.setAttribute(a, EN[v]); }
  }
}
