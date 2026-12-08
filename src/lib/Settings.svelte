<script lang="ts">
  // Réglages : sources de données (connexions, relevés), personnes, catégories,
  // hypothèses de calcul, apparence. Tout ce qu'on configure une fois.
  import { onMount } from "svelte";
  import {
    api, errorMessage,
    type Account, type AccountKind, type CategoryRule, type VaultInfo, type FinanceProfile, type Indicators, type OperationsOverview, type Person,
  } from "./api";
  import Investments from "./Investments.svelte";
  import UsagePicker from "./UsagePicker.svelte";
  import { detectUsages, saveUsages, usages } from "./usages.svelte";
  import Links from "./Links.svelte";
  import BackgroundSettings from "./BackgroundSettings.svelte";
  import RuleEditor from "./RuleEditor.svelte";
  import CustomCategoryForm from "./CustomCategoryForm.svelte";
  import { customCats, refreshCustomCats } from "./customCategories.svelte";
  import Help from "./Help.svelte";
  import { CUSTOM_CAT_HELP, RULE_HELP, USAGE_HELP, VAULTS_HELP } from "./help";
  import { categoryLabel, customKey, describeRule, refLabel, suggestPattern } from "./financeLabels";
  import { date, money0 } from "./format";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";

  // Sauvegarde et mot de passe : sans eux, une panne de disque efface tout.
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
      backupPath = await api.exportBackup();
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
  import { go, nav, openGaps, openHypotheses, openImport, openOperations } from "./nav.svelte";
  import ResumeBanner from "./ResumeBanner.svelte";
  // Arrivée par une ancienne adresse (« rappels », « apparence ») : on montre la bonne carte.
  $effect(() => {
    if (nav.settingsTab !== "preferences" || !nav.anchor) return;
    const id = nav.anchor;
    nav.anchor = null;
    setTimeout(() => document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" }), 80);
  });
  import { menu, setShowAll } from "./menu.svelte";
  import { assistant } from "./assistant.svelte";
  import { TEXT_SIZES, setTextSize, textSize } from "./textsize.svelte";
  import { discreet, setDiscreet } from "./discreet.svelte";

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
  let unknown = $state<{ label: string; count: number; total_cents: number }[]>([]);
  /** Indicateurs du foyer : la carte « Par établissement » des Sources. */
  let ind = $state<Indicators | null>(null);
  let error = $state("");

  async function loadRules() {
    try {
      refreshCustomCats();
      profile = await api.financeProfile();
      firstSnapshot = true;
      const i = await api.financeIndicators(null);
      unknown = i.spending.top_unknown;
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
    loadRules();
    loadCoverage();
    api.lastBackup().then((d) => (lastBackup = d)).catch(() => {});
    loadVault();
  });

  // Ce coffre : nom, emplacement, rappels coffre fermé.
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
    } catch { /* coffre fermé entre-temps */ }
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

  // Hypothèses : sauvegarde différée (le serveur garde les règles et les comptes).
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

  /** Règle dont la suppression attend une confirmation (deuxième clic sur ✕). */
  let removingRule = $state<number | null>(null);
  let removingTimer: ReturnType<typeof setTimeout> | undefined;
  function askDeleteRule(i: number, r: CategoryRule) {
    if (removingRule === i) {
      removingRule = null;
      return deleteRule(i, r);
    }
    removingRule = i;
    clearTimeout(removingTimer);
    removingTimer = setTimeout(() => (removingRule = null), 5000);
  }
  async function deleteRule(i: number, r: CategoryRule) {
    try {
      await api.deleteCategoryRule(i, r.pattern);
      await api.deleteDraft(`rule:${i}`);
      ruleEdit = null;
      await loadRules();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  // Mes catégories : création, modification (nom, rangement) et suppression.
  /** Catégorie en cours d'édition : « new » ou son identifiant. */
  let catEdit = $state<number | "new" | null>(null);
  let catMsg = $state("");
  let removingCat = $state<number | null>(null);
  async function catSaved(name: string, isNew: boolean) {
    catEdit = null;
    catMsg = `✓ Catégorie « ${name} » ${isNew ? "créée" : "enregistrée"}.`;
    await loadRules();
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
      await loadRules();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Règle ouverte dans l'éditeur (index null = nouvelle). */
  let ruleEdit = $state<{ index: number | null; rule: Partial<CategoryRule> } | null>(null);
  let ruleMsg = $state("");
  async function ruleSaved(reclassified: number) {
    const isNew = ruleEdit?.index === null;
    ruleEdit = null;
    ruleMsg = `✓ Règle ${isNew ? "créée" : "enregistrée"}${reclassified ? `, ${reclassified} opération${reclassified > 1 ? "s" : ""} reclassée${reclassified > 1 ? "s" : ""}` : ""}.`;
    await loadRules();
    onChanged();
  }

  const accountName = (id: number) => accounts.find((a) => a.id === id)?.name ?? "Compte supprimé";

  // Règle gardée en brouillon : rouverte dans l'éditeur, qui reprend la saisie.
  async function resumeRule(kind: string) {
    const id = kind.split(":")[1];
    if (id === "new") {
      const d = await api.getDraft<{ init: Partial<CategoryRule> }>(kind);
      ruleEdit = { index: null, rule: d?.data.init ?? {} };
      return;
    }
    if (!profile) await loadRules();
    const i = Number(id);
    const r = profile?.category_rules[i];
    if (r) ruleEdit = { index: i, rule: r };
    else await api.deleteDraft(kind); // la règle n'existe plus
  }
  $effect(() => {
    const r = nav.resume;
    if (!r?.startsWith("rule:")) return;
    nav.resume = null;
    ruleMsg = "";
    resumeRule(r);
  });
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
        <table>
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
    <ResumeBanner kinds={["rule"]} hide={ruleEdit ? [`rule:${ruleEdit.index ?? "new"}`] : []} onResume={(k) => { ruleMsg = ""; resumeRule(k); }} />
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
    <section class="card">
      <div class="rules-head">
        <h3>Mes règles <Help entry={RULE_HELP.priority} /></h3>
        <button class="btn primary" onclick={() => { ruleMsg = ""; ruleEdit = { index: null, rule: {} }; }}>+ Nouvelle règle</button>
      </div>
      <p class="muted small">Une règle classe automatiquement les opérations passées et à venir : « le libellé commence par… », « finit par… », « contient… », avec, si besoin, un sens, un montant ou un compte. Tu peux aussi en créer une en changeant la catégorie d'une opération dans Budget › Opérations.</p>
      {#if ruleMsg}<p class="ok small">{ruleMsg}</p>{/if}
      {#if profile?.category_rules.length}
        <table>
          <tbody>
            {#each profile.category_rules as r, i (i + ":" + r.pattern)}
              <tr>
                <td><button class="linklike" title="Modifier la règle" onclick={() => { ruleMsg = ""; ruleEdit = { index: i, rule: r }; }}>{describeRule(r, accountName)}</button></td>
                <td class="nowrap">→ {refLabel(r.category, r.custom)}</td>
                <td class="right nowrap">
                  <button class="btn ghost tiny" onclick={() => { ruleMsg = ""; ruleEdit = { index: i, rule: r }; }}>Modifier</button>
                  {#if r.pattern.trim()}<button class="btn ghost tiny" onclick={() => openOperations({ text: r.pattern, from: null, to: null })}>Voir</button>{/if}
                  {#if removingRule === i}
                    <button class="btn danger tiny" onclick={() => askDeleteRule(i, r)}>Supprimer ?</button>
                  {:else}
                    <button class="btn ghost tiny" aria-label="Supprimer la règle {describeRule(r, accountName)}" onclick={() => askDeleteRule(i, r)}>✕</button>
                  {/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      {:else}
        <p class="muted">Aucune règle pour l'instant.</p>
      {/if}
    </section>
    {#if unknown.length}
      <section class="card">
        <h3>Opérations à classer</h3>
        <p class="muted small">{unknown.length} libellé{unknown.length > 1 ? "s" : ""} fréquent{unknown.length > 1 ? "s" : ""} sans catégorie. Crée une règle pour chacun : elle classera aussi les prochaines.</p>
        <table>
          <tbody>
            {#each unknown.slice(0, 8) as u (u.label)}
              <tr>
                <td class="label">{u.label}</td>
                <td class="muted small nowrap">{u.count}×</td>
                <td class="right"><button class="btn ghost tiny" onclick={() => { ruleMsg = ""; ruleEdit = { index: null, rule: suggestPattern(u.label) }; }}>Créer une règle</button></td>
              </tr>
            {/each}
          </tbody>
        </table>
        <div><button class="bridge" onclick={() => openOperations({ uncategorized: true })}>Voir toutes les opérations non classées</button></div>
      </section>
    {/if}
    {#if ruleEdit}
      <RuleEditor
        {accounts}
        initial={ruleEdit.rule}
        index={ruleEdit.index}
        onClose={() => (ruleEdit = null)}
        onSaved={ruleSaved}
        onDelete={ruleEdit.index !== null ? () => deleteRule(ruleEdit!.index!, ruleEdit!.rule as CategoryRule) : null}
      />
    {/if}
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
        Compte commun avec un compte à plusieurs titulaires, Factures avec une facture. La recherche (Ctrl+K) trouve toujours toutes les pages.</p>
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
      <p class="muted small">Cache tous les montants (les pourcentages restent) pour montrer l'écran sans dévoiler tes chiffres. Aussi avec l'œil en haut à droite ou Ctrl+Maj+M, et retenu au prochain lancement.</p>
      <h4>Raccourcis clavier</h4>
      <p class="muted small">Ctrl+K pour chercher ou aller n'importe où, Ctrl+N pour ajouter quelque chose, Ctrl+I pour importer un relevé,
        Ctrl+Maj+M pour masquer les montants, Alt+← pour revenir à la page précédente, Échap pour fermer une fenêtre.</p>
    </section>
    <div id="rappels"><BackgroundSettings /></div>
    <section class="card" id="assistant">
      <h3>Assistant IA</h3>
      <p class="muted small">Facultatif. Pose tes questions sur tes finances à Claude ou ChatGPT avec ton compte, ou à une IA installée sur cet
        ordinateur (rien ne sort). Une question part seulement quand tu cliques sur « Demander ».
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
      <p class="muted small">Tes données restent sur cet ordinateur, dans un coffre chiffré. Verrouiller referme le coffre : il faudra ton mot de passe pour le rouvrir.
        L'écran qui s'affiche alors permet aussi d'ouvrir un autre coffre ou d'en créer un.</p>
      <div><button class="btn" onclick={onLock}>Verrouiller maintenant</button></div>

      {#if vault}
        <h4>Ce coffre <Help entry={VAULTS_HELP} /></h4>
        <p class="muted small">
          {vaultCount > 1 ? `Un des ${vaultCount} coffres de cet ordinateur.` : "Le seul coffre de cet ordinateur."}
          Chaque coffre a son mot de passe, ses comptes et ses réglages ; la synchronisation en arrière-plan ne touche que le coffre ouvert.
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
        <div class="row-actions">
          <button class="btn ghost" onclick={() => revealItemInDir(vault!.location).catch(() => {})}>Afficher le dossier du coffre</button>
        </div>
        {#if vaultMsg}<p class="small" class:error={!vaultMsg.startsWith("✓")} class:ok={vaultMsg.startsWith("✓")}>{vaultMsg}</p>{/if}
      {/if}

      <h4>Sauvegarde</h4>
      <p class="muted small">
        Une copie chiffrée de toutes tes données, en un seul fichier. Copie-la sur une clé USB ou ton cloud : elle s'ouvre avec ton
        mot de passe, depuis l'écran de déverrouillage (« Restaurer une sauvegarde »), même sur un autre ordinateur.
        {#if lastBackup}Dernière sauvegarde : <b>{date(lastBackup)}</b>.{:else}<b class="warn">Aucune sauvegarde pour l'instant.</b>{/if}
      </p>
      <div class="row-actions">
        <button class="btn primary" onclick={backup}>Créer une sauvegarde</button>
        {#if backupPath}<button class="btn ghost" onclick={() => revealItemInDir(backupPath).catch(() => {})}>Afficher le fichier</button>{/if}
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
  .linklike { background: none; border: none; padding: 0; color: inherit; cursor: pointer; text-align: left; font: inherit; }
  .linklike:hover { color: var(--link); }
  .ok { color: var(--good); margin: 0; }
  .nowrap { white-space: nowrap; }
  td.label { max-width: 380px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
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
</style>
