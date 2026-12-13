<script lang="ts">
  // Phone (≤ 640 px): the main sections at the bottom of the screen, within
  // reach of the thumb, like native apps. « Menu » opens the full menu (the
  // other sections, search, sync, lock). Audit audit-v18-responsive R1.
  import Icon from "./Icon.svelte";
  import { SECTIONS, visibleSubs, type Household, type Section } from "./pages";
  import { go, nav, tabOf } from "./nav.svelte";
  import { menu } from "./menu.svelte";
  import { work } from "./drafts.svelte";

  let { household, menuOpen = false, onMenu }: { household: Household | null; menuOpen?: boolean; onMenu: () => void } = $props();

  /** The sections that get their own button; the others are in « Menu ». */
  const MAIN = ["accueil", "patrimoine", "budget", "objectifs"];
  const main = $derived(SECTIONS.filter((s) => MAIN.includes(s.view)));
  const inMenu = $derived(!MAIN.includes(nav.view));

  function open(s: Section) {
    const subs = visibleSubs(s, household, menu.showAll, nav.view === s.view ? tabOf(s.view) : null);
    go(s.view, subs.length && !subs.some((x) => x.tab === tabOf(s.view)) ? subs[0].tab : undefined);
  }
</script>

<nav class="bottom-nav" aria-label="Sections principales">
  {#each main as s (s.view)}
    <button class:on={nav.view === s.view && !menuOpen} aria-current={nav.view === s.view ? "page" : undefined} onclick={() => open(s)}>
      <span class="ico"><Icon name={s.icon} size={22} />{#if s.view === "budget" && work.reviews}<span class="badge" aria-label="{work.reviews} opérations à revoir">{work.reviews}</span>{/if}</span>
      <span class="lbl">{s.label}</span>
    </button>
  {/each}
  <button class:on={inMenu || menuOpen} aria-expanded={menuOpen} onclick={onMenu} aria-label="Menu : toutes les pages, recherche, réglages">
    <span class="ico"><Icon name="menu" size={22} /></span>
    <span class="lbl">Menu</span>
  </button>
</nav>

<style>
  .bottom-nav { display: none; }
  @media (max-width: 640px) {
    .bottom-nav {
      display: grid; grid-template-columns: repeat(5, minmax(0, 1fr));
      position: fixed; left: 0; right: 0; bottom: 0; z-index: 9;
      background: var(--surface-1); border-top: 1px solid var(--border);
      padding: 4px 4px calc(4px + env(safe-area-inset-bottom));
    }
    button {
      display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 2px;
      min-height: 52px; border: none; background: none; border-radius: var(--radius-sm);
      font: inherit; font-size: 12px; color: var(--text-secondary); cursor: pointer; min-width: 0; padding: 0 1px;
    }
    @media (max-width: 370px) { button { font-size: 11.5px; letter-spacing: -0.01em; } }
    .lbl { max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .ico { position: relative; display: inline-flex; padding: 2px 14px; border-radius: 999px; }
    button.on { color: var(--text-primary); font-weight: 600; }
    button.on .ico { background: var(--accent-soft); color: var(--accent); }
    .badge {
      position: absolute; top: -4px; right: 2px; min-width: 18px; padding: 0 5px; border-radius: 9px;
      background: var(--accent-fill); color: #fff; font-size: 11px; font-weight: 600; line-height: 17px; text-align: center;
    }
  }
</style>
