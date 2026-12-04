<script lang="ts">
  import { helpFor, type HelpCtx, type HelpKey, type HelpEntry } from "./help";

  /**
   * Petit « ? » à côté d'un libellé : un clic (ou Entrée) affiche l'explication du champ,
   * un exemple chiffré et où trouver l'information. Le texte vient du catalogue unique `help.ts`.
   */
  let { topic, ctx = {}, entry = null, label = "" }: { topic?: HelpKey; ctx?: HelpCtx; entry?: HelpEntry | null; label?: string } = $props();

  const h = $derived(entry ?? (topic ? helpFor(topic, ctx) : null));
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
  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && open) {
      e.stopPropagation();
      open = false;
      btn?.focus();
    }
  }
  function outside(e: MouseEvent) {
    if (open && btn && !btn.contains(e.target as Node) && !(e.target as HTMLElement).closest?.(`#${id}`)) open = false;
  }
</script>

<svelte:window onmousedown={outside} onkeydown={onKey} onresize={() => (open = false)} />

{#if h}
  <button
    bind:this={btn}
    type="button"
    class="help"
    aria-label={`Aide : ${label || h.title || "ce champ"}`}
    aria-expanded={open}
    aria-controls={id}
    onclick={toggle}>?</button>
  {#if open}
    <div {id} class="bubble" role="note" class:above={pos.above} style:top="{pos.top}px" style:left="{pos.left}px">
      {#if h.title}<strong>{h.title}</strong>{/if}
      <p>{h.text}</p>
      {#if h.example}<p class="ex"><span>Exemple</span> {h.example}</p>{/if}
      {#if h.where}<p class="where"><span>Où le trouver</span> {h.where}</p>{/if}
    </div>
  {/if}
{/if}

<style>
  .help {
    display: inline-grid;
    place-items: center;
    width: 16px;
    height: 16px;
    margin-left: 6px;
    padding: 0;
    border-radius: 50%;
    border: 1px solid var(--border);
    background: var(--surface-3);
    color: var(--text-secondary);
    font-size: 10px;
    font-weight: 700;
    line-height: 1;
    cursor: help;
    vertical-align: 1px;
  }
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
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-secondary);
  }
  .ex, .where { padding-top: 6px; border-top: 1px solid var(--border); }
</style>
