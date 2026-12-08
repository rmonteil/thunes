// Drag and drop: on Ubuntu, the Tauri window only passes the paths of the
// dropped files. We check that the zone under the pointer does receive the files
// (read on the Rust side), that rejected formats are explained, and that a drop outside
// any zone goes to the import.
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

describe("drag and drop", () => {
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
    // jsdom does not compute layout: we tell it what is under the pointer.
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

  it("highlights the zone while hovering, then hands it the files", async () => {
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

  it("rejects an unexpected format and says so, without reading anything", async () => {
    handler!({ payload: { type: "drop", paths: ["/home/r/photo.jpg"], position: { x: 10, y: 10 } } });
    await wait();
    expect(got).toEqual([]);
    expect(reads).toEqual([]);
    expect(drop.message).toContain("photo.jpg");
  });

  it("outside a zone, sends to the import what the only visible zone does not accept", async () => {
    const toImport: File[][] = [];
    setDropFallback((f) => toImport.push(f));
    handler!({ payload: { type: "drop", paths: ["/home/r/releve.csv"], position: { x: 500, y: 10 } } });
    await wait();
    expect(got).toEqual([]);
    expect(toImport[0].map((f) => f.name)).toEqual(["releve.csv"]);
  });

  it("outside a zone, the only visible zone takes the files it accepts", async () => {
    setDropFallback(() => {
      throw new Error("should not go to the import");
    });
    handler!({ payload: { type: "drop", paths: ["/home/r/bulletin.pdf"], position: { x: 500, y: 10 } } });
    await wait();
    expect(got[0].map((f) => f.name)).toEqual(["bulletin.pdf"]);
  });

  it("hovering out of the window clears the highlight", () => {
    handler!({ payload: { type: "over", position: { x: 10, y: 10 } } });
    expect(zoneEl.classList.contains("drop-over")).toBe(true);
    handler!({ payload: { type: "leave" } });
    expect(drop.dragging).toBe(false);
    expect(zoneEl.classList.contains("drop-over")).toBe(false);
  });
});

describe("format filter", () => {
  it("keeps only one file when the zone takes only one", () => {
    expect(filterNames({ accept: [".thunes"], onFiles: () => {} }, ["a.thunes", "b.thunes"])).toEqual(["a.thunes"]);
  });
  it("accepts everything without an extension list", () => {
    expect(filterNames({ multiple: true, onFiles: () => {} }, ["a.x", "b"])).toEqual(["a.x", "b"]);
  });
});

describe("reading bytes", async () => {
  const { toBytes } = await import("../lib/drop.svelte");
  it("accepts ArrayBuffer, Uint8Array and number array", () => {
    expect([...toBytes(new Uint8Array([37, 80]).buffer)]).toEqual([37, 80]);
    expect([...toBytes(new Uint8Array([1, 37, 80]).subarray(1))]).toEqual([37, 80]);
    expect([...toBytes([37, 80, 68, 70])]).toEqual([37, 80, 68, 70]);
  });
});
