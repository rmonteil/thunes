<script lang="ts">
  import DateField from "./DateField.svelte";
  import { dropzone } from "./drop.svelte";
  // A property's loan: guided entry, instalment preview and import of the bank's schedule.
  import { api, errorMessage, type LoanKind, type LoanSummary, type ParsedTable } from "./api";
  import Help from "./Help.svelte";
  import { PROPERTY_HELP as H } from "./help";
  import { date, money, money0 } from "./format";
  import { personById } from "./scope.svelte";
  import {
    DEFERRAL_LABELS, LOAN_KIND_LABELS, addMonths, applyTable, durationLabel, loanFromDraft, loanWarnings, maxPenalty, tableChanges,
    type BorrowerDraft, type LoanDraft,
  } from "./loans";

  let {
    draft = $bindable(),
    n,
    purchaseDate,
    price,
    owners,
    onRemove,
  }: {
    draft: LoanDraft;
    n: number;
    purchaseDate: string;
    price: number;
    /** Owners: insured borrowers suggested by default. */
    owners: number[];
    onRemove: () => void;
  } = $props();

  const defaultBorrowers = (): BorrowerDraft[] =>
    owners.length ? owners.map((id) => ({ person_id: id, quota: "100" })) : [{ person_id: null, quota: "100" }];

  const warn = $derived(loanWarnings(draft, { price, purchaseDate }));
  const built = $derived(loanFromDraft(draft, purchaseDate, n));

  // Preview computed by the same engine as the rest of the app.
  let preview = $state<LoanSummary | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const l = built;
    clearTimeout(timer);
    if (typeof l === "string") return void (preview = null);
    timer = setTimeout(() => {
      api.loanPreview(l).then((s) => (preview = s)).catch(() => (preview = null));
    }, 250);
  });
  const first = $derived(preview?.rows.find((r) => r.principal_cents > 0) ?? preview?.rows[0] ?? null);

  function setInsurance(mode: LoanDraft["insuranceMode"]) {
    draft.insuranceMode = mode;
    if (mode !== "aucune" && !draft.borrowers.length) draft.borrowers = defaultBorrowers();
  }

  // ------------------------------------------------------------- bank's schedule
  let table = $state<ParsedTable | null>(null);
  let tableFile = $state<{ name: string; bytes: number[] } | null>(null);
  let tableError = $state("");
  let reading = $state(false);
  let tableHasPrepayments = $state(false);
  let input: HTMLInputElement | undefined = $state();

  async function read(firstDue: string) {
    if (!tableFile) return;
    reading = true;
    tableError = "";
    try {
      table = await api.loanTablePreview(tableFile.name, tableFile.bytes, firstDue);
    } catch (e) {
      table = null;
      tableError = errorMessage(e);
    } finally {
      reading = false;
    }
  }

  async function pick(e: Event) {
    // currentTarget no longer exists after the first await: keep the element.
    const el = e.currentTarget as HTMLInputElement;
    const f = el.files?.[0];
    if (!f) return;
    await pickFile(f);
    el.value = "";
  }
  async function pickFile(f: File) {
    tableFile = { name: f.name, bytes: Array.from(new Uint8Array(await f.arrayBuffer())) };
    await read(draft.firstDue || addMonths(purchaseDate, 1));
  }

  const changes = $derived(table ? tableChanges(draft, table, defaultBorrowers()) : []);
  // Can be undone for a few seconds after the import.
  let undo = $state<{ before: LoanDraft; months: number } | null>(null);
  let undoTimer: ReturnType<typeof setTimeout> | undefined;

  function accept() {
    if (!table) return;
    const before = $state.snapshot(draft) as LoanDraft;
    draft = applyTable(draft, table, defaultBorrowers(), tableHasPrepayments);
    draft.open = draft.open || draft.deferral !== "aucun";
    undo = { before, months: table.months };
    clearTimeout(undoTimer);
    undoTimer = setTimeout(() => (undo = null), 10_000);
    table = null;
    tableFile = null;
  }
  function cancelImport() {
    if (undo) draft = undo.before;
    undo = null;
  }

  let confirmRemove = $state(false);
  function remove() {
    if (!confirmRemove && (draft.amount.trim() || draft.bankSchedule.length)) {
      confirmRemove = true;
      setTimeout(() => (confirmRemove = false), 4000);
      return;
    }
    onRemove();
  }

  /** Gap between what Thunes was computing and the bank, today. */
  const gap = $derived.by(() => {
    if (!table || !preview || preview.from_bank) return null;
    const t = new Date().toISOString().slice(0, 10);
    const at = (rows: { date: string; remaining_cents: number }[], start: number) =>
      rows.filter((r) => r.date <= t).at(-1)?.remaining_cents ?? start;
    return { bank: at(table.rows, table.amount_cents), ours: at(preview.rows, preview.amount_cents) };
  });
  const tableInsurance = $derived(table?.rows.find((r) => r.insurance_cents > 0)?.insurance_cents ?? 0);
  const who = (id: number | null) => (id === null ? "Emprunteur" : (personById(id)?.name ?? "?"));
</script>

<div class="loan" use:dropzone={{ accept: [".pdf", ".csv", ".txt", ".tsv"], label: "le tableau d'amortissement de la banque", disabled: reading, onFiles: (f) => pickFile(f[0]) }}>
  <div class="head">
    <b>{draft.label.trim() || (n > 1 ? `Prêt ${n}` : "Prêt")}</b>
    {#if draft.bankSchedule.length}
      <span class="badge" title="Le tableau de la banque fait foi pour chaque échéance">Tableau de la banque · {draft.bankSchedule.length} échéances</span>
    {/if}
    <span class="grow"></span>
    <button type="button" class="btn ghost small" onclick={() => input?.click()} disabled={reading}>
      {reading ? "Lecture…" : draft.bankSchedule.length ? "Réimporter le tableau" : "Importer le tableau de la banque"}
    </button>
    <Help entry={H.tableau_banque} />
    <button type="button" class="btn ghost small" class:danger={confirmRemove} onclick={remove} aria-label="Retirer ce prêt">{confirmRemove ? "Confirmer le retrait" : "Retirer"}</button>
    <input bind:this={input} type="file" accept=".pdf,.csv,.txt,.tsv" hidden onchange={pick} />
  </div>

  {#if tableError}<p class="error">{tableError}</p>{/if}
  {#if undo}
    <p class="done-note">✓ Tableau de la banque importé : {undo.months} échéances. <button type="button" class="linklike" onclick={cancelImport}>Annuler</button></p>
  {/if}

  {#if table}
    <div class="review" role="region" aria-label="Vérification du tableau importé">
      <h4>Vérifie le tableau lu dans « {tableFile?.name} »</h4>
      <div class="facts">
        <span>Capital emprunté <b class="num">{money(table.amount_cents)}</b></span>
        <span>Taux déduit <b class="num">{table.rate_pct !== null ? `${table.rate_pct.toLocaleString("fr-FR")} %` : "—"}</b></span>
        <span>Échéances <b class="num">{table.months}</b> ({date(table.first_due)} → {date(table.last_due)})</span>
        <span>Assurance <b class="num">{table.insurance ? (table.insurance.monthly_cents !== null ? `${money(table.insurance.monthly_cents)}/mois` : `${table.insurance.rate_pct.toLocaleString("fr-FR")} % du restant dû`) : "absente"}</b></span>
        <span>Intérêts sur la durée <b class="num">{money0(table.total_interest_cents)}</b></span>
        {#if table.total_insurance_cents}<span>Assurance sur la durée <b class="num">{money0(table.total_insurance_cents)}</b></span>{/if}
        {#if table.deferral !== "aucun"}<span>Différé <b>{DEFERRAL_LABELS[table.deferral].toLowerCase()}, {table.deferral_months} mois</b></span>{/if}
      </div>
      <p class="muted small">Colonnes reconnues : {table.columns.join(", ")}.{table.skipped_lines ? ` ${table.skipped_lines} ligne(s) écartée(s) (en-têtes, totaux).` : ""}</p>
      {#if !table.dates_found}
        <label class="field inline">
          <span>Le fichier n'indique pas les dates : 1re échéance le</span>
          <DateField value={table.first_due} onchange={(v) => read(v)} />
        </label>
      {/if}
      {#if gap && Math.abs(gap.bank - gap.ours) > 100}
        <p class="field-warn">
          Aujourd'hui, la banque indique {money0(gap.bank)} restant dû ; la saisie actuelle donnait {money0(gap.ours)}
          ({money0(Math.abs(gap.bank - gap.ours))} d'écart). Le tableau corrigera le calcul.
        </p>
      {/if}
      {#if changes.length}
        <div class="changes">
          <b>Ce qui va changer dans ta saisie</b>
          {#each changes as c}<div>{c.label} : <span class="muted">{c.before}</span> → <b>{c.after}</b></div>{/each}
        </div>
      {/if}
      {#each table.anomalies as a}<p class="field-warn">⚠ {a}</p>{/each}
      <table class="rows">
        <thead><tr><th>Date</th><th>Capital</th><th>Intérêts</th><th>Assurance</th><th>Restant dû</th></tr></thead>
        <tbody>
          {#each [...table.rows.slice(0, 4), null, ...table.rows.slice(-2)] as r, i (i)}
            {#if r}
              <tr><td>{date(r.date)}</td><td class="num">{money(r.principal_cents)}</td><td class="num">{money(r.interest_cents)}</td>
                <td class="num">{money(r.insurance_cents)}</td><td class="num">{money(r.remaining_cents)}</td></tr>
            {:else if table.rows.length > 6}
              <tr><td colspan="5" class="muted">… {table.rows.length - 6} échéances …</td></tr>
            {/if}
          {/each}
        </tbody>
      </table>
      {#if draft.prepayments.length}
        <label class="check small"><input type="checkbox" bind:checked={tableHasPrepayments} />
          Ce tableau inclut déjà mes {draft.prepayments.length} remboursement(s) anticipé(s) (tableau édité après) : ne pas les appliquer en plus</label>
      {/if}
      {#if tableInsurance === 0 && draft.insuranceMode !== "aucune"}
        <p class="muted small">Le tableau ne contient pas l'assurance : celle que tu as saisie s'y ajoute.</p>
      {/if}
      <div class="actions">
        <button type="button" class="btn ghost" onclick={() => ((table = null), (tableFile = null))}>Annuler</button>
        <button type="button" class="btn primary" onclick={accept}>{changes.length ? "Remplacer par le tableau de la banque" : "Utiliser ce tableau"}</button>
      </div>
    </div>
  {/if}

  <div class="grid four">
    <label class="field">
      <span>Type <Help entry={H.type_pret} /></span>
      <select class="input" bind:value={draft.kind} onchange={() => draft.kind === "ptz" && !draft.rate.trim() && (draft.rate = "0")}>
        {#each Object.entries(LOAN_KIND_LABELS) as [k, l]}<option value={k as LoanKind}>{l}</option>{/each}
      </select>
    </label>
    <label class="field">
      <span>Nom <Help entry={H.libelle_pret} /></span>
      <input class="input" bind:value={draft.label} placeholder={n > 1 ? "Ex. PTZ" : "Ex. Prêt principal"} />
    </label>
    <label class="field">
      <span>Montant emprunté <Help entry={H.emprunt} /></span>
      <input class="input num" bind:value={draft.amount} placeholder="0 €" inputmode="decimal" data-field="loan-amount" />
      {#if warn.amount}<small class="field-warn">{warn.amount}</small>{/if}
    </label>
    <label class="field">
      <span>Taux (%) <Help entry={H.taux} /></span>
      <input class="input num" bind:value={draft.rate} placeholder={draft.kind === "ptz" ? "0" : "Ex. 3,2"} inputmode="decimal" />
      {#if warn.rate}<small class="field-warn">{warn.rate}</small>{/if}
    </label>
    <label class="field">
      <span>Durée (ans) <Help entry={H.duree} /></span>
      <input class="input num" bind:value={draft.duration} placeholder="Ex. 25" />
      {#if durationLabel(draft.duration) && !/^\d+$/.test(draft.duration.trim()) || (Number(draft.duration) > 50)}<small class="muted">= {durationLabel(draft.duration)}</small>{/if}
      {#if warn.duration}<small class="field-warn">{warn.duration}</small>{/if}
    </label>
    <label class="field">
      <span>1re échéance <Help entry={H.debut} /></span>
      <DateField bind:value={draft.firstDue} />
      {#if !draft.firstDue && purchaseDate}<small class="muted">Par défaut : {date(addMonths(purchaseDate, 1))}, un mois après l'achat</small>{/if}
      {#if warn.firstDue}<small class="field-warn">{warn.firstDue}</small>{/if}
    </label>
    <label class="field">
      <span>Assurance <Help entry={H.assurance} /></span>
      <select class="input" value={draft.insuranceMode} onchange={(e) => setInsurance((e.currentTarget as HTMLSelectElement).value as LoanDraft["insuranceMode"])}>
        <option value="aucune">Aucune</option>
        <option value="taux">Taux (%)</option>
        <option value="montant">€ par mois</option>
      </select>
    </label>
    {#if draft.insuranceMode === "taux"}
      <label class="field">
        <span>Taux par assuré <Help entry={H.assurance_taux} /></span>
        <input class="input num" bind:value={draft.insuranceRate} placeholder="Ex. 0,30" inputmode="decimal" />
        {#if warn.insurance}<small class="field-warn">{warn.insurance}</small>{/if}
      </label>
    {:else if draft.insuranceMode === "montant"}
      <label class="field">
        <span>Par mois, tous assurés <Help entry={H.assurance_mensuel} /></span>
        <input class="input num" bind:value={draft.insuranceMonthly} placeholder="Ex. 62,40" inputmode="decimal" />
      </label>
    {/if}
  </div>

  {#if draft.insuranceMode !== "aucune"}
    <div class="insurance">
      {#if draft.insuranceMode === "taux"}
        <label class="field inline">
          <span>Calculée sur <Help entry={H.assurance_base} /></span>
          <select class="input" bind:value={draft.insuranceBase}>
            <option value="initial">le capital emprunté (fixe)</option>
            <option value="restant">le capital restant dû (baisse)</option>
          </select>
        </label>
      {/if}
      <div class="quotas">
        <span class="muted small">Quotités <Help entry={H.quotite} /></span>
        {#each draft.borrowers as b, i (i)}
          <label class="quota"><span>{who(b.person_id)}</span>
            <input class="input num" bind:value={b.quota} inputmode="decimal" aria-label="Quotité de {who(b.person_id)} en %" /> %</label>
        {/each}
      </div>
      {#if warn.quota}<small class="field-warn">{warn.quota}</small>{/if}
    </div>
  {/if}

  <button type="button" class="linklike small" onclick={() => (draft.open = !draft.open)} aria-expanded={draft.open}>
    {draft.open ? "▾" : "▸"} Différé, paliers, frais, remboursements anticipés
  </button>
  {#if draft.open}
    <div class="more">
      <div class="grid four">
        <label class="field">
          <span>Différé <Help entry={H.differe} /></span>
          <select class="input" bind:value={draft.deferral}>
            {#each Object.entries(DEFERRAL_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
          </select>
        </label>
        {#if draft.deferral !== "aucun"}
          <label class="field">
            <span>Durée du différé (mois) <Help entry={H.differe} /></span>
            <input class="input num" bind:value={draft.deferralMonths} placeholder="Ex. 24" inputmode="numeric" />
            {#if warn.deferral}<small class="field-warn">{warn.deferral}</small>{/if}
          </label>
        {/if}
        <label class="field">
          <span>Frais de dossier et courtage <Help entry={H.frais_dossier} /></span>
          <input class="input num" bind:value={draft.fees} placeholder="0 €" inputmode="decimal" />
        </label>
        <label class="field">
          <span>Garantie (caution, hypothèque) <Help entry={H.garantie} /></span>
          <input class="input num" bind:value={draft.guarantee} placeholder="0 €" inputmode="decimal" />
        </label>
      </div>

      <div class="list">
        <span class="muted small">Paliers de mensualité <Help entry={H.paliers} /></span>
        {#each draft.steps as s, i (i)}
          <div class="row">
            <input class="input num" bind:value={s.months} placeholder="Mois" inputmode="numeric" aria-label="Durée du palier en mois" />
            <span class="muted small">mois à</span>
            <input class="input num" bind:value={s.payment} placeholder="€ / mois" inputmode="decimal" aria-label="Mensualité hors assurance" />
            <span class="muted small">€ / mois hors assurance</span>
            <button type="button" class="btn ghost small" onclick={() => draft.steps.splice(i, 1)} aria-label="Retirer le palier">✕</button>
          </div>
        {/each}
        {#if warn.steps}<small class="field-warn">{warn.steps}</small>{/if}
        <button type="button" class="linklike small" onclick={() => draft.steps.push({ months: "", payment: "" })}>+ Ajouter un palier</button>
      </div>

      <div class="list">
        <span class="muted small">Remboursements anticipés <Help entry={H.anticipe} /></span>
        {#if draft.prepayments.length}
          <div class="row heads muted small" aria-hidden="true"><span class="c-date">Date</span><span class="c-num">Montant remboursé</span><span class="c-sel">Effet</span><span class="c-num">Indemnités (IRA) <Help entry={H.ira} /></span></div>
        {/if}
        {#each draft.prepayments as p, i (i)}
          {@const max = maxPenalty(draft, p.amount)}
          <div class="row">
            <DateField bind:value={p.date} aria-label="Date du remboursement" />
            <input class="input num" bind:value={p.amount} placeholder="Montant" inputmode="decimal" aria-label="Montant remboursé" />
            <select class="input" bind:value={p.keep} aria-label="Effet du remboursement">
              <option value={true}>même mensualité, fin plus tôt</option>
              <option value={false}>même durée, mensualité plus basse</option>
            </select>
            <input class="input num" bind:value={p.penalty} placeholder={max !== null ? `max ${money0(max)}` : "Indemnités"} inputmode="decimal" aria-label="Indemnités de remboursement anticipé" />
            {#if max && !p.penalty.trim()}<button type="button" class="linklike small" onclick={() => (p.penalty = String(Math.round(max / 100)))}>reprendre le maximum</button>{/if}
            <button type="button" class="btn ghost small" onclick={() => draft.prepayments.splice(i, 1)} aria-label="Retirer">✕</button>
          </div>
        {/each}
        {#if warn.prepay}<small class="field-warn">{warn.prepay}</small>{/if}
        <button type="button" class="linklike small" onclick={() => draft.prepayments.push({ date: "", amount: "", keep: true, penalty: "" })}>+ Ajouter un remboursement anticipé</button>
      </div>
      {#if draft.bankSchedule.length}
        <p class="muted small">
          Le tableau de la banque fait foi ; les remboursements anticipés postérieurs le prolongent.
          <button type="button" class="linklike" onclick={() => (draft.bankSchedule = [])}>Revenir au calcul à partir des caractéristiques</button>
        </p>
      {/if}
    </div>
  {/if}

  {#if typeof built === "string"}
    {#if draft.amount.trim()}<p class="muted small">{built}</p>{/if}
  {:else if preview && first}
    <p class="preview">
      Échéance <b class="num">{money(first.payment_cents + first.insurance_cents)}</b>
      {#if first.insurance_cents}dont assurance {money(first.insurance_cents)}{/if}
      · 1re échéance : {money(first.principal_cents)} de capital pour {money(first.interest_cents + first.insurance_cents)} d'intérêts et d'assurance
      · coût total {money0(preview.total_cost_cents)}{#if preview.taeg !== null} · TAEG {preview.taeg.toLocaleString("fr-FR", { maximumFractionDigits: 2 })} % <Help topic="glossary.taeg" />{/if}
      · fin {date(preview.end_date)}
    </p>
  {/if}
</div>

<style>
  .loan { display: flex; flex-direction: column; gap: 10px; padding: 10px 0; border-top: 1px solid var(--border); }
  .loan:first-child { border-top: none; padding-top: 0; }
  .head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .grow { flex: 1; }
  .badge { font-size: 12px; background: var(--surface-2); border-radius: 999px; padding: 2px 8px; color: var(--text-secondary); }
  .grid { display: grid; gap: 10px; }
  .grid.four { grid-template-columns: repeat(auto-fit, minmax(min(170px, 100%), 1fr)); }
  .changes { font-size: 13px; background: var(--surface-1, var(--surface)); border-radius: var(--radius-sm); padding: 8px 10px; display: flex; flex-direction: column; gap: 2px; }
  .done-note { font-size: 13px; color: var(--good); }
  .heads span { color: var(--text-secondary); }
  .heads .c-date { width: 140px; }
  .heads .c-num { width: 110px; }
  .heads .c-sel { flex: 1; }
  .danger { color: var(--bad); }
  .insurance { display: flex; flex-wrap: wrap; gap: 12px; align-items: center; }
  .quotas { display: flex; gap: 10px; align-items: center; flex-wrap: wrap; }
  .quota { display: flex; gap: 6px; align-items: center; font-size: 13px; }
  .quota input { width: 64px; }
  .inline { flex-direction: row; align-items: center; gap: 8px; display: flex; white-space: nowrap; }
  .more { display: flex; flex-direction: column; gap: 12px; padding: 4px 0 0 12px; border-left: 2px solid var(--border); }
  .list { display: flex; flex-direction: column; gap: 6px; }
  .row { display: flex; gap: 6px; align-items: center; }
  .row .input { min-width: 0; }
  .row .num { width: 110px; }
  .linklike { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; text-align: left; font: inherit; }
  .small { font-size: 12px; }
  .preview { font-size: 13px; color: var(--text-secondary); background: var(--surface-2); border-radius: var(--radius-sm); padding: 8px 10px; margin: 0; line-height: 1.5; }
  .review { border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 12px; display: flex; flex-direction: column; gap: 8px; background: var(--surface-2); }
  .review h4 { margin: 0; font-size: 14px; }
  .facts { display: flex; flex-wrap: wrap; gap: 6px 16px; font-size: 13px; color: var(--text-secondary); }
  .facts b { color: var(--text-primary); }
  .rows { width: 100%; border-collapse: collapse; font-size: 12px; }
  .rows th { text-align: right; color: var(--text-muted); font-weight: normal; }
  .rows th:first-child, .rows td:first-child { text-align: left; }
  .rows td { padding: 2px 0; }
  .rows td.num { text-align: right; }
  .check { display: flex; gap: 8px; align-items: center; color: var(--text-secondary); }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
  p { margin: 0; }
</style>
