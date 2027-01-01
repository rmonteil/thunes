<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { helpFor, type HelpCtx, type HelpKey, type HelpEntry } from "./help";
  import { checkedOn, sourcesOf } from "./sources";

  /**
   * Small « ? » next to a label: a click (or Enter) shows the field's explanation,
   * a worked example and where to find the information. The text comes from the single `help.ts` catalog.
   */
  let { topic, ctx = {}, entry = null, label = "" }: { topic?: HelpKey; ctx?: HelpCtx; entry?: HelpEntry | null; label?: string } = $props();

  const h = $derived(entry ?? (topic ? helpFor(topic, ctx) : null));
  const sources = $derived(sourcesOf(h?.source));
  let open = $state(false);
  let btn: HTMLButtonElement | undefined = $state();
  let pos = $state({ top: 0, left: 0, above: false });
  const id = `help-${Math.random().toString(36).slice(2, 9)}`;

  function toggle(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    if (!open && btn) {
      const r = btn.getBoundingClientRect();
      const width = 320;
      const left = Math.max(8, Math.min(r.left - 12, window.innerWidth - width - 8));
      const above = r.bottom + 220 > window.innerHeight;
      pos = { top: above ? r.top - 6 : r.bottom + 6, left, above };
    }
    open = !open;
  }
  // Capture phase: Escape closes the bubble without closing the dialog that contains it.
  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && open) {
      e.preventDefault();
      e.stopPropagation();
      open = false;
      btn?.focus();
    }
  }
  function outside(e: MouseEvent) {
    if (open && btn && !btn.contains(e.target as Node) && !(e.target as HTMLElement).closest?.(`#${id}`)) open = false;
  }
</script>

<svelte:window
  onmousedown={outside}
  onkeydowncapture={onKey}
  onresize={() => (open = false)}
  onscrollcapture={() => (open = false)}
  onwheel={() => (open = false)} />

{#if h}
  <button
    bind:this={btn}
    type="button"
    class="help"
    aria-label={`Aide : ${label || h.title || "ce champ"}`}
    aria-expanded={open}
    aria-controls={id}
    onclick={toggle}
    onfocusout={(e) => {
      if (open && !(e.relatedTarget as HTMLElement | null)?.closest?.(`#${id}`)) open = false;
    }}>?</button>
  {#if open}
    <div {id} class="bubble" role="dialog" aria-label={h.title || label || "Aide"} class:above={pos.above} style:top="{pos.top}px" style:left="{pos.left}px">
      {#if h.title}<strong>{h.title}</strong>{/if}
      <p>{h.text}</p>
      {#if h.more}<details class="more"><summary>Cas particuliers</summary><p>{h.more}</p></details>{/if}
      {#if h.example}<p class="ex"><span>Exemple</span> {h.example}</p>{/if}
      {#if h.where}<p class="where"><span>Où le trouver</span> {h.where}</p>{/if}
      {#if sources.length}
        <div class="src">
          <span>{sources.length > 1 ? "Sources officielles, vérifiées" : "Source officielle, vérifiée"} le {checkedOn(sources)}</span>
          {#each sources as s (s.id)}
            <button type="button" class="srclink" title={s.url} onclick={() => openUrl(s.url).catch(() => {})}>{s.label}<small>{s.site} ↗</small></button>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
{/if}

<style>
  .help {
    display: inline-grid;
    place-items: center;
    width: 18px;
    height: 18px;
    margin-left: 6px;
    position: relative;
    padding: 0;
    border-radius: 50%;
    border: 1px solid var(--border);
    background: var(--surface-3);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 700;
    line-height: 1;
    cursor: help;
    vertical-align: 1px;
  }
  /* 26 px clickable area around the circle */
  .help::after { content: ""; position: absolute; inset: -4px; }
  .help:hover, .help[aria-expanded="true"] { color: var(--text-primary); border-color: var(--accent); }
  .bubble {
    position: fixed;
    z-index: 100;
    width: 320px;
    padding: 12px 14px;
    border-radius: var(--radius-sm);
    background: var(--surface-3);
    border: 1px solid var(--border);
    box-shadow: var(--shadow);
    color: var(--text-primary);
    font-size: 12.5px;
    line-height: 1.5;
    display: flex;
    flex-direction: column;
    gap: 6px;
    text-align: left;
    white-space: normal;
    font-weight: 400;
  }
  .bubble.above { transform: translateY(-100%); }
  .bubble p { margin: 0; }
  .bubble span {
    display: block;
    font-size: 12px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-secondary);
  }
  .ex, .where, .src { padding-top: 6px; border-top: 1px solid var(--border); }
  .src { display: flex; flex-direction: column; gap: 4px; }
  .srclink {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    background: none;
    border: none;
    padding: 0;
    color: var(--link);
    font: inherit;
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
  }
  .srclink:hover { text-decoration: underline; }
  .srclink:focus-visible { outline: 2px solid var(--link); outline-offset: 2px; }
  .srclink small { font-size: 12px; color: var(--text-secondary); }
</style>
