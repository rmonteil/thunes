// Bouton « + » de la barre des personnes : ajout rapide sans quitter l'écran.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const created: Record<string, unknown>[] = [];
let persons = [
  { id: 1, name: "Moi", relation: "moi", birth_date: null, color: null, in_household: true, archived: false, death_date: null },
  { id: 2, name: "Léa", relation: "conjoint", birth_date: null, color: null, in_household: true, archived: false, death_date: null },
];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: { input: Record<string, unknown> }) => {
    if (cmd === "list_persons") return persons;
    if (cmd === "create_person") {
      created.push(args.input);
      const p = { id: persons.length + 1, ...args.input };
      persons = [...persons, p as (typeof persons)[number]];
      return p;
    }
    return null;
  }),
}));

import ScopeBar from "../lib/ScopeBar.svelte";
import { loadPersons } from "../lib/scope.svelte";

async function settle() {
  for (let i = 0; i < 5; i++) await tick();
  await new Promise((r) => setTimeout(r, 0));
  flushSync();
}

describe("ajout rapide d'une personne", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount>;
  let changes = 0;
  beforeEach(async () => {
    created.length = 0;
    changes = 0;
    await loadPersons();
    target = document.body.appendChild(document.createElement("div"));
    app = mount(ScopeBar, { target, props: { onChange: () => changes++ } });
    flushSync();
  });
  afterEach(() => {
    unmount(app);
    target.remove();
  });

  const input = (sel: string) => target.querySelector<HTMLInputElement>(sel)!;
  const type = (el: HTMLInputElement, v: string) => {
    el.value = v;
    el.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };

  it("ajoute un enfant au foyer et le montre dans les filtres", async () => {
    target.querySelector<HTMLButtonElement>("button[aria-label='Ajouter une personne']")!.click();
    flushSync();
    type(input(".pop input.input"), "Tom");
    target.querySelector<HTMLFormElement>(".pop")!.requestSubmit();
    await settle();
    expect(created).toEqual([
      { name: "Tom", relation: "enfant", birth_date: null, color: null, in_household: true, archived: false, death_date: null },
    ]);
    expect(changes).toBe(1);
    expect(target.textContent).toContain("Tom est ajouté(e)");
    expect([...target.querySelectorAll(".pill.person")].map((b) => b.textContent?.trim())).toContain("TTom");
  });

  it("prévient d'un doublon et d'un second conjoint", () => {
    target.querySelector<HTMLButtonElement>("button[aria-label='Ajouter une personne']")!.click();
    flushSync();
    type(input(".pop input.input"), "léa");
    expect(target.textContent).toContain("Léa existe déjà");
    [...target.querySelectorAll<HTMLButtonElement>(".chip")].find((b) => b.textContent === "Conjoint(e)")!.click();
    flushSync();
    expect(target.textContent).toContain("déjà renseigné(e) comme conjoint(e)");
  });

  it("un parent n'est pas compté dans le foyer par défaut", async () => {
    target.querySelector<HTMLButtonElement>("button[aria-label='Ajouter une personne']")!.click();
    flushSync();
    type(input(".pop input.input"), "Jean");
    [...target.querySelectorAll<HTMLButtonElement>(".chip")].find((b) => b.textContent === "Parent")!.click();
    flushSync();
    target.querySelector<HTMLFormElement>(".pop")!.requestSubmit();
    await settle();
    expect(created[0]).toMatchObject({ name: "Jean", relation: "parent", in_household: false });
  });
});
