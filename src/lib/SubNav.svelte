<script lang="ts">
  // Pages of the current section as a strip of tabs under the title, whenever
  // the full menu is not on screen (rail ≤ 1100 px, phone). It replaces the
  // breadcrumb there. Audit audit-v18-responsive R2.
  import { SECTIONS, SETTINGS, visibleSubs, type Household } from "./pages";
  import { go, nav, tabOf } from "./nav.svelte";
  import { menu } from "./menu.svelte";
  import { work } from "./drafts.svelte";

  let { household }: { household: Household | null } = $props();

  const section = $derived(nav.view === "reglages" ? SETTINGS : SECTIONS.find((s) => s.view === nav.view));
  const current = $derived(section ? tabOf(section.view) : null);
  const subs = $derived(section ? visibleSubs(section, household, menu.showAll, current) : []);

  let strip: HTMLElement | undefined = $state();
  // The current tab is always visible, even at the end of a long strip.
  $effect(() => {
    void current;
    const on = strip?.querySelector<HTMLElement>("[aria-current='page']");
    if (on && strip) strip.scrollLeft = Math.max(0, on.offsetLeft - (strip.clientWidth - on.offsetWidth) / 2);
  });
</script>

{#if section && subs.length > 1}
  <nav class="subnav" aria-label="Pages de {section.label}" bind:this={strip}>
    {#each subs as sub (sub.tab)}
      <button class:on={current === sub.tab} aria-current={current === sub.tab ? "page" : undefined} onclick={() => go(section.view, sub.tab)}>
        {sub.label}{#if sub.tab === "operations" && work.reviews}<span class="count">{work.reviews}</span>{/if}
      </button>
    {/each}
  </nav>
{/if}

<style>
  .subnav { display: none; }
  @media (max-width: 1100px) {
    .subnav {
      display: flex; gap: 6px; overflow-x: auto; scrollbar-width: none; margin: 0 -4px; padding: 2px 4px;
      /* A fade on the edges says the strip goes on. */
      mask-image: linear-gradient(to right, transparent 0, #000 8px, #000 calc(100% - 24px), transparent);
      -webkit-mask-image: linear-gradient(to right, transparent 0, #000 8px, #000 calc(100% - 24px), transparent);
    }
    .subnav::-webkit-scrollbar { display: none; }
    button {
      flex: none; display: inline-flex; align-items: center; gap: 6px; white-space: nowrap;
      border: 1px solid var(--border); background: var(--surface-1); color: var(--text-secondary);
      border-radius: 999px; padding: 6px 14px; min-height: 36px; font: inherit; font-size: 14px; cursor: pointer;
    }
    button:hover:not(.on) { color: var(--text-primary); }
    button.on { background: var(--accent-soft); border-color: color-mix(in srgb, var(--accent) 45%, transparent); color: var(--text-primary); font-weight: 600; }
    .count { font-size: 11px; font-weight: 600; min-width: 18px; padding: 0 5px; border-radius: 9px; background: var(--accent-fill); color: #fff; line-height: 17px; text-align: center; }
  }
  @media (pointer: coarse) and (max-width: 1100px) { button { min-height: 40px; } }
</style>
