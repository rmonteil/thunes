<script lang="ts">
  // Réglages › Préférences: notifications, system tray
  // icon, automatic sync and launch at login.
  // The reminders themselves come from « À faire » (a single list), configurable
  // per family.
  import { onMount } from "svelte";
  import { api, errorMessage, type BackgroundPrefs, type BackgroundView, type ReminderFamily, type RulesRefresh } from "./api";
  import { ago, date } from "./format";
  import { openTodo } from "./nav.svelte";
  import { appVersion } from "./version.svelte";
  import { check, install, update } from "./update.svelte";
  import { os, osName, updateInstallNote, thisDevice } from "./platform";

  const FAMILIES: { id: ReminderFamily; label: string; detail: string }[] = [
    { id: "echeances", label: "Échéances fiscales", detail: "Versement PER avant le 31 décembre, déclaration de revenus et des cryptos, URSSAF, TVA, nouvel avis d'impôt, 5 ans d'un PEA et 8 ans d'une assurance vie." },
    { id: "comptes", label: "Mes comptes", detail: "Découvert prévu, connexion bancaire en erreur ou pas synchronisée, accord bancaire à renouveler, relevés à importer." },
    { id: "sauvegarde", label: "Sauvegarde", detail: "Aucune sauvegarde, ou la dernière a plus d'un mois." },
    { id: "travaux", label: "Travaux à reprendre", detail: "Saisie ou import commencés, bulletins et factures lus à vérifier." },
    { id: "bilan", label: "Bilan du mois", detail: "Le 1er du mois, ton bilan du mois écoulé : patrimoine, dépenses, revenus, épargne et dépenses inhabituelles." },
  ];

  function toggleFamily(id: ReminderFamily, on: boolean) {
    if (!view) return;
    const muted = view.prefs.muted.filter((f) => f !== id);
    save({ muted: on ? muted : [...muted, id] });
  }

  let view = $state<BackgroundView | null>(null);
  let rules = $state<RulesRefresh | null>(null);
  let rulesBusy = $state(false);
  api.rulesRefresh(false).then((r) => (rules = r)).catch(() => {});
  async function checkRules() {
    rulesBusy = true;
    try {
      rules = await api.rulesRefresh(true);
    } catch (e) {
      rules = null;
      error = errorMessage(e);
    } finally {
      rulesBusy = false;
    }
  }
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
        error = os === "linux"
          ? "L'icône n'a pas pu être créée : la bibliothèque AppIndicator manque. Sous Ubuntu : sudo apt install libayatana-appindicator3-1, puis relance Thunes."
          : "L'icône n'a pas pu être créée : relance Thunes pour réessayer.";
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
      note = `Notification envoyée. Si rien n'apparaît, vérifie que les notifications de Thunes sont autorisées dans les paramètres ${os === "macos" ? "Système de macOS (Notifications)" : `de ${osName} (Notifications)`}.`;
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<section class="card">
  <h3>Rappels</h3>
  <p class="muted small">
    Thunes te prévient par une notification du bureau quand un point de « À faire » le mérite. Pas de notification la nuit
    (21 h – 8 h), et un même rappel au plus tous les 14 jours.
  </p>
  {#if view}
    <label class="check">
      <input type="checkbox" checked={view.prefs.reminders} onchange={(e) => save({ reminders: e.currentTarget.checked })} />
      <span>M'envoyer des rappels
        {#if view.prefs.reminders && view.next_reminder}<span class="muted small"> · prochain prévu le {date(view.next_reminder)}</span>{/if}
      </span>
    </label>
    <fieldset class="families" disabled={!view.prefs.reminders} class:off={!view.prefs.reminders}>
      <legend class="sr-only">Familles de rappels</legend>
      {#each FAMILIES as f (f.id)}
        {@const on = !view.prefs.muted.includes(f.id)}
        {@const next = view.next_by_family[f.id]}
        <label class="check">
          <input type="checkbox" checked={on} onchange={(e) => toggleFamily(f.id, e.currentTarget.checked)} />
          <span>{f.label}
            <span class="muted small block">{f.detail}</span>
            {#if on && view.prefs.reminders}
              <span class="muted small block">{next ? `Prochain rappel prévu le ${date(next)}.` : "Aucun rappel prévu dans les deux mois qui viennent."}</span>
            {/if}
          </span>
        </label>
      {/each}
    </fieldset>
    <p class="muted small">
      Les rappels reprennent les points de <button class="link" onclick={() => openTodo()}>« À faire »</button> :
      « C'est fait » ou « Ne me concerne pas » sur un point arrête aussi son rappel.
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

<section class="card" id="mises-a-jour">
  <h3>Mises à jour</h3>
  <p class="muted small">
    Version installée : {appVersion.value || "—"}. Thunes regarde au démarrage si une nouvelle version est sortie et te le signale
    en haut de l'écran. Rien n'est installé sans ton accord, et tes données ne quittent pas {thisDevice} : seul le numéro de
    version est demandé.
  </p>
  {#if view}
    <label class="check">
      <input type="checkbox" checked={view.prefs.check_updates} onchange={(e) => save({ check_updates: e.currentTarget.checked })} />
      <span>Me prévenir quand une nouvelle version sort</span>
    </label>
  {/if}
  <div class="row">
    <button class="btn small" onclick={() => check(true)} disabled={update.checking || update.installing}>
      {update.checking ? "Recherche…" : "Rechercher une mise à jour"}
    </button>
    {#if update.available}
      <button class="btn primary small" onclick={install} disabled={update.installing}>
        {update.installing ? "Mise à jour en cours…" : `Installer la version ${update.available.version} et redémarrer`}
      </button>
    {/if}
  </div>
  {#if update.available && !update.installing}
    <p class="muted small">{updateInstallNote}</p>
  {/if}
  {#if update.note}<p class="ok small">{update.note}</p>{/if}
  {#if update.error}<p class="error small">{update.error}</p>{/if}
</section>

<section class="card" id="taux-officiels">
  <h3>Taux et barèmes officiels</h3>
  <p class="muted small">
    Taux du Livret A et du LEP, plafond de la Sécurité sociale, barème de l'impôt : Thunes récupère chaque jour les chiffres
    publiés depuis sa dernière version (relus sur les sites officiels) et te prévient dans « À faire » quand l'un d'eux change.
    Seule cette liste de chiffres est téléchargée : rien de tes données ne part.
  </p>
  {#if rules}
    <p class="small">
      {rules.checked_on ? `Dernière vérification : ${date(rules.checked_on)}` : "Pas encore vérifié"}{rules.feed_updated ? ` · chiffres relus le ${date(rules.feed_updated)}` : ""}.
      {#if rules.changes.length}<b>{rules.changes.length} changement{rules.changes.length > 1 ? "s" : ""}</b> : <button class="bridge" onclick={() => openTodo("bientot")}>voir dans « À faire »</button>{/if}
    </p>
    {#if rules.error}<p class="error small">{rules.error}</p>{/if}
  {/if}
  <div class="row">
    <button class="btn small" onclick={checkRules} disabled={rulesBusy}>{rulesBusy ? "Vérification…" : "Vérifier maintenant"}</button>
  </div>
</section>

<style>
  .row { display: flex; gap: 8px; flex-wrap: wrap; }
  .card { display: flex; flex-direction: column; gap: 10px; }
  h3 { font-size: 15px; margin: 0; }
  p { margin: 0; }
  .check { display: flex; gap: 8px; align-items: flex-start; font-size: 14px; cursor: pointer; }
  .check input { margin-top: 3px; }
  .check.off { opacity: 0.6; }
  .families { border: none; margin: 0 0 0 24px; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  .families.off { opacity: 0.6; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); }
  .block { display: block; margin-top: 2px; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .inline { display: inline-block; width: auto; height: auto; min-height: 0; padding: 1px 22px 1px 6px; background-position: right 4px center; font-size: 12px; line-height: 1.4; vertical-align: baseline; }
  .explain { font-size: 13px; color: var(--text-secondary); background: var(--surface-2, transparent); border-left: 3px solid var(--border); padding: 8px 12px; }
  .link { background: none; border: none; padding: 0; color: var(--accent); cursor: pointer; font: inherit; text-decoration: underline; }
</style>
