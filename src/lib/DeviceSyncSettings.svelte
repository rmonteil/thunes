<script lang="ts">
  // Réglages › Sécurité: the same vault on several devices through a copy
  // in a folder synced by the user's own service (no Thunes server).
  import { onMount } from "svelte";
  import { api, errorMessage } from "./api";
  import { deviceSync, keepThis, startDeviceSync, syncedAt, takeOther } from "./deviceSync.svelte";
  import Help from "./Help.svelte";
  import { DEVICE_SYNC_HELP } from "./help";
  import { mobile, os } from "./platform";

  let msg = $state("");
  let error = $state("");
  let busy = $state(false);
  let confirmUnlink = $state(false);

  onMount(startDeviceSync);

  const view = $derived(deviceSync.view);
  const linked = $derived(!!view && view.phase !== "off");

  async function run(f: () => Promise<void>) {
    busy = true;
    msg = error = "";
    try {
      await f();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  const link = () =>
    run(async () => {
      const v = await api.deviceSyncLink();
      if (v) {
        deviceSync.view = v;
        msg = "✓ Copie enregistrée. Ouvre-la maintenant sur ton autre appareil (« Ouvrir mon coffre depuis un autre appareil »).";
      }
    });
  const now = () =>
    run(async () => {
      deviceSync.view = await api.deviceSyncNow();
      if (deviceSync.view.phase === "up_to_date") msg = "✓ La copie est à jour.";
    });
  const unlink = () =>
    run(async () => {
      deviceSync.view = await api.deviceSyncUnlink();
      confirmUnlink = false;
      msg = "✓ Ce coffre n'est plus synchronisé. La copie est restée à sa place : supprime-la toi-même si tu n'en as plus besoin.";
    });

  const STATE: Record<string, string> = {
    up_to_date: "À jour",
    pending: "Modifications en cours d'envoi",
    offline: "Copie inaccessible pour l'instant",
    remote_newer: "Nouvelle version venue d'un autre appareil",
    conflict: "Modifié des deux côtés : à toi de choisir",
  };
</script>

<h4 id="synchro" class="anchor">Synchroniser entre appareils <Help entry={DEVICE_SYNC_HELP} /></h4>
{#if !linked}
  <p class="muted small">
    Pour retrouver ce coffre sur {mobile ? "ton ordinateur" : "ton téléphone ou un autre ordinateur"}, Thunes peut en garder une copie chiffrée
    dans un dossier que tu synchronises toi-même ({mobile ? "Google Drive, Dropbox, OneDrive…" : "Google Drive, Dropbox, OneDrive, Nextcloud, Syncthing…"}).
    Facultatif : sans cela, tes données ne quittent jamais {mobile ? "ce téléphone" : "cet ordinateur"}.
  </p>
  <!-- Steps and advice on demand (audit v19, R11). -->
  <details class="more"><summary>Comment ça marche</summary>
  <ol class="steps small muted">
    {#if mobile}
      <li>Touche le bouton ci-dessous et choisis ton service de stockage dans la liste d'Android (Google Drive y apparaît s'il est installé).</li>
    {:else}
      <li>Choisis un dossier synchronisé par ton service (par exemple le dossier Google Drive ou Dropbox de ton ordinateur).</li>
    {/if}
    <li>Sur l'autre appareil, à l'ouverture de Thunes : « Ouvrir mon coffre depuis un autre appareil », choisis ce fichier, tape ton mot de passe.</li>
    <li>Ensuite, chaque appareil reprend la dernière version tout seul.</li>
  </ol>
  {#if os === "linux"}
    <p class="small muted">Sous Ubuntu, Google Drive n'a pas d'application officielle (et GNOME a retiré son accès dans Fichiers en 2026) :
      l'outil gratuit rclone peut l'afficher comme un dossier. Plus simple : Dropbox, Nextcloud ou Syncthing, qui ont une application pour Ubuntu et pour Android.</p>
  {/if}
  <p class="small muted">Ton fichier sera stocké chez ce service, chiffré : un mot de passe long (une phrase de 4 mots ou plus) le protège même
    si ce compte était piraté. Et garde aussi des sauvegardes : une erreur faite sur un appareil part sur l'autre.</p>
  </details>
  <div class="row-actions">
    <button class="btn primary" disabled={busy} onclick={link}>{busy ? "Enregistrement…" : "Choisir où garder la copie…"}</button>
  </div>
{:else if view}
  <p class="small">
    <b>{STATE[view.phase] ?? ""}</b>{#if view.last_sync}{" "}· dernier échange le {syncedAt(view.last_sync)}{/if}
  </p>
  <p class="muted small">
    Copie : <code>{view.location ?? view.label}</code> <Help entry={{ text: `Thunes y écrit tes modifications moins d'une minute après les avoir faites (tout de suite quand tu quittes ${mobile ? "l'app" : "Thunes"} ou verrouilles le coffre), et la relit à l'ouverture puis toutes les 20 secondes.` }} />
    {#if view.phase === "offline" && view.message}<br /><span class="warn">{view.message}</span>{/if}
  </p>
  {#if view.phase === "remote_newer"}
    <div class="row-actions"><button class="btn primary" disabled={deviceSync.busy} onclick={() => takeOther(false)}>Mettre à jour ce coffre</button></div>
  {:else if view.phase === "conflict"}
    <div class="row-actions">
      <button class="btn primary" disabled={deviceSync.busy} onclick={keepThis}>Garder la version de cet appareil</button>
      <button class="btn" disabled={deviceSync.busy} onclick={() => takeOther(true)}>Prendre celle de l'autre appareil</button>
    </div>
  {/if}
  <div class="row-actions">
    <button class="btn" disabled={busy} onclick={now}>Synchroniser maintenant</button>
    {#if confirmUnlink}
      <button class="btn danger" disabled={busy} onclick={unlink}>Oui, arrêter</button>
      <button class="btn ghost" onclick={() => (confirmUnlink = false)}>Annuler</button>
    {:else}
      <button class="btn ghost" onclick={() => (confirmUnlink = true)}>Arrêter la synchronisation</button>
    {/if}
  </div>
  {#if confirmUnlink}<p class="small muted">Ce coffre restera sur {mobile ? "ce téléphone" : "cet ordinateur"} et la copie là où elle est, mais ils ne s'échangeront plus rien.</p>{/if}
{/if}
{#if deviceSync.error}<p class="error small">{deviceSync.error}</p>{/if}
{#if msg}<p class="small ok">{msg}</p>{/if}
{#if error}<p class="error small">{error}</p>{/if}

<style>
  .anchor { scroll-margin-top: 16px; }
  h4 { font-size: 13px; margin: 10px 0 0; display: flex; align-items: center; gap: 6px; }
  p { margin: 0; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .ok { color: var(--good); }
  .warn { color: var(--warn, var(--bad)); }
  .error { color: var(--bad); }
  .steps { margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 2px; }
  .row-actions { display: flex; gap: 8px; flex-wrap: wrap; }
  code { word-break: break-all; }
</style>
