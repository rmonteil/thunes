// Weekly check of docs/rules.json against the official websites.
//
// Reads the current Livret A, LEP and PEL rates on service-public.gouv.fr, the
// PASS on urssaf.fr, and whether impots.gouv.fr has published the brochure of
// the next income-tax year. Prints one line per difference and exits with 1
// when something must be updated (the workflow then opens an issue). A page
// that cannot be read is reported but is not a difference.
//
// Usage: node scripts/official-rates/check.mjs [docs/rules.json]
import { readFileSync } from "node:fs";

const file = process.argv[2] ?? "docs/rules.json";
const feed = JSON.parse(readFileSync(file, "utf8"));
const UA = { "user-agent": "Mozilla/5.0 (compatible; thunes-official-rates-check)" };

async function text(url) {
  const r = await fetch(url, { headers: UA, redirect: "follow" });
  if (!r.ok) throw new Error(`${url} : HTTP ${r.status}`);
  return (await r.text())
    .replace(/<[^>]+>/g, " ")
    .replace(/&nbsp;|&#160;| /g, " ")
    .replace(/&#039;|&rsquo;/g, "'")
    .replace(/\s+/g, " ");
}

const pct = (s) => Number(s.replace(",", ".")) / 100;
const latest = (list) => [...(list ?? [])].sort((a, b) => a.from.localeCompare(b.from)).at(-1);

const diffs = [];
const unreadable = [];

async function rate(name, url, re, list) {
  try {
    const m = (await text(url)).match(re);
    if (!m) return unreadable.push(`${name} : taux introuvable sur ${url}`);
    const official = pct(m[1]);
    const known = latest(list)?.rate;
    if (known === undefined || Math.abs(known - official) > 1e-9)
      diffs.push(`${name} : ${m[1]} % sur ${url}, ${known === undefined ? "absent" : `${(known * 100).toFixed(2)} %`} dans ${file}`);
  } catch (e) {
    unreadable.push(`${name} : ${e.message}`);
  }
}

await rate(
  "Livret A",
  "https://www.service-public.gouv.fr/particuliers/vosdroits/F2365",
  /taux d'intérêt annuel du livret A est de (\d+,\d+) ?%/i,
  feed.livret_a,
);
await rate(
  "LEP",
  "https://www.service-public.gouv.fr/particuliers/vosdroits/F2367",
  /taux d'intérêt du LEP est de (\d+,\d+) ?%/i,
  feed.lep,
);
await rate(
  "PEL",
  "https://www.service-public.gouv.fr/particuliers/vosdroits/F16140",
  /(\d+(?:,\d+)?) ?% pour les PEL ouverts à partir du/i,
  feed.pel,
);

// PASS of next year: once announced, it must be in the feed.
try {
  const year = new Date().getFullYear() + (new Date().getMonth() >= 9 ? 1 : 0);
  const t = await text("https://www.urssaf.fr/accueil/outils-documentation/taux-baremes/plafonds-securite-sociale.html");
  const m = t.match(new RegExp(`${year}[^€]{0,200}?(\\d{2} \\d{3}) ?€`));
  const known = (feed.pass ?? []).find((p) => p.year === year);
  if (m) {
    const cents = Number(m[1].replace(" ", "")) * 100;
    if (!known || known.cents !== cents) diffs.push(`PASS ${year} : ${m[1]} € sur urssaf.fr, ${known ? known.cents / 100 + " €" : "absent"} dans ${file}`);
  } else if (!known) unreadable.push(`PASS ${year} : pas trouvé sur urssaf.fr`);
} catch (e) {
  unreadable.push(`PASS : ${e.message}`);
}

// Inflation of last year (Insee, annual average of the consumer price index):
// published mid-January. Series 011814639: annual index, base 2025, all
// households, France, all items. The base-2015 series (001764363) stopped in
// December 2025 and will never show 2026.
try {
  const year = new Date().getFullYear() - 1;
  const r = await fetch("https://api.insee.fr/series/BDM/V1/data/SERIES_BDM/011814639?lastNObservations=3", { headers: UA });
  if (!r.ok) throw new Error(`HTTP ${r.status}`);
  const xml = await r.text();
  const index = (y) => Number(xml.match(new RegExp(`TIME_PERIOD="${y}"[^>]*OBS_VALUE="([\\d.]+)"`))?.[1]);
  const official = Math.round((index(year) / index(year - 1) - 1) * 1000) / 1000;
  const known = (feed.inflation ?? []).find((i) => i.year === year)?.rate;
  if (!Number.isFinite(official)) unreadable.push(`Inflation ${year} : pas encore publiée par l'Insee`);
  else if (known === undefined || Math.abs(known - official) > 1e-9)
    diffs.push(`Inflation ${year} : ${(official * 100).toFixed(1)} % (Insee, série 011814639), ${known === undefined ? "absente" : `${(known * 100).toFixed(1)} %`} dans ${file}`);
} catch (e) {
  unreadable.push(`Inflation : ${e.message}`);
}

// Mortgage rates: no official page a script can read, only a reminder.
{
  const [y, m] = (feed.mortgage_rates?.as_of ?? "2000-01").split("-").map(Number);
  const now = new Date();
  const age = (now.getFullYear() - y) * 12 + now.getMonth() + 1 - m;
  if (age > 4) diffs.push(`Taux de crédit immobilier : relevés il y a ${age} mois, à relire (Observatoire Crédit Logement/CSA, Banque de France) dans ${file}`);
}

// Brochure of the next income-tax year published: the scale is final.
try {
  const years = (feed.income_tax ?? []).map((t) => t.income_year);
  const nextBrochure = Math.max(...years) + 1; // brochure N describes income N-1
  const r = await fetch(`https://www.impots.gouv.fr/www2/fichiers/documentation/brochure/ir_${nextBrochure}/accueil.htm`, { headers: UA });
  const last = (feed.income_tax ?? []).find((t) => t.income_year === nextBrochure - 1);
  // While the site is closed (maintenance, load shedding), every address answers
  // 200 with the same notice: that is not a publication. The real page names
  // the brochure and its year.
  const page = await r.text();
  const title = page.match(/<title[^>]*>([^<]*)<\/title>/i)?.[1] ?? "";
  const closed = /maintenance|temporairement ferm|indisponible/i.test(title) || /site (?:impots\.gouv )?est temporairement ferm|site en maintenance/i.test(page);
  const named = /brochure/i.test(page) && page.includes(String(nextBrochure));
  const published = r.ok && !closed && named && r.url.includes(`ir_${nextBrochure}`);
  if (closed) unreadable.push("Brochure IR : impots.gouv.fr est fermé (page de maintenance), à relire plus tard");
  if (published && last?.status !== "official")
    diffs.push(`Brochure IR ${nextBrochure} publiée sur impots.gouv.fr : le barème des revenus ${nextBrochure - 1} est définitif, à reporter dans ${file} et dans crates/thunes-core/src/rules/mod.rs`);
} catch (e) {
  unreadable.push(`Brochure IR : ${e.message}`);
}

for (const u of unreadable) console.log(`⚠ ${u}`);
for (const d of diffs) console.log(`✗ ${d}`);
if (!diffs.length) console.log("✓ docs/rules.json est à jour");
process.exit(diffs.length ? 1 : 0);
