<script lang="ts">
  import { cardsPhone } from "./cardsPhone";
  // Settings: data sources (connections, statements), persons, categories,
  // calculation assumptions, appearance. Everything you configure once.
  import { onMount } from "svelte";
  import {
    api, errorMessage,
    type Account, type AccountKind, type VaultInfo, type FinanceProfile, type Indicators, type OperationsOverview, type Person,
  } from "./api";
  import Investments from "./Investments.svelte";
  import UsagePicker from "./UsagePicker.svelte";
  import { detectUsages, saveUsages, usages } from "./usages.svelte";
  import Links from "./Links.svelte";
  import BackgroundSettings from "./BackgroundSettings.svelte";
  import DeviceSyncSettings from "./DeviceSyncSettings.svelte";
    import CustomCategoryForm from "./CustomCategoryForm.svelte";
  import { customCats, refreshCustomCats } from "./customCategories.svelte";
  import Help from "./Help.svelte";
  import { CUSTOM_CAT_HELP, RULE_HELP, USAGE_HELP, VAULTS_HELP } from "./help";
  import { categoryLabel, customKey } from "./financeLabels";
  import { date, money0 } from "./format";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";

  // Backup and password: without them, a disk failure wipes everything.
  let lastBackup = $state<string | null>(null);
  let backupPath = $state("");
  let backupError = $state("");
  let pwOld = $state("");
  let pwNew = $state("");
  let pwConfirm = $state("");
  let pwMsg = $state("");
  let pwBusy = $state(false);
  async function backup() {
    backupError = "";
    try {
      if (mobile) {
        // Android: the system asks where (phone storage, Google Drive…).
        const saved = await api.saveBackupAs();
        if (saved === null) return;
        backupPath = saved;
      } else backupPath = await api.exportBackup();
      lastBackup = await api.lastBackup();
    } catch (err) {
      backupError = errorMessage(err);
    }
  }
  async function changePassword(e: SubmitEvent) {
    e.preventDefault();
    pwMsg = "";
    if (pwNew !== pwConfirm) return void (pwMsg = "Les deux nouveaux mots de passe diffèrent.");
    pwBusy = true;
    try {
      await api.changePassword(pwOld, pwNew);
      pwOld = pwNew = pwConfirm = "";
      pwMsg = "✓ Mot de passe changé. Pense à refaire une sauvegarde : les anciennes s'ouvrent avec l'ancien mot de passe.";
    } catch (err) {
      pwMsg = errorMessage(err);
    } finally {
      pwBusy = false;
    }
  }
  import { go, nav, openGaps, openHypotheses, openImport, openOperations, openRules } from "./nav.svelte";
  import ResumeBanner from "./ResumeBanner.svelte";
  // Arriving via an old address ("rappels", "apparence"): show the right card.
  $effect(() => {
    if ((nav.settingsTab !== "preferences" && nav.settingsTab !== "securite") || !nav.anchor) return;
    const id = nav.anchor;
    nav.anchor = null;
    setTimeout(() => document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" }), 80);
  });
  import { menu, setShowAll } from "./menu.svelte";
  import { assistant } from "./assistant-state.svelte";
  import { TEXT_SIZES, setTextSize, textSize } from "./textsize.svelte";
  import { discreet, setDiscreet } from "./discreet.svelte";
  import { mobile, os, shortcut } from "./platform";
  /** "cet ordinateur" or "ce téléphone". */
  const here = mobile ? "ce téléphone" : "cet ordinateur";

  type ThemeMode = "auto" | "light" | "dark";
  let {
    accounts,
    persons = [],
    theme,
    onTheme,
    onLock,
    onChanged,
    onAddAccount,
  }: {
    accounts: Account[];
    persons?: Person[];
    theme: ThemeMode;
    onTheme: (m: ThemeMode) => void;
    onLock: () => void;
    onChanged: () => void;
    onAddAccount: (kind: AccountKind, institution?: string) => void;
  } = $props();


  let profile = $state<FinanceProfile | null>(null);
  let coverage = $state<OperationsOverview["coverage"]>([]);
  /** Household indicators: the "Par établissement" (by institution) card in Sources. */
  let ind = $state<Indicators | null>(null);
  let error = $state("");

  async function loadProfile() {
    try {
      refreshCustomCats();
      profile = await api.financeProfile();
      firstSnapshot = true;
      const i = await api.financeIndicators(null);
      ind = i;
    } catch (e) {
      error = errorMessage(e);
    }
  }
  async function loadCoverage() {
    try {
      coverage = (await api.operationsOverview(null, { limit: 0, include_internal: true })).coverage;
    } catch (e) {
      error = errorMessage(e);
    }
  }
  onMount(() => {
    loadProfile();
    loadCoverage();
    api.lastBackup().then((d) => (lastBackup = d)).catch(() => {});
    loadVault();
  });

  // This vault: name, location, reminders while the vault is closed.
  let vault = $state<VaultInfo | null>(null);
  let vaultCount = $state(0);
  let vaultName = $state("");
  let vaultMsg = $state("");
  async function loadVault() {
    try {
      const st = await api.vaultStatus();
      vault = st.vault;
      vaultCount = st.vaults.length;
      vaultName = st.vault?.name ?? "";
    } catch { /* vault closed in the meantime */ }
  }
  async function renameVault(e: SubmitEvent) {
    e.preventDefault();
    if (!vault) return;
    vaultMsg = "";
    try {
      await api.renameVault(vault.id, vaultName);
      await loadVault();
      vaultMsg = "✓ Nom enregistré.";
    } catch (err) {
      vaultMsg = errorMessage(err);
    }
  }
  async function toggleVaultReminders() {
    if (!vault) return;
    try {
      await api.setVaultReminders(vault.id, !vault.locked_reminders);
      await loadVault();
    } catch (err) {
      vaultMsg = errorMessage(err);
    }
  }

  // Assumptions: deferred save (the server keeps the rules and the accounts).
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let firstSnapshot = true;
  $effect(() => {
    if (!profile) return;
    const snap = $state.snapshot(profile) as FinanceProfile;
    if (firstSnapshot) {
      firstSnapshot = false;
      return;
    }
    clearTimeout(saveTimer);
    saveTimer = setTimeout(async () => {
      try {
        await api.saveFinanceProfile(snap);
        onChanged();
      } catch (e) {
        error = errorMessage(e);
      }
    }, 500);
  });

  // Mes catégories (my categories): creation, editing (name, grouping) and deletion.
  /** Category being edited: "new" or its id. */
  let catEdit = $state<number | "new" | null>(null);
  let catMsg = $state("");
  let removingCat = $state<number | null>(null);
  async function catSaved(name: string, isNew: boolean) {
    catEdit = null;
    catMsg = `✓ Catégorie « ${name} » ${isNew ? "créée" : "enregistrée"}.`;
    await loadProfile();
    onChanged();
  }
  async function deleteCat(id: number) {
    if (removingCat !== id) {
      removingCat = id;
      return;
    }
    removingCat = null;
    try {
      const n = await api.deleteCustomCategory(id);
      catMsg = `✓ Catégorie supprimée${n ? ` : ${n} opération${n > 1 ? "s reviennent" : " revient"} dans sa catégorie de départ` : ""}.`;
      await refreshCustomCats();
      await loadProfile();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const accountName = (id: number) => accounts.find((a) => a.id === id)?.name ?? "Compte supprimé";
</script>

<div class="wrap">
  {#if error}<p class="error">{error}</p>{/if}

  {#if nav.settingsTab === "sources"}
    <Links onChanged={() => { onChanged(); loadCoverage(); }} onAddAccount={onAddAccount} onImport={openImport} />
    <section class="card">
      <div class="card-head">
        <div>
          <h3>Historique des opérations</h3>
          <p class="muted small">Ce que Thunes connaît de chaque compte. Les relevés manquants (mois sans opération, relevés récents) sont listés dans <button class="link inline" onclick={openGaps}>À faire › À compléter</button>.</p>
        </div>
        <button class="btn" onclick={openImport}>Importer des relevés</button>
      </div>
      {#if coverage.length}
        <table use:cardsPhone>
          <thead><tr><th>Compte</th><th>Du</th><th>Au</th><th class="right">Opérations</th><th>Source</th></tr></thead>
          <tbody>
            {#each coverage as c (c.account_id)}
              <tr>
                <td><button class="link" onclick={() => openOperations({ accountIds: [c.account_id], from: null, to: null })}>{accountName(c.account_id)}</button></td>
                <td>{date(c.first)}</td>
                <td>{date(c.last)}</td>
                <td class="right num">{c.count.toLocaleString("fr-FR")}</td>
                <td class="muted small">{#if c.from_bank && c.from_import}banque et relevés{:else if c.from_bank}banque{:else}relevés{/if}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {:else}
        <p class="muted">Aucune opération pour l'instant.</p>
      {/if}
    </section>
    {#if ind}<Investments {ind} part="etablissements" />{/if}
  {:else if nav.settingsTab === "categories"}
    <section class="card" id="mes-categories">
      <div class="rules-head">
        <h3>Mes catégories <Help entry={CUSTOM_CAT_HELP.what} /></h3>
        <button class="btn primary" onclick={() => { catMsg = ""; catEdit = "new"; }}>+ Nouvelle catégorie</button>
      </div>
      <p class="muted small">Pour suivre à part ce qui compte pour toi (cantine, ménage, club de foot…). Chaque catégorie est rangée dans une catégorie de Thunes, qui reste celle du budget et des indicateurs.</p>
      {#if catMsg}<p class="ok small">{catMsg}</p>{/if}
      {#if catEdit === "new"}
        <CustomCategoryForm onClose={() => (catEdit = null)} onSaved={(c) => catSaved(c.name, true)} />
      {/if}
      {#if customCats.list.length}
        <table>
          <tbody>
            {#each customCats.list as c (c.id)}
              {#if catEdit === c.id}
                <tr><td colspan="4"><CustomCategoryForm initial={c} onClose={() => (catEdit = null)} onSaved={(x) => catSaved(x.name, false)} /></td></tr>
              {:else}
                <tr>
                  <td><button class="linklike" title="Modifier la catégorie" onclick={() => { catMsg = ""; catEdit = c.id; }}>{c.name}</button></td>
                  <td class="muted nowrap">dans {categoryLabel(c.parent)}</td>
                  <td class="muted small nowrap">{c.count ? `${c.count} opération${c.count > 1 ? "s" : ""}` : "aucune opération"}</td>
                  <td class="right nowrap">
                    <button class="btn ghost tiny" onclick={() => { catMsg = ""; catEdit = c.id; }}>Modifier</button>
                    {#if c.count}<button class="btn ghost tiny" onclick={() => openOperations({ category: customKey(c.id), from: null, to: null })}>Voir</button>{/if}
                    {#if removingCat === c.id}
                      <button class="btn danger tiny" title="Ses opérations et règles reviennent dans {categoryLabel(c.parent)}" onclick={() => deleteCat(c.id)}>Supprimer ?</button>
                      <Help entry={CUSTOM_CAT_HELP.delete} />
                    {:else}
                      <button class="btn ghost tiny" aria-label="Supprimer la catégorie {c.name}" onclick={() => deleteCat(c.id)}>✕</button>
                    {/if}
                  </td>
                </tr>
              {/if}
            {/each}
          </tbody>
        </table>
      {:else if catEdit !== "new"}
        <p class="muted">Aucune catégorie à toi pour l'instant.</p>
      {/if}
    </section>
    <section class="card bridge-card">
      <div>
        <h3>Règles de classement <Help entry={RULE_HELP.what} /></h3>
        <p class="muted small">Elles sont maintenant dans Budget › Opérations, à côté de tes opérations : crée une règle d'un clic à partir d'une opération, et retrouve toutes tes règles en haut de la page.</p>
      </div>
      <button class="btn" onclick={openRules}>Ouvrir mes règles</button>
    </section>
  {:else if nav.settingsTab === "preferences"}
    <section class="card" id="usages">
      <h3>Ce qui te concerne <Help entry={USAGE_HELP} /></h3>
      <p class="muted small">Le menu, le bouton « + Ajouter », le plan d'épargne et les projections n'affichent que ce qui te sert. Enregistré aussitôt.</p>
      <UsagePicker value={usages.list ?? detectUsages(accounts, persons)} onchange={(v) => saveUsages(v)} />
      <label class="check">
        <input type="checkbox" checked={menu.showAll} onchange={(e) => setShowAll(e.currentTarget.checked)} />
        Afficher quand même toutes les pages dans le menu
      </label>
      <p class="muted small">Une page apparaît aussi d'elle-même dès qu'elle sert : Mes cryptos avec un compte crypto, Immobilier avec un bien ou un crédit,
        Compte commun avec un compte à plusieurs titulaires, Factures avec une facture. La recherche ({shortcut("Ctrl+K")}) trouve toujours toutes les pages.</p>
    </section>
    <section class="card" id="apparence">
      <h3>Affichage</h3>
      <h4>Thème</h4>
      <div class="theme" role="radiogroup" aria-label="Thème">
        {#each [["auto", "Comme le système"], ["light", "Clair"], ["dark", "Sombre"]] as [m, label]}
          <button role="radio" aria-checked={theme === m} class:active={theme === m} onclick={() => onTheme(m as ThemeMode)}>{label}</button>
        {/each}
      </div>
      <h4>Taille du texte</h4>
      <div class="theme" role="radiogroup" aria-label="Taille du texte">
        {#each TEXT_SIZES as t (t.value)}
          <button role="radio" aria-checked={textSize.value === t.value} class:active={textSize.value === t.value} onclick={() => setTextSize(t.value)}
            style:font-size="{Math.round(13 * t.zoom)}px">{t.label}</button>
        {/each}
      </div>
      <p class="muted small">Agrandit toute la fenêtre, graphiques compris, et se retrouve au prochain lancement. Ctrl + et Ctrl − ajustent ponctuellement.</p>
      <h4>Mode discret</h4>
      <div class="theme" role="radiogroup" aria-label="Mode discret">
        <button role="radio" aria-checked={!discreet.on} class:active={!discreet.on} onclick={() => setDiscreet(false)}>Montants affichés</button>
        <button role="radio" aria-checked={discreet.on} class:active={discreet.on} onclick={() => setDiscreet(true)}>Montants masqués</button>
      </div>
      <p class="muted small">Cache tous les montants (les pourcentages restent) pour montrer l'écran sans dévoiler tes chiffres. Aussi avec l'œil en haut à droite{#if !mobile} ou {shortcut("Ctrl+Maj+M")}{/if}, et retenu au prochain lancement.</p>
      {#if !mobile}
        <h4>Raccourcis clavier</h4>
        <p class="muted small">{shortcut("Ctrl+K")} pour chercher ou aller n'importe où, {shortcut("Ctrl+N")} pour ajouter quelque chose, {shortcut("Ctrl+I")} pour importer un relevé,
          {shortcut("Ctrl+Maj+M")} pour masquer les montants, {os === "macos" ? "⌥←" : "Alt+←"} pour revenir à la page précédente, Échap pour fermer une fenêtre.</p>
      {/if}
    </section>
    <div id="rappels"><BackgroundSettings /></div>
    <section class="card" id="assistant">
      <h3>Assistant IA</h3>
      <p class="muted small">Facultatif. Pose tes questions sur tes finances à Claude ou ChatGPT avec ton compte, ou à une IA installée sur
        {mobile ? "un ordinateur" : "cet ordinateur"} (rien ne sort). Une question part seulement quand tu cliques sur « Demander ».
        {assistant.settings?.enabled
          ? assistant.settings.engine === "claude_code" ? "Activé, avec ton compte Claude."
            : assistant.settings.engine === "codex" ? "Activé, avec ton compte ChatGPT."
            : `Activé, avec ${assistant.settings.model}.`
          : "Désactivé."}</p>
      <button class="bridge" onclick={() => go("assistant")}>{assistant.settings?.enabled ? "Ouvrir l'assistant" : "Découvrir et activer l'assistant"}</button>
    </section>
    <p class="muted small">Les hypothèses de calcul sont maintenant là où elles servent : taux de retrait et dépenses visées dans
      <button class="link" onclick={() => openHypotheses()}>Mon plan d'épargne › Indépendance financière</button>, mois de précaution dans l'étape « Précaution »
      du même plan, inflation et rendements dans <button class="link" onclick={() => go("objectifs", "projections")}>Projections</button>.</p>
  {:else}
    <section class="card">
      <h3>Sécurité</h3>
      <p class="muted small">Tes données restent sur {here}, dans un coffre chiffré. Verrouiller referme le coffre : il faudra ton mot de passe pour le rouvrir.
        L'écran qui s'affiche alors permet aussi d'ouvrir un autre coffre ou d'en créer un.</p>
      <div><button class="btn" onclick={onLock}>Verrouiller maintenant</button></div>

      {#if vault}
        <h4>Ce coffre <Help entry={VAULTS_HELP} /></h4>
        <p class="muted small">
          {vaultCount > 1 ? `Un des ${vaultCount} coffres de ${here}.` : `Le seul coffre de ${here}.`}
          Chaque coffre a son mot de passe, ses comptes et ses réglages ; la synchronisation des banques en arrière-plan ne touche que le coffre ouvert.
          {#if vault.demo}C'est un coffre de démonstration (foyer fictif).{/if}
        </p>
        <form class="vault-form" onsubmit={renameVault}>
          <label class="field"><span>Nom affiché à l'ouverture</span>
            <input class="input" bind:value={vaultName} maxlength="40" /></label>
          <button class="btn" disabled={!vaultName.trim() || vaultName.trim() === vault.name}>Renommer</button>
        </form>
        <label class="check">
          <input type="checkbox" checked={vault.locked_reminders} onchange={toggleVaultReminders} />
          <span>Me prévenir d'un rappel même quand ce coffre est fermé (« un rappel t'attend dans « {vault.name} » », sans le détail)</span>
        </label>
        {#if !mobile}
          <div class="row-actions">
            <button class="btn ghost" onclick={() => revealItemInDir(vault!.location).catch(() => {})}>Afficher le dossier du coffre</button>
          </div>
        {/if}
        {#if vaultMsg}<p class="small" class:error={!vaultMsg.startsWith("✓")} class:ok={vaultMsg.startsWith("✓")}>{vaultMsg}</p>{/if}
      {/if}

      {#if vault && !vault.demo}<DeviceSyncSettings />{/if}

      <h4>Sauvegarde</h4>
      <p class="muted small">
        Une copie chiffrée de toutes tes données, en un seul fichier. Copie-la sur une clé USB ou ton cloud : elle s'ouvre avec ton
        mot de passe, depuis l'écran de déverrouillage (« Restaurer une sauvegarde »), même sur un autre appareil.
        {#if lastBackup}Dernière sauvegarde : <b>{date(lastBackup)}</b>.{:else}<b class="warn">Aucune sauvegarde pour l'instant.</b>{/if}
      </p>
      <div class="row-actions">
        <button class="btn primary" onclick={backup}>{mobile ? "Enregistrer une sauvegarde…" : "Créer une sauvegarde"}</button>
        {#if backupPath && !mobile}<button class="btn ghost" onclick={() => revealItemInDir(backupPath).catch(() => {})}>Afficher le fichier</button>{/if}
      </div>
      {#if backupPath}<p class="small">✓ Enregistrée dans <code>{backupPath}</code></p>{/if}
      {#if backupError}<p class="error small">{backupError}</p>{/if}

      <h4>Changer le mot de passe</h4>
      <form class="pw-form" onsubmit={changePassword}>
        <label class="field"><span>Mot de passe actuel</span><input class="input" type="password" autocomplete="current-password" bind:value={pwOld} /></label>
        <label class="field"><span>Nouveau (8 caractères minimum)</span><input class="input" type="password" autocomplete="new-password" bind:value={pwNew} /></label>
        <label class="field"><span>Confirmation</span><input class="input" type="password" autocomplete="new-password" bind:value={pwConfirm}
          aria-invalid={pwConfirm && pwConfirm !== pwNew ? "true" : undefined} /></label>
        <button class="btn" disabled={pwBusy || !pwOld || pwNew.length < 8 || pwNew !== pwConfirm}>{pwBusy ? "Re-chiffrement…" : "Changer"}</button>
      </form>
      {#if pwMsg}<p class="small" class:error={!pwMsg.startsWith("✓")}>{pwMsg}</p>{/if}
    </section>
  {/if}
</div>

<style>
  .vault-form { display: flex; gap: 8px; align-items: flex-end; flex-wrap: wrap; }
  .vault-form .field { flex: 1; min-width: 220px; }
  .check { display: flex; gap: 8px; align-items: flex-start; font-size: 14px; cursor: pointer; }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; }
  .check input { margin-top: 3px; }
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .card { display: flex; flex-direction: column; gap: 10px; }
  .card-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; }
  h3 { font-size: 15px; margin: 0; }
  p { margin: 0; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { text-align: left; font-weight: 500; font-size: 12px; color: var(--text-muted); padding: 6px 8px; border-bottom: 1px solid var(--border); }
  td { padding: 7px 8px; border-bottom: 1px solid var(--border); vertical-align: middle; }
  tr:last-child td { border-bottom: none; }
  .right, th.right { text-align: right; }
  .num { font-variant-numeric: tabular-nums; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .error { color: var(--bad); }
  .tiny { padding: 2px 8px; }
  .rules-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .rules-head h3 { display: flex; gap: 6px; align-items: center; }
  .bridge-card { flex-direction: row; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; }
  .bridge-card h3 { display: flex; gap: 6px; align-items: center; }
  .linklike { background: none; border: none; padding: 0; color: inherit; cursor: pointer; text-align: left; font: inherit; }
  .linklike:hover { color: var(--link); }
  .ok { color: var(--good); margin: 0; }
  .nowrap { white-space: nowrap; }
  .link { background: none; border: none; padding: 0; color: inherit; cursor: pointer; font: inherit; text-align: left; }
  .link:hover { color: var(--link); }
  .link.inline { color: var(--link); font-size: inherit; }
  h4 { font-size: 13px; margin: 10px 0 0; }
  .row-actions { display: flex; gap: 8px; }
  .pw-form { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)) auto; gap: 8px; align-items: end; }
  .warn { color: var(--warn); }
  .theme { display: inline-flex; background: var(--surface-2); border-radius: var(--radius-sm); padding: 3px; gap: 2px; }
  .theme button { border: none; background: transparent; padding: 6px 14px; border-radius: 6px; cursor: pointer; color: var(--text-secondary); }
  .theme button.active { background: var(--surface-3); color: var(--text-primary); }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .pw-form { grid-template-columns: minmax(0, 1fr); }
  }
</style>
