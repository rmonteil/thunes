// Appels au cœur : deux lectures identiques en même temps n'en font qu'une
// (audit de performances), une écriture n'est jamais fusionnée.
import { describe, expect, it, vi } from "vitest";

const calls: string[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string) => {
    calls.push(cmd);
    await new Promise((r) => setTimeout(r, 5));
    return { gaps: [1, 2] };
  }),
}));

import { invoke } from "../lib/ipc";

describe("ipc", () => {
  it("partage une lecture identique en cours, sans partager l'objet", async () => {
    calls.length = 0;
    const [a, b] = await Promise.all([invoke<{ gaps: number[] }>("data_gaps"), invoke<{ gaps: number[] }>("data_gaps")]);
    expect(calls).toEqual(["data_gaps"]);
    expect(a).toEqual(b);
    a.gaps.push(3);
    expect(b.gaps).toEqual([1, 2]);
    // Arguments différents : deux appels.
    await Promise.all([invoke("get_dashboard", { scope: { persons: [1] } }), invoke("get_dashboard", { scope: { persons: [2] } })]);
    expect(calls.filter((c) => c === "get_dashboard")).toHaveLength(2);
    // Une fois la réponse arrivée, on redemande au cœur.
    await invoke("data_gaps");
    expect(calls.filter((c) => c === "data_gaps")).toHaveLength(2);
  });

  it("ne fusionne jamais deux écritures", async () => {
    calls.length = 0;
    await Promise.all([invoke("set_valuation", { a: 1 }), invoke("set_valuation", { a: 1 })]);
    expect(calls).toEqual(["set_valuation", "set_valuation"]);
  });
});
