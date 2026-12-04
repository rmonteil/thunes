<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorMessage, type Account, type Dashboard as DashboardData, type Property, type VaultStatus } from "$lib/api";
  import Unlock from "$lib/Unlock.svelte";
  import Dashboard from "$lib/Dashboard.svelte";
  import AccountForm from "$lib/AccountForm.svelte";
  import AccountPanel from "$lib/AccountPanel.svelte";
  import PropertyForm from "$lib/PropertyForm.svelte";
  import PropertyPanel from "$lib/PropertyPanel.svelte";
  import Links from "$lib/Links.svelte";
  import Projections from "$lib/Projections.svelte";
  import Import from "$lib/Import.svelte";
  import Indicators from "$lib/Indicators.svelte";
  import Operations from "$lib/Operations.svelte";
  import People from "$lib/People.svelte";
  import JointAccount from "$lib/JointAccount.svelte";
  import ScopeBar from "$lib/ScopeBar.svelte";
  import { loadPersons, people, scope, scopeValue } from "$lib/scope.svelte";
  import type { AccountKind, Link, SyncReport } from "$lib/api";
  import { ago } from "$lib/format";

  let status = $state<VaultStatus | null>(null);
  let data = $state<DashboardData | null>(null);
  let selected = $state<Account | null>(null);
  let form = $state<{ account: Account | null; preset?: { kind: AccountKind; institution?: string } } | null>(null);
  let propertyForm = $state<{ account: Account | null } | null>(null);
  let properties = $state<Property[]>([]);
  const propertyOf = (a: Account | null) => (a ? properties.find((p) => p.account_id === a.id) ?? null : null);
  let error = $state("");
  let view = $state<"patrimoine" | "personnes" | "connexions" | "projections" | "imports" | "indicateurs" | "operations" | "commun">("patrimoine");
  /** Change à chaque modification du périmètre, pour recharger les écrans qui en dépendent. */
  const scopeKey = $derived(JSON.stringify(scope));
  /** Tous les comptes, hors filtre (imports, donations). */
  let allAccounts = $state<Account[]>([]);
  let syncing = $state(false);
  let syncNote = $state("");
  let linksKey = $state(0);
  let links = $state<Link[]>([]);
  const lastSync = $derived(
    links.map((l) => l.last_sync_at).filter((x): x is string => !!x).sort().at(-1) ?? null,
  );
  let addMenu = $state(false);

  // Message éphémère en bas à droite.
  let toast = $state("");
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function notify(msg: string) {
    toast = msg;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), 4000);
  }

  // Thème : automatique (système), clair ou sombre. Les graphiques lisent les couleurs
  // une fois ; on les redessine en changeant `themeKey`.
  type ThemeMode = "auto" | "light" | "dark";
  let theme = $state<ThemeMode>("auto");
  let themeKey = $state(0);
  function applyTheme(mode: ThemeMode) {
    theme = mode;
    try { localStorage.setItem("thunes.theme", mode); } catch { /* stockage indisponible */ }
    if (mode === "auto") delete document.documentElement.dataset.theme;
    else document.documentElement.dataset.theme = mode;
    themeKey++;
  }

  /** Synchronise toutes les connexions ; `auto` = seulement si la dernière synchro date de plus de 6 h. */
  async function syncAll(auto = false) {
    try {
      links = await api.listLinks();
      if (links.length === 0) {
        if (!auto) view = "connexions";
        return;
      }
      const stale = links.some(
        (l) => l.status !== "expired" && (!l.last_sync_at || Date.now() - Date.parse(l.last_sync_at) > 6 * 3600_000),
      );
      if (auto && !stale) return;
      syncing = true;
      const reports: SyncReport[] = await api.syncAll();
      const failed = reports.filter((r) => !r.ok);
      if (!failed.length) notify(`Synchronisé · ${reports.length} connexion${reports.length > 1 ? "s" : ""} à jour`);
      const expired = links.filter((l) => l.status === "expired").length;
      syncNote = failed.length
        ? `${failed.length} connexion(s) en erreur : ${failed.map((r) => r.label).join(", ")}`
        : expired
          ? `${expired} banque(s) à reconnecter`
          : "";
      await refresh();
      links = await api.listLinks();
      linksKey++;
    } catch (e) {
      syncNote = errorMessage(e);
    } finally {
      syncing = false;
    }
  }

  async function refreshStatus() {
    status = await api.vaultStatus();
    if (status.unlocked) {
      await refresh();
      syncAll(true);
    }
  }

  async function refresh() {
    try {
      await loadPersons();
      [data, properties, allAccounts] = await Promise.all([
        api.dashboard(scopeValue()),
        api.listProperties(),
        api.listAccounts(),
      ]);
      if (selected) selected = allAccounts.find((a) => a.id === selected!.id) ?? null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function lock() {
    await api.lock();
    data = null;
    selected = null;
    await refreshStatus();
  }

  onMount(() => {
    try { theme = (localStorage.getItem("thunes.theme") as ThemeMode) || "auto"; } catch { /* idem */ }
    if (theme !== "auto") document.documentElement.dataset.theme = theme;
    const mq = window.matchMedia("(prefers-color-scheme: light)");
    const onScheme = () => { if (theme === "auto") themeKey++; };
    mq.addEventListener("change", onScheme);
    refreshStatus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (addMenu) addMenu = false;
        else if (form) form = null;
        else if (propertyForm) propertyForm = null;
        else selected = null;
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      mq.removeEventListener("change", onScheme);
    };
  });
</script>

{#if !status}
  <div></div>
{:else if !status.unlocked}
  <Unlock exists={status.exists} onUnlocked={refreshStatus} />
{:else}
  <div class="app">
    <nav>
      <div class="brand"><span class="logo">€</span> Thunes</div>
      <button class="item" class:active={view === "patrimoine"} onclick={() => (view = "patrimoine")}>Patrimoine</button>
      <button class="item" class:active={view === "personnes"} onclick={() => (view = "personnes")}>Personnes</button>
      <button class="item" class:active={view === "connexions"} onclick={() => (view = "connexions")}>Connexions</button>
      <button class="item" class:active={view === "commun"} onclick={() => (view = "commun")}>Compte commun</button>
      <button class="item" class:active={view === "operations"} onclick={() => (view = "operations")}>Opérations</button>
      <button class="item" class:active={view === "indicateurs"} onclick={() => (view = "indicateurs")}>Indicateurs</button>
      <button class="item" class:active={view === "projections"} onclick={() => (view = "projections")}>Projections</button>
      <button class="item" class:active={view === "imports"} onclick={() => (view = "imports")}>Imports</button>
      <div class="spacer"></div>
      {#if links.length}
        <button class="item sync" disabled={syncing} onclick={() => syncAll(false)} title="Synchroniser Coinbase et les banques">
          <span><span class:spin={syncing}>⟳</span> {syncing ? "Synchronisation…" : "Synchroniser"}</span>
          {#if lastSync && !syncing}<small>{ago(lastSync)}</small>{/if}
        </button>
      {/if}
      <div class="theme" role="radiogroup" aria-label="Thème">
        {#each [["auto", "Auto"], ["light", "Clair"], ["dark", "Sombre"]] as [m, label]}
          <button role="radio" aria-checked={theme === m} class:active={theme === m} onclick={() => applyTheme(m as ThemeMode)}>{label}</button>
        {/each}
      </div>
      <button class="btn ghost" onclick={lock}>Verrouiller</button>
    </nav>

    <main>
      <header class="top">
        <h1>{{ patrimoine: "Patrimoine", personnes: "Personnes & transmission", connexions: "Connexions", projections: "Projections", indicateurs: "Indicateurs financiers", operations: "Opérations", commun: "Compte commun", imports: "Importer des relevés" }[view]}</h1>
        <div class="top-actions">
          {#if syncNote}
            <button class="note warn" onclick={() => (view = "connexions")}>⚠ {syncNote}</button>
          {/if}
          {#if view === "patrimoine" && allAccounts.length > 0}
            <div class="menu-wrap">
              <button class="btn primary" aria-haspopup="menu" aria-expanded={addMenu} onclick={() => (addMenu = !addMenu)}>+ Ajouter ▾</button>
              {#if addMenu}
                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                <div class="menu-backdrop" onclick={() => (addMenu = false)}></div>
                <div class="menu card" role="menu">
                  <button role="menuitem" onclick={() => { addMenu = false; form = { account: null }; }}>
                    <strong>Un compte</strong><small>Livret, PEA, assurance vie, crypto, crédit…</small>
                  </button>
                  <button role="menuitem" onclick={() => { addMenu = false; propertyForm = { account: null }; }}>
                    <strong>Un bien immobilier</strong><small>Valeur estimée avec les prix du quartier</small>
                  </button>
                  <button role="menuitem" onclick={() => { addMenu = false; view = "imports"; }}>
                    <strong>Un relevé à importer</strong><small>OFX, CSV ou PDF de ta banque</small>
                  </button>
                </div>
              {/if}
            </div>
          {/if}
        </div>
      </header>

      {#if error}<p class="error">{error}</p>{/if}

      {#if view === "patrimoine" || view === "projections" || view === "indicateurs" || view === "operations"}
        <ScopeBar onChange={refresh} />
      {/if}

      {#key themeKey}
      {#if view === "projections"}
        {#key scopeKey}<Projections />{/key}
      {:else if view === "indicateurs"}
        <Indicators {scope} persons={people.list} />
      {:else if view === "operations"}
        <Operations {scope} accounts={allAccounts} onImport={() => (view = "imports")} onChanged={refresh} />
      {:else if view === "commun"}
        <JointAccount accounts={allAccounts} persons={people.list} onChanged={refresh} />
      {:else if view === "personnes"}
        <People accounts={allAccounts} onChanged={refresh} />
      {:else if view === "imports"}
        <Import accounts={allAccounts} onChanged={refresh} />
      {:else if view === "connexions"}
        {#key linksKey}
          <Links
            onChanged={refresh}
            onAddAccount={(kind, institution) => (form = { account: null, preset: { kind, institution } })}
            onImport={() => (view = "imports")}
          />
        {/key}
      {:else if data && data.accounts.length === 0 && allAccounts.length === 0}
        <div class="card empty">
          <h2>Bienvenue 👋</h2>
          <p class="muted">
            Commence par ajouter tes comptes : Livret A, PEA, assurance vie, crypto… Pour chacun, saisis
            le solde actuel puis, si tu les as, quelques valeurs passées pour tracer l'historique.
            Tu peux aussi connecter Coinbase et tes banques pour que les soldes se mettent à jour tout seuls.
          </p>
          <div class="row">
            <button class="btn primary" onclick={() => (form = { account: null })}>Ajouter mon premier compte</button>
            <button class="btn" onclick={() => (view = "connexions")}>Connecter Coinbase ou une banque</button>
            <button class="btn ghost" onclick={() => (view = "imports")}>Importer un relevé</button>
          </div>
        </div>
      {:else if data && data.accounts.length === 0}
        <div class="card empty">
          <p class="muted">Rien dans ce périmètre. Change les filtres ci-dessus, ou renseigne les titulaires de tes comptes.</p>
        </div>
      {:else if data}
        <Dashboard {data} onOpen={(a) => (selected = a)} />
      {/if}
      {/key}
    </main>
  </div>

  {#if selected && propertyOf(selected)}
    <PropertyPanel
      account={selected}
      onChanged={refresh}
      onEdit={() => (propertyForm = { account: selected })}
      onClose={() => (selected = null)}
    />
  {:else if selected}
    <AccountPanel
      account={selected}
      onChanged={refresh}
      onEdit={() => (selected?.kind === "immobilier" ? (propertyForm = { account: selected }) : (form = { account: selected }))}
      onClose={() => (selected = null)}
    />
  {/if}

  {#if propertyForm}
    <PropertyForm
      account={propertyForm.account}
      property={propertyOf(propertyForm.account)}
      onClose={() => (propertyForm = null)}
      onSaved={async (id) => {
        propertyForm = null;
        await refresh();
        selected = allAccounts.find((a) => a.id === id) ?? null;
      }}
    />
  {/if}

  {#if form}
    <AccountForm
      account={form.account}
      preset={form.preset ?? null}
      onClose={() => (form = null)}
      onSaved={async (a) => {
        form = null;
        await refresh();
        selected = allAccounts.find((x) => x.id === a.id) ?? a;
      }}
    />
  {/if}
{/if}

{#if toast}<div class="toast" role="status">✓ {toast}</div>{/if}

<style>
  .app { display: grid; grid-template-columns: 220px 1fr; min-height: 100vh; }
  nav {
    background: var(--surface-1);
    border-right: 1px solid var(--border);
    padding: 20px 12px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    position: sticky;
    top: 0;
    height: 100vh;
  }
  .brand { display: flex; align-items: center; gap: 10px; font-weight: 650; font-size: 16px; padding: 0 8px 20px; }
  .logo {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    color: #fff;
    font-weight: 700;
    background: linear-gradient(135deg, var(--series-1), var(--series-3));
  }
  .item { border: none; background: none; text-align: left; font: inherit; cursor: pointer; }
  .item { padding: 8px 12px; border-radius: var(--radius-sm); color: var(--text-secondary); text-decoration: none; }
  .item.active { background: var(--surface-3); color: var(--text-primary); }
  .item:hover:not(.active) { background: var(--surface-2); color: var(--text-primary); }
  .top-actions { display: flex; gap: 8px; align-items: center; }
  .note { border: none; background: none; cursor: pointer; font-size: 13px; }
  .sync { display: flex; flex-direction: column; gap: 2px; }
  .sync small { font-size: 11px; color: var(--text-muted); padding-left: 18px; }
  .sync:disabled { cursor: default; }
  .theme { display: flex; background: var(--surface-2); border-radius: var(--radius-sm); padding: 3px; gap: 2px; margin: 8px 0; }
  .theme button { flex: 1; border: none; background: transparent; padding: 4px 0; border-radius: 6px; cursor: pointer; color: var(--text-secondary); font-size: 12px; }
  .theme button.active { background: var(--surface-3); color: var(--text-primary); }
  .menu-wrap { position: relative; }
  .menu-backdrop { position: fixed; inset: 0; z-index: 14; }
  .menu {
    position: absolute; right: 0; top: calc(100% + 6px); z-index: 15; padding: 6px; width: 300px;
    display: flex; flex-direction: column; box-shadow: var(--shadow);
  }
  .menu button {
    display: flex; flex-direction: column; align-items: flex-start; gap: 2px; text-align: left;
    border: none; background: none; padding: 9px 12px; border-radius: var(--radius-sm); cursor: pointer;
  }
  .menu button:hover, .menu button:focus-visible { background: var(--surface-3); }
  .menu small { color: var(--text-secondary); font-size: 12px; }
  .row { display: flex; gap: 8px; }
  .spin { display: inline-block; animation: spin 900ms linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .spacer { flex: 1; }
  main { padding: 28px 32px 48px; display: flex; flex-direction: column; gap: 20px; max-width: 1400px; width: 100%; }
  .top { display: flex; justify-content: space-between; align-items: center; }
  .top-actions { display: flex; gap: 8px; }
  h1 { font-size: 22px; }
  .empty { display: flex; flex-direction: column; gap: 12px; align-items: flex-start; padding: 32px; }
  .empty p { margin: 0; max-width: 560px; line-height: 1.6; }
</style>
