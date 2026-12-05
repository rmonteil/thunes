// « À faire » : une seule boîte, trois rubriques, un seul compteur.
import { describe, expect, it } from "vitest";
import { countOf, daysUntil, inDays, missingOf, resumeOf, soonOf } from "../lib/todo.svelte";
import type { DataGap } from "../lib/api";
import type { ImportJob } from "../lib/imports.svelte";

const g = (id: string, area: string, weight: string, due: string | null = null) =>
  ({ id, area, weight, title: id, why: "", fix: null, account_id: null, due }) as DataGap;
const now = new Date(2026, 11, 5);

describe("À faire", () => {
  const list = [
    g("birth:me", "famille", "essentiel"),
    g("anniversary:3:2027", "echeances", "bonus", "2027-01-20"),
    g("fee:7", "comptes", "utile"),
    g("per:2026", "echeances", "utile", "2026-12-31"),
    g("impots_decl:2026", "echeances", "bonus"),
  ];

  it("range les échéances par date, puis le reste dans « À compléter »", () => {
    expect(soonOf(list).map((x) => x.id)).toEqual(["per:2026", "anniversary:3:2027", "impots_decl:2026"]);
    expect(missingOf(list).map((x) => x.id)).toEqual(["birth:me", "fee:7"]);
  });

  it("compte les échéances sous 30 jours, le travail commencé et l'essentiel", () => {
    const job = { kind: "payslips", phase: "lecture", label: "Bulletins" } as ImportJob;
    const resume = resumeOf([{ kind: "donation", title: "Donation", summary: "", updated_at: "", count: 0 }], [job]);
    expect(resume.map((r) => r.kind)).toEqual(["payslips", "donation"]);
    // PER (26 j) + déclaration sans date + 2 en cours + 1 essentiel ; les 5 ans (46 j) attendent
    expect(countOf(soonOf(list), resume, missingOf(list), now)).toBe(5);
  });

  it("dit le délai en clair", () => {
    expect(daysUntil("2026-12-31", now)).toBe(26);
    expect(inDays(0)).toBe("aujourd'hui");
    expect(inDays(1)).toBe("demain");
    expect(inDays(26)).toBe("dans 26 jours");
    expect(inDays(90)).toBe("dans 3 mois");
  });
});
