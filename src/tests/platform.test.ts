import { describe, expect, it } from "vitest";
import { detectOs } from "../lib/platform";

describe("computer operating system", () => {
  it("recognizes Linux, macOS and Windows", () => {
    expect(detectOs("Mozilla/5.0 (X11; Ubuntu; Linux x86_64) AppleWebKit/605.1.15")).toBe("linux");
    expect(detectOs("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15")).toBe("macos");
    expect(detectOs("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Edg/131.0")).toBe("windows");
  });

  it("recognizes Android before Linux", () => {
    expect(detectOs("Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 Chrome/131.0 Mobile Safari/537.36")).toBe("android");
  });
});

const svelteFiles = import.meta.glob("../lib/**/*.svelte", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

describe("texts on a phone", () => {
  it("never says the data stays on « cet ordinateur » without checking the device", () => {
    // On Android the same screens run on a phone: use thisDevice / yourDevice
    // (platform.ts) or a `mobile ?` choice.
    const bad = Object.entries(svelteFiles).flatMap(([f, src]) =>
      src.split("\n").filter((l) => /(cet|ton) ordinateur/.test(l) && !/mobile \?|\/\*\*|<li>Choisis un dossier/.test(l)).map((l) => `${f}: ${l.trim().slice(0, 80)}`),
    );
    expect(bad).toEqual([]);
  });
});
