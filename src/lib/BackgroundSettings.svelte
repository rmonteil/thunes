<script lang="ts">
  // Réglages › Rappels et arrière-plan : notifications, icône de la barre
  // système, synchro automatique et lancement à l'ouverture de session.
  // Les rappels eux-mêmes viennent de « Ce qu'il manque » (une seule liste).
  import { onMount } from "svelte";
  import { api, errorMessage, type BackgroundPrefs, type BackgroundView } from "./api";
  import { ago, date } from "./format";
  import { openGaps } from "./nav.svelte";

  let view = $state<BackgroundView | null>(null);
  let error = $state("");
  let note = $state("");
  let busy = $state(false);

  onMount(load);

  async function load() {
    try {
      view = await api.backgroundSettings();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function save(change: Partial<BackgroundPrefs>) {
    if (!view) return;
    error = "";
    note = "";
    try {
      view = await api.setBackgroundSettings({ ...view.prefs, ...change });
      if (change.tray && !view.tray_available) {
        error = "L'icône n'a pas pu être créée : la bibliothèque AppIndicator manque. Sous Ubuntu : sudo apt install libayatana-appindicator3-1, puis relance Thunes.";
      }
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function autostart(enabled: boolean) {
    if (!view) return;
    busy = true;
    error = "";
    try {
      view.autostart = await api.setAutostart(enabled);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  async function test() {
    note = "";
    try {
      await api.testReminder();
      note = "Notification envoyée. Si rien n'apparaît, vérifie que les notifications de Thunes sont autorisées dans les paramètres d'Ubuntu (Notifications).";
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<section class="card">
  <h3>Rappels</h3>
  <p class="muted small">
    Thunes te prévient par une notification du bureau quand une échéance approche : versement PER avant le 31 décembre,
    déclaration de revenus et des cryptos au printemps, 8 ans d'une assurance vie ou 5 ans d'un PEA, accord bancaire à
    renouveler, relevés à importer, sauvegarde à refaire, travail commencé à reprendre. Pas de notification la nuit (21 h – 8 h),
    et un même rappel au plus tous les 14 jours.
  </p>
  {#if view}
    <label class="check">
      <input type="checkbox" checked={view.prefs.reminders} onchange={(e) => save({ reminders: e.currentTarget.checked })} />
      <span>M'envoyer des rappels
        {#if view.prefs.reminders && view.next_reminder}<span class="muted small"> · prochain prévu le {date(view.next_reminder)}</span>{/if}
      </span>
    </label>
    <p class="muted small">
      La liste des rappels est celle de <button class="link" onclick={openGaps}>« Ce qu'il manque »</button>, rubrique « À faire bientôt » :
      « C'est fait » ou « Ignorer » sur un point arrête aussi son rappel.
    </p>
    <div><button class="btn small" onclick={test}>Envoyer une notification d'essai</button></div>
  {/if}
</section>

<section class="card">
  <h3>Quand la fenêtre est fermée</h3>
  {#if view}
    <label class="check">
      <input type="checkbox" checked={view.prefs.tray} onchange={(e) => save({ tray: e.currentTarget.checked })} />
      <span>Garder Thunes dans la barre système
        <span class="muted small block">Fermer la fenêtre ne quitte plus Thunes : l'icône en haut de l'écran la rouvre, synchronise, verrouille ou quitte.</span>
      </span>
    </label>
    <label class="check" class:off={!view.prefs.tray}>
      <input type="checkbox" checked={view.prefs.background_sync} disabled={!view.prefs.tray}
        onchange={(e) => save({ background_sync: e.currentTarget.checked })} />
      <span>Synchroniser mes comptes en arrière-plan
        <span class="muted small block">
          Toutes les
          <select class="input inline" value={view.prefs.sync_hours} disabled={!view.prefs.tray || !view.prefs.background_sync}
            onchange={(e) => save({ sync_hours: Number(e.currentTarget.value) })}>
            <option value={6}>6 heures</option>
            <option value={12}>12 heures</option>
            <option value={24}>24 heures</option>
          </select>
          (les banques limitent à 4 synchros par jour quand tu n'es pas devant l'écran).
          {#if view.last_auto_sync}Dernière : {ago(view.last_auto_sync)}.{/if}
        </span>
      </span>
    </label>
    <div class="explain">
      <b>Et le coffre chiffré ?</b>
      {#if view.prefs.tray && view.prefs.background_sync}
        Pour synchroniser et te donner le détail des rappels, Thunes garde le coffre ouvert tant qu'il tourne, fenêtre fermée
        comprise, comme quand la fenêtre est ouverte. Il se referme quand tu quittes Thunes, quand tu choisis « Verrouiller le coffre »
        dans l'icône, et à chaque redémarrage de l'ordinateur.
      {:else}
        Fermer la fenêtre verrouille le coffre. Thunes ne peut alors plus rien lire : il te dira seulement « un rappel t'attend »,
        sans le sujet, jusqu'à ce que tu le rouvres avec ton mot de passe.
      {/if}
      Coffre verrouillé, Thunes ne garde en clair que les dates des prochains rappels, sans sujet ni montant.
    </div>
  {/if}
</section>

<section class="card">
  <h3>Au démarrage de l'ordinateur</h3>
  {#if view}
    <label class="check">
      <input type="checkbox" checked={view.autostart} disabled={busy} onchange={(e) => autostart(e.currentTarget.checked)} />
      <span>Lancer Thunes à l'ouverture de ma session
        <span class="muted small block">
          Il démarre discrètement dans la barre système, coffre verrouillé : les rappels arrivent (sans leur sujet), la synchro
          reprend dès que tu saisis ton mot de passe.
        </span>
      </span>
    </label>
  {/if}
  {#if note}<p class="ok small">{note}</p>{/if}
  {#if error}<p class="error small">{error}</p>{/if}
</section>

<style>
  .card { display: flex; flex-direction: column; gap: 10px; }
  h3 { font-size: 15px; margin: 0; }
  p { margin: 0; }
  .check { display: flex; gap: 8px; align-items: flex-start; font-size: 14px; cursor: pointer; }
  .check input { margin-top: 3px; }
  .check.off { opacity: 0.6; }
  .block { display: block; margin-top: 2px; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .inline { display: inline-block; width: auto; height: auto; min-height: 0; padding: 1px 4px; font-size: 12px; line-height: 1.4; vertical-align: baseline; }
  .explain { font-size: 13px; color: var(--text-secondary); background: var(--surface-2, transparent); border-left: 3px solid var(--border); padding: 8px 12px; }
  .link { background: none; border: none; padding: 0; color: var(--accent); cursor: pointer; font: inherit; text-decoration: underline; }
</style>
