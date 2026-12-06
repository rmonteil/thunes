import { describe, expect, it } from "vitest";
import { checkFee, checkUnique, checkValuation } from "../lib/checks";
import { findInstitution, institutionSuggestions } from "../lib/institutions";
import { helpFor } from "../lib/help";

const base = { date: "2026-12-01", today: "2026-12-04", invested: null };
describe("contrôles de cohérence", () => {
  it("bloque une date future", () => {
    expect(checkValuation({ ...base, kind: "livret_a", value: 100, date: "2027-01-01" })[0].level).toBe("block");
  });
  it("signale un Livret A au-dessus du plafond", () => {
    expect(checkValuation({ ...base, kind: "livret_a", value: 229_500_00 }).map((c) => c.message).join()).toMatch(/plafond/);
    expect(checkValuation({ ...base, kind: "livret_a", value: 23_400_00 })).toHaveLength(0);
  });
  it("repère un zéro de trop", () => {
    expect(checkValuation({ ...base, kind: "pea", value: 120_000_00, previous: 12_000_00 })[0].message).toMatch(/×10/);
  });
  it("signale un total versé incohérent et le plafond du PEA", () => {
    expect(checkValuation({ ...base, kind: "assurance_vie", value: 1_000_00, invested: 10_000_00 })).toHaveLength(1);
    expect(checkValuation({ ...base, kind: "pea", value: 200_000_00, invested: 160_000_00 })[0].message).toMatch(/150/);
  });
  it("frais d'entrée pris pour des frais annuels", () => {
    expect(checkFee(5)).toHaveLength(1);
    expect(checkFee(0.75)).toHaveLength(0);
  });
});

describe("établissements et aides", () => {
  it("reconnaît les alias", () => {
    expect(findInstitution("Boursorama")?.name).toBe("BoursoBank");
    expect(findInstitution("crédit agricole")?.name).toBe("Crédit Agricole");
  });
  it("met en tête les établissements déjà utilisés puis ceux du bon type", () => {
    const s = institutionSuggestions(["Ma banque"], "crypto");
    expect(s[0]).toBe("Ma banque");
    expect(s[1]).toBe("Coinbase");
  });
  it("l'aide des frais reprend l'estimation du moteur", () => {
    const fee = { rate: 0.0075, source: "etablissement" as const, label: "frais habituels chez BoursoBank", note: "Bourso Vie" };
    expect(helpFor("account.fee", { kind: "assurance_vie", institution: "BoursoBank", fee }).example).toMatch(/0,75 % \(frais habituels chez BoursoBank\)/);
    // Des frais saisis n'ont pas besoin d'exemple estimé.
    expect(helpFor("account.fee", { fee: { ...fee, source: "saisi" } }).example).not.toMatch(/retient/);
  });
  it("explique la valeur d'un compte-titres, espèces comprises", () => {
    expect(helpFor("account.value", { kind: "cto" }).text).toMatch(/espèces/);
    expect(helpFor("account.invested", { kind: "crypto", institution: "Coinbase" }).where).toMatch(/Coinbase/);
  });
});

import { parseAmount } from "../lib/format";
describe("montants du budget", () => {
  it("lit « 3 300 » comme 3 300 €, pas 3 €", () => {
    expect(parseAmount("3 300")).toBe(330000);
    expect(parseAmount("2 600,50")).toBe(260050);
    expect(parseAmount("abc")).toBeNull();
    expect(parseAmount("")).toBe(0);
  });
});

describe("checkUnique", () => {
  it("ne dit rien pour un premier livret ou un type non limité", () => {
    expect(checkUnique("livret_a", 0, 2)).toEqual([]);
    expect(checkUnique("assurance_vie", 3, 1)).toEqual([]);
  });
  it("signale un doublon probable", () => {
    expect(checkUnique("livret_a", 1, 1)[0].message).toContain("Doublon");
    expect(checkUnique("pea", 1, 2)[0].message).toContain("Un seul par personne");
  });
});

import { checkInvestedTrend } from "../lib/checks";
import { cumulatePreview, firstDrop, investedAt, investedNeighbours } from "../lib/valuations";
import type { Valuation } from "../lib/api";

const row = (id: number, date: string, invested: number | null, source = "manual"): Valuation =>
  ({ id, account_id: 1, date, value_cents: 100_000, source, invested_cents: invested }) as Valuation;

describe("total versé = cumul", () => {
  // Saisie de Robin : versement du jour à la place du cumul (liste du plus récent au plus ancien, comme l'API).
  const vals = [row(3, "2024-03-01", 30_000), row(2, "2024-02-01", 50_000), row(1, "2024-01-01", 100_000)];

  it("repère une baisse et propose l'addition", () => {
    expect(firstDrop(vals)?.at.date).toBe("2024-02-01");
    expect(cumulatePreview(vals).map((r) => r.to)).toEqual([150_000, 180_000]);
    expect(firstDrop([row(2, "2024-02-01", 150_000), row(1, "2024-01-01", 100_000)])).toBeNull();
  });

  it("préremplit le total versé connu à la date choisie", () => {
    expect(investedAt(vals, "2024-02-15")).toBe(50_000);
    expect(investedAt(vals, "2023-12-31")).toBeNull();
    expect(investedNeighbours(vals, "2024-02-15")).toEqual({
      before: { date: "2024-02-01", invested: 50_000 },
      after: { date: "2024-03-01", invested: 30_000 },
    });
  });

  it("prévient quand le total versé baisse ou dépasse un cumul plus récent", () => {
    const n = { before: { date: "2024-01-01", invested: 100_000 }, after: null };
    expect(checkInvestedTrend({ invested: 50_000, ...n })[0].message).toContain("pas le versement du jour");
    expect(checkInvestedTrend({ invested: 150_000, ...n })).toEqual([]);
    expect(checkInvestedTrend({ invested: 200_000, before: null, after: { date: "2024-06-01", invested: 150_000 } })).toHaveLength(1);
  });
});

describe("montants tapés à la main et versements (v0.30)", () => {
  it("lit les formats courants", async () => {
    const { parseEuros } = await import("../lib/format");
    expect(parseEuros("3 300")).toBe(330000);
    expect(parseEuros("3.300,50")).toBe(330050);
    expect(parseEuros("3,300.50")).toBe(330050);
    expect(parseEuros("3.300")).toBe(330000);
    expect(parseEuros("12345.67")).toBe(1234567);
    expect(parseEuros("0.12")).toBe(12);
    expect(parseEuros("1,5k")).toBe(150000);
    expect(parseEuros("2 k€")).toBe(200000);
    expect(parseEuros("1,000,000")).toBe(100000000);
    expect(parseEuros("abc")).toBeNull();
  });
  it("accepte les montants des comptes en devises", async () => {
    const { parseEuros, moneyIn, isForeign } = await import("../lib/format");
    expect(parseEuros("1 200 $")).toBe(120000);
    expect(parseEuros("CHF 300")).toBe(30000);
    expect(parseEuros("250,5 USD")).toBe(25050);
    expect(parseEuros("£12.30")).toBe(1230);
    expect(parseEuros("-40 GBP")).toBe(-4000);
    expect(moneyIn(123456, "USD").replace(/\s/g, " ")).toMatch(/1 234,56/);
    expect(moneyIn(100, "EUR")).toMatch(/€/);
    expect(isForeign("USD")).toBe(true);
    expect(isForeign("EUR")).toBe(false);
  });
  it("lit les taux et nombres à la française", async () => {
    const { parseDecimal, decimalField } = await import("../lib/format");
    expect(parseDecimal("4,5")).toBe(4.5);
    expect(parseDecimal("4.5 %")).toBe(4.5);
    expect(parseDecimal(" 0,25% ")).toBe(0.25);
    expect(parseDecimal("-1,2")).toBe(-1.2);
    expect(parseDecimal(",5")).toBe(0.5);
    expect(parseDecimal("1 200")).toBe(1200);
    expect(parseDecimal("")).toBeNull();
    expect(parseDecimal("4,5abc")).toBeNull();
    expect(parseDecimal("1,2,3")).toBeNull();
    expect(decimalField(4.5)).toBe("4,5");
    expect(decimalField(0.30000000000000004)).toBe("0,3");
    expect(decimalField(12, 0)).toBe("12");
  });
  it("prévient d'un versement au-delà du plafond du PEA ou avec un zéro de trop", async () => {
    const { checkDeposit, largestDeposit } = await import("../lib/checks");
    expect(largestDeposit([{ invested_cents: 1_700_00 }, { invested_cents: 1_500_00 }, { invested_cents: 1_000_00 }])).toBe(1_000_00);
    expect(checkDeposit({ kind: "pea", amount: 5_000_00, total: 152_000_00, largest: 5_000_00 })[0].message).toContain("plafond du PEA");
    expect(checkDeposit({ kind: "pea", amount: 20_000_00, total: 30_000_00, largest: 2_000_00 })[0].message).toContain("zéro de trop");
    expect(checkDeposit({ kind: "pea", amount: 200_00, total: 10_000_00, largest: 2_000_00 })).toEqual([]);
  });
});
