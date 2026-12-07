// Octets de JS chargés au démarrage : entrée + page, importations statiques seulement.
import fs from "node:fs"; import path from "node:path";
const dir = process.argv[2]; const imm = path.join(dir, "_app/immutable");
const html = fs.readFileSync(path.join(dir, "index.html"), "utf8");
const roots = [...html.matchAll(/(?:href|import\()"?\.?\/?(_app\/immutable\/[^"')]+\.js)/g)].map(m => path.join(dir, m[1]));
const seen = new Set(); const stack = [...roots];
while (stack.length) { const f = stack.pop(); if (seen.has(f) || !fs.existsSync(f)) continue; seen.add(f);
  const src = fs.readFileSync(f, "utf8");
  for (const m of src.matchAll(/(?:from\s*|import\s*)["']([^"']+\.js)["']/g)) stack.push(path.resolve(path.dirname(f), m[1]));
}
// nodes chargés par le routeur (layout + page)
for (const n of fs.readdirSync(path.join(imm, "nodes"))) { const f = path.join(imm, "nodes", n); if (!seen.has(f)) { stack.push(f); } }
while (stack.length) { const f = stack.pop(); if (seen.has(f) || !fs.existsSync(f)) continue; seen.add(f);
  const src = fs.readFileSync(f, "utf8");
  for (const m of src.matchAll(/(?:from\s*|import\s*)["']([^"']+\.js)["']/g)) stack.push(path.resolve(path.dirname(f), m[1]));
}
let total = 0; for (const f of seen) total += fs.statSync(f).size;
const all = fs.readdirSync(path.join(imm, "chunks")).reduce((a, n) => a + fs.statSync(path.join(imm, "chunks", n)).size, 0);
console.log(`démarrage : ${(total/1024).toFixed(0)} Kio de JS en ${seen.size} fichiers ; tout le JS : ${((all)/1024).toFixed(0)} Kio (chunks)`);
