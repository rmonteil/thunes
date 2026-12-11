// Person photos: shown on every avatar, initials when there is none.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const PHOTO = "data:image/jpeg;base64,/9j/AAAA";
const persons = [
  { id: 1, name: "Moi", relation: "moi", birth_date: null, color: null, in_household: true, archived: false, death_date: null },
  { id: 2, name: "Léa Martin", relation: "conjoint", birth_date: null, color: null, in_household: true, archived: false, death_date: null },
];
let failPhotos = false;
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string) => {
    if (cmd === "list_persons") return persons;
    if (cmd === "person_photos") {
      if (failPhotos) throw new Error("unreadable");
      return [{ person_id: 2, data_url: PHOTO }];
    }
    return null;
  }),
}));

import Avatar from "../lib/Avatar.svelte";
import PhotoPicker from "../lib/PhotoPicker.svelte";
import { loadPersons, people, personById, photos, setPhoto } from "../lib/scope.svelte";

async function settle() {
  for (let i = 0; i < 5; i++) await tick();
  flushSync();
}

describe("person photos", () => {
  let target: HTMLElement;
  let apps: ReturnType<typeof mount>[] = [];
  beforeEach(async () => {
    failPhotos = false;
    photos.byId = {};
    await loadPersons();
    target = document.body.appendChild(document.createElement("div"));
  });
  afterEach(() => {
    apps.forEach((a) => unmount(a));
    apps = [];
    target.remove();
  });

  it("shows the photo when there is one, the initials otherwise", async () => {
    apps.push(mount(Avatar, { target, props: { person: personById(2), size: 24 } }));
    apps.push(mount(Avatar, { target, props: { person: personById(1), size: 24 } }));
    flushSync();
    const [lea, me] = target.querySelectorAll(".avatar");
    expect(lea.querySelector("img")?.getAttribute("src")).toBe(PHOTO);
    expect(me.querySelector("img")).toBeNull();
    expect(me.textContent).toBe("M");

    setPhoto(2, null);
    await settle();
    expect(lea.querySelector("img")).toBeNull();
    expect(lea.textContent).toBe("LM");
  });

  it("still lists people when photos cannot be read", async () => {
    failPhotos = true;
    photos.byId = {};
    await loadPersons();
    expect(people.list).toHaveLength(2);
    expect(photos.byId).toEqual({});
  });

  it("removing a photo waits for the sheet to be saved", async () => {
    apps.push(mount(PhotoPicker, { target, props: { personId: 2, name: "Léa Martin", color: "#5b8def", change: { kind: "keep" } } }));
    flushSync();
    expect(target.querySelector(".preview img")?.getAttribute("src")).toBe(PHOTO);
    const remove = [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Retirer")!;
    remove.click();
    await settle();
    expect(target.querySelector(".preview img")).toBeNull();
    expect(target.textContent).toContain("retirée à l'enregistrement");
    // nothing written yet: the shared photo is still there
    expect(photos.byId[2]).toBe(PHOTO);
    [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Remettre la photo")!.click();
    await settle();
    expect(target.querySelector(".preview img")?.getAttribute("src")).toBe(PHOTO);
  });

  it("refuses a format the app cannot read, with a way out", async () => {
    apps.push(mount(PhotoPicker, { target, props: { personId: 1, name: "Moi", color: "#5b8def", change: { kind: "keep" } } }));
    flushSync();
    const input = target.querySelector<HTMLInputElement>("input[type=file]")!;
    Object.defineProperty(input, "files", { value: [new File(["x"], "IMG_0001.HEIC", { type: "image/heic" })] });
    input.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
    expect(target.querySelector("[role=alert]")?.textContent).toContain("HEIC");
  });
});
