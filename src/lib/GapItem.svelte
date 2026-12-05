<script lang="ts">
  // Une ligne « ce qu'il manque » : quoi, pourquoi ça compte, où le compléter.
  import type { DataGap, GapFix } from "./api";
  import { WEIGHTS } from "./gaps.svelte";

  let {
    gap,
    onFix,
    onDismiss,
    dismissed = false,
  }: { gap: DataGap; onFix: (f: GapFix) => void; onDismiss: () => void; dismissed?: boolean } = $props();
</script>

<li class:dismissed>
  <span class="dot {gap.weight}" title={WEIGHTS[gap.weight]} aria-hidden="true"></span>
  <div class="text">
    <b>{gap.title}</b>
    <span class="sr-only"> ({WEIGHTS[gap.weight]})</span>
    <div class="muted small">{gap.why}</div>
  </div>
  <span class="acts">
    {#if dismissed}
      <button class="btn ghost small" onclick={onDismiss}>Rétablir</button>
    {:else}
      {#if gap.area === "echeances"}
        <button class="btn ghost small" title="Ne plus le rappeler cette fois-ci (il reviendra à la prochaine échéance)" onclick={onDismiss}>C'est fait</button>
      {:else if gap.dismissable !== false}
        <button class="btn ghost small" title="Ne concerne pas ma situation : ne plus le signaler" onclick={onDismiss}>Ignorer</button>
      {/if}
      {#if gap.fix}<button class="btn small" onclick={() => onFix(gap.fix!)}>{gap.fix.label}</button>{/if}
    {/if}
  </span>
</li>

<style>
  li { display: grid; grid-template-columns: 12px 1fr auto; gap: 10px; align-items: center; padding: 9px 0; border-top: 1px solid var(--border); }
  li:first-child { border-top: none; }
  .dot { width: 9px; height: 9px; border-radius: 50%; background: var(--text-muted); }
  .dot.essentiel { background: var(--bad); }
  .dot.utile { background: var(--warn); }
  .dot.bonus { background: var(--text-muted); }
  .text { min-width: 0; }
  .text b { font-weight: 550; }
  .acts { display: flex; gap: 6px; flex-wrap: wrap; justify-content: flex-end; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .dismissed b { color: var(--text-secondary); font-weight: 500; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); }
</style>
