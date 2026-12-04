<script lang="ts">
  // Carte « Ce qu'il manque », en tête de Patrimoine : le taux de complétude et
  // les trois points les plus importants. Le détail vit dans le panneau.
  import { onMount } from "svelte";
  import { gaps, loadGaps, dismissGap, runFix, type FixHandlers } from "./gaps.svelte";
  import { openGaps } from "./nav.svelte";
  import GapItem from "./GapItem.svelte";

  let { version = 0, handlers }: { version?: number; handlers: FixHandlers } = $props();

  const KEY = "thunes.gaps.folded";
  let folded = $state(false);
  try {
    folded = localStorage.getItem(KEY) === "1";
  } catch {
    /* stockage indisponible */
  }
  function fold(v: boolean) {
    folded = v;
    try {
      localStorage.setItem(KEY, v ? "1" : "0");
    } catch {
      /* idem */
    }
  }

  onMount(loadGaps);
  $effect(() => {
    void version;
    loadGaps();
  });

  const report = $derived(gaps.report);
  const top = $derived(report?.gaps.slice(0, 3) ?? []);
  const essentials = $derived(report?.gaps.filter((g) => g.weight === "essentiel").length ?? 0);
</script>

{#if report && report.gaps.length}
  <section class="card gaps" aria-labelledby="gaps-title">
    <div class="head">
      <div class="title">
        <h3 id="gaps-title">Ce qu'il manque</h3>
        <span class="muted small">
          <b>{report.gaps.length} point{report.gaps.length > 1 ? "s" : ""} à compléter</b>{#if essentials}, dont {essentials} essentiel{essentials > 1 ? "s" : ""}{/if}
          · fiabilité de tes chiffres : {report.score} %
        </span>
      </div>
      <div class="acts">
        {#if folded}<button class="btn small" onclick={openGaps}>Tout voir</button>{/if}
        <button class="btn ghost small" onclick={() => fold(!folded)} aria-expanded={!folded}>{folded ? "Déplier" : "Replier"}</button>
      </div>
    </div>
    <div class="bar" role="progressbar" aria-label="Complétude des données" aria-valuenow={report.score} aria-valuemin={0} aria-valuemax={100}>
      <i style:width="{report.score}%"></i>
    </div>
    {#if !folded}
      <ul>
        {#each top as g (g.id)}
          <GapItem gap={g} onFix={(f) => runFix(f, handlers)} onDismiss={() => dismissGap(g)} />
        {/each}
      </ul>
      {#if report.gaps.length > top.length}
        <div><button class="bridge" onclick={openGaps}>Voir les {report.gaps.length - top.length} autres points</button></div>
      {/if}
    {/if}
    {#if gaps.note}<p class="ok small">{gaps.note}</p>{/if}
    {#if gaps.error}<p class="error small">{gaps.error}</p>{/if}
  </section>
{/if}

<style>
  .gaps { display: flex; flex-direction: column; gap: 10px; }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  .title { display: flex; flex-direction: column; gap: 2px; }
  h3 { margin: 0; font-size: 15px; }
  .acts { display: flex; gap: 6px; }
  .bar { height: 6px; background: var(--surface-3); border-radius: 3px; overflow: hidden; }
  .bar i { display: block; height: 100%; background: var(--accent-fill); border-radius: 3px; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .ok { color: var(--good); margin: 0; }
  .error { margin: 0; }
</style>
