<script lang="ts">
  // Où en est le brouillon de l'écran : l'utilisateur sait toujours qu'il peut
  // fermer sans rien perdre.
  import type { DraftKeeper } from "./drafts.svelte";

  let {
    keeper,
    onDiscard = null,
    what = "ta saisie",
  }: {
    keeper: DraftKeeper<unknown>;
    /** « Repartir de zéro » : l'écran retire le brouillon et se réinitialise. */
    onDiscard?: (() => void) | null;
    what?: string;
  } = $props();

  let confirm = $state(false);
  const time = (iso: string | null) => {
    if (!iso) return "";
    const d = new Date(iso);
    const today = new Date().toDateString() === d.toDateString();
    const hm = d.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
    return today ? `à ${hm}` : `le ${d.toLocaleDateString("fr-FR", { day: "numeric", month: "short" })} à ${hm}`;
  };
  function discard() {
    if (!confirm) {
      confirm = true;
      setTimeout(() => (confirm = false), 4000);
      return;
    }
    confirm = false;
    onDiscard?.();
  }
</script>

<div class="saved {keeper.status}" role="status" aria-live="polite">
  {#if keeper.status === "error"}
    <span class="dot">!</span>
    <span>Brouillon non enregistré : {keeper.error}</span>
  {:else if keeper.status === "saving"}
    <span class="dot">…</span><span>Enregistrement du brouillon…</span>
  {:else if keeper.exists}
    <span class="dot">✓</span>
    <span>
      {#if keeper.restoredAt}
        <b>Repris là où tu t'étais arrêté</b> (brouillon {time(keeper.restoredAt)}).
      {:else}
        <b>Brouillon enregistré {time(keeper.savedAt)}.</b>
      {/if}
      Tu peux fermer : tu reprendras ici, ou depuis « À reprendre ».
    </span>
  {:else}
    <span class="dot">✓</span>
    <span>Enregistrement automatique : {what} est gardée en brouillon dès la première modification.</span>
  {/if}
  {#if keeper.exists && onDiscard}
    <button type="button" class="discard" onclick={discard}>{confirm ? "Confirmer : tout effacer" : "Repartir de zéro"}</button>
  {/if}
</div>

<style>
  .saved { flex: 1; min-width: 0; display: flex; align-items: center; gap: 8px; font-size: 12px; color: var(--text-secondary); line-height: 1.4; }
  .dot { width: 16px; height: 16px; border-radius: 50%; display: grid; place-items: center; font-size: 10px; font-weight: 700; flex: none; background: var(--surface-3); color: var(--text-secondary); }
  .saved.saved .dot, .saved.idle .dot { background: var(--good); color: #fff; }
  .saved.idle .dot { opacity: 0.55; }
  .saved.error { color: var(--bad); }
  .saved.error .dot { background: var(--bad); color: #fff; }
  .discard { margin-left: auto; border: none; background: none; padding: 0; font: inherit; color: var(--text-secondary); text-decoration: underline; cursor: pointer; white-space: nowrap; }
  .discard:hover { color: var(--bad); }
</style>
