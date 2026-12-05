// Composants uniques d'onglets et de choix (audit UX v6, P2-5) : rôles et flèches.
import { describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Seg from "../lib/Seg.svelte";
import Tabs from "../lib/Tabs.svelte";

describe("Seg et Tabs", () => {
  it("Seg : groupe radio, flèches qui changent la valeur, un seul arrêt de tabulation", () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    let picked = "";
    const c = mount(Seg, {
      target,
      props: { label: "Période", value: "1A", options: [{ value: "1M", label: "1M" }, { value: "1A", label: "1A" }, { value: "Tout", label: "Tout" }], onchange: (v: string | number) => (picked = String(v)) },
    });
    flushSync();
    const group = target.querySelector('[role="radiogroup"]')!;
    expect(group.getAttribute("aria-label")).toBe("Période");
    const radios = [...target.querySelectorAll<HTMLButtonElement>('[role="radio"]')];
    expect(radios.map((r) => r.tabIndex)).toEqual([-1, 0, -1]);
    expect(radios[1].getAttribute("aria-checked")).toBe("true");
    group.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    flushSync();
    expect(picked).toBe("Tout");
    expect(radios[2].getAttribute("aria-checked")).toBe("true");
    unmount(c);
    target.remove();
  });

  it("Tabs : liste d'onglets, flèche gauche en boucle", () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    let picked = "";
    const c = mount(Tabs, {
      target,
      props: { label: "Transmission", value: "a", tabs: [{ value: "a", label: "A" }, { value: "b", label: "B", badge: 3 }], onchange: (v: string | number) => (picked = String(v)) },
    });
    flushSync();
    const list = target.querySelector('[role="tablist"]')!;
    list.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
    flushSync();
    expect(picked).toBe("b");
    const tabs = [...target.querySelectorAll('[role="tab"]')];
    expect(tabs[1].getAttribute("aria-selected")).toBe("true");
    expect(tabs[1].textContent).toContain("3");
    unmount(c);
    target.remove();
  });
});
