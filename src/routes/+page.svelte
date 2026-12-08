<script lang="ts">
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
  import AddMenu from "$lib/AddMenu.svelte";
  import Icon from "$lib/Icon.svelte";
  import TodoButton from "$lib/TodoButton.svelte";
  import UpdateNotice from "$lib/UpdateNotice.svelte";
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
  import type { AccountKind, Link, SyncReport } from "$lib/api";
  import { themeChanged } from "$lib/theme.svelte";
  import { appVersion, loadVersion } from "$lib/version.svelte";
  import { onImportSaved } from "$lib/imports.svelte";
  import { assistant, loadAssistant, resetAssistant } from "$lib/assistant-state.svelte";
  import { shortcut } from "$lib/platform";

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

  // Le menu décrit le foyer, pas le filtre : un compte joint vu une fois le reste,
  // même quand on filtre sur une personne ou une catégorie.
  let jointSeen = $state(false);
  $effect(() => {
    if ((data?.accounts ?? []).some((s) => !s.account.archived && s.account.kind === "compte_courant" && s.owners.length > 1)) jointSeen = true;
  });
  /** Ce que possède le foyer : le menu masque les pages qui ne le concernent pas. */
  // Une page sert si « Ce qui te concerne » la coche, ou dès que des données la concernent.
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
  /** Clic sur le nom de la rubrique dans le fil d'Ariane : sa première page visible. */
  function goSection() {
    const s = sectionOf(nav.view);
    if (!s) return;
    const subs = visibleSubs(s, household, menu.showAll);
    go(s.view, subs[0]?.tab);
  }

  // Message éphémère en bas à droite.
  let toast = $state("");
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function notify(msg: string, ms = 4000) {
    toast = msg;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), ms);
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

  async function refreshStatus(known?: VaultStatus) {
    status = known ?? (await api.vaultStatus());
    if (status.unlocked) {
      refreshCustomCats();
      await refresh();
      preloadScreens();
      syncAll(true);
      // Cours de bourse des lignes PEA/CTO : une fois par jour, en arrière-plan.
      api.quotesRefresh(false).then((r) => { if (!r.skipped && r.added) refresh(); }).catch(() => {});
      // Taux de change BCE des comptes en devises : une fois par jour.
      api.fxRefresh(false).then((r) => { if (!r.skipped && r.added) refresh(); }).catch(() => {});
    }
  }

  // Un import fini en arrière-plan (hors de son écran) rafraîchit les chiffres.
  onImportSaved(() => refresh());
  // Tout part en même temps : le cœur lit en parallèle (voir l'audit de performances).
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
      // Une personne supprimée a quitté le filtre entre-temps : chiffres à relire.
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
   * Coffre ouvert. Si c'est un autre coffre que la dernière fois, l'interface
   * repart de zéro : rien de l'ancien coffre (personnes du filtre, listes en
   * mémoire, brouillons affichés) ne doit déborder sur le nouveau.
   */
  const VAULT_KEY = "thunes.vault";
  async function afterUnlock() {
    const next = await api.vaultStatus();
    const id = next.vault?.id ?? "";
    let previous: string | null = null;
    try { previous = localStorage.getItem(VAULT_KEY); } catch { /* stockage indisponible */ }
    if (previous !== null && previous !== id) {
      try {
        localStorage.setItem(VAULT_KEY, id);
        localStorage.removeItem("thunes.scope");
      } catch { /* idem */ }
      location.reload();
      return;
    }
    try { localStorage.setItem(VAULT_KEY, id); } catch { /* idem */ }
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

  // « Brouillon gardé… » : dit à la fermeture d'un écran où retrouver son travail.
  $effect(() => {
    if (!work.toastKey) return;
    notify(work.toast, 7000);
  });

  // Premiers pas terminés dès qu'il y a un compte : leur brouillon n'a plus lieu d'être.
  $effect(() => {
    if (allAccounts.length && work.list.some((w) => w.kind === "welcome")) api.deleteDraft("welcome").then(() => refreshWork());
  });

  // Reprise d'un formulaire de compte ou de bien depuis « À reprendre ».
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

  // Changer de page ferme la fiche ouverte : elle appartenait à la page quittée
  // (avant, la fiche d'un compte restait par-dessus « Mon impôt » ou les Préférences).
  // Déclaré avant l'effet suivant : une passerelle qui change de page PUIS ouvre un compte garde sa fiche.
  let sheetPage = "";
  $effect(() => {
    const page = `${nav.view}/${tabOf(nav.view) ?? ""}`;
    if (sheetPage && page !== sheetPage) {
      selected = null;
      nav.gapsOpen = false;
    }
    sheetPage = page;
  });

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

  // Mode discret : montants masqués partout (œil en haut à droite, Ctrl+Maj+M).
  async function switchDiscreet() {
    await toggleDiscreet();
    notify(discreet.on ? `Montants masqués (${shortcut("Ctrl+Maj+M")} pour les revoir)` : "Montants affichés", 2500);
  }

  function paletteAction(a: string) {
    if (a === "discreet") switchDiscreet();
    if (a === "add-account") form = { account: null };
    else if (a === "add-property") propertyForm = { account: null };
    else if (a === "sync") syncAll(false);
    else if (a === "lock") lock();
    else if (a.startsWith("theme-")) applyTheme(a.slice(6) as ThemeMode);
  }

  // Passerelle « Ajouter mon compte courant » (opérations permanentes sans compte).
  $effect(() => {
    if (nav.intent === "new_current_account") {
      nav.intent = null;
      form = { account: null, preset: { kind: "compte_courant" } };
    }
  });

  // Fichiers déposés hors d'une zone : l'import les analyse (coffre ouvert seulement).
  $effect(() => {
    setDropFallback(status?.unlocked ? importFiles : null);
  });

  onMount(() => {
    initTextSize();
    let stopDrops: (() => void) | undefined;
    listenWindowDrops().then((un) => (stopDrops = un));
    try { theme = (localStorage.getItem("thunes.theme") as ThemeMode) || "auto"; } catch { /* idem */ }
    if (theme !== "auto") document.documentElement.dataset.theme = theme;
    const mq = window.matchMedia("(prefers-color-scheme: light)");
    const onScheme = () => { if (theme === "auto") themeChanged(); };
    mq.addEventListener("change", onScheme);
    refreshStatus();
    loadDiscreet();
    // Arrière-plan (barre système) : synchro faite, coffre verrouillé depuis
    // l'icône, clic sur une notification de rappel.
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
      } else if (e.altKey && e.key === "ArrowLeft" && !palette && !addMenu) {
        e.preventDefault();
        back();
      } else if (e.key === "Escape" && !palette && !addMenu) {
        if (nav.gapsOpen) nav.gapsOpen = false;
        else if (form) form = null;
        else if (propertyForm) propertyForm = null;
        else if (selected) selected = null;
        else if (nav.view === "import") back() || go("accueil");
      }
    };
    // Bouton « précédent » de la souris.
    const onMouse = (e: MouseEvent) => {
      if (status?.unlocked && e.button === 3) {
        e.preventDefault();
        back();
      }
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("mouseup", onMouse);
    return () => {
      stopDrops?.();
      unlisten.forEach((u) => u());
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mouseup", onMouse);
      mq.removeEventListener("change", onScheme);
    };
  });

  // Changement de page : on repart du haut, et le titre prend le focus quand on
  // arrive par le menu (lecteur d'écran, clavier). Une passerelle qui vise un
  // champ garde la main : elle place le focus après ce rendu.
  const TRANSMISSION_TABS: { tab: TransmissionTab; label: string }[] = [
    { tab: "succession", label: "Succession" },
    { tab: "donations", label: "Donations" },
    { tab: "assurances", label: "Assurances vie" },
  ];
  let pageTitle: HTMLHeadingElement | undefined = $state();
  let lastPage = "";
  $effect(() => {
    const key = `${nav.view}/${tabOf(nav.view) ?? ""}`;
    if (key === lastPage) return;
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
      {household}
      version={appVersion.value ?? ""}
      {syncing}
      {lastSync}
      hasLinks={links.length > 0}
      onSearch={() => (palette = true)}
      onSync={() => syncAll(false)}
      onLock={lock}
      vaultName={status.vaults.length > 1 ? (status.vault?.name ?? "") : ""}
    />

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
          <h1 tabindex="-1" bind:this={pageTitle}>{info.title}</h1>
          {#if info.question}<p class="question">{info.question}</p>{/if}
        </div>
        <div class="top-actions">
          {#if syncNote}
            <button class="note warn" onclick={() => go("reglages", "sources")}>⚠ {syncNote}</button>
          {/if}
          <UpdateNotice />
          <button class="btn ghost eye" class:on={discreet.on} onclick={switchDiscreet} aria-pressed={discreet.on}
            title={discreet.on ? `Montrer les montants (${shortcut("Ctrl+Maj+M")})` : `Masquer les montants, pour montrer l'écran sans les dévoiler (${shortcut("Ctrl+Maj+M")})`}
            aria-label={discreet.on ? "Montrer les montants" : "Masquer les montants"}><Icon name={discreet.on ? "eye-off" : "eye"} size={18} /></button>
          <TodoButton />
          <button class="btn primary" onclick={() => (addMenu = true)} title="Ajouter un compte, un bulletin, un relevé, une donation… (Ctrl+N)">+ Ajouter</button>
        </div>
      </header>

      {#if error}<p class="error">{error}</p>{/if}

      {#if allAccounts.length === 0 || nav.view === "import" || nav.view === "assistant" || nav.view === "reglages" || nav.view === "famille"}
        <!-- Pas de filtre : coffre vide, import, réglages et famille concernent tout le foyer. -->
      {:else if nav.view === "budget" || nav.view === "revenus"}
        {#if !(nav.view === "budget" && nav.budgetTab === "commun")}<ScopeBar onChange={refresh} categories={false} />{/if}
      {:else if !(nav.view === "patrimoine" && nav.patrimoineTab === "crypto")}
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
        {#if nav.patrimoineTab === "crypto"}
          <Lazy screen="crypto" version={dataVersion} onChanged={refresh} />
        {:else if data && data.accounts.length === 0}
          <div class="card empty">
            <p class="muted">Rien dans ce périmètre. Change les filtres ci-dessus, ou renseigne les titulaires de tes comptes.</p>
          </div>
        {:else if data && nav.patrimoineTab === "immobilier"}
          <Realty {data} {ind} {properties} onOpen={(a) => (selected = a)} onAdd={() => (propertyForm = { account: null })} />
        {:else if data && nav.patrimoineTab === "comptes"}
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
        <Lazy screen="goals" scope={scopeValue()} persons={people.list} version={dataVersion} part={nav.objectifsTab} />
      {:else if nav.view === "famille"}
        {#if nav.familleTab === "transmission"}
          <Tabs label="Transmission" tabs={TRANSMISSION_TABS.map((t) => ({ value: t.tab, label: t.label }))} bind:value={nav.transmissionTab} />
          {#if nav.transmissionTab === "assurances"}
            <Lazy screen="lifeInsurance" accounts={allAccounts} refreshKey={dataVersion} />
          {:else if nav.transmissionTab === "donations"}
            <Lazy screen="people" accounts={allAccounts} onChanged={refresh} mode="donations" />
          {:else}
            <Lazy screen="succession" refreshKey={dataVersion} />
          {/if}
        {:else if nav.familleTab === "dossier"}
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

{#if toast}<div class="toast" role="status">✓ {toast}</div>{/if}

<style>
  .app { display: grid; grid-template-columns: 236px 1fr; min-height: 100vh; }
  .top-actions { display: flex; gap: 8px; align-items: center; flex: none; }
  .eye { display: inline-flex; align-items: center; padding: 6px 8px; }
  .eye.on { color: var(--accent); background: var(--accent-soft); }
  .note { border: none; background: none; cursor: pointer; font-size: 13px; }
  .drawer-veil { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); z-index: 25; display: flex; justify-content: flex-end; }
  .drawer { width: min(980px, 96vw); height: 100%; overflow-y: auto; background: var(--bg); padding: 24px; display: flex; flex-direction: column; gap: 16px; box-shadow: var(--shadow); }
  .drawer header { display: flex; justify-content: space-between; align-items: center; }
  .drawer h2 { font-size: 18px; margin: 0; }
  h1:focus { outline: none; }
  main { padding: 24px 32px 48px; display: flex; flex-direction: column; gap: 20px; max-width: 1400px; width: 100%; box-sizing: border-box; min-width: 0; }
  .top { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; }
  .titles { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  .crumbs { display: flex; align-items: center; gap: 10px; font-size: 13px; color: var(--text-secondary); margin-bottom: 4px; }
  .back {
    display: inline-flex; align-items: center; gap: 4px; font: inherit; font-size: 13px; cursor: pointer; color: var(--text-primary);
    border: 1px solid var(--border); background: var(--surface-1); border-radius: var(--radius-sm); padding: 3px 10px 3px 6px;
  }
  .back:hover { background: var(--surface-3); }
  .trail { display: flex; align-items: center; gap: 6px; }
  .crumb { border: none; background: none; padding: 0; font: inherit; color: var(--text-secondary); cursor: pointer; }
  .crumb:hover { color: var(--text-primary); text-decoration: underline; }
  h1 { font-size: 24px; margin: 0; }
  .question { margin: 0; color: var(--text-secondary); font-size: 14px; }
  .empty { display: flex; flex-direction: column; gap: 12px; align-items: flex-start; padding: 32px; }
  .empty p { margin: 0; max-width: 560px; line-height: 1.6; }
</style>
