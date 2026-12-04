<script lang="ts">
  // Panneau « Ce qu'il manque » : tous les points, par rubrique, chacun avec sa
  // passerelle vers l'écran où le compléter. Les points ignorés restent consultables.
  import { onMount } from "svelte";
  import { AREAS, AREA_ORDER, WEIGHTS, dismissGap, gaps, loadGaps, runFix, type FixHandlers } from "./gaps.svelte";
  import type { DataGap, GapWeight } from "./api";
  import GapItem from "./GapItem.svelte";

  let { handlers }: { handlers: FixHandlers } = $props();

  onMount(loadGaps);

  let weight = $state<GapWeight | "tout">("tout");
  let showDismissed = $state(false);
  const report = $derived(gaps.report);
  const shown = $derived((report?.gaps ?? []).filter((g) => weight === "tout" || g.weight === weight));
  const groups = $derived(
    AREA_ORDER.map((a) => ({ area: a, items: shown.filter((g) => g.area === a) })).filter((g) => g.items.length),
  );
  const count = (w: GapWeight) => report?.gaps.filter((g) => g.weight === w).length ?? 0;
  const fix = (g: DataGap) => g.fix && runFix(g.fix, handlers);
</script>

{#if report}
  <div class="summary card">
    <div class="score">
      <b class="num">{report.score} %</b>
      <span class="muted small">de tes données sont complètes ({report.checks} vérifications)</span>
    </div>
    <div class="bar" aria-hidden="true"><i style:width="{report.score}%"></i></div>
    <p class="muted small">
      Chaque point dit ce qu'il fausse et mène à l'endroit où le compléter. Un point qui ne te concerne pas (pas de logement à toi,
      pas de bulletin de paie…) se range avec « Ignorer » : il compte alors comme fait.
    </p>
    {#if gaps.note}<p class="ok small">{gaps.note}</p>{/if}
    {#if gaps.error}<p class="error small">{gaps.error}</p>{/if}
  </div>

  {#if report.gaps.length}
    <div class="filters" role="radiogroup" aria-label="Importance">
      <button role="radio" aria-checked={weight === "tout"} class:active={weight === "tout"} onclick={() => (weight = "tout")}>Tout ({report.gaps.length})</button>
      {#each ["essentiel", "utile", "bonus"] as GapWeight[] as w}
        {#if count(w)}
          <button role="radio" aria-checked={weight === w} class:active={weight === w} onclick={() => (weight = w)}>
            <span class="dot {w}" aria-hidden="true"></span>{WEIGHTS[w]} ({count(w)})
          </button>
        {/if}
      {/each}
    </div>
    {#each groups as g (g.area)}
      <section class="card">
        <h3>{AREAS[g.area]} <span class="muted small">{g.items.length}</span></h3>
        <ul>
          {#each g.items as item (item.id)}
            <GapItem gap={item} onFix={() => fix(item)} onDismiss={() => dismissGap(item)} />
          {/each}
        </ul>
      </section>
    {/each}
  {:else}
    <section class="card"><p>✓ Rien ne manque : tous les chiffres de Thunes reposent sur des données complètes.</p></section>
  {/if}

  {#if report.dismissed.length}
    <section class="card">
      <button class="linklike" aria-expanded={showDismissed} onclick={() => (showDismissed = !showDismissed)}>
        {showDismissed ? "▾" : "▸"} Points ignorés ({report.dismissed.length})
      </button>
      {#if showDismissed}
        <ul>
          {#each report.dismissed as item (item.id)}
            <GapItem gap={item} dismissed onFix={() => {}} onDismiss={() => dismissGap(item, false)} />
          {/each}
        </ul>
      {/if}
    </section>
  {/if}
{:else if gaps.error}
  <p class="error">{gaps.error}</p>
{/if}

<style>
  .summary { display: flex; flex-direction: column; gap: 8px; }
  .score { display: flex; align-items: baseline; gap: 10px; }
  .score b { font-size: 26px; }
  .bar { height: 8px; background: var(--surface-3); border-radius: 4px; overflow: hidden; }
  .bar i { display: block; height: 100%; background: var(--accent-fill); }
  .filters { display: flex; gap: 6px; flex-wrap: wrap; }
  .filters button { display: inline-flex; align-items: center; gap: 6px; border: 1px solid var(--border); background: var(--surface-1); padding: 6px 12px; border-radius: 999px; cursor: pointer; color: var(--text-secondary); font: inherit; font-size: 13px; }
  .filters button.active { background: var(--surface-3); color: var(--text-primary); border-color: var(--text-muted); }
  .dot { width: 8px; height: 8px; border-radius: 50%; }
  .dot.essentiel { background: var(--bad); }
  .dot.utile { background: var(--warn); }
  .dot.bonus { background: var(--text-muted); }
  .card { display: flex; flex-direction: column; gap: 6px; }
  h3 { margin: 0; font-size: 15px; display: flex; gap: 8px; align-items: baseline; }
  ul { list-style: none; margin: 0; padding: 0; }
  p { margin: 0; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .ok { color: var(--good); }
  .linklike { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; text-align: left; }
</style>
