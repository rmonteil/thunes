// Calls to the core: two identical concurrent reads are merged into one
// (performance audit), a write is never merged.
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
  it("shares an identical in-flight read, without sharing the object", async () => {
    calls.length = 0;
    const [a, b] = await Promise.all([invoke<{ gaps: number[] }>("data_gaps"), invoke<{ gaps: number[] }>("data_gaps")]);
    expect(calls).toEqual(["data_gaps"]);
    expect(a).toEqual(b);
    a.gaps.push(3);
    expect(b.gaps).toEqual([1, 2]);
    // Different arguments: two calls.
    await Promise.all([invoke("get_dashboard", { scope: { persons: [1] } }), invoke("get_dashboard", { scope: { persons: [2] } })]);
    expect(calls.filter((c) => c === "get_dashboard")).toHaveLength(2);
    // Once the response has arrived, we ask the core again.
    await invoke("data_gaps");
    expect(calls.filter((c) => c === "data_gaps")).toHaveLength(2);
  });

  it("never merges two writes", async () => {
    calls.length = 0;
    await Promise.all([invoke("set_valuation", { a: 1 }), invoke("set_valuation", { a: 1 })]);
    expect(calls).toEqual(["set_valuation", "set_valuation"]);
  });
});
