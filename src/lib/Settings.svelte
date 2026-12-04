<script lang="ts">
  // Réglages : sources de données (connexions, relevés), personnes, catégories,
  // hypothèses de calcul, apparence. Tout ce qu'on configure une fois.
  import { onMount } from "svelte";
  import {
    api, errorMessage,
    type Account, type AccountKind, type CategoryRule, type FinanceProfile, type OperationsOverview, type Person,
  } from "./api";
  import FinanceProfileEditor from "./FinanceProfileEditor.svelte";
  import Links from "./Links.svelte";
  import People from "./People.svelte";
  import { RULE_CHOICES, categoryLabel } from "./financeLabels";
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
  import { nav, openImport, openOperations, type SettingsTab } from "./nav.svelte";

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

  const TABS: [SettingsTab, string][] = [
    ["sources", "Sources de données"],
    ["personnes", "Personnes"],
    ["categories", "Catégories"],
    ["hypotheses", "Hypothèses"],
    ["apparence", "Apparence et sécurité"],
  ];

  let profile = $state<FinanceProfile | null>(null);
  let coverage = $state<OperationsOverview["coverage"]>([]);
  let unknown = $state<{ label: string; count: number; total_cents: number }[]>([]);
  let error = $state("");

  async function loadRules() {
    try {
      profile = await api.financeProfile();
      firstSnapshot = true;
      const ind = await api.financeIndicators(null);
      unknown = ind.spending.top_unknown;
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
  });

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

  async function deleteRule(r: CategoryRule) {
    try {
      await api.deleteCategoryRule(r.pattern);
      await loadRules();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }
  async function addRule(pattern: string, key: string) {
    if (!key) return;
    try {
      await api.setOperationsCategory([], key, pattern);
      await loadRules();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const accountName = (id: number) => accounts.find((a) => a.id === id)?.name ?? "Compte supprimé";
  const monthLabel = (m: string) => new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "short", year: "2-digit" });
</script>

<div class="wrap">
  <div class="tabs" role="tablist">
    {#each TABS as [k, label]}
      <button role="tab" class="tab" aria-selected={nav.settingsTab === k} class:active={nav.settingsTab === k} onclick={() => (nav.settingsTab = k)}>{label}</button>
    {/each}
  </div>
  {#if error}<p class="error">{error}</p>{/if}

  {#if nav.settingsTab === "sources"}
    <Links onChanged={() => { onChanged(); loadCoverage(); }} onAddAccount={onAddAccount} onImport={openImport} />
    <section class="card">
      <div class="card-head">
        <div>
          <h3>Historique des opérations</h3>
          <p class="muted small">Ce que Thunes connaît de chaque compte. Un mois sans aucune opération signale souvent un relevé manquant.</p>
        </div>
        <button class="btn" onclick={openImport}>Importer des relevés</button>
      </div>
      {#if coverage.length}
        <table>
          <thead><tr><th>Compte</th><th>Du</th><th>Au</th><th class="right">Opérations</th><th>Source</th><th>Mois manquants</th></tr></thead>
          <tbody>
            {#each coverage as c (c.account_id)}
              <tr>
                <td><button class="link" onclick={() => openOperations({ accountIds: [c.account_id], from: null, to: null })}>{accountName(c.account_id)}</button></td>
                <td>{date(c.first)}</td>
                <td>{date(c.last)}</td>
                <td class="right num">{c.count.toLocaleString("fr-FR")}</td>
                <td class="muted small">{#if c.from_bank && c.from_import}banque et relevés{:else if c.from_bank}banque{:else}relevés{/if}</td>
                <td class="small">{#if c.gaps.length}<span class="gap">{c.gaps.slice(0, 6).map(monthLabel).join(", ")}{c.gaps.length > 6 ? ` +${c.gaps.length - 6}` : ""}</span>{:else}<span class="muted">aucun</span>{/if}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {:else}
        <p class="muted">Aucune opération pour l'instant.</p>
      {/if}
    </section>
  {:else if nav.settingsTab === "personnes"}
    <People {accounts} {onChanged} mode="personnes" />
  {:else if nav.settingsTab === "categories"}
    <section class="card">
      <h3>Mes règles</h3>
      <p class="muted small">Une opération dont le libellé contient le motif reçoit la catégorie, sur tous les écrans. Les règles se créent aussi en changeant la catégorie d'une opération.</p>
      {#if profile?.category_rules.length}
        <table>
          <tbody>
            {#each profile.category_rules as r (r.pattern)}
              <tr>
                <td>« {r.pattern} »</td>
                <td>{categoryLabel(r.category)}</td>
                <td class="right">
                  <button class="btn ghost tiny" onclick={() => openOperations({ text: r.pattern, from: null, to: null })}>Voir</button>
                  <button class="btn ghost tiny" aria-label="Supprimer la règle {r.pattern}" onclick={() => deleteRule(r)}>✕</button>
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
        <h3>Libellés fréquents à classer</h3>
        <table>
          <tbody>
            {#each unknown as u (u.label)}
              <tr>
                <td>{u.label}<div class="muted small">{u.count} opération{u.count > 1 ? "s" : ""}</div></td>
                <td class="right num">{money0(u.total_cents)}</td>
                <td class="right"><select class="input sm" aria-label="Catégorie pour {u.label}" onchange={(e) => addRule(u.label, e.currentTarget.value)}>
                  <option value="">Classer…</option>
                  {#each RULE_CHOICES as c}<option value={c.value}>{c.label}</option>{/each}
                </select></td>
              </tr>
            {/each}
          </tbody>
        </table>
      </section>
    {/if}
  {:else if nav.settingsTab === "hypotheses"}
    {#if profile}<FinanceProfileEditor bind:profile {persons} section="hypotheses" />{/if}
  {:else}
    <section class="card">
      <h3>Apparence</h3>
      <div class="theme" role="radiogroup" aria-label="Thème">
        {#each [["auto", "Comme le système"], ["light", "Clair"], ["dark", "Sombre"]] as [m, label]}
          <button role="radio" aria-checked={theme === m} class:active={theme === m} onclick={() => onTheme(m as ThemeMode)}>{label}</button>
        {/each}
      </div>
    </section>
    <section class="card">
      <h3>Sécurité</h3>
      <p class="muted small">Tes données restent sur cet ordinateur, dans un coffre chiffré. Verrouiller referme le coffre : il faudra ton mot de passe pour le rouvrir.</p>
      <div><button class="btn" onclick={onLock}>Verrouiller maintenant</button></div>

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
      <p class="muted small">Raccourcis : Ctrl+K pour chercher ou aller n'importe où, Ctrl+I pour importer un relevé.</p>
    </section>
  {/if}
</div>

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .tabs { display: flex; gap: 6px; flex-wrap: wrap; }
  .tab { border: 1px solid var(--border); background: var(--surface-1); padding: 7px 14px; border-radius: 999px; cursor: pointer; color: var(--text-secondary); }
  .tab.active { background: var(--surface-3); color: var(--text-primary); border-color: var(--text-muted); }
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
  .gap { color: var(--warn); }
  .tiny { padding: 2px 8px; }
  .input.sm { height: 30px; font-size: 12px; padding: 0 8px; }
  .link { background: none; border: none; padding: 0; color: inherit; cursor: pointer; font: inherit; text-align: left; }
  .link:hover { color: var(--accent); }
  h4 { font-size: 13px; margin: 10px 0 0; }
  .row-actions { display: flex; gap: 8px; }
  .pw-form { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)) auto; gap: 8px; align-items: end; }
  .warn { color: var(--warn); }
  .theme { display: inline-flex; background: var(--surface-2); border-radius: var(--radius-sm); padding: 3px; gap: 2px; }
  .theme button { border: none; background: transparent; padding: 6px 14px; border-radius: 6px; cursor: pointer; color: var(--text-secondary); }
  .theme button.active { background: var(--surface-3); color: var(--text-primary); }
</style>
