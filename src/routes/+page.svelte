<script lang="ts">
  import { sheetCanClose } from "$lib/sidePanel";
  import { onMount, tick } from "svelte";
  import { api, errorMessage, type Account, type Dashboard as DashboardData, type Indicators, type Property, type VaultStatus } from "$lib/api";
  import Unlock from "$lib/Unlock.svelte";
  import DropOverlay from "$lib/DropOverlay.svelte";
  import { listenWindowDrops, setDropFallback } from "$lib/drop.svelte";
  import Dashboard from "$lib/Dashboard.svelte";
  import TodoPanel from "$lib/TodoPanel.svelte";
  import Investments from "$lib/Investments.svelte";
  import Tabs from "$lib/Tabs.svelte";
  import AccountForm from "$lib/AccountForm.svelte";
  import AccountPanel from "$lib/AccountPanel.svelte";
  import Welcome from "$lib/Welcome.svelte";
  import UsageAsk from "$lib/UsageAsk.svelte";
  import PropertyForm from "$lib/PropertyForm.svelte";
  import PropertyPanel from "$lib/PropertyPanel.svelte";
  import { initTextSize } from "$lib/textsize.svelte";
  import Realty from "$lib/Realty.svelte";
  import Home from "$lib/Home.svelte";
  import Lazy from "$lib/Lazy.svelte";
  import { preloadScreens } from "$lib/lazy";
  import Sidebar from "$lib/Sidebar.svelte";
  import BottomNav from "$lib/BottomNav.svelte";
  import SubNav from "$lib/SubNav.svelte";
  import SyncPicker from "$lib/SyncPicker.svelte";
  import AddMenu from "$lib/AddMenu.svelte";
  import Icon from "$lib/Icon.svelte";
  import TodoButton from "$lib/TodoButton.svelte";
  import UpdateNotice from "$lib/UpdateNotice.svelte";
  import DeviceSyncBanner from "$lib/DeviceSyncBanner.svelte";
  import { startDeviceSync } from "$lib/deviceSync.svelte";
  import { discreet, loadDiscreet, toggleDiscreet } from "$lib/discreet.svelte";
  import { refreshCustomCats } from "$lib/customCategories.svelte";
  import { refreshWork, work } from "$lib/drafts.svelte";
  import { pageInfo, sectionOf, visibleSubs, type Household } from "$lib/pages";
  import { menu } from "$lib/menu.svelte";
  import { loadUsages, usages, type Usage } from "$lib/usages.svelte";
  import CommandPalette from "$lib/CommandPalette.svelte";
  import ScopeBar from "$lib/ScopeBar.svelte";
  import { loadPersons, people, personsScope, scope, scopeValue } from "$lib/scope.svelte";
  import { back, go, history, importFiles, nav, openImport, openTodo, tabOf, type TransmissionTab } from "$lib/nav.svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import type { AccountKind, Link, SyncChoice, SyncReport } from "$lib/api";
  import { themeChanged } from "$lib/theme.svelte";
  import { appVersion, loadVersion } from "$lib/version.svelte";
  import { onImportSaved } from "$lib/imports.svelte";
  import { assistant, assistantReady, loadAssistant, resetAssistant, toggleAssistant } from "$lib/assistant-state.svelte";
  import { mobile, shortcut } from "$lib/platform";
  import { onBackButtonPress } from "@tauri-apps/api/app";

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
  /** All accounts, unfiltered (imports, gifts). */
  let allAccounts = $state<Account[]>([]);
  let syncing = $state(false);
  let syncNote = $state("");
  let links = $state<Link[]>([]);
  const lastSync = $derived(
    links.map((l) => l.last_sync_at).filter((x): x is string => !!x).sort().at(-1) ?? null,
  );
  let addMenu = $state(false);
  let palette = $state(false);
  /** Narrow window (≤ 1100 px): the menu slides in over the page. */
  let menuOpen = $state(false);
  /**
   * Changes on every data modification (input, sync, import…): screens
   * receive it as `version` and reload their figures. We don't recreate them
   * (`{#key}`): that used to close open panels and erase the input in progress.
   */
  let dataVersion = $state(0);

  // The menu describes the household, not the filter: a joint account seen once stays seen,
  // even when filtering on a person or a category.
  let jointSeen = $state(false);
  $effect(() => {
    if ((data?.accounts ?? []).some((s) => !s.account.archived && s.account.kind === "compte_courant" && s.owners.length > 1)) jointSeen = true;
  });
  /** What the household owns: the menu hides pages that don't apply to it. */
  // A page is useful if "Ce qui te concerne" ticks it, or as soon as some data relates to it.
  const household = $derived.by((): Household | null => {
    if (!allAccounts.length) return null;
    const live = allAccounts.filter((a) => !a.archived);
    const has = (...k: AccountKind[]) => live.some((a) => k.includes(a.kind));
    const said = usages.list;
    const ticked = (u: Usage) => !!said?.includes(u);
    const income = (k: string) => (ind?.budget.income_by_kind ?? []).some((x) => x.kind === k && x.amount_cents > 0);
    return {
      immobilier: has("immobilier", "credit") || ticked("immobilier") || ticked("location"),
      crypto: has("crypto") || ticked("crypto"),
      joint: jointSeen || people.list.some((p) => !p.archived && p.relation === "conjoint") || ticked("couple"),
      contrat: has("assurance_vie", "per"),
      famille: people.list.some((p) => !p.archived && p.relation !== "moi") || ticked("enfants"),
      salarie: said === null || ticked("salarie") || income("salaire") || has("epargne_salariale"),
      independant: said === null || ticked("independant") || income("independant"),
    };
  });
  const me = $derived(people.list.find((p) => p.relation === "moi" && !p.archived) ?? null);
  const info = $derived(pageInfo(nav.view, tabOf(nav.view)));
  /** Home's title: a greeting, instead of « Accueil » and a sentence under it. */
  const hello = $derived(`${new Date().getHours() >= 18 || new Date().getHours() < 5 ? "Bonsoir" : "Bonjour"}${me ? ` ${me.name}` : ""}`);
  /** Click on the section name in the breadcrumb: its first visible page. */
  function goSection() {
    const s = sectionOf(nav.view);
    if (!s) return;
    const subs = visibleSubs(s, household, menu.showAll);
    go(s.view, subs[0]?.tab);
  }

  // Transient message at the bottom right.
  let toast = $state("");
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function notify(msg: string, ms = 4000) {
    toast = msg;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), ms);
  }

  // Theme: automatic (system), light or dark. Charts redraw themselves
  // via `themeChanged()` (see theme.svelte.ts).
  type ThemeMode = "auto" | "light" | "dark";
  let theme = $state<ThemeMode>("auto");
  function applyTheme(mode: ThemeMode) {
    theme = mode;
    try { localStorage.setItem("thunes.theme", mode); } catch { /* storage unavailable */ }
    if (mode === "auto") delete document.documentElement.dataset.theme;
    else document.documentElement.dataset.theme = mode;
    themeChanged();
  }

  /** « Synchroniser » clicked: choose the connections and accounts first. */
  let picking = $state(false);
  async function askSync() {
    try {
      links = await api.listLinks();
    } catch { /* the dialog shows the error */ }
    if (links.length === 0) go("reglages", "sources");
    else picking = true;
  }

  /** Syncs all connections (or the chosen ones); `auto` = only if the last sync is more than 6 h old. */
  async function syncAll(auto = false, choices: SyncChoice[] | null = null) {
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
      const reports: SyncReport[] = choices ? await api.syncSelected(choices) : await api.syncAll();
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

  function checkRules() {
    api.rulesRefresh(false).then((r) => {
      if (r.changes.length) {
        notify(r.changes.length > 1 ? `${r.changes.length} chiffres officiels ont changé : voir « À faire »` : `${r.changes[0].title}`);
        refresh();
      }
    }).catch(() => {});
  }
  // The app can stay open for days: check the official figures again every 6 hours.
  $effect(() => {
    const t = setInterval(() => { if (status?.unlocked) checkRules(); }, 6 * 3600_000);
    return () => clearInterval(t);
  });

  async function refreshStatus(known?: VaultStatus) {
    status = known ?? (await api.vaultStatus());
    if (status.unlocked) {
      refreshCustomCats();
      startDeviceSync();
      await refresh();
      preloadScreens();
      syncAll(true);
      // Stock prices for PEA/CTO holdings: once a day, in the background.
      api.quotesRefresh(false).then((r) => { if (!r.skipped && r.added) refresh(); }).catch(() => {});
      // ECB exchange rates for foreign currency accounts: once a day.
      api.fxRefresh(false).then((r) => { if (!r.skipped && r.added) refresh(); }).catch(() => {});
      // Official rates and scales (Livret A, PASS, tax scale): once a day; a change lands in « À faire ».
      checkRules();
    }
  }

  // An import finished in the background (outside its screen) refreshes the figures.
  onImportSaved(() => refresh());
  // Everything fires at once: the core reads in parallel (see the performance audit).
  async function refresh() {
    try {
      const asked = JSON.stringify(scopeValue());
      const indicators = api.financeIndicators(scopeValue());
      indicators.catch(() => {});
      [, , , data, properties, allAccounts] = await Promise.all([
        loadPersons(),
        usages.loaded ? null : loadUsages(),
        assistant.loaded ? null : loadAssistant(),
        api.dashboard(scopeValue()),
        api.listProperties(),
        api.listAccounts(),
      ]);
      // A deleted person left the filter in the meantime: figures must be reloaded.
      const scopeChanged = JSON.stringify(scopeValue()) !== asked;
      if (scopeChanged) data = await api.dashboard(scopeValue());
      if (selected) selected = allAccounts.find((a) => a.id === selected!.id) ?? null;
      dataVersion++;
      refreshWork(true);
      ind = scopeChanged ? await api.financeIndicators(scopeValue()) : await indicators;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /**
   * Vault opened. If it's a different vault than last time, the UI
   * starts from scratch: nothing from the old vault (filter people, in-memory
   * lists, displayed drafts) must leak into the new one.
   */
  const VAULT_KEY = "thunes.vault";
  async function afterUnlock() {
    const next = await api.vaultStatus();
    const id = next.vault?.id ?? "";
    let previous: string | null = null;
    try { previous = localStorage.getItem(VAULT_KEY); } catch { /* storage unavailable */ }
    if (previous !== null && previous !== id) {
      try {
        localStorage.setItem(VAULT_KEY, id);
        localStorage.removeItem("thunes.scope");
      } catch { /* same */ }
      location.reload();
      return;
    }
    try { localStorage.setItem(VAULT_KEY, id); } catch { /* same */ }
    await refreshStatus(next);
  }

  async function lock() {
    await api.lock();
    resetAssistant();
    data = null;
    ind = null;
    selected = null;
    await refreshStatus();
  }

  // "Brouillon gardé…" (draft kept): tells, when a screen closes, where to find one's work.
  $effect(() => {
    if (!work.toastKey) return;
    notify(work.toast, 7000);
  });

  // First steps are done as soon as there is an account: their draft is no longer needed.
  $effect(() => {
    if (allAccounts.length && work.list.some((w) => w.kind === "welcome")) api.deleteDraft("welcome").then(() => refreshWork());
  });

  // Resuming an account or property form from "À reprendre".
  $effect(() => {
    const r = nav.resume;
    if (!r || !(r.startsWith("property:") || r.startsWith("account:"))) return;
    nav.resume = null;
    const id = r.split(":")[1];
    const account = id === "new" ? null : (allAccounts.find((a) => a.id === Number(id)) ?? null);
    if (id !== "new" && !account) return;
    if (r.startsWith("property:")) {
      form = null;
      propertyForm = { account };
    } else {
      propertyForm = null;
      form = { account };
    }
  });

  // Changing page closes the open sheet: it belonged to the page left
  // (previously, an account sheet stayed on top of "Mon impôt" or Preferences).
  // Declared before the next effect: a link that changes page THEN opens an account keeps its sheet.
  let sheetPage = "";
  $effect(() => {
    const page = `${nav.view}/${tabOf(nav.view) ?? ""}`;
    if (sheetPage && page !== sheetPage) {
      selected = null;
      nav.gapsOpen = false;
    }
    sheetPage = page;
  });

  // A screen requests opening an account (palette, investments table…).
  $effect(() => {
    const id = nav.openAccountId;
    if (id === null) return;
    selected = allAccounts.find((a) => a.id === id) ?? null;
    nav.openAccountId = null;
  });

  /** "Ce qu'il manque" (what's missing) links that open an add form. */
  const gapHandlers = {
    addAccount: () => (form = { account: null }),
    addProperty: () => (propertyForm = { account: null }),
  };

  // Discreet mode: amounts masked everywhere (eye at the top right, Ctrl+Shift+M).
  async function switchDiscreet() {
    await toggleDiscreet();
    notify(discreet.on ? `Montants masqués (${shortcut("Ctrl+Maj+M")} pour les revoir)` : "Montants affichés", 2500);
  }

  function paletteAction(a: string) {
    if (a === "discreet") switchDiscreet();
    if (a === "add-account") form = { account: null };
    else if (a === "add-property") propertyForm = { account: null };
    else if (a === "sync") askSync();
    else if (a === "lock") lock();
    else if (a.startsWith("theme-")) applyTheme(a.slice(6) as ThemeMode);
  }

  // "Ajouter mon compte courant" link (recurring transactions without an account).
  $effect(() => {
    if (nav.intent === "new_current_account") {
      nav.intent = null;
      form = { account: null, preset: { kind: "compte_courant" } };
    }
  });

  // Files dropped outside a zone: the import analyzes them (vault open only).
  $effect(() => {
    setDropFallback(status?.unlocked ? importFiles : null);
  });

  onMount(() => {
    initTextSize();
    let stopDrops: (() => void) | undefined;
    listenWindowDrops().then((un) => (stopDrops = un));
    try { theme = (localStorage.getItem("thunes.theme") as ThemeMode) || "auto"; } catch { /* same */ }
    if (theme !== "auto") document.documentElement.dataset.theme = theme;
    const mq = window.matchMedia("(prefers-color-scheme: light)");
    const onScheme = () => { if (theme === "auto") themeChanged(); };
    mq.addEventListener("change", onScheme);
    refreshStatus();
    loadDiscreet();
    // Background (system tray): sync done, vault locked from
    // the icon, click on a reminder notification.
    const unlisten: UnlistenFn[] = [];
    if ("__TAURI_INTERNALS__" in window) {
      listen<{ ok: number; failed: string[] }>("background-synced", async (e) => {
        if (!status?.unlocked) return;
        syncNote = e.payload.failed.length ? `${e.payload.failed.length} connexion(s) en erreur : ${e.payload.failed.join(", ")}` : "";
        links = await api.listLinks();
        await refresh();
      }).then((u) => unlisten.push(u));
      listen("vault-locked", () => {
        data = null;
        ind = null;
        selected = null;
        refreshStatus();
      }).then((u) => unlisten.push(u));
      listen("open-gaps", () => {
        if (status?.unlocked) openTodo();
      }).then((u) => unlisten.push(u));
    }
    const onKey = (e: KeyboardEvent) => {
      if (!status?.unlocked || e.defaultPrevented) return;
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.shiftKey && e.key.toLowerCase() === "m") {
        e.preventDefault();
        switchDiscreet();
      } else if (mod && e.key.toLowerCase() === "k") {
        e.preventDefault();
        palette = !palette;
      } else if (mod && e.key.toLowerCase() === "i") {
        e.preventDefault();
        openImport();
      } else if (mod && e.key.toLowerCase() === "n") {
        e.preventDefault();
        addMenu = true;
      } else if (mod && !e.shiftKey && e.key.toLowerCase() === "j" && assistantReady()) {
        // Ctrl+J (as in Linear and Raycast); preventDefault also keeps WebView2
        // from opening its downloads panel on Windows.
        e.preventDefault();
        toggleAssistant();
      } else if (e.altKey && e.key === "ArrowLeft" && !palette && !addMenu) {
        e.preventDefault();
        back();
      } else if (e.key === "Escape" && !palette && !addMenu) {
        if (menuOpen) menuOpen = false;
        // The assistant slides over everything else (sheets included): it closes first.
        else if (assistant.open && assistantReady()) assistant.open = false;
        else if (nav.gapsOpen) nav.gapsOpen = false;
        else if (form) form = null;
        else if (propertyForm) propertyForm = null;
        else if (selected && sheetCanClose()) selected = null;
        else if (nav.view === "import") back() || go("accueil");
      }
    };
    // Mouse "back" button.
    const onMouse = (e: MouseEvent) => {
      if (status?.unlocked && e.button === 3) {
        e.preventDefault();
        back();
      }
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("mouseup", onMouse);
    // Android "back" (button or gesture): closes what is open, then goes
    // back to the previous page; at the start, twice to leave Thunes.
    let leaveAsked = 0;
    if (mobile && "__TAURI_INTERNALS__" in window) {
      onBackButtonPress(() => {
        if (palette) palette = false;
        else if (addMenu) addMenu = false;
        else if (menuOpen) menuOpen = false;
        else if (assistant.open) assistant.open = false;
        else if (nav.gapsOpen) nav.gapsOpen = false;
        else if (form) form = null;
        else if (propertyForm) propertyForm = null;
        else if (selected) selected = null;
        else if (status?.unlocked && back()) { /* previous page */ }
        else if (status?.unlocked && nav.view !== "accueil") go("accueil");
        else if (Date.now() - leaveAsked < 2500) api.quitApp();
        else {
          leaveAsked = Date.now();
          notify("Appuie encore sur Retour pour quitter Thunes", 2500);
        }
      }).then((l) => unlisten.push(() => l.unregister()));
    }
    return () => {
      stopDrops?.();
      unlisten.forEach((u) => u());
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mouseup", onMouse);
      mq.removeEventListener("change", onScheme);
    };
  });

  // Page change: scroll back to the top, and the title takes focus when
  // arriving via the menu (screen reader, keyboard). A link targeting a
  // field keeps control: it sets focus after this render.
  const TRANSMISSION_TABS: { tab: TransmissionTab; label: string }[] = [
    { tab: "ensemble", label: "Vue d'ensemble" },
    { tab: "donations", label: "Donations" },
    { tab: "assurances", label: "Assurance vie, PER, prévoyance" },
  ];
  let pageTitle: HTMLHeadingElement | undefined = $state();
  let lastPage = "";
  $effect(() => {
    const key = `${nav.view}/${tabOf(nav.view) ?? ""}`;
    if (key === lastPage) return;
    menuOpen = false;
    const first = lastPage === "";
    lastPage = key;
    if (first) return;
    tick().then(() => {
      window.scrollTo(0, 0);
      for (let el = pageTitle?.parentElement; el; el = el.parentElement) if (el.scrollTop) el.scrollTop = 0;
      const a = document.activeElement;
      if (!a || a === document.body || a.closest("nav.side, .palette, [role='dialog']")) pageTitle?.focus({ preventScroll: true });
    });
  });
</script>

<DropOverlay canImport={!!status?.unlocked} />

{#if !status}
  <div></div>
{:else if !status.unlocked}
  <Unlock {status} onUnlocked={afterUnlock} />
{:else}
  <div class="app">
    <Sidebar
      open={menuOpen}
      onClose={() => (menuOpen = false)}
      {household}
      version={appVersion.value ?? ""}
      {syncing}
      {lastSync}
      hasLinks={links.length > 0}
      onSearch={() => (palette = true)}
      onSync={askSync}
      onLock={lock}
      vaultName={status.vaults.length > 1 ? (status.vault?.name ?? "") : ""}
    />

    {#if menuOpen}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="menu-veil" onclick={() => (menuOpen = false)}></div>
    {/if}

    <main>
      <header class="top">
        <div class="titles">
          {#if history.stack.length || info.crumbs.length}
            <div class="crumbs">
              {#if history.stack.length}
                <button class="back" onclick={back} title="Revenir à la page précédente (Alt+←)"><Icon name="back" size={14} />Retour</button>
              {/if}
              {#if info.crumbs.length}
                <nav class="trail" aria-label="Fil d'Ariane">
                  <button class="crumb" onclick={goSection}>{info.crumbs[0]}</button><span aria-hidden="true">›</span><span>{info.title}</span>
                </nav>
              {/if}
            </div>
          {/if}
          <!-- The page's question stays in the search (Ctrl+K) and in the title's
               tooltip: a sentence under every title repeated it (audit v19, R1). -->
          <h1 tabindex="-1" bind:this={pageTitle} title={info.question || undefined}>{nav.view === "accueil" ? hello : info.title}</h1>
        </div>
        <!-- Menu button and actions: a bar that stays at the top of the screen
             while scrolling, as soon as the menu is a drawer (≤ 1100 px). -->
        <div class="bar">
        <!-- ≤ 1100 px: the menu is the rail or the bottom bar; « Retour » sits here. -->
        <button class="btn ghost back-btn" class:hidden={!history.stack.length} onclick={back} aria-label="Revenir à la page précédente" title="Revenir à la page précédente">
          <Icon name="back" size={20} />
        </button>
        <div class="top-actions">
          {#if syncNote}
            <button class="note warn" onclick={() => go("reglages", "sources")}>⚠ {syncNote}</button>
          {/if}
          <UpdateNotice />
          <button class="btn ghost eye" class:on={discreet.on} onclick={switchDiscreet} aria-pressed={discreet.on}
            title={discreet.on ? `Montrer les montants (${shortcut("Ctrl+Maj+M")})` : `Masquer les montants, pour montrer l'écran sans les dévoiler (${shortcut("Ctrl+Maj+M")})`}
            aria-label={discreet.on ? "Montrer les montants" : "Masquer les montants"}><Icon name={discreet.on ? "eye-off" : "eye"} size={18} /></button>
          <TodoButton />
          {#if assistantReady()}
            <button class="btn assistant-btn" class:on={assistant.open} aria-pressed={assistant.open} onclick={toggleAssistant}
              title={`Poser une question sur tes chiffres (${shortcut("Ctrl+J")})`}>
              <Icon name="assistant" size={16} /><span class="wide-only">Assistant</span>{#if assistant.unread}<span class="dot" aria-label="nouvelle réponse"></span>{/if}
            </button>
          {/if}
          <button class="btn primary" onclick={() => (addMenu = true)} title="Ajouter un compte, un bulletin, un relevé, une donation… (Ctrl+N)" aria-label="Ajouter"><Icon name="plus" size={16} /><span class="wide-only">Ajouter</span></button>
        </div>
        </div>
      </header>

      <SubNav {household} />
      <DeviceSyncBanner />
      {#if error}<p class="error">{error}</p>{/if}

      {#if allAccounts.length === 0 || nav.view === "import" || nav.view === "assistant" || nav.view === "reglages" || nav.view === "famille"}
        <!-- No filter: empty vault, import, settings and family concern the whole household. -->
      {:else if nav.view === "budget" || nav.view === "revenus"}
        {#if !(nav.view === "budget" && nav.budgetTab === "commun")}<ScopeBar onChange={refresh} categories={false} />{/if}
      {:else if !(nav.view === "patrimoine" && nav.wealthTab === "crypto")}
        <ScopeBar onChange={refresh} />
      {/if}

      {#if nav.view === "import"}
        <Lazy screen="import" accounts={allAccounts} onChanged={refresh} />
      {:else if nav.view === "assistant"}
        <Lazy screen="assistant" />
      {:else if allAccounts.length === 0 && (nav.view === "accueil" || nav.view === "patrimoine")}
        <Welcome
          onAddAccount={(kind) => (form = { account: null, preset: kind ? { kind } : undefined })}
          onAddProperty={() => (propertyForm = { account: null })}
          onImport={openImport}
          onConnect={() => go("reglages", "sources")}
        />
      {:else if nav.view === "accueil"}
        {#if usages.loaded && usages.list === null}
          <UsageAsk accounts={allAccounts} persons={people.list} incomeKinds={(ind?.budget.income_by_kind ?? []).filter((x) => x.amount_cents > 0).map((x) => x.kind)} />
        {/if}
        {#if data}<Home {data} {ind} {me} version={dataVersion} handlers={gapHandlers} />{/if}
      {:else if nav.view === "patrimoine"}
        {#if nav.wealthTab === "crypto"}
          <Lazy screen="crypto" version={dataVersion} onChanged={refresh} />
        {:else if data && data.accounts.length === 0}
          <div class="card empty">
            <p class="muted">Rien dans ce périmètre. Change les filtres ci-dessus, ou renseigne les titulaires de tes comptes.</p>
          </div>
        {:else if data && nav.wealthTab === "immobilier"}
          <Realty {data} {ind} {properties} onOpen={(a) => (selected = a)} onAdd={() => (propertyForm = { account: null })} />
        {:else if data && nav.wealthTab === "comptes"}
          <Dashboard {data} {ind} part="comptes" onOpen={(a) => (selected = a)} />
          <Lazy screen="goals" scope={scopeValue()} persons={people.list} version={dataVersion} part="plafonds" />
        {:else if data}
          <Dashboard {data} {ind} part="vue" onOpen={(a) => (selected = a)} />
          {#if ind}<Investments {ind} part="vue" />{/if}
          <p><button class="bridge" onclick={() => go("patrimoine", "comptes")}>Le détail compte par compte, avec frais et rendement : Mes comptes</button></p>
        {/if}
      {:else if nav.view === "budget"}
        <Lazy screen="budget" scope={personsScope()} accounts={allAccounts} persons={people.list} version={dataVersion} onChanged={refresh} />
      {:else if nav.view === "revenus"}
        <Lazy screen="revenus" scope={personsScope()} persons={people.list} version={dataVersion} onChanged={refresh} />
      {:else if nav.view === "objectifs"}
        <Lazy screen="goals" scope={scopeValue()} persons={people.list} version={dataVersion} part={nav.goalsTab} />
      {:else if nav.view === "famille"}
        {#if nav.familyTab === "transmission"}
          <Tabs label="Transmission" tabs={TRANSMISSION_TABS.map((t) => ({ value: t.tab, label: t.label }))} bind:value={nav.transmissionTab} />
          {#if nav.transmissionTab === "assurances"}
            <Lazy screen="lifeInsurance" accounts={allAccounts} refreshKey={dataVersion} />
          {:else if nav.transmissionTab === "donations"}
            <Lazy screen="people" accounts={allAccounts} onChanged={refresh} mode="donations" />
          {:else}
            <Lazy screen="estateOverview" refreshKey={dataVersion} />
          {/if}
        {:else if nav.familyTab === "dossier"}
          <Lazy screen="dossier" accounts={allAccounts} refreshKey={dataVersion} />
        {:else}
          <Lazy screen="people" accounts={allAccounts} onChanged={refresh} mode="personnes" />
        {/if}
      {:else if nav.view === "reglages"}
        <Lazy screen="settings"
          accounts={allAccounts}
          persons={people.list}
          {theme}
          onTheme={applyTheme}
          onLock={lock}
          onChanged={refresh}
          onAddAccount={(kind: AccountKind, institution?: string) => (form = { account: null, preset: { kind, institution } })}
        />
      {/if}
    </main>
    <BottomNav {household} {menuOpen} onMenu={() => (menuOpen = !menuOpen)} />
    {#if assistant.open && assistantReady()}
      <Lazy screen="assistantPanel" onClose={() => (assistant.open = false)} />
    {/if}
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
      forecast={ind?.forecast ?? null}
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

{#if status?.unlocked && nav.gapsOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="drawer-veil" onclick={(e) => e.target === e.currentTarget && (nav.gapsOpen = false)}>
    <aside class="drawer" aria-label="À faire">
      <header>
        <h2>À faire <span class="muted sub">bientôt, à reprendre, à compléter</span></h2>
        <button class="btn ghost" onclick={() => (nav.gapsOpen = false)} aria-label="Fermer">✕</button>
      </header>
      <TodoPanel handlers={gapHandlers} />
    </aside>
  </div>
{/if}

{#if status?.unlocked && addMenu}
  <AddMenu onClose={() => (addMenu = false)} onAction={paletteAction} accounts={allAccounts} />
{/if}

{#if status?.unlocked && palette}
  <CommandPalette accounts={allAccounts} onClose={() => (palette = false)} onAction={paletteAction} />
{/if}

{#if status?.unlocked && nav.bilanOpen}
  <Lazy screen="bilan" onClose={() => (nav.bilanOpen = false)} />
{/if}

{#if status?.unlocked && picking}
  <SyncPicker
    onClose={() => (picking = false)}
    onManage={() => { picking = false; go("reglages", "sources"); }}
    onConfirm={(choices) => { picking = false; syncAll(false, choices); }} />
{/if}

{#if toast}<div class="toast" role="status">✓ {toast}</div>{/if}

<style>
  /* minmax(0, 1fr): a wide table scrolls inside its card instead of widening the whole page. */
  .app { display: grid; grid-template-columns: 236px minmax(0, 1fr); min-height: 100vh; }
  /* Base rules first: the screen-size rules below must come after them to win. */
  main { padding: 24px 32px 48px; display: flex; flex-direction: column; gap: 20px; max-width: 1400px; width: 100%; box-sizing: border-box; min-width: 0; }
  .top { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; }
  .bar { display: flex; align-items: center; gap: 8px; flex: none; }
  .top-actions { display: flex; gap: 8px; align-items: center; flex: none; }
  .titles { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  h1 { font-size: 24px; margin: 0; }
  .crumbs { display: flex; align-items: center; gap: 10px; font-size: 13px; color: var(--text-secondary); margin-bottom: 4px; }
  .back-btn { display: none; padding: 6px; flex: none; }
  .back-btn.hidden { visibility: hidden; }
  .menu-veil { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); z-index: 34; }
  /* Large screens: the content stays at a readable width, centred. */
  @media (min-width: 1800px) {
    main { max-width: 1600px; margin-inline: auto; }
  }
  /* Tablet and small windows (≤ 1100 px): the menu is a rail of icons (phone: a
     bar at the bottom); the bar (Retour, À faire, +) stays at the top of the
     screen, under the sheets and windows (z-index 10 and more); the section's
     pages are tabs under the title (SubNav), which replace the breadcrumb.
     Audit audit-v18-responsive. */
  @media (max-width: 1100px) {
    .app { grid-template-columns: 84px minmax(0, 1fr); }
    .back-btn { display: inline-flex; }
    .crumbs { display: none; }
    main { padding: 0 20px 40px; gap: 16px; }
    .top { display: contents; }
    .bar {
      position: sticky; top: 0; z-index: 8; order: -1; justify-content: space-between;
      margin: 0 -20px; padding: 8px 20px; background: var(--bg);
      border-bottom: 1px solid var(--border);
    }
    .top-actions { flex: 0 1 auto; min-width: 0; flex-wrap: wrap; justify-content: flex-end; }
  }
  /* Phone: almost no margin around the app, room for the bottom bar, icon-only buttons. */
  @media (max-width: 640px) {
    .app { grid-template-columns: minmax(0, 1fr); }
    main { padding: 0 8px calc(88px + env(safe-area-inset-bottom)); gap: 12px; }
    .bar { margin: 0 -8px; padding: 6px 8px; }
    .top-actions { gap: 4px; }
    .top-actions .wide-only { display: none; }
    .top-actions .btn.primary { padding: 8px 10px; }
    h1 { font-size: 20px; }
  }
  .assistant-btn { display: inline-flex; align-items: center; gap: 6px; position: relative; }
  .assistant-btn.on { color: var(--accent); background: var(--accent-soft); }
  .assistant-btn .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--accent); position: absolute; top: 3px; right: 3px; }
  .eye { display: inline-flex; align-items: center; padding: 6px 8px; }
  .eye.on { color: var(--accent); background: var(--accent-soft); }
  .note { border: none; background: none; cursor: pointer; font-size: 13px; }
  .drawer-veil { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); z-index: 25; display: flex; justify-content: flex-end; }
  .drawer { width: min(980px, 96vw); height: 100%; overflow-y: auto; background: var(--bg); padding: 24px; display: flex; flex-direction: column; gap: 16px; box-shadow: var(--shadow); }
  .drawer header { display: flex; justify-content: space-between; align-items: center; }
  .drawer h2 { font-size: 18px; margin: 0; }
  h1:focus { outline: none; }
  .back {
    display: inline-flex; align-items: center; gap: 4px; font: inherit; font-size: 13px; cursor: pointer; color: var(--text-primary);
    border: 1px solid var(--border); background: var(--surface-1); border-radius: var(--radius-sm); padding: 3px 10px 3px 6px;
  }
  .back:hover { background: var(--surface-3); }
  .trail { display: flex; align-items: center; gap: 6px; }
  .crumb { border: none; background: none; padding: 0; font: inherit; color: var(--text-secondary); cursor: pointer; }
  .crumb:hover { color: var(--text-primary); text-decoration: underline; }
  .empty { display: flex; flex-direction: column; gap: 12px; align-items: flex-start; padding: 32px; }
  .empty p { margin: 0; max-width: 560px; line-height: 1.6; }
</style>
