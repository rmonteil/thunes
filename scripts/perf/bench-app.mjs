// Banc de mesure de l'app réelle (WebKitGTK + cœur Rust) via tauri-driver.
// node bench.mjs <binaire> <sortie.json> [tours]
import fs from "node:fs";
const [app, out, roundsArg] = process.argv.slice(2);
const ROUNDS = Number(roundsArg || 3);
const WD = "http://127.0.0.1:4444";
async function wd(method, path, body) {
  const r = await fetch(WD + path, { method, headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined });
  const j = await r.json();
  if (j.value && j.value.error) throw new Error(path + " " + j.value.error + " " + j.value.message);
  return j.value;
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let sid;
const exec = (script, args = []) => wd("POST", `/session/${sid}/execute/sync`, { script, args });
const execAsync = (script, args = []) => script === MEASURE
  ? wd("POST", `/session/${sid}/execute/async`, { script: MEASURE.replace("/*ACTION*/", args[0]), args })
  : wd("POST", `/session/${sid}/execute/async`, { script, args });
async function waitFor(js, timeout = 60000) {
  const t = Date.now();
  while (Date.now() - t < timeout) { if (await exec(js)) return Date.now() - t; await sleep(20); }
  throw new Error("timeout " + js);
}
// Lance une action dans la page puis attend le calme : plus d'appel en cours depuis 300 ms.
const MEASURE = `
const [action, arg] = arguments; const done = arguments[arguments.length - 1];
const p = window.__thunesPerf; const first = p.calls.length; const t0 = performance.now();
let quiet = null, lastFrame = t0, maxGap = 0, frames = 0;
try { /*ACTION*/ } catch (e) { return done({ error: String(e) }); }
function tick() {
  const now = performance.now(); maxGap = Math.max(maxGap, now - lastFrame); lastFrame = now; frames++;
  if (p.pending === 0) { if (quiet === null) quiet = now; if (now - quiet > 300) {
    const calls = p.calls.slice(first).map(c => ({ cmd: c.cmd, ms: Math.round(c.ms * 10) / 10, at: Math.round(c.start - t0) }));
    const lastEnd = calls.reduce((m, c) => Math.max(m, c.at + c.ms), 0);
    return done({ ready: Math.round(Math.max(lastEnd, 0) + 0), settled: Math.round(quiet - t0), maxGap: Math.round(maxGap), calls });
  } } else quiet = null;
  if (now - t0 > 60000) return done({ error: "timeout" });
  requestAnimationFrame(tick);
}
requestAnimationFrame(tick);`;
const clickSection = `
const [label, sub] = arg; const items = [...document.querySelectorAll("nav button.item")];
const it = items.find(b => b.textContent.trim().startsWith(label)); if (!it) throw new Error("section " + label);
if (!sub) it.click(); else {
let s = [...document.querySelectorAll("nav button.sub")].find(b => b.querySelector(".lbl")?.textContent.trim() === sub);
if (!s) { it.click(); }
setTimeout(() => { s = [...document.querySelectorAll("nav button.sub")].find(b => b.querySelector(".lbl")?.textContent.trim() === sub); if (!s) throw new Error("sub " + sub); s.click(); }, 0); }`;
const PAGES = [
  ["Patrimoine", "Vue d'ensemble"], ["Patrimoine", "Mes comptes"], ["Patrimoine", "Immobilier et crédits"], ["Patrimoine", "Mes cryptos"],
  ["Budget", "Vue d'ensemble"], ["Budget", "Bilan du mois"], ["Budget", "Opérations"], ["Budget", "Opérations permanentes"], ["Budget", "Compte commun"],
  ["Revenus et impôt", "Mon impôt"], ["Revenus et impôt", "Salaire"], ["Revenus et impôt", "Factures"], ["Revenus et impôt", "Revenus du patrimoine"],
  ["Objectifs", "Mon plan d'épargne"], ["Objectifs", "Projections"], ["Objectifs", "Ma retraite"],
  ["Famille", "Mon foyer"], ["Famille", "Transmission"], ["Famille", "Dossier pour mes proches"],
  ["Réglages", "Sources et connexions"], ["Réglages", "Règles de classement"], ["Réglages", "Préférences"],
  ["Accueil", null],
];
const results = { startup: [], unlock: [], pages: {}, refresh: [], account: [] };
async function main() {
  for (let round = 0; round < ROUNDS; round++) {
    const t0 = Date.now();
    const s = await wd("POST", "/session", { capabilities: { alwaysMatch: { browserName: "wry", "tauri:options": { application: app } } } });
    sid = s.sessionId;
    await wd("POST", `/session/${sid}/timeouts`, { script: 120000 });
    const coldStart = Date.now() - t0;
    await exec(`localStorage.setItem("thunes.perf","1"); localStorage.setItem("thunes.menu.all","1");`);
    // Premier lancement de la session : on recharge pour activer la mesure, puis on chronomètre un rechargement à froid.
    await exec(`window.__old = 1; location.reload()`);
    await waitFor(`return !window.__old && !!window.__thunesPerf && !!document.querySelector("#vault-pw")`);
    await sleep(500);
    const tr = Date.now(); await exec(`window.__old = 1; location.reload()`);
    await waitFor(`return !window.__old && !!window.__thunesPerf && !!document.querySelector("#vault-pw")`);
    results.startup.push({ coldStart, unlockScreenMs: Date.now() - tr });
    const unlock = await execAsync(MEASURE, [`
      const i = document.querySelector("#vault-pw"); const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
      set.call(i, "demo1234"); i.dispatchEvent(new Event("input", { bubbles: true }));
      document.querySelector("button.submit").click();`, null]);
    results.unlock.push(unlock);
    fs.writeFileSync(out, JSON.stringify(results, null, 1));
    console.log(`tour ${round}: lancement à froid ${coldStart} ms, rechargement ${results.startup.at(-1).unlockScreenMs} ms, déverrouillage prêt ${unlock.settled} ms (${unlock.calls?.length} appels)`);
    await sleep(500);
    for (const [sec, sub] of PAGES) {
      const key = sub ? `${sec} › ${sub}` : sec;
      const r = await execAsync(MEASURE, [clickSection, [sec, sub]]);
      (results.pages[key] ??= []).push(r);
      fs.writeFileSync(out, JSON.stringify(results, null, 1));
      console.log(`  ${key}: ${r.settled} ms, ${r.calls?.length} appels, gel max ${r.maxGap} ms ${r.error ?? ""}`);
      await sleep(150);
    }
    // Rafraîchissement global (comme après une synchro) sur l'accueil puis sur les opérations.
    for (const [sec, sub] of [["Accueil", null], ["Budget", "Opérations"]]) {
      await execAsync(MEASURE, [clickSection, [sec, sub]]);
      const r = await execAsync(MEASURE, [`window.__TAURI_INTERNALS__.invoke("plugin:event|emit", { event: "background-synced", payload: { ok: 1, failed: [] } });`, null]);
      results.refresh.push({ page: sub ?? sec, ...r });
      console.log(`  rafraîchissement sur ${sub ?? sec}: ${r.settled} ms, ${r.calls?.length} appels`);
    }
    // Ouvrir la fiche du compte courant.
    await execAsync(MEASURE, [clickSection, ["Patrimoine", "Mes comptes"]]);
    const fiche = await execAsync(MEASURE, [`const b=[...document.querySelectorAll("button, a, tr")].find(e=>e.textContent.trim().startsWith("Compte courant")); if(!b) throw new Error("compte"); b.click();`, null]);
    results.account.push(fiche);
    console.log(`  fiche compte courant: ${fiche.settled} ms, ${fiche.calls?.length} appels ${fiche.error ?? ""}`);
    await wd("DELETE", `/session/${sid}`);
    await sleep(1000);
  }
  fs.writeFileSync(out, JSON.stringify(results, null, 1));
}
main().catch(async (e) => { console.error(e); try { await wd("DELETE", `/session/${sid}`); } catch {} process.exit(1); });
