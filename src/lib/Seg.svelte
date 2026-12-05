<script lang="ts" module>
  export interface SegOption<V> {
    value: V;
    label: string;
    title?: string;
    disabled?: boolean;
    /** Pastille de couleur avant le libellé (importance…). */
    dot?: string;
  }
</script>

<script lang="ts" generics="T extends string | number">
  /**
   * Choisir UNE valeur parmi quelques-unes (période, sens, mode d'affichage) :
   * un groupe de boutons radio. Flèches ← → (et ↑ ↓) pour changer de choix,
   * un seul arrêt de tabulation. Pour changer de contenu, utiliser `Tabs`.
   * Style unique : `.seg` dans app.css.
   */
  let {
    options,
    value = $bindable(),
    label,
    onchange,
    small = false,
  }: {
    options: SegOption<T>[];
    value: T;
    /** Nom du groupe lu par les lecteurs d'écran (« Période », « Sens »…). */
    label: string;
    onchange?: (v: T) => void;
    small?: boolean;
  } = $props();

  let group: HTMLDivElement | undefined = $state();

  function pick(v: T) {
    if (v === value) return;
    value = v;
    onchange?.(v);
  }
  function onKey(e: KeyboardEvent) {
    const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    const enabled = options.filter((o) => !o.disabled);
    if (!enabled.length) return;
    let next: SegOption<T> | undefined;
    if (step) {
      const i = Math.max(0, enabled.findIndex((o) => o.value === value));
      next = enabled[(i + step + enabled.length) % enabled.length];
    } else if (e.key === "Home") next = enabled[0];
    else if (e.key === "End") next = enabled[enabled.length - 1];
    if (!next) return;
    e.preventDefault();
    pick(next.value);
    const idx = options.indexOf(next);
    group?.querySelectorAll<HTMLButtonElement>("button")[idx]?.focus();
  }
</script>

<!-- Les flèches sont gérées sur le groupe, chaque bouton reçoit le focus. -->
<!-- svelte-ignore a11y_interactive_supports_focus -->
<div class="seg" class:seg-sm={small} role="radiogroup" aria-label={label} bind:this={group} onkeydown={onKey}>
  {#each options as o (o.value)}
    <button
      type="button"
      role="radio"
      aria-checked={o.value === value}
      class:active={o.value === value}
      tabindex={o.value === value || (!options.some((x) => x.value === value) && o === options[0]) ? 0 : -1}
      title={o.title}
      disabled={o.disabled}
      onclick={() => pick(o.value)}>{#if o.dot}<span class="tab-dot" style:background={o.dot} aria-hidden="true"></span>{/if}{o.label}</button>
  {/each}
</div>
