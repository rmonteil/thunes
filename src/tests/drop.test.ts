// Glisser-déposer : sous Ubuntu, la fenêtre Tauri ne transmet que les chemins des
// fichiers déposés. On vérifie que la zone sous le pointeur reçoit bien les fichiers
// (lus côté Rust), que les formats refusés sont expliqués, et qu'un dépôt hors zone
// part vers l'import.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

type Handler = (ev: { payload: Record<string, unknown> }) => void;
let handler: Handler | null = null;
const reads: string[] = [];
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: async (h: Handler) => {
      handler = h;
      return () => (handler = null);
    },
  }),
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: { path: string }) => {
    if (cmd !== "read_dropped_file") return null;
    reads.push(args.path);
    return new TextEncoder().encode("contenu").buffer;
  }),
}));

import { drop, dropzone, filterNames, listenWindowDrops, setDropFallback } from "../lib/drop.svelte";

const wait = () => new Promise((r) => setTimeout(r, 0));

describe("glisser-déposer", () => {
  let zoneEl: HTMLElement;
  let otherEl: HTMLElement;
  let got: File[][];
  let action: ReturnType<typeof dropzone>;
  let stop: () => void;

  beforeEach(async () => {
    got = [];
    reads.length = 0;
    drop.message = "";
    zoneEl = document.body.appendChild(document.createElement("div"));
    zoneEl.innerHTML = "<span>Dépose ici</span>";
    otherEl = document.body.appendChild(document.createElement("div"));
    action = dropzone(zoneEl, { accept: [".pdf"], multiple: true, label: "des bulletins", onFiles: (f) => got.push(f) });
    // jsdom ne calcule pas la mise en page : on dit qui est sous le pointeur.
    document.elementFromPoint = (x: number) => (x < 100 ? (zoneEl.firstChild as Element) : otherEl);
    zoneEl.getClientRects = () => [{}] as unknown as DOMRectList;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    stop = await listenWindowDrops();
  });
  afterEach(() => {
    stop();
    action.destroy();
    setDropFallback(null);
    zoneEl.remove();
    otherEl.remove();
  });

  it("met la zone en surbrillance pendant le survol, puis lui remet les fichiers", async () => {
    handler!({ payload: { type: "enter", paths: ["/home/r/bulletin.pdf"], position: { x: 10, y: 10 } } });
    expect(drop.dragging).toBe(true);
    expect(zoneEl.classList.contains("drop-over")).toBe(true);
    expect(drop.target).toBe("des bulletins");
    expect(document.documentElement.classList.contains("files-dragging")).toBe(true);

    handler!({ payload: { type: "drop", paths: ["/home/r/bulletin.pdf", "/home/r/janvier.PDF"], position: { x: 10, y: 10 } } });
    await wait();
    expect(drop.dragging).toBe(false);
    expect(zoneEl.classList.contains("drop-over")).toBe(false);
    expect(reads).toEqual(["/home/r/bulletin.pdf", "/home/r/janvier.PDF"]);
    expect(got[0].map((f) => f.name)).toEqual(["bulletin.pdf", "janvier.PDF"]);
    expect(await got[0][0].text()).toBe("contenu");
  });

  it("refuse un format inattendu en le disant, sans rien lire", async () => {
    handler!({ payload: { type: "drop", paths: ["/home/r/photo.jpg"], position: { x: 10, y: 10 } } });
    await wait();
    expect(got).toEqual([]);
    expect(reads).toEqual([]);
    expect(drop.message).toContain("photo.jpg");
  });

  it("hors zone, envoie à l'import ce que la seule zone visible n'accepte pas", async () => {
    const toImport: File[][] = [];
    setDropFallback((f) => toImport.push(f));
    handler!({ payload: { type: "drop", paths: ["/home/r/releve.csv"], position: { x: 500, y: 10 } } });
    await wait();
    expect(got).toEqual([]);
    expect(toImport[0].map((f) => f.name)).toEqual(["releve.csv"]);
  });

  it("hors zone, la seule zone visible prend les fichiers qu'elle accepte", async () => {
    setDropFallback(() => {
      throw new Error("ne devrait pas partir à l'import");
    });
    handler!({ payload: { type: "drop", paths: ["/home/r/bulletin.pdf"], position: { x: 500, y: 10 } } });
    await wait();
    expect(got[0].map((f) => f.name)).toEqual(["bulletin.pdf"]);
  });

  it("le survol qui sort de la fenêtre efface la surbrillance", () => {
    handler!({ payload: { type: "over", position: { x: 10, y: 10 } } });
    expect(zoneEl.classList.contains("drop-over")).toBe(true);
    handler!({ payload: { type: "leave" } });
    expect(drop.dragging).toBe(false);
    expect(zoneEl.classList.contains("drop-over")).toBe(false);
  });
});

describe("filtre des formats", () => {
  it("ne garde qu'un fichier quand la zone n'en prend qu'un", () => {
    expect(filterNames({ accept: [".thunes"], onFiles: () => {} }, ["a.thunes", "b.thunes"])).toEqual(["a.thunes"]);
  });
  it("accepte tout sans liste d'extensions", () => {
    expect(filterNames({ multiple: true, onFiles: () => {} }, ["a.x", "b"])).toEqual(["a.x", "b"]);
  });
});

describe("lecture des octets", async () => {
  const { toBytes } = await import("../lib/drop.svelte");
  it("accepte ArrayBuffer, Uint8Array et tableau de nombres", () => {
    expect([...toBytes(new Uint8Array([37, 80]).buffer)]).toEqual([37, 80]);
    expect([...toBytes(new Uint8Array([1, 37, 80]).subarray(1))]).toEqual([37, 80]);
    expect([...toBytes([37, 80, 68, 70])]).toEqual([37, 80, 68, 70]);
  });
});
