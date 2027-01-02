// Что можно поставить на главный экран. Порядок и выбор хранит prefs.js, рисуют tiles.js и HomeScreen.js.
import { T } from './lang';

export const TILES = {
  screen: { icon: 'monitor', name: T('Экран ПК') },
  buttons: { icon: 'power', name: T('Быстрые кнопки') },
  temps: { icon: 'pulse', name: T('Температура и нагрузка') },
  cat: { icon: 'cat', name: T('Котик'), about: T('Показывает, как дела у ПК') },
  music: { icon: 'music', name: T('Музыка'), about: T('Что играет, пауза и громкость') },
  game: { icon: 'game', name: T('Сейчас в игре'), about: T('Обложка и сколько наиграно') },
  favs: { icon: 'star', name: T('Любимые игры и программы'), about: T('Запуск одним нажатием') },
  chart: { icon: 'pulse', name: T('График температуры'), about: T('За последний час') },
  storage: { icon: 'drive', name: T('Память и диски'), about: T('Сколько занято и свободно') },
  files: { icon: 'file', name: T('Последние файлы с ПК'), about: T('Рабочий стол, Загрузки, Документы и другие папки') },
  pcs: { icon: 'laptop', name: T('Мои ПК'), about: T('Все подключённые ПК и их температура') },
};

export const BUTTONS = {
  lock: { icon: 'lock', name: T('Блок'), need: 'power' },
  sleep: { icon: 'moon', name: T('Сон'), need: 'power' },
  dark: { icon: 'screenOff', name: T('Погасить экран'), short: T('Экран'), need: 'power' },
  quiet: { icon: 'quiet', name: T('Отдых (эксперимент)'), short: T('Отдых'), need: 'power' },
  calm: { icon: 'fan', name: T('Тихо: меньше шума и скорости'), short: T('Тихо'), need: 'power' },
  shot: { icon: 'camera', name: T('Скриншот'), need: 'screen' },
  off: { icon: 'power', name: T('Выключить'), need: 'power' },
  play: { icon: 'play', name: T('Музыка: играть или пауза'), short: T('Музыка'), need: 'media' },
  mute: { icon: 'mute', name: T('Без звука'), need: 'media' },
  files: { icon: 'folder', name: T('Файлы'), need: 'files' },
  steam: { icon: 'game', name: 'Steam', need: 'apps' },
};
