<script lang="ts">
  // One « À faire » (to-do) row: what, why it matters, where to do it. The action
  // comes first; « C'est fait » (deadline) or « Ne me concerne pas » after.
  import type { DataGap, GapFix } from "./api";
  import { WEIGHTS, quietHoles } from "./gaps.svelte";
  import { date } from "./format";
  import { daysUntil, inDays, isNotice } from "./todo.svelte";

  let {
    gap,
    onFix,
    onDismiss,
    dismissed = false,
    compact = false,
  }: { gap: DataGap; onFix: (f: GapFix) => void; onDismiss: () => void; dismissed?: boolean; compact?: boolean } = $props();
</script>

<li class:dismissed>
  <span class="dot {gap.weight}" title={WEIGHTS[gap.weight]} aria-hidden="true"></span>
  <div class="text">
    <b>{gap.title}</b>
    <span class="sr-only"> ({WEIGHTS[gap.weight]})</span>
    {#if gap.due && !dismissed}
      {@const n = daysUntil(gap.due)}
      {#if isNotice(gap)}
        <span class="due">à lire avant le {date(gap.due)}</span>
      {:else}
        <span class="due" class:close={n <= 7}>{n >= 0 ? `${inDays(n)} · ` : ""}{date(gap.due)}</span>
      {/if}
    {/if}
    <!-- On Home (compact), the reason holds on one line; the full text is in the tooltip and in « Tout voir ». -->
    <div class="muted small" class:clamp1={compact} title={compact ? gap.why : undefined}>{gap.why}</div>
  </div>
  <span class="acts">
    {#if dismissed}
      <button class="btn ghost small" onclick={onDismiss}>Rétablir</button>
    {:else}
      {#if gap.fix}<button class="btn small" onclick={() => onFix(gap.fix!)}>{gap.fix.label}</button>{/if}
      {#if gap.id.startsWith("holes:")}
        <button class="btn ghost small" title="Aucun versement, retrait ni frais ces mois-là : pas de relevé à importer. Ces mois ne seront plus signalés."
          onclick={() => quietHoles(gap)}>Aucun mouvement ces mois-là</button>
      {/if}
      {#if gap.id.startsWith("rules:")}
        <button class="btn ghost small" aria-label="Compris : ne plus l'afficher" onclick={onDismiss}>Compris</button>
      {:else if gap.area === "echeances"}
        <button class="btn ghost small" aria-label="C'est fait : ne plus le rappeler jusqu'à la prochaine échéance" onclick={onDismiss}>C'est fait</button>
      {:else if gap.dismissable !== false}
        <button class="btn ghost small" aria-label="Ne me concerne pas : ne plus le signaler (il compte alors comme fait)" onclick={onDismiss}>Ne me concerne pas</button>
      {/if}
    {/if}
  </span>
</li>

<style>
  li { display: grid; grid-template-columns: 12px minmax(0, 1fr) auto; gap: 10px; align-items: center; padding: 9px 0; border-top: 1px solid var(--border); }
  li:first-child { border-top: none; }
  .dot { width: 9px; height: 9px; border-radius: 50%; background: var(--text-muted); }
  .dot.essentiel { background: var(--bad); }
  .dot.utile { background: var(--warn); }
  .dot.bonus { background: var(--text-muted); }
  .text { min-width: 0; }
  .text b { font-weight: 550; }
  .due { display: inline-block; margin-left: 8px; font-size: 12px; font-weight: 600; color: var(--text-secondary); background: var(--surface-3); border-radius: 999px; padding: 1px 8px; white-space: nowrap; }
  .due.close { color: var(--bad); }
  .acts { display: flex; gap: 6px; flex-wrap: wrap; justify-content: flex-end; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .dismissed b { color: var(--text-secondary); font-weight: 500; }
  /* Phone: the buttons go under the text, which keeps the full width. */
  @media (max-width: 640px) {
    li { grid-template-columns: 12px minmax(0, 1fr); align-items: start; row-gap: 6px; }
    .dot { margin-top: 5px; }
    .acts { grid-column: 2; justify-content: flex-start; }
  }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); }
</style>
