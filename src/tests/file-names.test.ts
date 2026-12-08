import { describe, expect, it } from "vitest";

// Mac and Windows file names are case-insensitive:
// "./assistant.svelte" would resolve to Assistant.svelte there instead of
// assistant.svelte.ts. No import should be able to hesitate between two files.
export function caseClashes(paths: string[]): string[] {
  const seen = new Map<string, string>();
  const clashes: string[] = [];
  for (const path of paths) {
    // Name as written in an import: with or without a trailing .ts/.js.
    for (const key of new Set([path, path.replace(/\.(ts|js)$/, "")].map((n) => n.toLowerCase()))) {
      const other = seen.get(key);
      if (other && other !== path) clashes.push(`${other} / ${path}`);
      seen.set(key, path);
    }
  }
  return clashes;
}

describe("file names on Mac and Windows", () => {
  it("detects two files that clash by case", () => {
    expect(caseClashes(["/src/lib/Assistant.svelte", "/src/lib/assistant.svelte.ts"])).toHaveLength(1);
  });

  it("no module clashes with another file by case", () => {
    const files = Object.keys(import.meta.glob(["/src/**/*.{ts,js,svelte}"]));
    expect(files.length).toBeGreaterThan(50);
    expect(caseClashes(files)).toEqual([]);
  });
});
