<script lang="ts">
  // Value of a PER contribution, computed by the single engine (salary::per):
  // actual saving, and what would remain at retirement after tax with a
  // PER, a PEA or a life insurance for the same effort. Shown in the savings
  // plan and in "Mon impôt": same figures everywhere.
  import type { PerAdvice } from "./api";
  import Disclaimer from "./Disclaimer.svelte";
  import Help from "./Help.svelte";
  import { PER_HELP } from "./help";
  import { money0 } from "./format";

  // `brief` (Mon impôt): verdict and saving only, the comparison lives in the
  // savings plan (one place, audit v19 R5). The comparison is folded by default.
  // `titled`: the saving is already in the step title (savings plan): not repeated.
  let { p, compact = false, brief = false, titled = false }: { p: PerAdvice; compact?: boolean; brief?: boolean; titled?: boolean } = $props();

  const LABEL: Record<PerAdvice["verdict"], string> = {
    interessant: "Calcul favorable",
    neutre: "Écart faible",
    pas_interessant: "Calcul défavorable",
    pas_maintenant: "Favorable, mais plus tard",
    impot_nul: "Aucune économie d'impôt",
    plafond_atteint: "Plafond atteint",
    trop_age: "Plus déductible après 70 ans",
  };
  const good = $derived(p.verdict === "interessant" || p.verdict === "pas_maintenant");
  const bad = $derived(p.verdict === "pas_interessant" || p.verdict === "impot_nul");
  const showCompare = $derived(!["plafond_atteint", "trop_age", "impot_nul"].includes(p.verdict) && p.per_net_cents > 0);
  const rows = $derived([
    { label: "PER", v: p.per_net_cents },
    { label: "PEA", v: p.pea_net_cents },
    { label: "Assurance vie", v: p.av_net_cents },
  ]);
  const max = $derived(Math.max(...rows.map((r) => r.v), 1));
  const pc = (r: number) => `${Math.round(r * 100)} %`;
</script>

<div class="per-verdict" class:compact>
  <p class="head">
    <span class="badge" class:good class:bad>{LABEL[p.verdict]}</span>
    <Help entry={PER_HELP.verdict} />
    {#if titled && p.saving_cents > 0}<span class="muted small">soit {pc(p.saving_rate)} du versement <Help entry={PER_HELP.saving} /></span>{/if}
  </p>
  {#if p.verdict !== "trop_age" && p.verdict !== "plafond_atteint" && !(titled && p.saving_cents > 0 && !(p.useful_cents > 0 && p.useful_cents < p.room_cents))}
    <p class="small">
      {#if p.saving_cents > 0}
        {#if !titled}Verser <b class="num">{money0(p.amount_cents)}</b> : <b class="num">{money0(p.saving_cents)}</b> d'impôt en moins ({pc(p.saving_rate)} du versement). <Help entry={PER_HELP.saving} />{/if}
        {#if p.useful_cents > 0 && p.useful_cents < p.room_cents}<span class="muted">Utile jusqu'à {money0(p.useful_cents)} sur {money0(p.room_cents)} de plafond. <Help entry={PER_HELP.useful} /></span>{/if}
      {:else}
        Ton impôt après réductions est de <b class="num">{money0(p.net_tax_cents)}</b> : un versement ne le ferait pas baisser <Help entry={PER_HELP.saving} />.
      {/if}
    </p>
  {/if}
  {#if showCompare && !brief}
    <details class="more"><summary>PER, PEA ou assurance vie : ce qu'il resterait</summary>
    <div class="compare" role="table" aria-label="Après impôt, à la retraite, pour le même effort">
      <p class="muted small cap" role="caption">Pour {money0(p.effort_cents)} de ta poche, il resterait après impôt {p.exit.known_date ? `dans environ ${Math.round(p.exit.years)} ans` : "à la retraite"} <Help entry={PER_HELP.compare} /></p>
      {#each rows as r}
        <div class="row" role="row">
          <span class="lbl small" role="cell">{r.label}</span>
          <span class="bar" role="presentation"><span class:per={r.label === "PER"} style:width={`${(r.v / max) * 100}%`}></span></span>
          <b class="num small" role="cell">{money0(r.v)}</b>
        </div>
      {/each}
      <p class="muted small">Sortie du PER imposée à {pc(p.exit.tmi)} ({p.exit.from_pension ? "d'après ta retraite estimée" : "supposée : renseigne ta retraite pour un chiffre juste"}), même rendement de 4 % par an partout.</p>
    </div>
    </details>
  {/if}
  {#if !titled}<Disclaimer />{/if}
</div>

<style>
  .per-verdict { display: flex; flex-direction: column; gap: 6px; width: 100%; max-width: 560px; }
  p { margin: 0; }
  .head { display: flex; align-items: center; gap: 6px; }
  .badge { font-size: 12px; padding: 2px 8px; border-radius: 999px; background: var(--surface-2); color: var(--text-secondary); font-weight: 600; }
  .badge.good { color: var(--good); }
  .badge.bad { color: var(--bad); }
  .compare { display: flex; flex-direction: column; gap: 4px; }
  .row { display: grid; grid-template-columns: 96px minmax(0, 1fr) 84px; gap: 8px; align-items: center; }
  .bar { height: 8px; background: var(--surface-2); border-radius: 4px; overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--text-secondary); opacity: 0.55; border-radius: 4px; }
  .bar span.per { background: var(--accent); opacity: 1; }
  .num { font-variant-numeric: tabular-nums; text-align: right; }
  .small { font-size: 12.5px; }
  .muted { color: var(--text-secondary); }
</style>
