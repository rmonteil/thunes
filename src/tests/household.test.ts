// Famille › Mon foyer : les membres du foyer d'un côté, les proches hors foyer
// de l'autre, jamais mélangés ; les parts se calculent sur le foyer seul.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";

const P = (id: number, name: string, relation: string, in_household: boolean) =>
  ({ id, name, relation, birth_date: null, color: null, in_household, archived: false, death_date: null });
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string) => {
    switch (cmd) {
      case "list_persons":
        return [P(1, "Robin", "moi", true), P(2, "Maman", "parent", false), P(3, "Léa", "enfant", true), P(4, "Paul", "frere_soeur", false)];
      case "get_dashboard":
        return { by_person: [{ key: 1, value_cents: 300_000_00 }, { key: 3, value_cents: 100_000_00 }, { key: 2, value_cents: 50_000_00 }] };
      case "transmission_report":
        return { donations: [], allowances: [] };
      case "simulate_gift":
        return { status: { donor_id: 0, donee_id: 0 } };
      default:
        return null;
    }
  }),
}));

import People from "../lib/People.svelte";

describe("Mon foyer", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount>;
  afterEach(() => {
    unmount(app);
    target.remove();
  });
  it("sépare le foyer des proches hors foyer", async () => {
    target = document.body.appendChild(document.createElement("div"));
    app = mount(People, { target, props: { accounts: [], onChanged: () => {} } });
    for (let i = 0; i < 6; i++) {
      await tick();
      await new Promise((r) => setTimeout(r, 0));
    }
    flushSync();
    const names = (label: string) =>
      [...target.querySelectorAll(`section[aria-label="${label}"] .name`)].map((n) => n.textContent?.trim());
    expect(names("Ton foyer")).toEqual(["Robin", "Léa", "Ajouter au foyer"]);
    expect(names("Tes proches, hors foyer")).toEqual(["Maman", "Paul", "Ajouter un proche"]);
    // 300 000 / 400 000 : la part de Maman n'entre pas dans le total du foyer.
    expect(target.querySelector('section[aria-label="Ton foyer"]')!.textContent).toMatch(/75\s?%/);
    // Le total du foyer, sans Maman, et la part d'un proche dite comme telle.
    expect(target.textContent).toMatch(/Total du foyer : 400\s000\s€/);
    expect(target.querySelector('section[aria-label="Tes proches, hors foyer"]')!.textContent).toContain("sa part dans tes biens");
  });

  it("une nouvelle personne reçoit une couleur libre, pas du noir", async () => {
    target = document.body.appendChild(document.createElement("div"));
    app = mount(People, { target, props: { accounts: [], onChanged: () => {} } });
    for (let i = 0; i < 6; i++) {
      await tick();
      await new Promise((r) => setTimeout(r, 0));
    }
    flushSync();
    const add = [...target.querySelectorAll<HTMLButtonElement>("button.person.add")].find((b) => b.textContent?.includes("Ajouter un proche"))!;
    add.click();
    flushSync();
    expect(target.querySelector("h2")?.textContent).toBe("Ajouter un proche");
    const color = target.querySelector<HTMLInputElement>('input[type="color"]')!.value.toLowerCase();
    expect(color).not.toBe("#000000");
    expect(color).toMatch(/^#[0-9a-f]{6}$/);
  });
});
