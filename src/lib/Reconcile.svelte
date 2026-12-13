<script lang="ts">
  import DateField from "./DateField.svelte";
  import Help from "./Help.svelte";
  import { api, errorMessage, type ReconcileHint, type ReconcileMonth } from "./api";
  import { date, parseEuros } from "./format";
  import { RECONCILE_HELP } from "./help";
  import { openImport } from "./nav.svelte";

  /**
   * Reconciliation of a month with the bank statement (single engine
   * `thunes_core::reconcile`): opening balance, ticked transactions, closing balance.
   * Shown in the account record, below the month's row in "Solde mois par mois".
   */
  let {
    accountId,
    month,
    label,
    money,
    currency = undefined,
    onChanged,
    onClose,
  }: {
    accountId: number;
    month: string;
    label: string;
    money: (c: number) => string;
    currency?: string;
    onChanged: () => void;
    onClose: () => void;
  } = $props();

  let v = $state<ReconcileMonth | null>(null);
  let error = $state("");
  let busy = $state(false);
  /** Entered fields (text): null = value suggested by Thunes. */
  let openingText = $state("");
  let closingText = $state("");
  let openingTouched = $state(false);
  /** "Non" to "Ton relevé indique-t-il … ?": show the input. */
  let manual = $state(false);
  let showAll = $state(false);
  const SHOWN = 40;

  /** Signed amount to the cent (a gap often comes down to a few cents). */
  const signedCents = (c: number) => (c > 0 ? "+" : "") + money(c);
  const euros = (c: number | null) => (c === null ? "" : (c / 100).toFixed(2).replace(".", ","));

  async function load() {
    error = "";
    try {
      apply(await api.reconcileMonth(accountId, month));
    } catch (e) {
      error = errorMessage(e);
    }
  }
  function apply(x: ReconcileMonth) {
    v = x;
    openingText = euros(x.opening_cents);
    openingTouched = x.opening_from === "saisi";
    closingText = euros(x.closing_cents);
    if (x.closing_cents !== null) manual = true;
  }
  $effect(() => {
    void month;
    manual = false;
    showAll = false;
    load();
  });

  const pointedIds = () => (v ? v.lines.filter((l) => l.pointed).map((l) => l.id) : []);

  async function save(patch: { pointed?: number[]; closing?: number | null; opening?: number | null; end?: string | null } = {}) {
    if (!v) return;
    error = "";
    const closing = "closing" in patch ? patch.closing! : v.closing_from === "saisi" ? v.closing_cents : null;
    const opening = "opening" in patch ? patch.opening! : openingTouched ? v.opening_cents : null;
    const end = "end" in patch ? patch.end! : v.end !== v.month_end ? v.end : null;
    const pointed = patch.pointed ?? null;
    try {
      apply(await api.reconcileUpdate(accountId, month, { opening_cents: opening, closing_cents: closing, statement_date: end, pointed }));
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function readAmount(text: string): number | null | undefined {
    if (!text.trim()) return null;
    const c = parseEuros(text);
    if (c === null) {
      error = "Montant illisible : écris par exemple 1 532,18 (ou −85 pour un découvert).";
      return undefined;
    }
    return c;
  }
  function setClosing() {
    const c = readAmount(closingText);
    if (c !== undefined) save({ closing: c });
  }
  function setOpening() {
    const c = readAmount(openingText);
    if (c === undefined) return;
    openingTouched = c !== null;
    save({ opening: c });
  }
  /** Suggested closing balance: opening + ticked transactions (otherwise the balance computed by Thunes). */
  const proposed = $derived(v ? (v.expected_cents ?? v.thunes_closing_cents) : null);
  function sameAsThunes() {
    if (proposed === null) return;
    manual = true;
    save({ closing: proposed });
  }
  function toggle(id: number) {
    const ids = new Set(pointedIds());
    if (ids.has(id)) ids.delete(id);
    else ids.add(id);
    save({ pointed: [...ids] });
  }
  function setAll(on: boolean) {
    save({ pointed: on && v ? v.lines.map((l) => l.id) : [] });
  }
  function hintAction(h: ReconcileHint) {
    if (h.action === "import") return openImport();
    if (h.action === "point_all") return setAll(true);
    if (h.op_id !== null) toggle(h.op_id);
  }
  const HINT_BUTTON: Record<string, string> = { point: "Cocher", unpoint: "Décocher", point_all: "Tout cocher", import: "Importer le relevé" };

  async function validate() {
    busy = true;
    error = "";
    try {
      apply(await api.reconcileValidate(accountId, month));
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
  async function reopen() {
    busy = true;
    try {
      apply(await api.reconcileReopen(accountId, month));
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  const OPENING_FROM = { saisi: "lu sur ton relevé", mois_precedent: "fin du relevé précédent", thunes: "calculé par Thunes" };
  const locked = $derived(v?.status === "rapproche" || v?.status === "a_revoir");
  const lines = $derived(v ? (showAll ? v.lines : v.lines.slice(0, SHOWN)) : []);
</script>

<div class="reco" role="region" aria-label="Rapprocher {label}">
  <div class="head">
    <b>Rapprocher {label} avec ton relevé</b>
    <Help entry={RECONCILE_HELP.reconcile} />
    <span class="grow"></span>
    <button class="btn ghost small" onclick={onClose} aria-label="Fermer le rapprochement">✕</button>
  </div>

  {#if !v}
    {#if error}<small class="field-error">{error}</small>{:else}<p class="muted small-note">Chargement…</p>{/if}
  {:else if locked}
    {#if v.status === "rapproche"}
      <p class="ok">
        ✓ Mois rapproché le {date(v.validated_on!)} : {money(v.closing_cents!)} au {date(v.end)}, {v.lines.filter((l) => l.pointed).length} opération{v.lines.filter((l) => l.pointed).length > 1 ? "s" : ""} cochée{v.lines.filter((l) => l.pointed).length > 1 ? "s" : ""}.
      </p>
      <p class="muted small-note">Le mois est verrouillé : le relevé qui contient ses opérations ne peut plus être retiré. Les catégories et les notes restent modifiables dans Opérations.</p>
    {:else}
      <div class="warn-box">
        <b>Ce mois rapproché a changé.</b>
        {#each v.changes as c}<span>{c}</span>{/each}
        <span class="muted">Rouvre-le, vérifie avec ton relevé, puis valide-le à nouveau.</span>
      </div>
    {/if}
    <button class="btn small start" disabled={busy} onclick={reopen}>Rouvrir le mois</button>
  {:else}
    {#if v.previous_pending}
      <p class="muted small-note">Le mois d'avant n'est pas rapproché : le solde de début vient du calcul de Thunes. Vérifie-le sur ton relevé.</p>
    {/if}

    {#if v.opening_from === "thunes" && v.end === v.month_end && v.lines.every((l) => l.pointed) && v.thunes_closing_cents !== null && v.expected_cents !== null && v.thunes_closing_cents !== v.expected_cents}
      <p class="warn-text small-note">
        « Solde mois par mois » affiche {money(v.thunes_closing_cents)} pour la fin du mois, mais les opérations de Thunes donnent
        {money(v.expected_cents)} : un solde enregistré à la main ne colle pas avec les opérations (voir l'encadré au-dessus de la liste des mois).
        Le relevé de ta banque tranche.
      </p>
    {/if}
    {#if !manual && v.closing_cents === null && proposed !== null}
      <div class="ask">
        <span>Ton relevé indique-t-il <b>{money(proposed)}</b> au {date(v.end)} ?</span>
        <div class="row-actions">
          <button class="btn primary small" onclick={sameAsThunes}>Oui, c'est le même</button>
          <button class="btn small" onclick={() => (manual = true)}>Non, j'écris le solde</button>
        </div>
      </div>
    {:else}
      <div class="grid">
        <label class="field">
          <span>Solde de début <Help entry={RECONCILE_HELP.opening} /></span>
          <span class="money" data-cur={currency}><input class="input" inputmode="decimal" bind:value={openingText} onchange={setOpening} aria-label="Solde de début du relevé" /></span>
          {#if v.opening_from}<small class="muted">{OPENING_FROM[v.opening_from]}</small>{/if}
        </label>
        <label class="field">
          <span>Solde de fin <Help entry={RECONCILE_HELP.closing} /></span>
          <span class="money" data-cur={currency}><input class="input" inputmode="decimal" bind:value={closingText} onchange={setClosing} placeholder="nouveau solde" aria-label="Solde de fin du relevé" /></span>
          {#if v.closing_from === "releve"}<small class="muted">lu dans le relevé importé</small>{:else if v.thunes_closing_cents !== null}<small class="muted">Thunes : {money(v.thunes_closing_cents)}</small>{/if}
        </label>
        <label class="field">
          <span>Fin du relevé <Help entry={RECONCILE_HELP.statement_date} /></span>
          <DateField value={v.end} min={v.start} max={v.month_end} onchange={(d: string) => save({ end: d === v!.month_end ? null : d })} />
        </label>
      </div>
    {/if}

    {#if v.expected_cents !== null}
      <div class="sum">
        <span class="muted">Début {money(v.opening_cents!)} + opérations cochées {signedCents(v.pointed_cents)} = <b>{money(v.expected_cents)}</b></span>
        {#if v.gap_cents === 0}
          <span class="ok">✓ Égal au solde de ton relevé : tout colle.</span>
        {:else if v.gap_cents !== null}
          <span class="warn-text">Écart avec le relevé : <b>{signedCents(v.gap_cents)}</b></span>
        {/if}
      </div>
    {:else if v.opening_cents === null}
      <p class="muted small-note">Écris le solde de début de ton relevé : Thunes ne le connaît pas encore.</p>
    {/if}

    {#each v.hints as h}
      <div class="hint">
        <span>{h.text}</span>
        {#if h.action && HINT_BUTTON[h.action]}
          <button class="btn small start" onclick={() => hintAction(h)}>{HINT_BUTTON[h.action]}</button>
        {/if}
      </div>
    {/each}

    {#if v.lines.length}
      <div class="list-head muted">
        <span>Coche les opérations qui figurent sur ton relevé</span>
        <span class="row-actions">
          <button class="link" onclick={() => setAll(true)}>tout</button>
          <button class="link" onclick={() => setAll(false)}>aucune</button>
        </span>
      </div>
      <div class="ops">
        {#each lines as l (l.id)}
          <label class="op" class:off={!l.pointed}>
            <input type="checkbox" checked={l.pointed} onchange={() => toggle(l.id)} />
            <span class="op-label">
              <span class="muted nowrap">{date(l.date)}</span> {l.label}
              {#if l.carried}<span class="chip">reportée <Help entry={RECONCILE_HELP.carried} /></span>{/if}
              {#if l.after_end}<span class="chip">après le relevé</span>{/if}
            </span>
            <span class="num" class:up={l.amount_cents > 0} class:down={l.amount_cents < 0}>{signedCents(l.amount_cents)}</span>
          </label>
        {/each}
      </div>
      {#if v.lines.length > SHOWN && !showAll}
        <button class="link start" onclick={() => (showAll = true)}>Voir les {v.lines.length} opérations</button>
      {/if}
      {#if v.unpointed_cents !== 0 || v.lines.some((l) => !l.pointed)}
        <p class="muted small-note">Les opérations décochées passeront au mois suivant (débit différé, chèque encaissé plus tard…).</p>
      {/if}
    {:else}
      <p class="muted small-note">Aucune opération ce mois-ci dans Thunes. Si ton relevé en contient, importe-le.</p>
    {/if}

    <div class="row-actions">
      <button class="btn primary small" disabled={!v.can_validate || busy} onclick={validate}
        title={v.can_validate ? "Le mois sera verrouillé." : "Possible quand l'écart avec le relevé est nul."}>Valider le mois</button>
      <button class="btn ghost small" onclick={openImport}>Importer le relevé</button>
    </div>
  {/if}
  {#if error && v}<small class="field-error">{error}</small>{/if}
</div>

<style>
  .reco { display: flex; flex-direction: column; gap: 8px; padding: 10px 12px; margin: 2px 0 8px; border: 1px solid var(--border); border-radius: var(--radius); background: var(--surface-2); font-size: 13px; }
  .head { display: flex; align-items: center; gap: 6px; }
  .grow { flex: 1; }
  .grid { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 8px; }
  .grid .field:last-child { grid-column: 1 / -1; }
  .field { display: flex; flex-direction: column; gap: 3px; }
  .field > span:first-child { display: flex; align-items: center; gap: 4px; white-space: nowrap; }
  .field small { font-size: 11px; }
  .ask { display: flex; flex-direction: column; gap: 6px; }
  .row-actions { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .sum { display: flex; flex-direction: column; gap: 2px; }
  .ok { color: var(--positive, var(--accent)); }
  .warn-text { color: var(--warn); }
  .warn-box { border: 1px solid var(--warn); border-radius: var(--radius-sm); padding: 8px 10px; display: flex; flex-direction: column; gap: 4px; }
  .hint { display: flex; flex-direction: column; gap: 4px; border-left: 3px solid var(--warn); padding: 4px 8px; }
  .start { align-self: flex-start; }
  .list-head .row-actions { flex-wrap: nowrap; }
  .list-head { display: flex; justify-content: space-between; align-items: center; font-size: 11px; text-transform: uppercase; letter-spacing: 0.04em; }
  .ops { display: flex; flex-direction: column; gap: 1px; max-height: 360px; overflow-y: auto; }
  .op { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; gap: 8px; align-items: center; padding: 4px 6px; border-radius: var(--radius-sm); cursor: pointer; }
  .op:hover { background: var(--surface-1); }
  .op.off .op-label, .op.off .num { opacity: 0.6; }
  .op-label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chip { font-size: 10px; padding: 0 6px; border-radius: 999px; border: 1px solid var(--border); color: var(--text-secondary); margin-left: 4px; }
  .nowrap { white-space: nowrap; }
  .small-note { font-size: 12px; margin: 0; }
  p { margin: 0; }
  .link { background: none; border: 0; padding: 0; color: var(--link); font: inherit; font-size: 12px; cursor: pointer; text-transform: none; letter-spacing: 0; }
  .small { padding: 2px 8px; }
</style>
