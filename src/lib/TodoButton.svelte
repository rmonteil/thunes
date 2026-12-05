<script lang="ts">
  // Pastille « À faire (n) », en haut de chaque page : la seule entrée vers les
  // échéances, le travail à reprendre et les données à compléter. Pendant la
  // lecture d'un import, elle montre aussi sa progression.
  import { onMount } from "svelte";
  import { refreshWork } from "./drafts.svelte";
  import { loadGaps } from "./gaps.svelte";
  import { nav, openTodo } from "./nav.svelte";
  import { todo } from "./todo.svelte";

  onMount(() => {
    refreshWork(true);
    loadGaps();
  });

  const label = $derived(
    todo.count
      ? `À faire : ${todo.count} point${todo.count > 1 ? "s" : ""} important${todo.count > 1 ? "s" : ""}${todo.reading ? ", lecture d'un import en cours" : ""}`
      : todo.reading ? "À faire : lecture d'un import en cours" : "À faire : rien d'urgent",
  );
</script>

<button class="pill" title={label} class:calm={!todo.count && !todo.reading} aria-expanded={nav.gapsOpen} aria-label={label}
  onclick={() => openTodo(todo.reading ? "reprendre" : null)}>
  {#if todo.reading}
    <span class="spin" aria-hidden="true"></span>
  {:else if todo.count}
    <span class="n" aria-hidden="true">{todo.count}</span>
  {:else}
    <span class="n ok" aria-hidden="true">✓</span>
  {/if}
  À faire
  {#if todo.reading && todo.reading.total > 1}<small class="prog" aria-hidden="true">{todo.reading.done}/{todo.reading.total}</small>{/if}
</button>

<style>
  .pill {
    display: inline-flex; align-items: center; gap: 8px; font: inherit; font-size: 13px; font-weight: 600; cursor: pointer; white-space: nowrap;
    border: 1px solid var(--accent); background: var(--accent-soft); color: var(--text-primary); border-radius: 999px; padding: 6px 12px 6px 6px;
  }
  .pill:hover { background: var(--accent); color: #fff; }
  .pill.calm { border-color: var(--border); background: var(--surface-1); color: var(--text-secondary); }
  .pill.calm:hover { background: var(--surface-3); color: var(--text-primary); }
  .n { min-width: 20px; height: 20px; border-radius: 999px; background: var(--accent); color: #fff; display: grid; place-items: center; font-size: 12px; padding: 0 5px; box-sizing: border-box; }
  .n.ok { background: var(--surface-3); color: var(--text-secondary); }
  .prog { font-size: 12px; font-weight: 500; font-variant-numeric: tabular-nums; }
  .spin { width: 16px; height: 16px; margin: 2px; border-radius: 50%; border: 2px solid var(--accent); border-right-color: transparent; animation: spin 900ms linear infinite; box-sizing: border-box; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation: none; } }
</style>
