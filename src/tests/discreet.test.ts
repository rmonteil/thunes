// Mode discret : un point unique (format.ts) masque les montants, un filet sur
// le DOM rattrape les phrases calculées ailleurs, les graphiques suivent.
import { afterEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn(async (_cmd: string, _args?: unknown) => null as unknown);
vi.mock("@tauri-apps/api/core", () => ({ invoke: (cmd: string, args?: unknown) => invoke(cmd, args) }));

import { discreet, discreetChartOption, loadDiscreet, maskText, MASK, setDiscreet } from "../lib/discreet.svelte";
import { money, money0, moneyCompact, percent, signedMoney } from "../lib/format";
import { qty } from "../lib/securities";

const tick = () => new Promise((r) => setTimeout(r, 0));

afterEach(async () => {
  await setDiscreet(false);
  document.body.innerHTML = "";
  invoke.mockClear();
});

describe("repérage des montants dans un texte", () => {
  it("masque les montants, garde dates, pourcentages et libellés", () => {
    expect(maskText("Il te reste 4 312 € de plafond PER")).toBe(`Il te reste ${MASK} de plafond PER`);
    expect(maskText("250 €/mois, -1 234,56 € et 3,5 k€ ou 1,2 M€")).toBe(`${MASK}/mois, ${MASK} et ${MASK} ou ${MASK}`);
    expect(maskText("Avant le 22 mai 2026, rendement 3,2 %")).toBe("Avant le 22 mai 2026, rendement 3,2 %");
  });

  it("le masque n'est pas lui-même un montant (pas de boucle)", () => {
    expect(maskText(MASK)).toBe(MASK);
    // Une date suivie d'une virgule n'est pas avalée avec le montant.
    expect(maskText("CARTE DARTY le 17/11, 649 € (nouvelle dépense)")).toBe(`CARTE DARTY le 17/11, ${MASK} (nouvelle dépense)`);
    expect(maskText("3 273 €, 532 € de plus")).toBe(`${MASK}, ${MASK} de plus`);
  });
});

describe("point unique de formatage", () => {
  it("money et ses variantes renvoient le masque, les pourcentages restent", async () => {
    expect(money(123456)).toContain("1");
    await setDiscreet(true);
    expect([money(123456), money0(-5000), moneyCompact(12_000_000), signedMoney(300)]).toEqual([MASK, MASK, MASK, MASK]);
    expect(percent(0.032)).toContain("3,2");
    expect(qty(12.5)).toBe("••••");
    await setDiscreet(false);
    expect(money0(5000)).toMatch(/50/);
  });

  it("l'état est mémorisé par le moteur et relu au démarrage", async () => {
    await setDiscreet(true);
    expect(invoke).toHaveBeenCalledWith("set_discreet_mode", { on: true });
    expect(document.documentElement.classList.contains("discreet")).toBe(true);
    invoke.mockImplementationOnce(async () => false);
    await loadDiscreet();
    expect(discreet.on).toBe(false);
    expect(document.documentElement.classList.contains("discreet")).toBe(false);
  });
});

describe("filet sur l'écran", () => {
  it("masque les textes et infobulles déjà affichés puis rend les originaux", async () => {
    document.body.innerHTML = `<p id="a">Ton épargne : 3 200 € ce mois-ci</p><span id="b" title="Plafond 22 950 €">Livret A</span>`;
    await setDiscreet(true);
    expect(document.getElementById("a")!.textContent).toBe(`Ton épargne : ${MASK} ce mois-ci`);
    expect(document.getElementById("b")!.getAttribute("title")).toBe(`Plafond ${MASK}`);
    await setDiscreet(false);
    expect(document.getElementById("a")!.textContent).toBe("Ton épargne : 3 200 € ce mois-ci");
    expect(document.getElementById("b")!.getAttribute("title")).toBe("Plafond 22 950 €");
  });

  it("masque ce qui apparaît ou change pendant le mode discret", async () => {
    await setDiscreet(true);
    const p = document.createElement("p");
    p.textContent = "Solde prévu : 812 €";
    document.body.append(p);
    await tick();
    expect(p.textContent).toBe(`Solde prévu : ${MASK}`);
    p.firstChild!.nodeValue = "Solde prévu : 640 €";
    await tick();
    expect(p.textContent).toBe(`Solde prévu : ${MASK}`);
    await setDiscreet(false);
    expect(p.textContent).toBe("Solde prévu : 640 €");
  });

  it("ne rend pas un ancien texte que l'écran a remplacé entre-temps", async () => {
    document.body.innerHTML = `<p id="a">1 000 €</p>`;
    await setDiscreet(true);
    document.getElementById("a")!.firstChild!.nodeValue = "—";
    await tick();
    await setDiscreet(false);
    expect(document.getElementById("a")!.textContent).toBe("—");
  });
});

describe("graphiques", () => {
  it("axes de valeurs, infobulles et description masqués ; données intactes", () => {
    const o = discreetChartOption({
      xAxis: { type: "category", data: ["2025", "2026"] },
      yAxis: { type: "value" },
      tooltip: { trigger: "axis" },
      series: [{ type: "bar", data: [1200, 1500], label: { formatter: () => "1 500 €" } }],
    }) as Record<string, any>;
    expect(o.yAxis[0].axisLabel.formatter(1500)).toBe("••••");
    expect(o.xAxis[0].axisLabel).toBeUndefined();
    expect(o.tooltip.valueFormatter(1500)).toBe("••••");
    expect(o.series[0].label.formatter()).toBe(MASK);
    expect(o.series[0].data).toEqual([1200, 1500]);
    expect(o.aria.label.description).toMatch(/masqué/);
  });
});
