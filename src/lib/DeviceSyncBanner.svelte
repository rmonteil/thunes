<script lang="ts">
  // Banner shown on every page when the synced copy needs the user: a newer
  // version written by another device, or changes on both sides (conflict).
  import { deviceSync, keepThis, takeOther } from "./deviceSync.svelte";
  import Help from "./Help.svelte";
  import { DEVICE_SYNC_HELP } from "./help";

  const phase = $derived(deviceSync.view?.phase ?? "off");
</script>

{#if phase === "remote_newer"}
  <div class="banner info" role="status">
    <p><b>Ton coffre a été modifié sur un autre appareil.</b> Mets-le à jour ici pour voir ces changements.</p>
    <div class="actions">
      <button class="btn primary small" disabled={deviceSync.busy} onclick={() => takeOther(false)}>
        {deviceSync.busy ? "Mise à jour…" : "Mettre à jour"}</button>
    </div>
    {#if deviceSync.error}<p class="error">{deviceSync.error}</p>{/if}
  </div>
{:else if phase === "conflict"}
  <div class="banner warn" role="alert">
    <p><b>Ce coffre a changé ici et sur un autre appareil.</b> Choisis la version qui continue : l'autre est gardée comme
      coffre à part, que tu retrouves à l'ouverture de Thunes. <Help entry={DEVICE_SYNC_HELP} /></p>
    <div class="actions">
      <button class="btn primary small" disabled={deviceSync.busy} onclick={keepThis}>Garder celle de cet appareil</button>
      <button class="btn small" disabled={deviceSync.busy} onclick={() => takeOther(true)}>Prendre celle de l'autre appareil</button>
    </div>
    {#if deviceSync.error}<p class="error">{deviceSync.error}</p>{/if}
  </div>
{/if}

<style>
  .banner {
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px 16px;
    border: 1px solid var(--border); border-radius: 10px; padding: 10px 14px; background: var(--surface-1); font-size: 13.5px;
  }
  .banner.info { border-color: color-mix(in srgb, var(--accent) 50%, var(--border)); }
  .banner.warn { border-color: color-mix(in srgb, var(--warn, #c80) 60%, var(--border)); }
  .banner p { margin: 0; flex: 1 1 280px; line-height: 1.45; }
  .actions { display: flex; gap: 8px; flex-wrap: wrap; }
  .error { color: var(--bad); flex-basis: 100%; }
</style>
