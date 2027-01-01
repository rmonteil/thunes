// Official sources: every regulatory figure quoted in a help entry links
// to the single `sources.ts` table, which only points to official websites.
import { flushSync, mount, unmount } from "svelte";
import { describe, expect, it, vi } from "vitest";

const opened: string[] = [];
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn(async (u: string) => void opened.push(u)) }));

import Help from "../lib/Help.svelte";
import * as HELP from "../lib/help";
import { SOURCES, SOURCES_CHECKED_ON, checkedOn, sourcesOf, type SourceId } from "../lib/sources";

const OFFICIAL = [
  "www.service-public.gouv.fr",
  "entreprendre.service-public.gouv.fr",
  "www.impots.gouv.fr",
  "bofip.impots.gouv.fr",
  "www.urssaf.fr",
  "reglementation.agirc-arrco.fr",
  // Assurance retraite (Cnav), the basic scheme's own website.
  "www.lassuranceretraite.fr",
  "www.garantiedesdepots.fr",
  "www.ecb.europa.eu",
  "www.assemblee-nationale.fr",
  "questions.assemblee-nationale.fr",
  // Official statistics (Insee).
  "www.insee.fr",
  // Parliamentary reports on bills not voted yet (finance bill).
  "www.senat.fr",
  // ANTS (France Titres): the 2D-Doc standard.
  "ants.gouv.fr",
  // Terms of the assistant's AI providers: the vendor's official documentation.
  "code.claude.com",
  "help.openai.com",
  "learn.chatgpt.com",
];

/** Unambiguous regulatory figures: a help entry quoting them must give its source. */
const REGULATORY = [
  "22 950 €", "61 200 €", "15 300 €", "225 000 €", "152 500 €", "30 500 €", "700 000 €", "31,25 %",
  "31 865 €", "15 932 €", "7 967 €", "80 724 €", "159 325 €", "4 600 €", "9 200 €", "17,2 %", "18,6 %",
  "31,4 %", "12,8 %", "11,5 %", "1,4587", "4 710 €", "305 €", "21,2 %", "25,6 %", "1,7 %", "35 %",
  "70 000 €", "150 000 €", "300 000 € par", "300 000 € reçus", "à 6 %", "puis 6 %", "taux de 6 %",
];

type Entry = { text?: unknown; more?: unknown; example?: unknown; where?: unknown; source?: SourceId | SourceId[] };
const entries: [string, Entry][] = [];
for (const [name, value] of Object.entries(HELP)) {
  if (!value || typeof value !== "object") continue;
  // A help entry exported on its own (ASSISTANT_MODEL_HELP…).
  if (typeof (value as Entry).text === "string") {
    entries.push([name, value as Entry]);
    continue;
  }
  for (const [key, e] of Object.entries(value as Record<string, unknown>)) {
    if (e && typeof e === "object" && typeof (e as Entry).text === "string") entries.push([`${name}.${key}`, e as Entry]);
  }
}
// The screens (SourceLink) and the Rust engine (`Insight.source` alerts, dossier) also cite the table.
const AUX = {
  ...import.meta.glob("../lib/*.svelte", { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob("../../crates/thunes-core/src/**/*.rs", { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob("../../src-tauri/src/*.rs", { query: "?raw", import: "default", eager: true }),
} as Record<string, string>;
const escape = (r: string) => r.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
/** The figure quoted on its own, not inside another one ("4 600 €" is not in "44 600 €"). */
const cites = (t: unknown, r: string) => typeof t === "string" && new RegExp(`(?<![\\d,]|\\d )${escape(r)}`).test(t);

describe("official sources", () => {
  it("the table only points to official websites, over https", () => {
    for (const s of Object.values(SOURCES)) {
      const u = new URL(s.url);
      expect(u.protocol).toBe("https:");
      expect(OFFICIAL).toContain(u.hostname);
    }
  });

  it("every help entry quoting a regulatory figure carries its source", () => {
    const missing = entries
      .filter(([, e]) => !e.source)
      .filter(([, e]) => REGULATORY.some((r) => [e.text, e.more, e.example, e.where].some((t) => cites(t, r))))
      .map(([k]) => k);
    expect(missing).toEqual([]);
  });

  it("every source in the table is used at least once", () => {
    const used = new Set<string>(entries.flatMap(([, e]) => sourcesOf(e.source).map((s) => s.id)));
    Object.values(HELP.KIND_SOURCES).forEach((id) => id && used.add(id));
    const raw = Object.values(AUX).join("\n");
    const unused = (Object.keys(SOURCES) as SourceId[]).filter((id) => !used.has(id) && !raw.includes(`"${id}"`) && !raw.includes(SOURCES[id].url));
    expect(unused).toEqual([]);
  });

  it("sourcesOf deduplicates and keeps order", () => {
    expect(sourcesOf(["pea", "livret_a", "pea"]).map((s) => s.id)).toEqual(["pea", "livret_a"]);
    expect(sourcesOf(undefined)).toEqual([]);
  });

  it("gives the oldest check date of the sources quoted together", () => {
    expect(checkedOn(sourcesOf("pel"))).toBe("01/01/2027");
    expect(checkedOn(sourcesOf(["pel", "livret_a"]))).toBe(SOURCES_CHECKED_ON);
  });

  it("the help bubble shows the source and opens it in the browser", () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    const app = mount(Help, { target, props: { entry: HELP.GLOSSARY.fgdr } });
    (target.querySelector("button.help") as HTMLButtonElement).click();
    flushSync();
    const link = target.querySelector("button.srclink") as HTMLButtonElement;
    expect(target.textContent).toContain("Sources officielles, vérifiées le 01/01/2027");
    expect(link.textContent).toContain("garantiedesdepots.fr");
    link.click();
    expect(opened).toEqual([SOURCES.fgdr_accounts.url]);
    unmount(app);
    target.remove();
  });
});
