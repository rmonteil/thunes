// French-style dates, whatever the system language (UX audit v7, R8).
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import DateField from "../lib/DateField.svelte";
import SheetSection from "./SheetSectionHarness.svelte";
import { boundsError, frDate, monthGrid, parseFrDate } from "../lib/dates";

const now = new Date(2026, 11, 5);
const iso = (s: string) => {
  const r = parseFrDate(s, now);
  return r && "iso" in r ? r.iso : r && "error" in r ? `!${r.error}` : null;
};

describe("parsing a date", () => {
  it("accepts common spellings", () => {
    expect(iso("21/09/2012")).toBe("2012-09-21");
    expect(iso("21-9-12")).toBe("2012-09-21");
    expect(iso("21.09.2012")).toBe("2012-09-21");
    expect(iso("21092012")).toBe("2012-09-21");
    expect(iso("5/12")).toBe("2026-12-05");
    expect(iso("5 déc. 2026")).toBe("2026-12-05");
    expect(iso("1 aout 2020")).toBe("2020-08-01");
    expect(iso("2012-09-21")).toBe("2012-09-21");
    expect(iso("aujourd'hui")).toBe("2026-12-05");
    expect(iso("hier")).toBe("2026-12-04");
    expect(iso("3/4/85")).toBe("1985-04-03");
    expect(iso("")).toBeNull();
  });
  it("rejects impossible dates with a clear message", () => {
    expect(iso("31/02/2026")).toBe("!Le 31/02/2026 n'existe pas.");
    expect(iso("12/13/2026")).toContain("Le mois 13 n'existe pas");
    expect(iso("bonjour")).toContain("Date illisible");
  });
  it("checks the bounds", () => {
    expect(boundsError("2026-12-06", null, "2026-12-05", "2026-12-05")).toBe("Cette date est dans le futur.");
    expect(boundsError("2026-01-01", "2026-02-01", null, "2026-12-05")).toBe("La date doit être au plus tôt le 01/02/2026.");
    expect(boundsError("2026-01-01", null, null)).toBeNull();
  });
  it("displays dd/mm/yyyy and builds a month starting on Monday", () => {
    expect(frDate("2012-09-21")).toBe("21/09/2012");
    expect(frDate(null)).toBe("");
    const dec = monthGrid(2026, 11); // December 1st 2026 = Tuesday
    expect(dec[0]).toBeNull();
    expect(dec[1]).toBe("2026-12-01");
    expect(dec.length % 7).toBe(0);
  });
});

describe("date field", () => {
  let app: ReturnType<typeof mount> | undefined;
  afterEach(() => {
    if (app) unmount(app);
    app = undefined;
    document.body.innerHTML = "";
  });

  it("shows the date in French and returns an ISO date", () => {
    const target = document.body.appendChild(document.createElement("div"));
    const got: string[] = [];
    app = mount(DateField, { target, props: { value: "2012-09-21", max: "2026-12-05", onchange: (v: string) => got.push(v) } });
    const input = target.querySelector("input")!;
    expect(input.type).toBe("text");
    expect(input.value).toBe("21/09/2012");
    input.dispatchEvent(new Event("focus"));
    input.value = "1/3/21";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("blur"));
    flushSync();
    expect(input.value).toBe("01/03/2021");
    expect(got).toEqual(["2021-03-01"]);
  });

  it("reports an impossible date without saving it", () => {
    const target = document.body.appendChild(document.createElement("div"));
    const got: string[] = [];
    app = mount(DateField, { target, props: { value: "", onchange: (v: string) => got.push(v) } });
    const input = target.querySelector("input")!;
    input.dispatchEvent(new Event("focus"));
    input.value = "30/02/2025";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("blur"));
    flushSync();
    expect(target.querySelector(".field-error")?.textContent).toBe("Le 30/02/2025 n'existe pas.");
    expect(got).toEqual([]);
  });

  it("picks a date in the calendar", () => {
    const target = document.body.appendChild(document.createElement("div"));
    const got: string[] = [];
    app = mount(DateField, { target, props: { value: "2026-11-10", onchange: (v: string) => got.push(v) } });
    target.querySelector<HTMLButtonElement>(".cal")!.click();
    flushSync();
    expect(target.querySelector(".pop-head b")?.textContent).toBe("novembre 2026");
    [...target.querySelectorAll<HTMLButtonElement>(".day")].find((b) => b.textContent === "20")!.click();
    flushSync();
    expect(got).toEqual(["2026-11-20"]);
    expect(target.querySelector("input")!.value).toBe("20/11/2026");
  });
});

describe("sheet section", () => {
  it("when collapsed, it shows its summary and hides its content", () => {
    localStorage.clear();
    const target = document.body.appendChild(document.createElement("div"));
    const app = mount(SheetSection, { target });
    expect(target.textContent).toContain("2 valeurs");
    expect(target.textContent).not.toContain("contenu caché");
    target.querySelector<HTMLButtonElement>(".sheet-toggle")!.click();
    flushSync();
    expect(target.textContent).toContain("contenu caché");
    expect(JSON.parse(localStorage.getItem("thunes.sheet.sections")!)).toEqual({ "test-history": true });
    unmount(app);
  });
});
