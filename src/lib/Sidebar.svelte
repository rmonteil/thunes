<script lang="ts">
  // Two-level left menu: every page is visible, nothing is
  // hidden behind a tab. Pages that don't apply to the household are
  // hidden until "Tout afficher" (show all) is checked.
  import Icon from "./Icon.svelte";
  import { SECTIONS, SETTINGS, hiddenCount, visibleSubs, type Household, type Section } from "./pages";
  import { go, nav, tabOf } from "./nav.svelte";
  import { menu, setShowAll } from "./menu.svelte";
  import { ago } from "./format";
  import { work } from "./drafts.svelte";
  import { assistantReady } from "./assistant-state.svelte";
  import { mobile, shortcut } from "./platform";
  import { viewport } from "./viewport.svelte";
  import { deviceSync, syncedAt } from "./deviceSync.svelte";

  const SYNC_STATE: Record<string, string> = {
    up_to_date: "À jour",
    pending: "Envoi en attente",
    offline: "Copie inaccessible",
    remote_newer: "Nouvelle version à prendre",
    conflict: "À toi de choisir",
  };

  let {
    household,
    version = "",
    syncing = false,
    lastSync = null,
    hasLinks = false,
    onSearch,
    onSync,
    onLock,
    vaultName = "",
    open = false,
    onClose = () => {},
  }: {
    household: Household | null;
    version?: string;
    syncing?: boolean;
    lastSync?: string | null;
    hasLinks?: boolean;
    onSearch: () => void;
    onSync: () => void;
    onLock: () => void;
    /** Name of the open vault, shown when there are several. */
    vaultName?: string;
    /** Narrow window: the menu is a drawer, shown when `open`. */
    open?: boolean;
    onClose?: () => void;
  } = $props();

  let side: HTMLElement | undefined = $state();
  // Drawer opened: focus goes to the current page's entry (keyboard, screen reader).
  $effect(() => {
    if (open) side?.querySelector<HTMLElement>("[aria-current='page'], .item")?.focus({ preventScroll: true });
  });

  const hidden = $derived(hiddenCount(household, menu.showAll));

  const isOn = (s: Section) => nav.view === s.view;
  const subOn = (s: Section, tab: string) => nav.view === s.view && tabOf(s.view) === tab;
</script>

<nav class="side" class:open aria-label="Navigation principale" bind:this={side}>
  <div class="brand"><img class="logo" src="/logo.svg" alt="" /> <span class="name">Thunes</span>
    <button class="btn ghost close" onclick={onClose} aria-label="Fermer le menu"><Icon name="close" size={18} /></button>
  </div>
  <div class="tools">
    <button class="search" onclick={onSearch}
      title={assistantReady() ? "Aller à une page, ouvrir un compte, chercher une opération, ou poser ta question à l'assistant" : "Aller à une page, ouvrir un compte, chercher une opération"}>
      <Icon name="search" size={14} /><span>{assistantReady() ? "Chercher, demander" : "Rechercher"}</span>{#if !mobile}<kbd>{shortcut("Ctrl+K").replace("+", " ")}</kbd>{/if}
    </button>
  </div>

  <div class="sections">
    {#each SECTIONS as s (s.view)}
      {@const subs = visibleSubs(s, household, menu.showAll, nav.view === s.view ? tabOf(s.view) : null)}
      <button class="item" class:active={isOn(s) && !subs.length} class:open={isOn(s)}
        aria-current={isOn(s) && !subs.length ? "page" : undefined}
        onclick={() => go(s.view, subs.length && !subs.some((x) => x.tab === tabOf(s.view)) ? subs[0].tab : undefined)}>
        <span class="ico"><Icon name={s.icon} /></span><span class="label">{s.label}</span>
      </button>
      {#each subs as sub (sub.tab)}
        <button class="sub" class:active={subOn(s, sub.tab)} aria-current={subOn(s, sub.tab) ? "page" : undefined}
          onclick={() => go(s.view, sub.tab)}><span class="lbl">{sub.label}</span>{#if sub.tab === "operations" && work.reviews}<span class="count" title="{work.reviews} opération{work.reviews > 1 ? 's' : ''} nouvelle{work.reviews > 1 ? 's' : ''} à revoir">{work.reviews}</span>{/if}</button>
      {/each}
    {/each}
    {#if hidden}
      <button class="more" onclick={() => setShowAll(true)} title="Pages sans objet pour ton foyer pour l'instant (pas de bien, pas de crypto…). Réglable dans Réglages › Préférences.">
        Afficher {hidden} page{hidden > 1 ? "s" : ""} masquée{hidden > 1 ? "s" : ""}
      </button>
    {:else if menu.showAll && household && hiddenCount(household, false)}
      <button class="more" onclick={() => setShowAll(false)}>Masquer les pages sans objet</button>
    {/if}
  </div>

  <div class="spacer"></div>

  {#if hasLinks}
    <button class="item sync" disabled={syncing} onclick={onSync} title="Synchroniser Coinbase, Binance et les banques">
      <span class="row"><span class="ico" class:spin={syncing}><Icon name="sync" /></span><span class="label">{syncing ? "Synchronisation…" : "Synchroniser"}</span></span>
      {#if lastSync && !syncing}<small>{ago(lastSync)}</small>{/if}
    </button>
  {/if}
  {#if deviceSync.view && deviceSync.view.phase !== "off"}
    <button class="item sync" onclick={() => { go("reglages", "securite"); nav.anchor = "synchro"; }}
      title="Le même coffre sur tes autres appareils, par ta copie synchronisée">
      <span class="row"><span class="ico"><Icon name={mobile ? "computer" : "phone"} /></span><span class="label">Autres appareils</span></span>
      <small class:warn={deviceSync.view.phase === "offline" || deviceSync.view.phase === "conflict"}>{SYNC_STATE[deviceSync.view.phase]}{#if deviceSync.view.phase === "up_to_date" && deviceSync.view.last_sync}{" "}· {syncedAt(deviceSync.view.last_sync)}{/if}</small>
    </button>
  {/if}
  <button class="item" class:active={nav.view === "reglages"} class:open={nav.view === "reglages"} onclick={() => go("reglages")}>
    <span class="ico"><Icon name="reglages" /></span><span class="label">Réglages</span>
  </button>
  <!-- Phone: the drawer is the only way to the settings, so their pages are always listed. -->
  {#if nav.view === "reglages" || viewport.phone}
    {#each SETTINGS.subs as sub (sub.tab)}
      <button class="sub" class:active={subOn(SETTINGS, sub.tab)} aria-current={subOn(SETTINGS, sub.tab) ? "page" : undefined}
        onclick={() => go("reglages", sub.tab)}><span class="lbl">{sub.label}</span></button>
    {/each}
  {/if}
  <button class="item sync" onclick={onLock} title={vaultName ? `Fermer « ${vaultName} » et revenir au choix du coffre` : "Fermer le coffre (mot de passe demandé pour le rouvrir)"}>
    <span class="row"><span class="ico"><Icon name="lock" /></span><span class="label">{vaultName ? "Changer de coffre" : "Verrouiller"}</span></span>
    {#if vaultName}<small class="vault-name">Coffre : {vaultName}</small>{/if}
  </button>
  {#if version}<small class="version" title="Version de Thunes installée">Thunes {version}</small>{/if}
</nav>

<style>
  .vault-name { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 100%; }
  .side {
    background: var(--surface-1); border-right: 1px solid var(--border); padding: 18px 10px 12px;
    display: flex; flex-direction: column; gap: 1px; position: sticky; top: 0; height: 100vh; overflow-y: auto; box-sizing: border-box;
  }
  .brand { display: flex; align-items: center; gap: 10px; font-weight: 650; font-size: 16px; padding: 0 8px 16px; }
  .logo { width: 28px; height: 28px; display: block; }
  .tools { display: flex; gap: 6px; margin-bottom: 10px; }
  .search {
    flex: 1; display: flex; align-items: center; gap: 6px; padding: 7px 8px; min-width: 0;
    border: 1px solid var(--border); background: var(--surface-2); border-radius: var(--radius-sm); cursor: pointer;
    color: var(--text-muted); font: inherit; font-size: 13px;
  }
  .search:hover { color: var(--text-primary); }
  .search span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  kbd { margin-left: auto; font: inherit; font-size: 11px; border: 1px solid var(--border); border-radius: 4px; padding: 0 4px; }
  /* The pages scroll inside the menu, so Synchroniser, Réglages and Verrouiller
     stay visible at the bottom even on a phone (the list is taller than the screen). */
  .sections { display: flex; flex-direction: column; gap: 1px; flex: 0 1 auto; min-height: 120px; overflow-y: auto; overscroll-behavior: contain; }
  .sections > * { flex-shrink: 0; }
  .item, .sub, .more { border: none; background: none; text-align: left; font: inherit; cursor: pointer; border-radius: var(--radius-sm); }
  .item { display: flex; align-items: center; padding: 7px 10px; margin-top: 3px; color: var(--text-primary); font-weight: 550; }
  .item.active { background: var(--surface-3); }
  .item:hover:not(.active) { background: var(--surface-2); }
  .ico { display: inline-flex; width: 18px; margin-right: 10px; color: var(--text-muted); }
  .item.open .ico { color: var(--accent); }
  .sub { padding: 4px 10px 4px 38px; color: var(--text-secondary); font-size: 13.5px; }
  .sub:hover:not(.active) { background: var(--surface-2); color: var(--text-primary); }
  .sub.active { background: var(--accent-soft, var(--surface-3)); color: var(--text-primary); }
  /* Bold doesn't change the width: the menu doesn't shift under the click. */
  .sub { display: flex; align-items: center; gap: 6px; }
  .sub .lbl { flex: 1; min-width: 0; text-shadow: none; }
  .sub.active .lbl { text-shadow: 0.35px 0 0 currentColor, -0.35px 0 0 currentColor; }
  .sub .count { font-size: 11px; font-weight: 600; min-width: 18px; padding: 0 5px; border-radius: 9px; text-align: center; background: var(--accent, #3b6); color: #fff; line-height: 17px; }
  .more { margin-top: 8px; padding: 5px 10px 5px 38px; color: var(--link); font-size: 12.5px; }
  .more:hover { text-decoration: underline; }
  .spacer { flex: 1; min-height: 12px; }
  .sync { flex-direction: column; align-items: flex-start; gap: 2px; }
  .sync .row { display: flex; align-items: center; }
  .sync small { font-size: 12px; color: var(--text-muted); padding-left: 28px; font-weight: 400; }
  .sync:disabled { cursor: default; }
  .spin { animation: spin 900ms linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .close { display: none; margin-left: auto; padding: 4px; }
  /* Tablet and small window (641-1100 px): a rail of section icons, always
     visible, each with a short label under it; the pages of the current section
     are the tabs under the title (SubNav.svelte). Audit audit-v18-responsive R1. */
  @media (min-width: 641px) and (max-width: 1100px) {
    .side { width: 84px; padding: 12px 6px; align-items: stretch; }
    .brand { justify-content: center; padding: 0 0 12px; }
    .brand .name, .search span, kbd, .sub, .more, .version, .sync small, .close { display: none !important; }
    .tools { justify-content: center; }
    .sections { scrollbar-width: none; }
    .search { flex: none; justify-content: center; width: 44px; height: 40px; padding: 0; }
    .item, .sync .row { flex-direction: column; align-items: center; text-align: center; gap: 3px; }
    .item { padding: 8px 2px; margin-top: 2px; font-size: 12px; font-weight: 500; line-height: 1.2; color: var(--text-secondary); }
    .item.open { background: var(--accent-soft); color: var(--text-primary); }
    .item .label { overflow-wrap: anywhere; hyphens: auto; }
    .ico { margin: 0; width: auto; }
    .ico :global(svg) { width: 20px; height: 20px; }
    .item .ico { color: var(--text-muted); }
    .item.open .ico { color: var(--accent); }
  }
  /* Phone: drawer over the page, opened by « Menu » of the bottom bar (BottomNav.svelte). */
  @media (max-width: 640px) {
    .side {
      position: fixed; left: 0; top: 0; bottom: 0; z-index: 35; width: min(300px, 86%);
      box-shadow: var(--shadow); transform: translateX(-105%); visibility: hidden;
      transition: transform 180ms ease-out, visibility 0s linear 180ms;
      padding-bottom: calc(12px + env(safe-area-inset-bottom));
    }
    .side.open { transform: none; visibility: visible; transition: transform 180ms ease-out; }
    .close { display: inline-flex; }
  }
  /* Touch screen: entries tall enough for a finger. */
  @media (pointer: coarse) { .sub, .item { padding-top: 10px; padding-bottom: 10px; } }
  @media (prefers-reduced-motion: reduce) { .side, .side.open { transition: none; } }
  .version { font-size: 12px; color: var(--text-muted); padding: 8px 10px 0; }
</style>
