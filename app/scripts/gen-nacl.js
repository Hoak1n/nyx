// Кладёт tweetnacl внутрь страницы экрана: страница открывается в WebView из самого приложения
// (не с ПК), поэтому никто в сети не может подменить её код. Запуск: node scripts/gen-nacl.js
const fs = require('fs');
const path = require('path');
const src = fs.readFileSync(path.join(__dirname, '..', 'node_modules', 'tweetnacl', 'nacl-fast.min.js'), 'utf8');
const out = '// Сгенерировано scripts/gen-nacl.js из tweetnacl 1.0.3 — не править руками.\n'
  + `export default ${JSON.stringify(src)};\n`;
fs.writeFileSync(path.join(__dirname, '..', 'src', 'naclSource.js'), out);
console.log('ok', src.length);
