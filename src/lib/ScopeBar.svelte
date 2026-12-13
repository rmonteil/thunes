<script lang="ts">
  // Global filters: persons (one or several, or the whole household) and asset families.
  import type { Category } from "./api";
  import Avatar from "./Avatar.svelte";
  import QuickPerson from "./QuickPerson.svelte";
  import { CATEGORIES, CATEGORY_LABELS, categoryColorVar } from "./format";
  import { people, resetScope, scope, setCategories, setPersons } from "./scope.svelte";

  /** `categories`: show the asset-type filter (no effect on the budget). */
  let { onChange, categories = true }: { onChange: () => void; categories?: boolean } = $props();

  const active = $derived(people.list.filter((p) => !p.archived));
  const household = $derived(active.filter((p) => p.in_household));
  const outsiders = $derived(active.filter((p) => !p.in_household));
  let catOpen = $state(false);
  // Relatives outside the household are rarely filtered: one « Proches ▾ » menu
  // instead of a pill each (audit v19, R4). The chosen ones show in the button.
  let closeOpen = $state(false);
  const chosenOutsiders = $derived(outsiders.filter((p) => scope.persons.includes(p.id)));
  const closeLabel = $derived(
    chosenOutsiders.length === 0 ? "Proches" : chosenOutsiders.length === 1 ? chosenOutsiders[0].name : `${chosenOutsiders.length} proches`,
  );

  function togglePerson(id: number, e: MouseEvent) {
    // plain click: this person only; Ctrl/Shift + click: add or remove
    const multi = e.ctrlKey || e.metaKey || e.shiftKey;
    let next: number[];
    if (!multi) next = scope.persons.length === 1 && scope.persons[0] === id ? [] : [id];
    else next = scope.persons.includes(id) ? scope.persons.filter((x) => x !== id) : [...scope.persons, id];
    setPersons(next);
    onChange();
  }

  function toggleCategory(c: Category) {
    // "empty" means "all": start from the full list
    const current = scope.categories.length ? scope.categories : CATEGORIES;
    const next = current.includes(c) ? current.filter((x) => x !== c) : [...current, c];
    setCategories(next.length === CATEGORIES.length || next.length === 0 ? [] : next);
    onChange();
  }

  const catLabel = $derived(
    scope.categories.length === 0
      ? "Tout le patrimoine"
      : scope.categories.length === 1
        ? CATEGORY_LABELS[scope.categories[0]]
        : `${scope.categories.length} types de patrimoine`,
  );
</script>

<div class="bar">
  <div class="group" role="group" aria-label="Personnes">
    <button class="pill" class:on={scope.persons.length === 0} onclick={() => { setPersons([]); onChange(); }}
      title="Toutes les personnes du foyer">
      Foyer
    </button>
    {#each household as p (p.id)}
      <button class="pill person" class:on={scope.persons.includes(p.id)} onclick={(e) => togglePerson(p.id, e)}
        title="Clic : {p.name} seul(e) · Ctrl + clic : ajouter à la sélection">
        <Avatar person={p} size={20} />{p.name}
      </button>
    {/each}
    <QuickPerson onAdded={onChange} />
  </div>
  {#if outsiders.length}
    <div class="cats">
      <button class="pill outsider" class:person={chosenOutsiders.length === 1} class:on={chosenOutsiders.length > 0}
        onclick={() => (closeOpen = !closeOpen)} aria-expanded={closeOpen} aria-haspopup="true"
        title="Proches hors foyer : pas comptés dans « Foyer »">
        {#if chosenOutsiders.length === 1}<Avatar person={chosenOutsiders[0]} size={20} />{/if}{closeLabel} ▾
      </button>
      {#if closeOpen}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="veil" onclick={() => (closeOpen = false)}></div>
        <div class="menu card" role="menu" aria-label="Proches hors foyer">
          {#each outsiders as p (p.id)}
            <button class="opt" role="menuitemcheckbox" aria-checked={scope.persons.includes(p.id)}
              onclick={(e) => { togglePerson(p.id, e); if (!(e.ctrlKey || e.metaKey || e.shiftKey)) closeOpen = false; }}
              title="{p.name} (hors foyer) · Ctrl + clic : ajouter à la sélection">
              <Avatar person={p} size={20} />{p.name}{#if scope.persons.includes(p.id)}<span class="tick" aria-hidden="true">✓</span>{/if}
            </button>
          {/each}
          <div class="menu-foot"><span class="muted foot-note">Pas comptés dans « Foyer »</span></div>
        </div>
      {/if}
    </div>
  {/if}

  {#if categories}
  <div class="cats">
    <button class="pill" class:on={scope.categories.length > 0} onclick={() => (catOpen = !catOpen)} aria-expanded={catOpen}>
      {catLabel} ▾
    </button>
    {#if catOpen}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="veil" onclick={() => (catOpen = false)}></div>
      <div class="menu card">
        {#each CATEGORIES as c}
          <label class="opt">
            <input type="checkbox" checked={scope.categories.length === 0 || scope.categories.includes(c)}
              onchange={() => toggleCategory(c)} />
            <span class="dot" style:background={categoryColorVar(c)}></span>
            {CATEGORY_LABELS[c]}
            <button class="only" onclick={(e) => { e.preventDefault(); setCategories([c]); onChange(); }}>seulement</button>
          </label>
        {/each}
        <div class="menu-foot">
          <button class="btn ghost" onclick={() => { setCategories([]); onChange(); }}>Tout sélectionner</button>
        </div>
      </div>
    {/if}
  </div>
  {/if}

  {#if scope.persons.length || (categories && scope.categories.length)}
    <button class="reset" onclick={() => { resetScope(); onChange(); }}>Réinitialiser</button>
  {/if}
</div>

<style>
  .bar { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
  .group { display: flex; gap: 6px; flex-wrap: wrap; }
  /* Phone: the people stay on one line that scrolls sideways. */
  /* Phone: people and « Tout le patrimoine ▾ » on one line; the people scroll
     sideways, with a fade on the edge that says there are more. */
  @media (max-width: 640px) {
    .bar { gap: 6px; flex-wrap: nowrap; }
    .group {
      flex: 1 1 auto; min-width: 0; flex-wrap: nowrap; overflow-x: auto; scrollbar-width: none; padding-bottom: 2px;
      mask-image: linear-gradient(to right, #000 calc(100% - 20px), transparent);
      -webkit-mask-image: linear-gradient(to right, #000 calc(100% - 20px), transparent);
    }
    .group::-webkit-scrollbar { display: none; }
    .pill { flex: none; }
    .cats { flex: none; }
  }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    border: 1px solid var(--border);
    background: var(--surface-1);
    color: var(--text-secondary);
    border-radius: 999px;
    padding: 4px 12px;
    cursor: pointer;
    font-size: 13px;
    height: 30px;
  }
  .pill.person { padding-left: 5px; }
  .pill.outsider { border-style: dashed; }
  .pill:hover { color: var(--text-primary); background: var(--surface-2); }
  .pill.on { background: var(--surface-3); color: var(--text-primary); border-color: var(--accent); }
  .cats { position: relative; }
  .veil { position: fixed; inset: 0; z-index: 9; }
  .menu {
    position: absolute;
    top: 36px;
    left: 0;
    z-index: 10;
    min-width: 280px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 8px;
    box-shadow: var(--shadow);
  }
  button.opt { border: none; background: none; font: inherit; color: inherit; text-align: left; width: 100%; }
  .tick { margin-left: auto; color: var(--accent); }
  .foot-note { font-size: 12px; padding: 4px 8px; display: block; }
  .opt { display: flex; align-items: center; gap: 8px; padding: 6px 8px; border-radius: 6px; cursor: pointer; }
  .opt:hover { background: var(--surface-2); }
  .opt .only { margin-left: auto; border: none; background: none; color: var(--link); cursor: pointer; font-size: 12px; opacity: 0; }
  .opt:hover .only { opacity: 1; }
  .dot { width: 8px; height: 8px; border-radius: 2px; display: inline-block; }
  .menu-foot { border-top: 1px solid var(--border); margin-top: 4px; padding-top: 4px; }
  .reset { border: none; background: none; color: var(--text-muted); cursor: pointer; font-size: 12px; }
  .reset:hover { color: var(--text-primary); }
</style>
