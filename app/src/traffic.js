// Большие файлы через мобильный интернет — только с согласия. Дома по Wi-Fi вопросов нет.
import { T } from './lang';
import { thrifty } from './remote';
import { fmtSize } from './transfer';

export const BIG = 20 * 1024 ** 2;
let batch = null;       // выбрали сразу несколько файлов — вопрос один, про все вместе

/** true — можно качать; ask — из useDialog(). */
export function mayDownload(ask, size) {
  if (!thrifty()) return Promise.resolve(true);
  if (!batch) {
    const mine = { sum: 0 };
    batch = mine;
    mine.answer = new Promise((r) => setTimeout(r, 100)).then(async () => {
      batch = null;
      if (mine.sum <= BIG) return true;
      return (await ask({
        title: T('Скачать через мобильный интернет?'), text: T('Уйдёт примерно {0} трафика. Дома по Wi-Fi это бесплатно и намного быстрее.', fmtSize(mine.sum)),
        buttons: [{ key: 'no', text: T('Не надо') }, { key: 'ok', text: T('Скачать'), primary: true }],
      })) === 'ok';
    });
  }
  batch.sum += size || 0;
  return batch.answer;
}

/** Начали по Wi-Fi, а он пропал: большой файл сам на мобильный интернет не переходит. */
export function trafficGuard(size, paid) {
  return () => {
    if (!paid && size > BIG && thrifty()) throw new Error(T('Wi-Fi пропал, а файл большой. Чтобы передать его через мобильный интернет, начни ещё раз'));
  };
}
