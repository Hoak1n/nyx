// Пункт «Что нового» из списка выпуска: «🖥 Заголовок. Пояснение ⇒ 🖥 Title. Explanation» → значок, заголовок, пояснение.
// То же в окне на ПК (../../ui/index.html, newsItem); вид строк проверяет ../../tools/release.py.
export function newsItem(line, lang) {
  const [ru, en] = String(line).split(' ⇒ ');
  const s = ((lang === 'en' && en) || ru).trim();
  const gap = s.indexOf(' '), has = gap > 0 && !/[\p{L}\p{N}]/u.test(s.slice(0, gap));     // первое «слово» без букв и цифр — значок; FE0F — чтобы 🖥 был цветным
  const body = has ? s.slice(gap + 1).trim() : s, dot = body.indexOf('. ');
  return { icon: has ? s.slice(0, gap).replace(/\uFE0F?$/, '\uFE0F') : '✨', title: dot < 0 ? body : body.slice(0, dot), text: dot < 0 ? '' : body.slice(dot + 2).trim() };
}
