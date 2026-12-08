import { describe, expect, it } from "vitest";

// Mac et Windows ne distinguent pas les majuscules dans les noms de fichiers :
// « ./assistant.svelte » y trouverait Assistant.svelte au lieu de
// assistant.svelte.ts. Aucun import ne doit pouvoir hésiter entre deux fichiers.
export function caseClashes(paths: string[]): string[] {
  const seen = new Map<string, string>();
  const clashes: string[] = [];
  for (const path of paths) {
    // Nom tel qu'écrit dans un import : avec ou sans .ts/.js final.
    for (const key of new Set([path, path.replace(/\.(ts|js)$/, "")].map((n) => n.toLowerCase()))) {
      const other = seen.get(key);
      if (other && other !== path) clashes.push(`${other} / ${path}`);
      seen.set(key, path);
    }
  }
  return clashes;
}

describe("noms de fichiers sur Mac et Windows", () => {
  it("repère deux fichiers confondus selon la casse", () => {
    expect(caseClashes(["/src/lib/Assistant.svelte", "/src/lib/assistant.svelte.ts"])).toHaveLength(1);
  });

  it("aucun module ne se confond avec un autre fichier selon la casse", () => {
    const files = Object.keys(import.meta.glob(["/src/**/*.{ts,js,svelte}"]));
    expect(files.length).toBeGreaterThan(50);
    expect(caseClashes(files)).toEqual([]);
  });
});
