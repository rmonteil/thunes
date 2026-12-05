<script lang="ts" module>
  export interface TabItem<V> {
    value: V;
    label: string;
    /** Petit compteur à droite du libellé. */
    badge?: string | number | null;
    title?: string;
    /** Pastille de couleur avant le libellé (scénarios). */
    dot?: string;
  }
</script>

<script lang="ts" generics="T extends string">
  /**
   * Onglets qui changent le contenu affiché dessous : `tablist` + `tab`, flèches
   * ← → pour passer d'un onglet à l'autre, un seul arrêt de tabulation. Le
   * contenu peut porter `role="tabpanel"` et `id={tabsPanelId(id, valeur)}`.
   * Pour choisir une valeur (période, sens), utiliser `Seg`.
   * Style unique : `.tabs` / `.tab` dans app.css.
   */
  let {
    tabs,
    value = $bindable(),
    label,
    onchange,
    id = "",
  }: {
    tabs: TabItem<T>[];
    value: T;
    label: string;
    onchange?: (v: T) => void;
    /** Préfixe des identifiants (lien onglet ↔ panneau). */
    id?: string;
  } = $props();

  let list: HTMLDivElement | undefined = $state();

  function pick(v: T) {
    if (v === value) return;
    value = v;
    onchange?.(v);
  }
  function onKey(e: KeyboardEvent) {
    const i = Math.max(0, tabs.findIndex((t) => t.value === value));
    let j = -1;
    if (e.key === "ArrowRight") j = (i + 1) % tabs.length;
    else if (e.key === "ArrowLeft") j = (i - 1 + tabs.length) % tabs.length;
    else if (e.key === "Home") j = 0;
    else if (e.key === "End") j = tabs.length - 1;
    if (j < 0) return;
    e.preventDefault();
    pick(tabs[j].value);
    list?.querySelectorAll<HTMLButtonElement>("[role=tab]")[j]?.focus();
  }
</script>

<!-- Les flèches sont gérées sur le groupe, chaque bouton reçoit le focus. -->
<!-- svelte-ignore a11y_interactive_supports_focus -->
<div class="tabs" role="tablist" aria-label={label} bind:this={list} onkeydown={onKey}>
  {#each tabs as t (t.value)}
    <button
      type="button"
      role="tab"
      class="tab"
      class:active={t.value === value}
      aria-selected={t.value === value}
      aria-controls={id ? `${id}-${t.value}` : undefined}
      id={id ? `${id}-tab-${t.value}` : undefined}
      tabindex={t.value === value ? 0 : -1}
      title={t.title}
      onclick={() => pick(t.value)}>{#if t.dot}<span class="tab-dot" style:background={t.dot}></span>{/if}{t.label}{#if t.badge != null && t.badge !== ""}<span class="tab-badge">{t.badge}</span>{/if}</button>
  {/each}
</div>
