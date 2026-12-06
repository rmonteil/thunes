<script lang="ts">
  // Ventilation d'une opération sur plusieurs catégories, ouverte sous sa
  // ligne dans Budget › Opérations. La première part prend le reste tant
  // qu'on ne la modifie pas : on tape « 25 € de lampe », les courses font 95 €.
  import { api, errorMessage, type OperationRow } from "./api";
  import Help from "./Help.svelte";
  import { OPS_HELP } from "./help";
  import { groupsFor, keyLabel, refValue } from "./financeLabels";
  import { money, parseEuros } from "./format";

  let { op, onClose, onSaved }: { op: OperationRow; onClose: () => void; onSaved: (msg: string) => void } = $props();

  type Line = { euros: string; key: string; note: string };
  const sign = $derived(op.amount_cents < 0 ? -1 : 1);
  const total = $derived(Math.abs(op.amount_cents));
  const fmt = (cents: number) => (Math.abs(cents) / 100).toFixed(2).replace(".", ",");
  const usable = (k: string) => (k && k !== "inconnu" && k !== "ventilee" ? k : "");

  function initial(): Line[] {
    if (op.splits?.length) return op.splits.map((p) => ({ euros: fmt(p.amount_cents), key: refValue(p.category, p.custom), note: p.note ?? "" }));
    if (op.parts?.length) return op.parts.map((p) => ({ euros: fmt(p.amount_cents), key: usable(p.category_key), note: p.note }));
    return [
      { euros: "", key: usable(op.category_key), note: "" },
      { euros: "", key: "", note: "" },
    ];
  }
  // Données d'une ligne de la liste : lues une fois à l'ouverture.
  // svelte-ignore state_referenced_locally
  let lines = $state<Line[]>(initial());
  // svelte-ignore state_referenced_locally
  let firstAuto = $state(!op.splits?.length && !op.parts?.length);
  let error = $state("");
  let busy = $state(false);

  const cents = (s: string) => {
    const c = s.trim() ? parseEuros(s) : null;
    return c === null ? null : Math.abs(c);
  };
  const others = $derived(lines.slice(1).reduce((t, l) => t + (cents(l.euros) ?? 0), 0));
  /** Montant de chaque part, la première calculée tant qu'elle est automatique. */
  const amounts = $derived(lines.map((l, i) => (i === 0 && firstAuto ? Math.max(0, total - others) : (cents(l.euros) ?? 0))));
  const left = $derived(total - amounts.reduce((t, a) => t + a, 0));
  const invalidAmount = $derived(lines.some((l, i) => !(i === 0 && firstAuto) && l.euros.trim() !== "" && cents(l.euros) === null));
  const ready = $derived(
    left === 0 && !invalidAmount && lines.length >= 2 && amounts.every((a) => a > 0) && lines.every((l) => l.key),
  );
  const problem = $derived.by(() => {
    if (invalidAmount) return "Un montant n'est pas lisible : écris par exemple 25 ou 25,90.";
    if (left > 0) return `Il reste ${money(left)} à répartir.`;
    if (left < 0) return `Les parts dépassent l'opération de ${money(-left)}.`;
    if (amounts.some((a) => a === 0)) return "Chaque part a besoin d'un montant (ou retire-la).";
    if (lines.some((l) => !l.key)) return "Choisis une catégorie pour chaque part.";
    return "";
  });

  function add() {
    lines.push({ euros: left > 0 && !firstAuto ? fmt(left) : "", key: "", note: "" });
  }
  function remove(i: number) {
    if (lines.length <= 2) return;
    if (i === 0) firstAuto = false;
    lines.splice(i, 1);
  }
  function editFirst() {
    if (firstAuto) {
      lines[0].euros = fmt(amounts[0]);
      firstAuto = false;
    }
  }
  /** Complète la part `i` avec ce qui reste (ou retire ce qui dépasse). */
  function fillHere(i: number) {
    const cur = amounts[i];
    if (i === 0) firstAuto = false;
    lines[i].euros = fmt(Math.max(0, cur + left));
  }
  /** Parts égales ; les centimes restants vont à la première part. */
  function equal() {
    const n = lines.length;
    const each = Math.floor(total / n);
    firstAuto = false;
    lines.forEach((l, i) => (l.euros = fmt(each + (i === 0 ? total - each * n : 0))));
  }

  async function save() {
    if (!ready) return;
    busy = true;
    try {
      await api.setOperationSplits(
        op.id,
        lines.map((l, i) => ({ amount_cents: sign * amounts[i], category: l.key, note: l.note.trim() })),
      );
      onSaved(`✓ Opération ventilée en ${lines.length} parts : ${lines.map((l, i) => `${money(amounts[i])} ${keyLabel(l.key)}`).join(", ")}.`);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
  async function unsplit() {
    busy = true;
    try {
      await api.setOperationSplits(op.id, null);
      onSaved("✓ Ventilation annulée : l'opération reprend sa catégorie automatique.");
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="split" role="group" aria-label="Ventiler l'opération">
  <div class="head">
    <b>Ventiler {money(op.amount_cents)} sur plusieurs catégories</b>
    <Help entry={OPS_HELP.split} />
    {#if op.split_by_rule}<span class="muted small">Ventilée aujourd'hui par une règle : ce que tu enregistres ici passe avant.</span>{/if}
  </div>
  {#each lines as l, i (i)}
    <div class="line">
      {#if i === 0 && firstAuto}
        <input class="input amount auto" value={fmt(amounts[0])} aria-label="Montant de la part 1 (le reste)"
          title="Calculé : le montant de l'opération moins les autres parts. Clique pour le changer." onfocus={editFirst} />
      {:else}
        <input class="input amount" class:bad={l.euros.trim() !== "" && cents(l.euros) === null} bind:value={l.euros}
          placeholder="0,00" aria-label="Montant de la part {i + 1}" inputmode="decimal" />
      {/if}
      <span class="eur">€</span>
      <select class="input cat" bind:value={l.key} aria-label="Catégorie de la part {i + 1}" class:missing={!l.key}>
        <option value="">Catégorie…</option>
        {#each groupsFor(op.amount_cents) as g}<optgroup label={g.label}>{#each g.choices as c}<option value={c.value}>{c.label}</option>{/each}</optgroup>{/each}
      </select>
      <input class="input note" bind:value={l.note} placeholder="Note (facultatif)" aria-label="Note de la part {i + 1}" maxlength="120" />
      {#if left !== 0 && !(i === 0 && firstAuto)}
        <button class="btn ghost small-btn" onclick={() => fillHere(i)} title="Ajuste cette part pour que le total tombe juste">Mettre le reste ici</button>
      {/if}
      <button class="btn ghost small-btn icon" disabled={lines.length <= 2} onclick={() => remove(i)} aria-label="Retirer la part {i + 1}" title="Retirer cette part">✕</button>
    </div>
  {/each}
  <div class="foot">
    <button class="btn ghost small-btn" onclick={add} disabled={lines.length >= 20}>+ Ajouter une part</button>
    <button class="btn ghost small-btn" onclick={equal}>Parts égales</button>
    <span class="status" class:okc={left === 0 && !problem} class:warn={!!problem}>
      {#if problem}{problem}{:else}Le compte est bon : {money(total)}.{/if}
      <Help entry={OPS_HELP.remainder} />
    </span>
    <span class="spacer"></span>
    {#if op.splits?.length}<button class="btn ghost small-btn" disabled={busy} onclick={unsplit}>Annuler la ventilation</button>{/if}
    <button class="btn ghost small-btn" onclick={onClose}>Fermer</button>
    <button class="btn small-btn" disabled={!ready || busy} onclick={save}>{busy ? "Enregistrement…" : "Enregistrer"}</button>
  </div>
  {#if error}<p class="error">{error}</p>{/if}
</div>

<style>
  .split { display: flex; flex-direction: column; gap: 8px; padding: 10px 12px; margin: 4px 0 6px 28px;
    border-left: 3px solid var(--accent); background: var(--surface-2); border-radius: var(--radius-sm); white-space: normal; }
  .head { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; font-size: 13px; }
  .line, .foot { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; }
  .amount { width: 100px; text-align: right; padding: 4px 8px; font-size: 13px; }
  .amount.auto { color: var(--text-secondary); font-style: italic; }
  .amount.bad { border-color: var(--bad); }
  .eur { color: var(--text-secondary); font-size: 13px; }
  .cat { width: 220px; padding: 4px 6px; font-size: 13px; }
  .cat.missing { border-color: var(--series-4); }
  .note { flex: 1; min-width: 160px; padding: 4px 8px; font-size: 13px; }
  .small-btn { padding: 4px 10px; font-size: 12px; }
  .icon { padding: 4px 8px; }
  .status { font-size: 13px; display: inline-flex; gap: 6px; align-items: center; }
  .status.warn { color: var(--warn); }
  .status.okc { color: var(--good); }
  .spacer { flex: 1; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  .error { color: var(--bad); margin: 0; font-size: 13px; }
</style>
