// Discreet mode: a single point (format.ts) masks amounts, a safety net on
// the DOM catches sentences computed elsewhere, charts follow.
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

describe("detecting amounts in a text", () => {
  it("masks amounts, keeps dates, percentages and labels", () => {
    expect(maskText("Il te reste 4 312 € de plafond PER")).toBe(`Il te reste ${MASK} de plafond PER`);
    expect(maskText("250 €/mois, -1 234,56 € et 3,5 k€ ou 1,2 M€")).toBe(`${MASK}/mois, ${MASK} et ${MASK} ou ${MASK}`);
    expect(maskText("Avant le 22 mai 2026, rendement 3,2 %")).toBe("Avant le 22 mai 2026, rendement 3,2 %");
  });

  it("the mask is not itself an amount (no loop)", () => {
    expect(maskText(MASK)).toBe(MASK);
    // A date followed by a comma is not swallowed along with the amount.
    expect(maskText("CARTE DARTY le 17/11, 649 € (nouvelle dépense)")).toBe(`CARTE DARTY le 17/11, ${MASK} (nouvelle dépense)`);
    expect(maskText("3 273 €, 532 € de plus")).toBe(`${MASK}, ${MASK} de plus`);
  });
});

describe("single formatting point", () => {
  it("money and its variants return the mask, percentages remain", async () => {
    expect(money(123456)).toContain("1");
    await setDiscreet(true);
    expect([money(123456), money0(-5000), moneyCompact(12_000_000), signedMoney(300)]).toEqual([MASK, MASK, MASK, MASK]);
    expect(percent(0.032)).toContain("3,2");
    expect(qty(12.5)).toBe("••••");
    await setDiscreet(false);
    expect(money0(5000)).toMatch(/50/);
  });

  it("the state is stored by the engine and read back at startup", async () => {
    await setDiscreet(true);
    expect(invoke).toHaveBeenCalledWith("set_discreet_mode", { on: true });
    expect(document.documentElement.classList.contains("discreet")).toBe(true);
    invoke.mockImplementationOnce(async () => false);
    await loadDiscreet();
    expect(discreet.on).toBe(false);
    expect(document.documentElement.classList.contains("discreet")).toBe(false);
  });
});

describe("on-screen safety net", () => {
  it("masks already displayed texts and tooltips then restores the originals", async () => {
    document.body.innerHTML = `<p id="a">Ton épargne : 3 200 € ce mois-ci</p><span id="b" title="Plafond 22 950 €">Livret A</span>`;
    await setDiscreet(true);
    expect(document.getElementById("a")!.textContent).toBe(`Ton épargne : ${MASK} ce mois-ci`);
    expect(document.getElementById("b")!.getAttribute("title")).toBe(`Plafond ${MASK}`);
    await setDiscreet(false);
    expect(document.getElementById("a")!.textContent).toBe("Ton épargne : 3 200 € ce mois-ci");
    expect(document.getElementById("b")!.getAttribute("title")).toBe("Plafond 22 950 €");
  });

  it("masks what appears or changes during discreet mode", async () => {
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

  it("does not restore an old text that the screen has replaced in the meantime", async () => {
    document.body.innerHTML = `<p id="a">1 000 €</p>`;
    await setDiscreet(true);
    document.getElementById("a")!.firstChild!.nodeValue = "—";
    await tick();
    await setDiscreet(false);
    expect(document.getElementById("a")!.textContent).toBe("—");
  });
});

describe("charts", () => {
  it("value axes, tooltips and description masked; data intact", () => {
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
