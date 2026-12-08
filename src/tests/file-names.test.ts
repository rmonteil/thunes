import { readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

// Mac et Windows ne distinguent pas les majuscules dans les noms de fichiers :
// « ./assistant.svelte » y trouverait Assistant.svelte au lieu de
// assistant.svelte.ts. Aucun import ne doit pouvoir hésiter entre deux fichiers.
describe("noms de fichiers sur Mac et Windows", () => {
  it("aucun module ne se confond avec un autre fichier selon la casse", () => {
    const clashes: string[] = [];
    const walk = (dir: string) => {
      const names = readdirSync(dir, { withFileTypes: true });
      const seen = new Map<string, string>();
      for (const e of names) {
        if (e.isDirectory()) {
          walk(join(dir, e.name));
          continue;
        }
        // Nom tel qu'écrit dans un import : sans .ts/.js final.
        for (const key of new Set([e.name, e.name.replace(/\.(ts|js)$/, "")].map((n) => n.toLowerCase()))) {
          const other = seen.get(key);
          if (other && other !== e.name) clashes.push(`${join(dir, other)} / ${e.name}`);
          seen.set(key, e.name);
        }
      }
    };
    walk("src");
    expect(clashes).toEqual([]);
  });
});
