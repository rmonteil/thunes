<script lang="ts">
  // New Thunes version: a small pill at the top of the screen that
  // expands the release notes and the "Mettre à jour et redémarrer" (update and restart) button.
  // Never installs without that click.
  import { onMount } from "svelte";
  import { checkAtStartup, install, update } from "./update.svelte";
  import { updateButton, updateInstallNote, updateInstallingNote } from "./platform";

  let open = $state(false);

  onMount(checkAtStartup);

  const percent = $derived(update.total ? Math.min(100, Math.round((update.downloaded / update.total) * 100)) : null);

  function later() {
    open = false;
    update.dismissed = true;
  }
</script>

{#if update.available && (!update.dismissed || update.installing)}
  <div class="wrap">
    <button class="pill" onclick={() => (open = !open)} aria-expanded={open}
      title="Une nouvelle version de Thunes est prête">
      <span class="dot" aria-hidden="true"></span><span class="long">Nouvelle version</span><span class="short">Mise à jour</span>
    </button>
    {#if open}
      <div class="panel" role="dialog" aria-label="Nouvelle version de Thunes">
        <b>Thunes {update.available.version} est disponible</b>
        {#if update.available.notes}<p class="notes">{update.available.notes}</p>{/if}
        <p class="muted">
          Tes données restent dans ton coffre, rien n'est modifié. {updateInstallNote}
        </p>
        {#if update.installing}
          <p class="muted" aria-live="polite">
            {percent === null ? "Téléchargement…" : percent < 100 ? `Téléchargement… ${percent} %` : updateInstallingNote}
          </p>
        {/if}
        {#if update.error}<p class="error">{update.error}</p>{/if}
        <div class="actions">
          <button class="btn primary small" onclick={install} disabled={update.installing}>{updateButton}</button>
          <button class="btn ghost small" onclick={later} disabled={update.installing}>Plus tard</button>
        </div>
      </div>
    {/if}
  </div>
{/if}

<style>
  .wrap { position: relative; }
  .pill {
    display: inline-flex; align-items: center; gap: 6px; border: 1px solid var(--border); background: var(--surface-1);
    color: var(--text-secondary); border-radius: 999px; padding: 4px 10px; font-size: 12px; cursor: pointer; white-space: nowrap;
  }
  .pill:hover { color: var(--text); border-color: var(--accent); }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: var(--accent); }
  .panel {
    position: absolute; right: 0; top: calc(100% + 6px); z-index: 30; width: 340px; display: flex; flex-direction: column; gap: 8px;
    background: var(--surface-1); border: 1px solid var(--border); border-radius: 10px; padding: 14px; box-shadow: var(--shadow); font-size: 13px;
  }
  .panel p { margin: 0; }
  .notes { white-space: pre-line; max-height: 180px; overflow-y: auto; }
  .muted { color: var(--text-secondary); font-size: 12px; }
  .actions { display: flex; gap: 8px; flex-wrap: wrap; }
  .short { display: none; }
  /* Phone: a shorter button, so the top bar stays on one line, and the panel
     spans the screen under the bar instead of hanging off its left edge. */
  @media (max-width: 640px) {
    .long { display: none; }
    .short { display: inline; }
    .panel { position: fixed; left: 8px; right: 8px; top: 56px; bottom: auto; width: auto; max-height: calc(100% - 72px); overflow-y: auto; }
  }
</style>
