<script lang="ts">
  // Menu de gauche à deux niveaux : toutes les pages sont visibles, rien n'est
  // caché derrière un onglet. Les pages qui ne concernent pas le foyer sont
  // masquées tant que « Tout afficher » n'est pas coché.
  import Icon from "./Icon.svelte";
  import { SECTIONS, SETTINGS, hiddenCount, visibleSubs, type Household, type Section } from "./pages";
  import { go, nav, tabOf } from "./nav.svelte";
  import { menu, setShowAll } from "./menu.svelte";
  import { ago } from "./format";
  import { work } from "./drafts.svelte";
  import { assistant } from "./assistant-state.svelte";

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
  }: {
    household: Household | null;
    version?: string;
    syncing?: boolean;
    lastSync?: string | null;
    hasLinks?: boolean;
    onSearch: () => void;
    onSync: () => void;
    onLock: () => void;
    /** Nom du coffre ouvert, montré quand il y en a plusieurs. */
    vaultName?: string;
  } = $props();

  const hidden = $derived(hiddenCount(household, menu.showAll));

  const isOn = (s: Section) => nav.view === s.view;
  const subOn = (s: Section, tab: string) => nav.view === s.view && tabOf(s.view) === tab;
</script>

<nav class="side" aria-label="Navigation principale">
  <div class="brand"><img class="logo" src="/logo.svg" alt="" /> Thunes</div>
  <div class="tools">
    <button class="search" onclick={onSearch} title="Aller à une page, ouvrir un compte, chercher une opération">
      <Icon name="search" size={14} /><span>Rechercher</span><kbd>Ctrl K</kbd>
    </button>
  </div>

  <div class="sections">
    {#each SECTIONS as s (s.view)}
      {@const subs = visibleSubs(s, household, menu.showAll, nav.view === s.view ? tabOf(s.view) : null)}
      <button class="item" class:active={isOn(s) && !subs.length} class:open={isOn(s)}
        aria-current={isOn(s) && !subs.length ? "page" : undefined}
        onclick={() => go(s.view, subs.length && !subs.some((x) => x.tab === tabOf(s.view)) ? subs[0].tab : undefined)}>
        <span class="ico"><Icon name={s.icon} /></span>{s.label}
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

  {#if assistant.settings?.enabled}
    <button class="item" class:active={nav.view === "assistant"} aria-current={nav.view === "assistant" ? "page" : undefined}
      onclick={() => go("assistant")} title="Pose tes questions sur tes finances à l'assistant IA">
      <span class="ico"><Icon name="assistant" /></span>Assistant
    </button>
  {/if}
  {#if hasLinks}
    <button class="item sync" disabled={syncing} onclick={onSync} title="Synchroniser Coinbase, Binance et les banques">
      <span class="row"><span class="ico" class:spin={syncing}><Icon name="sync" /></span>{syncing ? "Synchronisation…" : "Synchroniser"}</span>
      {#if lastSync && !syncing}<small>{ago(lastSync)}</small>{/if}
    </button>
  {/if}
  <button class="item" class:active={nav.view === "reglages"} class:open={nav.view === "reglages"} onclick={() => go("reglages")}>
    <span class="ico"><Icon name="reglages" /></span>Réglages
  </button>
  {#if nav.view === "reglages"}
    {#each SETTINGS.subs as sub (sub.tab)}
      <button class="sub" class:active={subOn(SETTINGS, sub.tab)} aria-current={subOn(SETTINGS, sub.tab) ? "page" : undefined}
        onclick={() => go("reglages", sub.tab)}><span class="lbl">{sub.label}</span></button>
    {/each}
  {/if}
  <button class="item sync" onclick={onLock} title={vaultName ? `Fermer « ${vaultName} » et revenir au choix du coffre` : "Fermer le coffre (mot de passe demandé pour le rouvrir)"}>
    <span class="row"><span class="ico"><Icon name="lock" /></span>{vaultName ? "Changer de coffre" : "Verrouiller"}</span>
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
  kbd { margin-left: auto; font: inherit; font-size: 11px; border: 1px solid var(--border); border-radius: 4px; padding: 0 4px; }
  .sections { display: flex; flex-direction: column; gap: 1px; }
  .item, .sub, .more { border: none; background: none; text-align: left; font: inherit; cursor: pointer; border-radius: var(--radius-sm); }
  .item { display: flex; align-items: center; padding: 7px 10px; margin-top: 3px; color: var(--text-primary); font-weight: 550; }
  .item.active { background: var(--surface-3); }
  .item:hover:not(.active) { background: var(--surface-2); }
  .ico { display: inline-flex; width: 18px; margin-right: 10px; color: var(--text-muted); }
  .item.open .ico { color: var(--accent); }
  .sub { padding: 4px 10px 4px 38px; color: var(--text-secondary); font-size: 13.5px; }
  .sub:hover:not(.active) { background: var(--surface-2); color: var(--text-primary); }
  .sub.active { background: var(--accent-soft, var(--surface-3)); color: var(--text-primary); }
  /* Le gras ne change pas la largeur : le menu ne bouge pas sous le clic. */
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
  .version { font-size: 12px; color: var(--text-muted); padding: 8px 10px 0; }
</style>
