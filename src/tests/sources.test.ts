// Sources officielles : chaque chiffre réglementaire cité dans une aide renvoie
// vers la table unique `sources.ts`, qui ne pointe que vers des sites officiels.
import { flushSync, mount, unmount } from "svelte";
import { describe, expect, it, vi } from "vitest";

const opened: string[] = [];
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn(async (u: string) => void opened.push(u)) }));

import Help from "../lib/Help.svelte";
import * as HELP from "../lib/help";
import { SOURCES, sourcesOf, type SourceId } from "../lib/sources";

const OFFICIAL = [
  "www.service-public.gouv.fr",
  "entreprendre.service-public.gouv.fr",
  "www.impots.gouv.fr",
  "bofip.impots.gouv.fr",
  "www.urssaf.fr",
  "reglementation.agirc-arrco.fr",
  "www.garantiedesdepots.fr",
  "www.ecb.europa.eu",
  "www.assemblee-nationale.fr",
  // Conditions des fournisseurs d'IA de l'assistant : documentation officielle de l'éditeur.
  "code.claude.com",
  "help.openai.com",
];

/** Chiffres réglementaires sans ambiguïté : une aide qui les cite doit donner sa source. */
const REGULATORY = [
  "22 950 €", "61 200 €", "15 300 €", "225 000 €", "152 500 €", "30 500 €", "700 000 €", "31,25 %",
  "31 865 €", "15 932 €", "7 967 €", "80 724 €", "159 325 €", "4 600 €", "9 200 €", "17,2 %", "18,6 %",
  "31,4 %", "12,8 %", "11,5 %", "1,4587", "4 710 €", "305 €", "21,2 %", "25,6 %", "1,7 %", "35 %",
];

type Entry = { text?: unknown; example?: unknown; where?: unknown; source?: SourceId | SourceId[] };
const entries: [string, Entry][] = [];
for (const [name, value] of Object.entries(HELP)) {
  if (!value || typeof value !== "object") continue;
  for (const [key, e] of Object.entries(value as Record<string, unknown>)) {
    if (e && typeof e === "object" && typeof (e as Entry).text === "string") entries.push([`${name}.${key}`, e as Entry]);
  }
}
// Les écrans (SourceLink) et le moteur Rust (alertes `Insight.source`, dossier) citent aussi la table.
const AUX = {
  ...import.meta.glob("../lib/*.svelte", { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob("../../crates/thunes-core/src/**/*.rs", { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob("../../src-tauri/src/*.rs", { query: "?raw", import: "default", eager: true }),
} as Record<string, string>;
const escape = (r: string) => r.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
/** Le chiffre cité seul, pas au milieu d'un autre (« 4 600 € » n'est pas dans « 44 600 € »). */
const cites = (t: unknown, r: string) => typeof t === "string" && new RegExp(`(?<![\\d,]|\\d )${escape(r)}`).test(t);

describe("sources officielles", () => {
  it("la table ne pointe que vers des sites officiels, en https", () => {
    for (const s of Object.values(SOURCES)) {
      const u = new URL(s.url);
      expect(u.protocol).toBe("https:");
      expect(OFFICIAL).toContain(u.hostname);
    }
  });

  it("toute aide qui cite un chiffre réglementaire porte sa source", () => {
    const missing = entries
      .filter(([, e]) => !e.source)
      .filter(([, e]) => REGULATORY.some((r) => [e.text, e.example, e.where].some((t) => cites(t, r))))
      .map(([k]) => k);
    expect(missing).toEqual([]);
  });

  it("chaque source de la table sert au moins une fois", () => {
    const used = new Set<string>(entries.flatMap(([, e]) => sourcesOf(e.source).map((s) => s.id)));
    Object.values(HELP.KIND_SOURCES).forEach((id) => id && used.add(id));
    const raw = Object.values(AUX).join("\n");
    const unused = (Object.keys(SOURCES) as SourceId[]).filter((id) => !used.has(id) && !raw.includes(`"${id}"`) && !raw.includes(SOURCES[id].url));
    expect(unused).toEqual([]);
  });

  it("sourcesOf déduplique et garde l'ordre", () => {
    expect(sourcesOf(["pea", "livret_a", "pea"]).map((s) => s.id)).toEqual(["pea", "livret_a"]);
    expect(sourcesOf(undefined)).toEqual([]);
  });

  it("la bulle d'aide affiche la source et l'ouvre dans le navigateur", () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    const app = mount(Help, { target, props: { entry: HELP.GLOSSARY.fgdr } });
    (target.querySelector("button.help") as HTMLButtonElement).click();
    flushSync();
    const link = target.querySelector("button.srclink") as HTMLButtonElement;
    expect(target.textContent).toContain("Source officielle, vérifiée le");
    expect(link.textContent).toContain("garantiedesdepots.fr");
    link.click();
    expect(opened).toEqual([SOURCES.fgdr.url]);
    unmount(app);
    target.remove();
  });
});
