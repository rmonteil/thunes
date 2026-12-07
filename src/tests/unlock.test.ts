// Écran d'ouverture : choisir un coffre parmi plusieurs, en créer un, la démo.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args?: unknown }[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args?: unknown) => {
    calls.push({ cmd, args });
    if (cmd === "app_version") return "0.74.0";
    if (cmd === "vault_status") return { exists: true, unlocked: false, vault: null, vaults: [], demo_password: "demo1234" };
    return null;
  }),
}));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn(), revealItemInDir: vi.fn() }));

import Unlock from "../lib/Unlock.svelte";
import type { VaultInfo, VaultStatus } from "../lib/api";

const v = (id: string, name: string, extra: Partial<VaultInfo> = {}): VaultInfo => ({
  id, name, demo: false, created: "2026-12-01 10:00", last_opened: "2026-12-06 09:30", locked_reminders: true, location: `/tmp/${id}`, ...extra,
});
const status = (vaults: VaultInfo[], last?: string): VaultStatus => ({
  exists: vaults.length > 0, unlocked: false, vault: vaults.find((x) => x.id === last) ?? vaults[0] ?? null, vaults, demo_password: "demo1234",
});

async function settle() {
  for (let i = 0; i < 5; i++) await tick();
  await new Promise((r) => setTimeout(r, 0));
  flushSync();
}

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;
const show = async (st: VaultStatus, onUnlocked: (id: string | null) => void = () => {}) => {
  app = mount(Unlock, { target, props: { status: st, onUnlocked } });
  await settle();
};
const button = (text: string | RegExp) =>
  [...target.querySelectorAll("button")].find((b) => (typeof text === "string" ? b.textContent?.trim() === text : text.test(b.textContent ?? ""))) as
    | HTMLButtonElement
    | undefined;
const type = async (el: HTMLInputElement, value: string) => {
  el.value = value;
  el.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
};
const pw = () => target.querySelector("#vault-pw") as HTMLInputElement;

beforeEach(() => {
  calls.length = 0;
  target = document.body.appendChild(document.createElement("div"));
});
afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
});

describe("écran d'ouverture à plusieurs coffres", () => {
  it("seulement la démo : un vrai bouton pour commencer, avec l'avertissement du mot de passe", async () => {
    await show(status([v("principal", "Démonstration", { demo: true })]));
    expect(button("+ Nouveau coffre")).toBeUndefined();
    button("Commencer avec mes vraies données")!.click();
    await settle();
    expect(target.textContent).toContain("Il n'existe aucun moyen de le récupérer");
    expect((target.querySelector("input.input") as HTMLInputElement).value).toBe("Mon coffre");
    expect(button("Créer mon coffre")).toBeDefined();
  });

  it("sans coffre : création du premier, avec un nom proposé et la démo à côté", async () => {
    await show(status([]));
    expect((target.querySelector('input[placeholder^="Ex."]') as HTMLInputElement).value).toBe("Mon coffre");
    expect(button("Créer mon coffre")).toBeTruthy();
    expect(button(/Essayer d'abord avec un coffre de démonstration/)).toBeTruthy();
  });

  it("un seul coffre : son nom, pas de liste", async () => {
    await show(status([v("principal", "Mon coffre")]));
    expect(target.querySelector('[role="radiogroup"]')).toBeNull();
    expect(target.textContent).toContain("déverrouiller Mon coffre");
    expect(button("+ Nouveau coffre")).toBeTruthy();
  });

  it("plusieurs coffres : le dernier ouvert est choisi, et c'est celui cliqué qu'on déverrouille", async () => {
    const onUnlocked = vi.fn();
    await show(status([v("principal", "Moi"), v("maman", "Maman")], "maman"), onUnlocked);
    const radios = [...target.querySelectorAll('[role="radio"]')] as HTMLButtonElement[];
    expect(radios.map((r) => r.getAttribute("aria-checked"))).toEqual(["false", "true"]);
    radios[0].click();
    await settle();
    await type(pw(), "secret123");
    target.querySelector("form")!.requestSubmit();
    await settle();
    expect(calls.find((c) => c.cmd === "unlock")?.args).toEqual({ id: "principal", password: "secret123" });
    expect(onUnlocked).toHaveBeenCalledWith("principal");
  });

  it("coffre de démonstration : le mot de passe est donné", async () => {
    await show(status([v("principal", "Moi"), v("demonstration", "Démonstration", { demo: true })], "demonstration"));
    expect(target.textContent).toContain("foyer fictif");
    button("Le remplir")!.click();
    await settle();
    expect(pw().value).toBe("demo1234");
    // La démo existe déjà : pas de second bouton pour la créer.
    expect(button(/Essayer avec un coffre de démonstration/)).toBeUndefined();
  });

  it("nouveau coffre : nom et mot de passe envoyés à la création", async () => {
    await show(status([v("principal", "Moi")]));
    button("+ Nouveau coffre")!.click();
    await settle();
    await type(target.querySelector('input[placeholder^="Ex."]') as HTMLInputElement, "Essai");
    await type(pw(), "motdepasse");
    const inputs = [...target.querySelectorAll('input[autocomplete="new-password"]')] as HTMLInputElement[];
    await type(inputs[1], "motdepasse");
    target.querySelector("form")!.requestSubmit();
    await settle();
    expect(calls.find((c) => c.cmd === "create_vault")?.args).toEqual({ name: "Essai", password: "motdepasse" });
  });

  it("supprimer demande de retaper le nom", async () => {
    await show(status([v("principal", "Moi"), v("essai", "Essai")]));
    button("Renommer ou supprimer un coffre")!.click();
    await settle();
    [...target.querySelectorAll("button")].filter((b) => b.textContent?.trim() === "Supprimer")[1].click();
    await settle();
    expect(button("Supprimer définitivement")!.disabled).toBe(true);
    await type(target.querySelector('input[aria-label="Nom du coffre à supprimer"]') as HTMLInputElement, "essai");
    expect(button("Supprimer définitivement")!.disabled).toBe(false);
    button("Supprimer définitivement")!.click();
    await settle();
    expect(calls.find((c) => c.cmd === "delete_vault")?.args).toEqual({ id: "essai", confirm: "essai" });
    expect(target.textContent).toContain("supprimé");
  });
});
