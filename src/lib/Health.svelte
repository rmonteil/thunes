<script lang="ts">
  import Disclaimer from "./Disclaimer.svelte";
  import SourceLink from "./SourceLink.svelte";
  // Financial health, on Home: score, benchmarks and tips. Each benchmark
  // leads to the screen where the data lives. Anything with a date (projected overdraft…) is
  // not a tip: it lives in « À faire › Bientôt », never hidden by collapsing.
  import type { Indicators } from "./api";
  import { moneyCompact, money0 } from "./format";
  import { go, openBudgetEditor, openGift, runInsightAction as runAction } from "./nav.svelte";
  import { people } from "./scope.svelte";

  let { ind }: { ind: Indicators } = $props();

  // Folded by default (audit v19, R3): the score line says enough at a glance;
  // open if the user left it open. A warning shows as a count in the header.
  let stored: string | null = null;
  try {
    stored = localStorage.getItem("thunes.health.open");
  } catch {
    /* storage unavailable */
  }
  let open = $state(stored === "1");
  const warnings = $derived(ind.insights.filter((i) => i.level === "warning").length);
  /** Tips shown before « Voir les N autres »: the rest is one click away. */
  const FIRST = 3;
  let allTips = $state(false);

  // Art. 790 A bis: tax-exempt gift for housing until 31/12/2026 (2027 extension not voted).
  const HOUSING_GIFT_END = "2026-12-31";
  const housingGift = $derived(
    new Date().toISOString().slice(0, 10) <= HOUSING_GIFT_END &&
      people.list.some((p) => !p.archived && !p.death_date && (p.relation === "enfant" || p.relation === "petit_enfant" || p.relation === "parent")),
  );
  function toggle() {
    open = !open;
    stored = open ? "1" : "0";
    try {
      localStorage.setItem("thunes.health.open", stored);
    } catch {
      /* same */
    }
  }

  const pct = (x: number | null | undefined, digits = 0) =>
    x === null || x === undefined ? "—" : `${(x * 100).toLocaleString("fr-FR", { maximumFractionDigits: digits, minimumFractionDigits: digits })} %`;
  /** « 5 ans et 11 mois » (runway, moved from Mon plan d'épargne in v0.56). */
  const autonomy = (m: number) => {
    const t = Math.round(m);
    const y = Math.floor(t / 12);
    const r = t % 12;
    return [y ? `${y} an${y > 1 ? "s" : ""}` : "", r ? `${r} mois` : ""].filter(Boolean).join(" et ") || "moins d'un mois";
  };
  const months = (x: number | null | undefined) =>
    x === null || x === undefined ? "—" : `${x.toLocaleString("fr-FR", { maximumFractionDigits: 1 })} mois`;
  const level = (score: number) => (score >= 0.75 ? "good" : score >= 0.4 ? "mid" : "low");
  const scoreWord = (s: number) => (s >= 80 ? "Excellente" : s >= 65 ? "Solide" : s >= 50 ? "Correcte" : s >= 35 ? "Fragile" : "À renforcer");
</script>

<section class="card health">
  <button class="head" onclick={toggle} aria-expanded={open}>
    <span class="title">
      {#if ind.health.score !== null}
        <span class="ring" style:--p={ind.health.score}><span>{ind.health.score}</span></span>
        <span><span class="muted small">Santé financière</span><br /><b>{scoreWord(ind.health.score)}</b></span>
      {:else}
        <b>Santé financière</b>
      {/if}
    </span>
    <span class="kpis">
      <span class="kpi"><span class="muted small">Précaution</span>
        <b class="num" class:down={(ind.emergency.months ?? 99) < 3}>{months(ind.emergency.months)}</b></span>
      <span class="kpi" title={ind.debt.income_basis ?? ""}><span class="muted small">Endettement</span>
        <b class="num" class:down={(ind.debt.ratio ?? 0) > ind.debt.limit}>{pct(ind.debt.ratio, 1)}</b></span>
      <span class="kpi"><span class="muted small">Indépendance</span><b class="num">{pct(ind.fire.progress)}</b></span>
    </span>
    <span class="chev">{#if !open && warnings}<span class="warn-count">{warnings} point{warnings > 1 ? "s" : ""} à lire</span>{/if}<span aria-hidden="true">{open ? "▴" : "▾"}</span></span>
  </button>

  {#if open}
    <div class="body">
      <div class="parts">
        {#if ind.health.score === null}
          <p class="muted">Pour obtenir un score, <button class="link" onclick={openBudgetEditor}>renseigne ton budget</button> ou importe tes relevés.</p>
        {/if}
        {#each ind.health.parts as p}
          <div class="part" title={p.detail}>
            <span class="plabel">{p.label}</span>
            <span class="bar"><i class={level(p.score)} style:width="{Math.round(p.score * 100)}%"></i></span>
            <span class="muted small">{p.detail}</span>
          </div>
        {/each}
        <div class="links small">
          <button class="link" onclick={() => go("objectifs", "plan")}>Indépendance : objectif {moneyCompact(ind.fire.target_cents)} →</button>
          <details class="more"><summary>Comment c'est calculé</summary>
          <span class="muted">Précaution : {money0(ind.emergency.liquid_cents)} disponibles{ind.emergency.reserved_cents + ind.emergency.provisions_cents > 0 ? ` (hors ${[ind.emergency.reserved_cents ? `${money0(ind.emergency.reserved_cents)} réservés à tes projets` : "", ind.emergency.provisions_cents ? `${money0(ind.emergency.provisions_cents)} d'enveloppes pour tes dépenses qui reviennent` : ""].filter(Boolean).join(" et ")})` : ""}, cible {months(ind.emergency.target_months)}
            ({ind.expenses.source === "operations" ? "dépenses réelles" : ind.expenses.source === "budget" ? "dépenses prévues" : "dépenses inconnues"})</span>
          {#if ind.debt.ratio !== null && ind.debt.income_basis}<span class="muted">Endettement {pct(ind.debt.ratio, 1)}, {ind.debt.income_basis}.</span>{/if}
          {#if ind.runway.financial_months !== null}<span class="muted">Autonomie : {autonomy(ind.runway.financial_months)} si tes revenus s'arrêtaient, en puisant dans tout ton patrimoine financier et en ne gardant que les dépenses indispensables.</span>{/if}
          </details>
        </div>
      </div>
      <div class="insights">
        <h3>Repères</h3>
        {#if ind.insights.length === 0 && !housingGift}<p class="muted small">Rien à signaler.</p>{/if}
        <ul>
          {#each ind.insights.slice(0, allTips ? 6 : FIRST) as i}
            <li class={i.level}>
              <span class="icon" aria-hidden="true">{i.level === "warning" ? "⚠" : i.level === "good" ? "✓" : "ℹ"}</span>
              <div><details class="tip"><summary><b>{i.title}</b></summary><div class="muted small">{i.detail}{#if i.source}<SourceLink id={i.source} />{/if}</div></details>
                {#if i.action}<button class="bridge" onclick={() => runAction(i.action!)}>{i.action.label}</button>{/if}</div>
            </li>
          {/each}
          {#if housingGift && (allTips || ind.insights.length < FIRST)}
            <li class="info">
              <span class="icon" aria-hidden="true">ℹ</span>
              <div><details class="tip"><summary><b>Don logement sans droits jusqu'au 31/12/2026</b></summary><div class="muted small">Chacun peut donner jusqu'à 100 000 € sans droits à son enfant, petit-enfant ou arrière-petit-enfant (à un neveu ou une nièce s'il n'a pas de descendants) pour un logement neuf ou une rénovation énergétique de sa résidence principale, et 300 000 € au plus par bénéficiaire, tous donateurs confondus. Les fonds doivent être utilisés dans les 6 mois. La prolongation en 2027 n'est pas encore votée.<SourceLink id="gift_exemptions" /></div></details>
                <button class="bridge" onclick={() => openGift(null)}>Simuler un don</button></div>
            </li>
          {/if}
        </ul>
        {#if !allTips && Math.min(ind.insights.length, 6) + (housingGift ? 1 : 0) > FIRST}
          <button class="link small" onclick={() => (allTips = true)}>Voir les {Math.min(ind.insights.length, 6) + (housingGift ? 1 : 0) - FIRST} autres repères</button>
        {/if}
        {#if ind.insights.length}<Disclaimer />{/if}
      </div>
    </div>
  {/if}
</section>

<style>
  .health { padding: 0; }
  .head {
    display: grid; grid-template-columns: 220px minmax(0, 1fr) auto; gap: 16px; align-items: center; width: 100%;
    border: none; background: none; padding: 14px 18px; cursor: pointer; text-align: left; font: inherit; color: inherit;
  }
  .title { display: flex; gap: 12px; align-items: center; }
  .ring {
    --p: 0;
    width: 52px; height: 52px; border-radius: 50%; display: grid; place-items: center; flex: none;
    background: conic-gradient(var(--accent) calc(var(--p) * 1%), var(--surface-3) 0);
  }
  .ring span { width: 42px; height: 42px; border-radius: 50%; background: var(--surface-1); display: grid; place-items: center; font-size: 17px; font-weight: 650; }
  .kpis { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 12px; }
  .kpi { display: flex; flex-direction: column; gap: 2px; }
  .kpi b { font-size: 18px; }
  .chev { color: var(--text-muted); display: inline-flex; gap: 10px; align-items: center; }
  .warn-count { font-size: 12px; color: var(--warn, var(--bad)); font-weight: 600; }
  details.tip > summary { cursor: pointer; list-style: none; }
  details.tip > summary::-webkit-details-marker { display: none; }
  details.tip > summary:hover b { text-decoration: underline; }
  details.tip[open] > summary { margin-bottom: 2px; }
  details.tip > summary::after { content: " ▸"; color: var(--text-muted); font-size: 11px; }
  details.tip[open] > summary::after { content: " ▾"; }
  .body { display: grid; grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr); gap: 24px; padding: 4px 18px 18px; border-top: 1px solid var(--border); padding-top: 14px; }
  .parts { display: flex; flex-direction: column; gap: 8px; }
  .part { display: grid; grid-template-columns: 160px minmax(0, 1fr) 200px; gap: 12px; align-items: center; font-size: 13px; }
  .bar { height: 6px; background: var(--surface-3); border-radius: 3px; overflow: hidden; }
  .bar i { display: block; height: 100%; border-radius: 3px; background: var(--accent); }
  .bar i.low { background: var(--bad); }
  .bar i.good { background: var(--good); }
  .links { display: flex; flex-direction: column; gap: 4px; margin-top: 6px; align-items: flex-start; }
  .bridge { margin-top: 2px; }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; }
  h3 { font-size: 14px; margin: 0 0 8px; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  li { display: flex; gap: 10px; align-items: flex-start; font-size: 13px; }
  .icon { width: 20px; height: 20px; border-radius: 50%; display: grid; place-items: center; font-size: 12px; flex: none; background: var(--surface-3); }
  .warning .icon { color: var(--bad); }
  .good .icon { color: var(--good); }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .down { color: var(--bad); }
  p { margin: 0; }
  @media (max-width: 1000px) {
    .head { grid-template-columns: minmax(0, 1fr) auto; }
    .kpis { grid-column: 1 / -1; grid-row: 2; grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .body { grid-template-columns: minmax(0, 1fr); }
    .part { grid-template-columns: minmax(0, 1fr); gap: 4px; }
  }
</style>
