<script lang="ts">
  import { norm } from "./institutions";

  /**
   * Champ texte avec suggestions (établissements, libellés…) : on filtre en tapant,
   * flèches haut/bas pour choisir, Entrée pour valider, Échap pour fermer.
   * Le texte reste libre : une valeur hors liste est acceptée.
   */
  let {
    value = $bindable(""),
    options,
    placeholder = "",
    id = undefined,
    invalid = false,
    onpick = undefined,
    describedby = undefined,
    label = undefined,
    autofocus = false,
  }: {
    value?: string;
    options: { label: string; hint?: string; keys?: string[] }[];
    placeholder?: string;
    id?: string;
    invalid?: boolean;
    onpick?: (label: string) => void;
    describedby?: string;
    /** Nom lu par les lecteurs d'écran quand le champ n'est pas dans un `<label>`. */
    label?: string;
    autofocus?: boolean;
  } = $props();

  let open = $state(false);
  let active = $state(0);
  const listId = `ac-${Math.random().toString(36).slice(2, 9)}`;

  const matches = $derived.by(() => {
    const q = norm(value);
    const list = q
      ? options.filter((o) => norm(o.label).includes(q) || o.keys?.some((k) => norm(k).startsWith(q)))
      : options;
    // Ce qui commence par la saisie passe devant.
    return [...list].sort((a, b) => Number(!norm(a.label).startsWith(q)) - Number(!norm(b.label).startsWith(q))).slice(0, 8);
  });

  const shown = $derived(open && matches.length > 0 && !(matches.length === 1 && matches[0].label === value));

  function pick(label: string) {
    value = label;
    open = false;
    onpick?.(label);
  }
  function key(e: KeyboardEvent) {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      // liste fermée : la première flèche l'ouvre sur le premier choix
      if (!open) {
        open = true;
        active = 0;
      } else active = Math.min(active + 1, matches.length - 1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      active = Math.max(active - 1, 0);
    } else if (e.key === "Enter" && open && matches[active]) {
      e.preventDefault();
      pick(matches[active].label);
    } else if (e.key === "Escape" && open) {
      e.stopPropagation();
      open = false;
    }
  }
</script>

<div class="ac">
  <!-- svelte-ignore a11y_autofocus -->
  <input
    class="input"
    aria-label={label}
    {autofocus}
    {id}
    {placeholder}
    bind:value
    role="combobox"
    autocomplete="off"
    aria-autocomplete="list"
    aria-expanded={shown}
    aria-controls={shown ? listId : undefined}
    aria-activedescendant={shown && matches[active] ? `${listId}-${active}` : undefined}
    aria-invalid={invalid ? "true" : undefined}
    aria-describedby={describedby}
    onfocus={() => (open = true)}
    oninput={() => {
      open = true;
      active = 0;
    }}
    onblur={() => setTimeout(() => (open = false), 120)}
    onkeydown={key} />
  {#if shown}
    <ul id={listId} role="listbox" class="list">
      {#each matches as m, i (m.label)}
        <li
          id={`${listId}-${i}`}
          role="option"
          aria-selected={i === active}
          class:active={i === active}
          onmousedown={(e) => {
            e.preventDefault();
            pick(m.label);
          }}>
          <span>{m.label}</span>{#if m.hint}<em>{m.hint}</em>{/if}
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .ac { position: relative; }
  .list {
    position: absolute;
    z-index: 30;
    top: calc(100% + 4px);
    left: 0;
    right: 0;
    margin: 0;
    padding: 4px;
    list-style: none;
    background: var(--surface-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    box-shadow: var(--shadow);
    max-height: 260px;
    overflow-y: auto;
  }
  li {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    padding: 7px 10px;
    border-radius: 6px;
    cursor: pointer;
  }
  li.active, li:hover { background: color-mix(in srgb, var(--accent) 18%, transparent); }
  em { font-style: normal; color: var(--text-secondary); font-size: 12px; }
</style>
