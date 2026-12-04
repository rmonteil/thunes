<script lang="ts">
  // Retour visuel pendant qu'on glisse des fichiers au-dessus de la fenêtre,
  // et message si un dépôt est refusé.
  import { drop } from "./drop.svelte";

  let { canImport }: { canImport: boolean } = $props();
</script>

{#if drop.dragging}
  <div class="frame" aria-hidden="true"></div>
  <div class="hint" role="status">
    {#if drop.target}
      Relâche pour importer <b>{drop.target}</b>
    {:else if canImport}
      Relâche n'importe où pour importer : relevés, exports crypto, bulletins… ou vise une zone en pointillés
    {:else}
      Vise la zone en pointillés
    {/if}
  </div>
{/if}
{#if drop.message}
  <div class="toast" role="alert">
    {drop.message}
    <button class="x" onclick={() => (drop.message = "")} aria-label="Fermer">✕</button>
  </div>
{/if}

<style>
  .frame {
    position: fixed;
    inset: 6px;
    border: 2px dashed color-mix(in srgb, var(--accent) 60%, transparent);
    border-radius: 14px;
    pointer-events: none;
    z-index: 1000;
  }
  .hint, .toast {
    position: fixed;
    left: 50%;
    bottom: 24px;
    transform: translateX(-50%);
    max-width: min(640px, 90vw);
    padding: 10px 16px;
    border-radius: 999px;
    background: var(--accent-fill);
    color: #fff;
    box-shadow: 0 6px 24px rgb(0 0 0 / 0.25);
    pointer-events: none;
    z-index: 1001;
    text-align: center;
    font-size: 0.95rem;
  }
  .toast {
    background: var(--surface-2);
    color: var(--text-primary);
    border: 1px solid var(--warn);
    border-radius: 12px;
    pointer-events: auto;
    display: flex;
    gap: 12px;
    align-items: center;
  }
  .x {
    background: none;
    border: 0;
    color: inherit;
    cursor: pointer;
  }
</style>
