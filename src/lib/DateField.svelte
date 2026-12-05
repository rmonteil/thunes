<script lang="ts">
  // Champ de date à la française (jj/mm/aaaa), quelle que soit la langue du système.
  // Lecture souple (« 5/12 », « 21092012 », « hier »…), contrôle de la date et des bornes,
  // et calendrier en français. La valeur reste une date ISO (« 2012-09-21 »).
  import type { HTMLInputAttributes } from "svelte/elements";
  import { MONTH_NAMES, boundsError, frDate, isoOf, monthGrid, parseFrDate } from "./dates";

  type Props = Omit<HTMLInputAttributes, "value" | "min" | "max" | "onchange" | "type" | "class"> & {
    value?: string | null;
    min?: string | null;
    max?: string | null;
    class?: string;
    /** Appelé quand la date validée change (date ISO, ou "" si le champ est vidé). */
    onchange?: (iso: string) => void;
  };
  let { value = $bindable(), min = null, max = null, class: cls = "", onchange, disabled, ...rest }: Props = $props();

  let text = $state(frDate(value));
  let error = $state("");
  let focused = $state(false);
  let committed = value ?? "";
  let root: HTMLElement | undefined = $state();

  // Valeur changée par la fiche (préremplissage, autre ligne) : on suit, sauf pendant la frappe.
  $effect(() => {
    const v = value ?? "";
    if (!focused && v !== (parseOk(text) ?? "")) {
      text = frDate(v);
      error = "";
    }
    if (!focused) committed = v;
  });

  function parseOk(t: string): string | null {
    const r = parseFrDate(t);
    return r && "iso" in r ? r.iso : null;
  }

  /** L'utilisateur a fini (sortie du champ, Entrée, calendrier) : on valide et on prévient. */
  function commit(iso: string | null, err = "") {
    error = err;
    const empty = typeof value === "string" || value === undefined ? "" : null;
    const next = iso ?? empty;
    if ((value ?? "") !== (next ?? "")) value = next;
    if ((next ?? "") !== committed) {
      committed = next ?? "";
      onchange?.(committed);
    }
  }

  function check(t: string): { iso: string | null; err: string } {
    const r = parseFrDate(t);
    if (r === null) return { iso: null, err: "" };
    if ("error" in r) return { iso: null, err: r.error };
    const b = boundsError(r.iso, min, max);
    return b ? { iso: null, err: b } : { iso: r.iso, err: "" };
  }

  function onInput() {
    // Date complète et juste pendant la frappe : la fiche en tient compte tout de suite.
    const digits = text.replace(/\D/g, "");
    if (digits.length >= 8 || /[a-zéû]{3}/i.test(text)) {
      const { iso, err } = check(text);
      if (iso && !err && iso !== (value ?? "")) value = iso;
    }
    error = "";
  }

  function onBlur() {
    focused = false;
    const { iso, err } = check(text);
    if (iso) text = frDate(iso);
    commit(iso, err);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      const { iso, err } = check(text);
      if (iso) text = frDate(iso);
      commit(iso, err);
    } else if (e.key === "ArrowDown" && e.altKey) {
      e.preventDefault();
      openPicker();
    }
  }

  // ------------------------------------------------------------ calendrier
  let picker = $state(false);
  let viewY = $state(0);
  let viewM = $state(0);
  const todayIso = isoOf(new Date());
  function openPicker() {
    const base = parseOk(text) ?? value ?? (max && max < todayIso ? max : min && min > todayIso ? min : todayIso);
    const [y, m] = base.split("-").map(Number);
    viewY = y;
    viewM = m - 1;
    picker = !picker;
  }
  function shift(n: number) {
    const d = new Date(viewY, viewM + n, 1);
    viewY = d.getFullYear();
    viewM = d.getMonth();
  }
  function pick(iso: string) {
    text = frDate(iso);
    commit(iso);
    picker = false;
    root?.querySelector("input")?.focus();
  }
  const cells = $derived(monthGrid(viewY, viewM));
  const outOfBounds = (iso: string) => (!!max && iso > max) || (!!min && iso < min);
  $effect(() => {
    if (!picker) return;
    const close = (e: Event) => {
      if (e instanceof KeyboardEvent ? e.key === "Escape" : !root?.contains(e.target as Node)) {
        if (e instanceof KeyboardEvent) e.stopPropagation();
        picker = false;
      }
    };
    document.addEventListener("pointerdown", close, true);
    document.addEventListener("keydown", close, true);
    return () => {
      document.removeEventListener("pointerdown", close, true);
      document.removeEventListener("keydown", close, true);
    };
  });
</script>

<span class="date-field {cls}" bind:this={root}>
  <input
    {...rest}
    class="input"
    class:invalid={!!error}
    type="text"
    inputmode="numeric"
    autocomplete="off"
    placeholder={rest.placeholder ?? "jj/mm/aaaa"}
    aria-invalid={error ? "true" : undefined}
    {disabled}
    bind:value={text}
    oninput={onInput}
    onfocus={() => (focused = true)}
    onblur={onBlur}
    onkeydown={onKey}
  />
  <button type="button" class="cal" tabindex="-1" aria-label="Ouvrir le calendrier" {disabled} onclick={openPicker}>
    <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true"><rect x="2" y="3" width="12" height="11" rx="2" fill="none" stroke="currentColor" stroke-width="1.4" /><path d="M2 6.5h12M5 1.5v3M11 1.5v3" stroke="currentColor" stroke-width="1.4" /></svg>
  </button>
  {#if picker}
    <div class="pop" role="dialog" aria-label="Choisir une date">
      <div class="pop-head">
        <button type="button" onclick={() => shift(-12)} aria-label="Année précédente">«</button>
        <button type="button" onclick={() => shift(-1)} aria-label="Mois précédent">‹</button>
        <b>{MONTH_NAMES[viewM]} {viewY}</b>
        <button type="button" onclick={() => shift(1)} aria-label="Mois suivant">›</button>
        <button type="button" onclick={() => shift(12)} aria-label="Année suivante">»</button>
      </div>
      <div class="grid">
        {#each ["lu", "ma", "me", "je", "ve", "sa", "di"] as d}<span class="dow">{d}</span>{/each}
        {#each cells as c, i (i)}
          {#if c}
            <button type="button" class="day" class:sel={c === (value ?? "")} class:today={c === todayIso} disabled={outOfBounds(c)} onclick={() => pick(c)}>{+c.slice(8)}</button>
          {:else}<span></span>{/if}
        {/each}
      </div>
      {#if !outOfBounds(todayIso)}<button type="button" class="link" onclick={() => pick(todayIso)}>Aujourd'hui</button>{/if}
    </div>
  {/if}
  {#if error}<small class="field-error date-error" role="alert">{error}</small>{/if}
</span>

<style>
  .date-field { position: relative; display: block; min-width: 0; }
  .date-field .input { width: 100%; padding-left: 10px; padding-right: 26px; font-variant-numeric: tabular-nums; }
  .date-field .input.invalid { border-color: var(--bad); }
  .cal { position: absolute; right: 2px; top: 50%; transform: translateY(-50%); width: 24px; height: 24px; display: grid; place-items: center; border: 0; background: none; color: var(--text-muted); cursor: pointer; border-radius: 6px; }
  .date-field:has(.date-error) .cal { top: 18px; }
  .cal:hover { color: var(--text-primary); background: var(--surface-2); }
  .date-error { display: block; margin-top: 4px; white-space: normal; }
  .pop { position: absolute; z-index: 30; top: calc(100% + 4px); right: 0; width: 248px; background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius-sm); box-shadow: var(--shadow); padding: 8px; display: flex; flex-direction: column; gap: 6px; }
  .pop-head { display: flex; align-items: center; gap: 2px; }
  .pop-head b { flex: 1; text-align: center; font-size: 13px; font-weight: 600; text-transform: capitalize; }
  .pop-head button { border: 0; background: none; color: var(--text-secondary); cursor: pointer; padding: 2px 6px; border-radius: 6px; font: inherit; }
  .pop-head button:hover { background: var(--surface-2); color: var(--text-primary); }
  .grid { display: grid; grid-template-columns: repeat(7, 1fr); gap: 2px; }
  .dow { font-size: 11px; color: var(--text-muted); text-align: center; padding: 2px 0; }
  .day { border: 0; background: none; color: var(--text-primary); font: inherit; font-size: 12px; padding: 5px 0; border-radius: 6px; cursor: pointer; font-variant-numeric: tabular-nums; }
  .day:hover:not(:disabled) { background: var(--surface-2); }
  .day.today { outline: 1px solid var(--border-input); }
  .day.sel { background: var(--accent-fill); color: #fff; }
  .day:disabled { color: var(--text-muted); opacity: 0.4; cursor: default; }
  .link { align-self: flex-start; border: 0; background: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; font-size: 12px; }
</style>
