// Vérifie que chaque phrase passée à t(…) ou tn(…) a une traduction dans web/src/i18n/en.ts.
// Usage : node tools/check-i18n.cjs
const fs = require('fs');
const path = require('path');

const unquote = (s) => s.slice(1, -1).replace(/\\(['"\\])/g, '$1');
const STR = `'(?:[^'\\\\\\n]|\\\\.)*'|"(?:[^"\\\\\\n]|\\\\.)*"`;

const dict = new Set();
for (const m of fs.readFileSync('web/src/i18n/en.ts', 'utf8').matchAll(new RegExp(`^\\s*(${STR})\\s*:`, 'gm'))) dict.add(unquote(m[1]));

const files = [];
(function walk(dir) {
  for (const f of fs.readdirSync(dir)) {
    const p = path.join(dir, f);
    if (fs.statSync(p).isDirectory()) { if (f !== 'i18n') walk(p); } else if (/\.tsx?$/.test(f)) files.push(p);
  }
})('web/src');

const missing = new Map();
const note = (key, file) => { if (!dict.has(key)) missing.set(key, file); };
for (const file of files) {
  const src = fs.readFileSync(file, 'utf8');
  for (const m of src.matchAll(new RegExp(`\\bt\\((${STR})`, 'g'))) note(unquote(m[1]), file);
  for (const m of src.matchAll(new RegExp(`\\btn\\([^,]+,\\s*(${STR}),\\s*(${STR})`, 'g'))) { note(unquote(m[1]), file); note(unquote(m[2]), file); }
}

if (missing.size) {
  console.error(`${missing.size} phrase(s) sans traduction anglaise :`);
  for (const [k, f] of missing) console.error(`  ${f.split(path.sep).join('/')} : ${k}`);
  process.exit(1);
}
console.log(`i18n : ${dict.size} traductions, aucune phrase manquante.`);
