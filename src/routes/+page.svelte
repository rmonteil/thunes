<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorMessage, type Account, type Dashboard as DashboardData, type Indicators, type Property, type VaultStatus } from "$lib/api";
  import Unlock from "$lib/Unlock.svelte";
  import DropOverlay from "$lib/DropOverlay.svelte";
  import { listenWindowDrops, setDropFallback } from "$lib/drop.svelte";
  import Dashboard from "$lib/Dashboard.svelte";
  import DataGaps from "$lib/DataGaps.svelte";
  import DataGapsPanel from "$lib/DataGapsPanel.svelte";
  import Health from "$lib/Health.svelte";
  import Investments from "$lib/Investments.svelte";
  import AccountForm from "$lib/AccountForm.svelte";
  import AccountPanel from "$lib/AccountPanel.svelte";
  import Welcome from "$lib/Welcome.svelte";
  import PropertyForm from "$lib/PropertyForm.svelte";
  import PropertyPanel from "$lib/PropertyPanel.svelte";
  import Budget from "$lib/Budget.svelte";
  import Goals from "$lib/Goals.svelte";
  import Import from "$lib/Import.svelte";
  import CryptoPanel from "$lib/CryptoPanel.svelte";
  import People from "$lib/People.svelte";
  import Settings from "$lib/Settings.svelte";
  import CommandPalette from "$lib/CommandPalette.svelte";
  import ScopeBar from "$lib/ScopeBar.svelte";
  import { loadPersons, people, personsScope, scope, scopeValue } from "$lib/scope.svelte";
  import { go, importFiles, nav, openImport, type View } from "$lib/nav.svelte";
  import type { AccountKind, Link, SyncReport } from "$lib/api";
  import { ago } from "$lib/format";
  import { themeChanged } from "$lib/theme.svelte";
  import { appVersion, loadVersion } from "$lib/version.svelte";

  loadVersion();

  let status = $state<VaultStatus | null>(null);
  let data = $state<DashboardData | null>(null);
  let ind = $state<Indicators | null>(null);
  let selected = $state<Account | null>(null);
  let form = $state<{ account: Account | null; preset?: { kind: AccountKind; institution?: string } } | null>(null);
  let propertyForm = $state<{ account: Account | null } | null>(null);
  let properties = $state<Property[]>([]);
  const propertyOf = (a: Account | null) => (a ? properties.find((p) => p.account_id === a.id) ?? null : null);
  let error = $state("");
  /** Tous les comptes, hors filtre (imports, donations). */
  let allAccounts = $state<Account[]>([]);
  let syncing = $state(false);
  let syncNote = $state("");
  let links = $state<Link[]>([]);
  const lastSync = $derived(
    links.map((l) => l.last_sync_at).filter((x): x is string => !!x).sort().at(-1) ?? null,
  );
  let addMenu = $state(false);
  let palette = $state(false);
  /**
   * Change à chaque modification des données (saisie, synchro, import…) : les écrans
   * le reçoivent en `version` et rechargent leurs chiffres. On ne les recrée pas
   * (`{#key}`) : cela fermait les panneaux ouverts et effaçait la saisie en cours.
   */
  let dataVersion = $state(0);

  const NAV: [View, string, string][] = [
    ["patrimoine", "Patrimoine", "◔"],
    ["budget", "Budget", "⇅"],
    ["objectifs", "Objectifs", "◎"],
    ["transmission", "Transmission", "⤳"],
  ];
  const TITLES: Record<View, string> = {
    patrimoine: "Patrimoine",
    budget: "Budget",
    objectifs: "Objectifs",
    transmission: "Transmission",
    reglages: "Réglages",
  };

  // Message éphémère en bas à droite.
  let toast = $state("");
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function notify(msg: string) {
    toast = msg;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), 4000);
  }

  // Thème : automatique (système), clair ou sombre. Les graphiques se redessinent
  // via `themeChanged()` (voir theme.svelte.ts).
  type ThemeMode = "auto" | "light" | "dark";
  let theme = $state<ThemeMode>("auto");
  function applyTheme(mode: ThemeMode) {
    theme = mode;
    try { localStorage.setItem("thunes.theme", mode); } catch { /* stockage indisponible */ }
    if (mode === "auto") delete document.documentElement.dataset.theme;
    else document.documentElement.dataset.theme = mode;
    themeChanged();
  }

  /** Synchronise toutes les connexions ; `auto` = seulement si la dernière synchro date de plus de 6 h. */
  async function syncAll(auto = false) {
    try {
      links = await api.listLinks();
      if (links.length === 0) {
        if (!auto) go("reglages", "sources");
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
      dataVersion++;
      ind = await api.financeIndicators(scopeValue());
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function lock() {
    await api.lock();
    data = null;
    ind = null;
    selected = null;
    await refreshStatus();
  }

  // Un écran demande l'ouverture d'un compte (palette, tableau des placements…).
  $effect(() => {
    const id = nav.openAccountId;
    if (id === null) return;
    selected = allAccounts.find((a) => a.id === id) ?? null;
    nav.openAccountId = null;
  });

  /** Passerelles « ce qu'il manque » qui ouvrent un formulaire d'ajout. */
  const gapHandlers = {
    addAccount: () => (form = { account: null }),
    addProperty: () => (propertyForm = { account: null }),
  };

  function paletteAction(a: string) {
    if (a === "add-account") form = { account: null };
    else if (a === "add-property") propertyForm = { account: null };
    else if (a === "sync") syncAll(false);
    else if (a === "lock") lock();
    else if (a.startsWith("theme-")) applyTheme(a.slice(6) as ThemeMode);
  }

  // Fichiers déposés hors d'une zone : l'import les analyse (coffre ouvert seulement).
  $effect(() => {
    setDropFallback(status?.unlocked ? importFiles : null);
  });

  onMount(() => {
    let stopDrops: (() => void) | undefined;
    listenWindowDrops().then((un) => (stopDrops = un));
    try { theme = (localStorage.getItem("thunes.theme") as ThemeMode) || "auto"; } catch { /* idem */ }
    if (theme !== "auto") document.documentElement.dataset.theme = theme;
    const mq = window.matchMedia("(prefers-color-scheme: light)");
    const onScheme = () => { if (theme === "auto") themeChanged(); };
    mq.addEventListener("change", onScheme);
    refreshStatus();
    const onKey = (e: KeyboardEvent) => {
      if (!status?.unlocked || e.defaultPrevented) return;
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key.toLowerCase() === "k") {
        e.preventDefault();
        palette = !palette;
      } else if (mod && e.key.toLowerCase() === "i") {
        e.preventDefault();
        openImport();
      } else if (e.key === "Escape" && !palette) {
        if (addMenu) addMenu = false;
        else if (nav.importOpen) nav.importOpen = false;
        else if (nav.gapsOpen) nav.gapsOpen = false;
        else if (form) form = null;
        else if (propertyForm) propertyForm = null;
        else selected = null;
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      stopDrops?.();
      window.removeEventListener("keydown", onKey);
      mq.removeEventListener("change", onScheme);
    };
  });
</script>

<DropOverlay canImport={!!status?.unlocked} />

{#if !status}
  <div></div>
{:else if !status.unlocked}
  <Unlock exists={status.exists} onUnlocked={refreshStatus} />
{:else}
  <div class="app">
    <nav>
      <div class="brand"><img class="logo" src="/logo.svg" alt="" /> Thunes</div>
      <button class="search" onclick={() => (palette = true)} title="Aller à, ouvrir un compte, chercher une opération">
        <span>Rechercher…</span><kbd>Ctrl K</kbd>
      </button>
      {#each NAV as [v, label, icon]}
        <button class="item" class:active={nav.view === v} aria-current={nav.view === v ? "page" : undefined} onclick={() => go(v)}>
          <span class="ico" aria-hidden="true">{icon}</span>{label}
        </button>
      {/each}
      <div class="spacer"></div>
      {#if links.length}
        <button class="item sync" disabled={syncing} onclick={() => syncAll(false)} title="Synchroniser Coinbase et les banques">
          <span><span class="ico" class:spin={syncing} aria-hidden="true">⟳</span>{syncing ? "Synchronisation…" : "Synchroniser"}</span>
          {#if lastSync && !syncing}<small>{ago(lastSync)}</small>{/if}
        </button>
      {/if}
      <button class="item" class:active={nav.view === "reglages"} aria-current={nav.view === "reglages" ? "page" : undefined} onclick={() => go("reglages")}>
        <span class="ico" aria-hidden="true">⚙</span>Réglages
      </button>
      <button class="item" onclick={lock}><span class="ico" aria-hidden="true">🔒</span>Verrouiller</button>
      {#if appVersion.value}<small class="version" title="Version de Thunes installée">Thunes {appVersion.value}</small>{/if}
    </nav>

    <main>
      <header class="top">
        <h1>{TITLES[nav.view]}</h1>
        <div class="top-actions">
          {#if syncNote}
            <button class="note warn" onclick={() => go("reglages", "sources")}>⚠ {syncNote}</button>
          {/if}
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
                  <button role="menuitem" onclick={() => { addMenu = false; openImport(); }}>
                    <strong>Des relevés à importer</strong><small>OFX, CSV ou PDF de ta banque · Ctrl+I · le plus simple</small>
                  </button>
                  <button role="menuitem" onclick={() => { addMenu = false; go("reglages", "sources"); }}>
                    <strong>Une connexion automatique</strong><small>Coinbase en 2 min ; banque : configuration avancée</small>
                  </button>
                </div>
              {/if}
            </div>
        </div>
      </header>

      {#if error}<p class="error">{error}</p>{/if}

      {#if allAccounts.length === 0}
        <!-- Coffre vide : pas de filtres tant qu'il n'y a rien à filtrer. -->
      {:else if nav.view === "patrimoine" || nav.view === "objectifs"}
        <ScopeBar onChange={refresh} />
      {:else if nav.view === "budget" && nav.budgetTab !== "commun"}
        <ScopeBar onChange={refresh} categories={false} />
      {/if}

      {#if nav.view === "budget"}
        <Budget scope={personsScope()} accounts={allAccounts} persons={people.list} version={dataVersion} onChanged={refresh} />
      {:else if nav.view === "objectifs"}
        <Goals scope={scopeValue()} persons={people.list} version={dataVersion} />
      {:else if nav.view === "transmission"}
        <People accounts={allAccounts} onChanged={refresh} mode="transmission" />
      {:else if nav.view === "reglages"}
        <Settings
          accounts={allAccounts}
          persons={people.list}
          {theme}
          onTheme={applyTheme}
          onLock={lock}
          onChanged={refresh}
          onAddAccount={(kind, institution) => (form = { account: null, preset: { kind, institution } })}
        />
      {:else if data && data.accounts.length === 0 && allAccounts.length === 0}
        <Welcome
          onAddAccount={(kind) => (form = { account: null, preset: kind ? { kind } : undefined })}
          onAddProperty={() => (propertyForm = { account: null })}
          onImport={openImport}
          onConnect={() => go("reglages", "sources")}
        />
      {:else if data && data.accounts.length === 0}
        <div class="card empty">
          <p class="muted">Rien dans ce périmètre. Change les filtres ci-dessus, ou renseigne les titulaires de tes comptes.</p>
        </div>
      {:else if data}
        <DataGaps version={dataVersion} handlers={gapHandlers} />
        <Dashboard {data} {ind} onOpen={(a) => (selected = a)}>
          {#snippet health()}{#if ind}<Health {ind} />{/if}{/snippet}
        </Dashboard>
        {#if ind}<Investments {ind} onOpen={(id) => (selected = allAccounts.find((a) => a.id === id) ?? null)} />{/if}
      {/if}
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
      accounts={allAccounts}
      onProperty={() => { form = null; propertyForm = { account: null }; }}
      onClose={() => (form = null)}
      onSaved={async (a) => {
        form = null;
        await refresh();
        selected = allAccounts.find((x) => x.id === a.id) ?? a;
      }}
    />
  {/if}
{/if}

{#if status?.unlocked && nav.importOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="drawer-veil" onclick={(e) => e.target === e.currentTarget && (nav.importOpen = false)}>
    <aside class="drawer" aria-label="Importer des relevés">
      <header>
        <h2>Importer des relevés</h2>
        <button class="btn ghost" onclick={() => (nav.importOpen = false)} aria-label="Fermer">✕</button>
      </header>
      <Import accounts={allAccounts} onChanged={refresh} />
    </aside>
  </div>
{/if}

{#if status?.unlocked && nav.cryptoOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="drawer-veil" onclick={(e) => e.target === e.currentTarget && (nav.cryptoOpen = false)}>
    <aside class="drawer" aria-label="Mes cryptos">
      <header>
        <h2>Mes cryptos <span class="muted sub">toutes plateformes</span></h2>
        <button class="btn ghost" onclick={() => (nav.cryptoOpen = false)} aria-label="Fermer">✕</button>
      </header>
      <CryptoPanel version={dataVersion} onChanged={refresh} />
    </aside>
  </div>
{/if}

{#if status?.unlocked && nav.gapsOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="drawer-veil" onclick={(e) => e.target === e.currentTarget && (nav.gapsOpen = false)}>
    <aside class="drawer" aria-label="Ce qu'il manque">
      <header>
        <h2>Ce qu'il manque <span class="muted sub">données à compléter pour des chiffres justes</span></h2>
        <button class="btn ghost" onclick={() => (nav.gapsOpen = false)} aria-label="Fermer">✕</button>
      </header>
      <DataGapsPanel handlers={gapHandlers} />
    </aside>
  </div>
{/if}

{#if status?.unlocked && palette}
  <CommandPalette accounts={allAccounts} onClose={() => (palette = false)} onAction={paletteAction} />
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
  .logo { width: 28px; height: 28px; display: block; }
  .item { border: none; background: none; text-align: left; font: inherit; cursor: pointer; }
  .item { padding: 8px 12px; border-radius: var(--radius-sm); color: var(--text-secondary); text-decoration: none; }
  .item.active { background: var(--surface-3); color: var(--text-primary); }
  .item:hover:not(.active) { background: var(--surface-2); color: var(--text-primary); }
  .top-actions { display: flex; gap: 8px; align-items: center; }
  .note { border: none; background: none; cursor: pointer; font-size: 13px; }
  .sync { display: flex; flex-direction: column; gap: 2px; }
  .sync small { font-size: 12px; color: var(--text-muted); padding-left: 26px; }
  .sync:disabled { cursor: default; }
  .ico { display: inline-block; width: 18px; margin-right: 8px; text-align: center; color: var(--text-muted); }
  .item.active .ico { color: var(--accent); }
  .search {
    display: flex; justify-content: space-between; align-items: center; margin: 0 0 12px; padding: 7px 10px;
    border: 1px solid var(--border); background: var(--surface-2); border-radius: var(--radius-sm); cursor: pointer;
    color: var(--text-muted); font: inherit; font-size: 13px;
  }
  .search:hover { color: var(--text-primary); }
  kbd { font: inherit; font-size: 12px; border: 1px solid var(--border); border-radius: 4px; padding: 0 5px; }
  .drawer-veil { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); z-index: 25; display: flex; justify-content: flex-end; }
  .drawer { width: min(980px, 96vw); height: 100%; overflow-y: auto; background: var(--bg); padding: 24px; display: flex; flex-direction: column; gap: 16px; box-shadow: var(--shadow); }
  .drawer header { display: flex; justify-content: space-between; align-items: center; }
  .drawer h2 { font-size: 18px; margin: 0; }
  .drawer h2 .sub { font-size: 13px; font-weight: 400; }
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
  .spin { display: inline-block; animation: spin 900ms linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .spacer { flex: 1; }
  .version { font-size: 12px; color: var(--text-muted); padding: 8px 12px 0; }
  main { padding: 28px 32px 48px; display: flex; flex-direction: column; gap: 20px; max-width: 1400px; width: 100%; }
  .top { display: flex; justify-content: space-between; align-items: center; }
  h1 { font-size: 22px; }
  .empty { display: flex; flex-direction: column; gap: 12px; align-items: flex-start; padding: 32px; }
  .empty p { margin: 0; max-width: 560px; line-height: 1.6; }
</style>
