<script lang="ts" module>
  export interface TabItem<V> {
    value: V;
    label: string;
    /** Small counter to the right of the label. */
    badge?: string | number | null;
    title?: string;
    /** Color dot before the label (scenarios). */
    dot?: string;
  }
</script>

<script lang="ts" generics="T extends string">
  /**
   * Tabs that change the content displayed below: `tablist` + `tab`, arrows
   * ← → to move from one tab to another, a single tab stop. The
   * content can carry `role="tabpanel"` and `id={tabsPanelId(id, value)}`.
   * To pick a value (period, direction), use `Seg`.
   * Single style: `.tabs` / `.tab` in app.css.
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
    /** Prefix for the ids (tab ↔ panel link). */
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

<!-- Arrows are handled on the group; each button receives focus. -->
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
