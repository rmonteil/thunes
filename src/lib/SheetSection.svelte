<script lang="ts" module>
  const KEY = "thunes.sheet.sections";
  function readSaved(): Record<string, boolean> {
    try {
      return JSON.parse(localStorage.getItem(KEY) ?? "{}");
    } catch {
      return {};
    }
  }
  function save(id: string, open: boolean) {
    try {
      localStorage.setItem(KEY, JSON.stringify({ ...readSaved(), [id]: open }));
    } catch {
      /* storage unavailable: the state is simply not remembered */
    }
  }
</script>

<script lang="ts">
  // Section of a detail sheet (account, property, loan): a titled card, with actions to
  // the right of the title and, if `collapsible`, a collapsed state that shows a one-line summary.
  // The collapsed state is remembered per section (`id`) from one opening of the sheet to the next.
  import { untrack, type Snippet } from "svelte";

  let {
    title,
    summary = "",
    id = "",
    collapsible = false,
    open = $bindable(true),
    tone = "default",
    actions,
    children,
  }: {
    title: string;
    summary?: string;
    id?: string;
    collapsible?: boolean;
    open?: boolean;
    tone?: "default" | "warn";
    actions?: Snippet;
    children: Snippet;
  } = $props();

  // Remembered preference, read once at creation (an opening forced by the sheet takes precedence afterwards).
  untrack(() => {
    if (collapsible && id) {
      const saved = readSaved()[id];
      if (saved !== undefined) open = saved;
    }
  });
  function toggle() {
    open = !open;
    if (id) save(id, open);
  }
  const bodyId = `sheet-${Math.random().toString(36).slice(2, 9)}`;
</script>

<section class="sheet-section" class:closed={collapsible && !open} class:warn={tone === "warn"} data-section={id || undefined}>
  <div class="sheet-head">
    {#if collapsible}
      <button type="button" class="sheet-toggle" aria-expanded={open} aria-controls={bodyId} onclick={toggle}>
        <span class="chev" aria-hidden="true">{open ? "▾" : "▸"}</span>
        <span class="sheet-title">{title}</span>
        {#if !open && summary}<span class="sheet-summary">{summary}</span>{/if}
      </button>
    {:else}
      <h3 class="sheet-title">{title}</h3>
      {#if summary}<span class="sheet-summary">{summary}</span>{/if}
    {/if}
    {#if actions && (open || !collapsible)}<div class="sheet-actions">{@render actions()}</div>{/if}
  </div>
  {#if open || !collapsible}
    <div class="sheet-body" id={bodyId}>{@render children()}</div>
  {/if}
</section>

<style>
  .sheet-section {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-1);
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    flex: none;
  }
  .sheet-section.closed { padding-block: 10px; background: var(--surface-2); }
  .sheet-section.warn { border-color: var(--warn); }
  .sheet-head { display: flex; align-items: center; gap: 8px; min-height: 24px; }
  .sheet-title { font-size: 14px; font-weight: 600; color: var(--text-primary); margin: 0; white-space: nowrap; }
  .sheet-summary { font-size: 12px; color: var(--text-secondary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .sheet-toggle {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 8px;
    background: none;
    border: 0;
    padding: 0;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .sheet-toggle:hover .sheet-title { color: var(--link); }
  .sheet-toggle .sheet-summary { margin-left: auto; padding-left: 8px; }
  .chev { width: 12px; color: var(--text-muted); font-size: 12px; flex: none; }
  .sheet-head > h3 + .sheet-summary { flex: 1; padding-top: 1px; }
  .sheet-actions { margin-left: auto; display: flex; gap: 4px; align-items: center; flex: none; }
  .sheet-actions :global(.btn) { padding: 2px 10px; font-size: 12px; min-height: 0; }
  .sheet-body { display: flex; flex-direction: column; gap: 8px; }
</style>
