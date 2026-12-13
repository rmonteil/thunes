<script lang="ts">
  import { cardsPhone } from "./cardsPhone";
  // Budget › Vue d'ensemble, « Dépenses par poste » card in edit mode: each
  // category's target is entered next to what is actually spent (like YNAB or
  // Monarch), then the planned income. Replaces the « Mon budget » panel (v0.56).
  // Each keystroke modifies `profile`; CashFlow saves it (debounced) and recomputes.
  import type { ExpenseKind, ExpenseLine, FinanceProfile, Frequency, IncomeKind, IncomeLine } from "./api";
  import { ESSENTIAL, EXPENSE_LABELS, FREQUENCY_LABELS, INCOME_LABELS, newId } from "./financeLabels";
  import { amountField, money0, parseAmount } from "./format";
  import Help from "./Help.svelte";
  import { BUDGET_HELP, EXPENSE_HELP, INCOME_HELP } from "./help";
  import { go, openFreelance } from "./nav.svelte";

  let {
    profile = $bindable(),
    persons = [],
    real = {},
    autoLoanCents = 0,
    periodLabel = "",
    measuredIncome = [],
    selected = [],
    onDone,
  }: {
    profile: FinanceProfile;
    persons?: { id: number; name: string }[];
    /** Average actual spending per month and per category, over the displayed period. */
    real?: Partial<Record<ExpenseKind, number>>;
    /** Instalments of loans entered with properties (used if there is no « Crédit immobilier » category). */
    autoLoanCents?: number;
    periodLabel?: string;
    /** Income measured in the operations, per earner and category (« revenu:salaire »), per month. */
    measuredIncome?: { person_id: number | null; key: string; monthly_cents: number }[];
    /** People of the filter (empty = the whole household). */
    selected?: number[];
    onDone: () => void;
  } = $props();

  const PER_YEAR: Record<Frequency, number> = { mensuel: 12, trimestriel: 4, annuel: 1 };
  const monthly = (l: { amount_cents: number; frequency: Frequency }) => (l.amount_cents * PER_YEAR[l.frequency]) / 12;
  /** Categories that come up once or twice a year: entered per year by default. */
  const YEARLY: ExpenseKind[] = ["impots", "vacances", "dons"];
  const ALL_EXPENSES = Object.keys(EXPENSE_LABELS) as ExpenseKind[];
  const ALL_INCOMES = Object.keys(INCOME_LABELS) as IncomeKind[];
  const FREQS = Object.keys(FREQUENCY_LABELS) as Frequency[];
  const round10 = (c: number) => Math.round(c / 1000) * 1000;

  let added = $state<ExpenseKind[]>([]);
  /** Categories shown: those with actual spending, a target, or just added. Largest first. */
  const kinds = $derived.by(() => {
    const set = new Set<ExpenseKind>([
      ...(Object.entries(real).filter(([, v]) => (v ?? 0) > 0).map(([k]) => k) as ExpenseKind[]),
      ...profile.expenses.map((l) => l.kind),
      ...added,
    ]);
    if (autoLoanCents > 0) set.add("credit_immo");
    const planned = (k: ExpenseKind) => profile.expenses.filter((l) => l.kind === k).reduce((a, l) => a + monthly(l), 0);
    return [...set].sort((a, b) => Math.max(real[b] ?? 0, planned(b)) - Math.max(real[a] ?? 0, planned(a)));
  });
  const missing = $derived(ALL_EXPENSES.filter((k) => !kinds.includes(k)));
  const linesOf = (k: ExpenseKind) => profile.expenses.filter((l) => l.kind === k);
  const totalExpense = $derived(profile.expenses.reduce((a, l) => a + monthly(l), 0) + (profile.expenses.some((l) => l.kind === "credit_immo") ? 0 : autoLoanCents));
  /** Bonus or 13th month of someone whose salary follows the payslips: already in it (same rule as the engine). */
  const inPayslips = (l: IncomeLine) =>
    (l.kind === "prime" || l.kind === "treizieme_mois") && l.person_id !== null && profile.incomes.some((s) => s.from_payslips && s.person_id === l.person_id);
  const totalIncome = $derived(profile.incomes.filter((l) => !inPayslips(l)).reduce((a, l) => a + monthly(l), 0));
  const totalReal = $derived(Object.values(real).reduce((a: number, v) => a + (v ?? 0), 0));

  let bad = $state<Record<string, boolean>>({});

  /** Entering a target on a category with no line: the line is created. Empty: the line disappears. */
  function setKindAmount(k: ExpenseKind, line: ExpenseLine | null, e: Event & { currentTarget: HTMLInputElement }) {
    const raw = e.currentTarget.value.trim();
    const key = line?.id ?? k;
    if (!raw) {
      bad[key] = false;
      if (line) profile.expenses = profile.expenses.filter((l) => l.id !== line.id);
      return;
    }
    const c = parseAmount(raw);
    bad[key] = c === null;
    if (c === null) return;
    if (line) line.amount_cents = c;
    // The unit or « indispensable » chosen before the amount apply to the created line.
    else profile.expenses.push({ id: newId(), person_id: null, label: "", kind: k, amount_cents: c, frequency: freqFor[k] ?? (YEARLY.includes(k) ? "annuel" : "mensuel"), essential: essentialFor[k] ?? null } as ExpenseLine);
    e.currentTarget.value = amountField(c);
  }
  function setFreq(k: ExpenseKind, line: ExpenseLine | null, f: Frequency) {
    if (line) line.frequency = f;
    else freqFor[k] = f;
  }
  /** Unit chosen before an amount was entered. */
  let freqFor = $state<Partial<Record<ExpenseKind, Frequency>>>({});
  function setEssential(k: ExpenseKind, value: boolean) {
    for (const l of linesOf(k)) l.essential = value;
    if (!linesOf(k).length) essentialFor[k] = value;
  }
  let essentialFor = $state<Partial<Record<ExpenseKind, boolean>>>({});
  const isEssential = (k: ExpenseKind) => linesOf(k)[0]?.essential ?? essentialFor[k] ?? ESSENTIAL.includes(k);

  /** Fills categories without a target with the average actual spending. */
  function fillFromReal() {
    for (const [k, v] of Object.entries(real) as [ExpenseKind, number][]) {
      if (v > 0 && !linesOf(k).length && !(k === "credit_immo" && autoLoanCents > 0)) {
        profile.expenses.push({ id: newId(), person_id: null, label: "", kind: k, amount_cents: round10(v), frequency: "mensuel", essential: null } as ExpenseLine);
      }
    }
  }
  const canFill = $derived(Object.entries(real).some(([k, v]) => (v ?? 0) > 0 && !linesOf(k as ExpenseKind).length && !(k === "credit_immo" && autoLoanCents > 0)));

  function addIncome() {
    profile.incomes.push({ id: newId(), person_id: persons[0]?.id ?? null, label: "", kind: "salaire", amount_cents: 0, frequency: "mensuel" } as IncomeLine);
  }
  function setIncome(l: IncomeLine, e: Event & { currentTarget: HTMLInputElement }) {
    const c = parseAmount(e.currentTarget.value);
    bad[l.id] = c === null;
    if (c === null) return;
    l.amount_cents = c;
    e.currentTarget.value = amountField(c);
  }
  const personName = (id: number | null) => (id === null ? "Foyer" : persons.find((p) => p.id === id)?.name ?? "");

  // ------------------------------------------------ income from the operations

  /** Incomes entered per year (once or twice a year): converted when filled from the operations. */
  const YEARLY_INCOME: IncomeKind[] = ["prime", "treizieme_mois", "interessement"];
  const kindOf = (key: string) => {
    const k = key.split(":")[1] as IncomeKind;
    return key.startsWith("revenu:") && k in INCOME_LABELS ? k : null;
  };
  /** Measured per month for a person and a kind (what the statements show). */
  const measuredOf = (person: number | null, kind: IncomeKind) =>
    measuredIncome.filter((m) => m.person_id === person && kindOf(m.key) === kind).reduce((a, m) => a + m.monthly_cents, 0);
  /** With a person filter, household lines are measured only in part: not filled. */
  const fillable = $derived(
    measuredIncome.filter((m) => m.monthly_cents >= 50_00 && kindOf(m.key) && (m.person_id !== null || !selected.length)),
  );
  const isLocked = (l: IncomeLine) => l.from_payslips || l.from_invoices;
  /** Fills the planned income with what the statements show, person by person; lines following payslips or invoices are left alone. */
  function fillIncomeFromOps() {
    for (const m of fillable) {
      const kind = kindOf(m.key)!;
      const same = profile.incomes.filter((l) => l.person_id === m.person_id && l.kind === kind);
      if (same.some(isLocked)) continue;
      // A bonus already counted by the payslips is not entered a second time.
      if ((kind === "prime" || kind === "treizieme_mois") && profile.incomes.some((l) => l.from_payslips && l.person_id === m.person_id)) continue;
      const yearly = YEARLY_INCOME.includes(kind);
      const amount = round10(yearly ? m.monthly_cents * 12 : m.monthly_cents);
      const frequency: Frequency = yearly ? "annuel" : "mensuel";
      if (same.length) {
        same[0].amount_cents = amount;
        same[0].frequency = frequency;
      } else {
        profile.incomes.push({ id: newId(), person_id: m.person_id, label: "", kind, amount_cents: amount, frequency, from_payslips: false, from_invoices: false } as IncomeLine);
      }
    }
  }
  /** Lines outside the person filter: shown, not counted in the figures of the selection. */
  const outOfScope = (l: IncomeLine) => selected.length > 0 && l.person_id !== null && !selected.includes(l.person_id);
  const scopedIncome = $derived(profile.incomes.filter((l) => !outOfScope(l) && !inPayslips(l)).reduce((a, l) => a + monthly(l), 0));
  const incomeWarn = (l: IncomeLine) =>
    l.from_payslips || l.from_invoices ? "" : l.frequency === "mensuel" && ["salaire", "pension", "independant"].includes(l.kind) && l.amount_cents > 15_000_00
      ? "Plus de 15 000 € par mois : n'est-ce pas un montant annuel ? Choisis « par an »."
      : ["prime", "treizieme_mois"].includes(l.kind) && l.frequency === "mensuel" && l.amount_cents > 0
        ? "Une prime se saisit en général « par an » : Thunes la lisse sur 12 mois."
        : "";
</script>

<div class="editor">
  <div class="head">
    <div>
      <h3>Mon budget prévu</h3>
      <p class="muted small">Fixe une cible par poste : Thunes la compare à ce que tu dépenses vraiment{periodLabel ? ` (moyenne ${periodLabel})` : ""}. Laisse vide pour ne pas suivre un poste.
        Chaque modification est enregistrée aussitôt.</p>
    </div>
    <div class="head-actions">
      {#if canFill}<button class="btn" onclick={fillFromReal} title={BUDGET_HELP.fill.text}>Prendre mes dépenses réelles</button>{/if}
      <button class="btn primary" onclick={onDone}>Terminé</button>
    </div>
  </div>

  <table class="lines" use:cardsPhone>
    <thead>
      <tr><th>Poste</th><th class="num">Réel par mois</th><th class="num">Prévu <Help entry={BUDGET_HELP.planned} /></th><th>Unité <Help entry={BUDGET_HELP.unit} /></th><th class="center">Indispensable <Help entry={BUDGET_HELP.essential} /></th></tr>
    </thead>
    <tbody>
      {#each kinds as k (k)}
        {@const lines = linesOf(k)}
        {#if lines.length <= 1}
          {@const line = lines[0] ?? null}
          <tr>
            <td><span class="kname">{EXPENSE_LABELS[k]}</span> {#if EXPENSE_HELP[k]}<Help entry={EXPENSE_HELP[k]} label={EXPENSE_LABELS[k]} />{/if}
              {#if k === "credit_immo" && autoLoanCents > 0 && !line}<div class="muted small">repris de tes crédits : {money0(autoLoanCents)} par mois</div>{/if}</td>
            <td class="num muted">{real[k] ? money0(real[k]!) : "—"}</td>
            <td class="num"><div class="amount"><input class="input num" inputmode="decimal" aria-label="Budget prévu : {EXPENSE_LABELS[k]}" aria-invalid={bad[line?.id ?? k] ? "true" : undefined}
              placeholder={k === "credit_immo" && autoLoanCents > 0 ? amountField(autoLoanCents) : ""}
              value={line?.amount_cents ? amountField(line.amount_cents) : ""} onchange={(e) => setKindAmount(k, line, e)} /><em>€</em></div>
              {#if bad[line?.id ?? k]}<small class="field-error">Montant non reconnu : écris par exemple 450 ou 1 100,50.</small>{/if}</td>
            <td><select class="input" aria-label="Unité : {EXPENSE_LABELS[k]}" value={line?.frequency ?? freqFor[k] ?? (YEARLY.includes(k) ? "annuel" : "mensuel")}
              onchange={(e) => setFreq(k, line, e.currentTarget.value as Frequency)}>
              {#each FREQS as f}<option value={f}>{FREQUENCY_LABELS[f]}</option>{/each}
            </select></td>
            <td class="center"><input type="checkbox" aria-label="Indispensable : {EXPENSE_LABELS[k]}" checked={isEssential(k)} onchange={(e) => setEssential(k, e.currentTarget.checked)} /></td>
          </tr>
        {:else}
          <!-- Several lines for the same category (one per person, for example): each keeps its own. -->
          {#each lines as line, i (line.id)}
            <tr class:sub={i > 0}>
              <td>{#if i === 0}<span class="kname">{EXPENSE_LABELS[k]}</span>{/if}<div class="muted small">{line.label || personName(line.person_id)}</div></td>
              <td class="num muted">{i === 0 && real[k] ? money0(real[k]!) : ""}</td>
              <td class="num"><div class="amount"><input class="input num" inputmode="decimal" aria-label="Budget prévu : {EXPENSE_LABELS[k]} ({line.label || personName(line.person_id)})"
                aria-invalid={bad[line.id] ? "true" : undefined} value={line.amount_cents ? amountField(line.amount_cents) : ""} onchange={(e) => setKindAmount(k, line, e)} /><em>€</em></div></td>
              <td><select class="input" bind:value={line.frequency}>{#each FREQS as f}<option value={f}>{FREQUENCY_LABELS[f]}</option>{/each}</select></td>
              <td class="center"><input type="checkbox" checked={line.essential ?? ESSENTIAL.includes(k)} onchange={(e) => (line.essential = e.currentTarget.checked)} /></td>
            </tr>
          {/each}
        {/if}
      {/each}
    </tbody>
    <tfoot>
      <tr><td><b>Total</b></td><td class="num muted">{money0(totalReal)}</td><td class="num"><b>{money0(totalExpense)}</b><span class="muted small"> par mois</span></td><td colspan="2"></td></tr>
    </tfoot>
  </table>
  {#if missing.length}
    <select class="input add" aria-label="Ajouter un poste" value="" onchange={(e) => { const v = e.currentTarget.value as ExpenseKind; if (v) added = [...added, v]; e.currentTarget.value = ""; }}>
      <option value="">+ Ajouter un poste…</option>
      {#each missing as k}<option value={k}>{EXPENSE_LABELS[k]}</option>{/each}
    </select>
  {/if}

  <div class="incomes">
    <div class="sub-head">
      <h4>Revenus prévus <Help entry={BUDGET_HELP.incomes} /></h4>
      <span class="muted small num">{money0(totalIncome)} par mois en moyenne pour le foyer{selected.length && scopedIncome !== totalIncome ? ` · dont ${money0(scopedIncome)} pour ${selected.map((id) => personName(id)).join(", ")}` : ""}</span>
      {#if fillable.length}<button class="btn" onclick={fillIncomeFromOps} title={BUDGET_HELP.fromOps.text}>Reprendre d'après mes opérations</button>{/if}
    </div>
    {#each profile.incomes as l, i (l.id)}
      {@const locked = l.from_payslips || l.from_invoices}
      <div class="inc">
        <span class="kind">
          <select class="input" bind:value={l.kind} aria-label="Type de revenu" disabled={locked}>
            {#each ALL_INCOMES as k}<option value={k}>{INCOME_LABELS[k]}</option>{/each}
          </select>
          <Help entry={INCOME_HELP[l.kind] ?? null} label={INCOME_LABELS[l.kind]} />
        </span>
        {#if persons.length > 1}
          <select class="input who" aria-label="Personne" value={l.person_id === null ? "" : String(l.person_id)} disabled={locked}
            onchange={(e) => (l.person_id = e.currentTarget.value === "" ? null : Number(e.currentTarget.value))}>
            <option value="">Foyer</option>
            {#each persons as p}<option value={String(p.id)}>{p.name}</option>{/each}
          </select>
        {/if}
        <div class="amount"><input class="input num" inputmode="decimal" aria-label="Montant : {INCOME_LABELS[l.kind]}" placeholder="0" readonly={locked}
          aria-invalid={bad[l.id] ? "true" : undefined} value={l.amount_cents ? amountField(l.amount_cents) : ""} onchange={(e) => setIncome(l, e)} /><em>€</em></div>
        <select class="input freq" bind:value={l.frequency} disabled={locked}>
          {#each FREQS as f}<option value={f}>{FREQUENCY_LABELS[f]}</option>{/each}
        </select>
        {#if !locked}<button class="btn ghost tiny" title="Supprimer ce revenu" aria-label="Supprimer ce revenu" onclick={() => profile.incomes.splice(i, 1)}>✕</button>{/if}
        {#if l.from_payslips}<small class="muted full">Suivi par tes bulletins de paie (moyenne des 12 derniers mois, primes lissées) : ne saisis pas tes primes à part.
          <button class="bridge" onclick={() => go("revenus", "salaire")}>Voir mon salaire</button></small>{/if}
        {#if l.from_invoices}<small class="muted full">Suivi par tes factures encaissées (net après URSSAF, moyenne des 12 derniers mois).
          <button class="bridge" onclick={() => openFreelance()}>Voir mes factures</button></small>{/if}
        {#if inPayslips(l)}<small class="field-warn full">Déjà comprise dans le salaire suivi par les bulletins de {personName(l.person_id)} (primes lissées) : cette ligne n'est pas comptée.
          <button class="bridge" onclick={() => profile.incomes.splice(i, 1)}>La retirer</button></small>{/if}
        {#if bad[l.id]}<small class="field-error full">Montant non reconnu : écris par exemple 3 300 ou 3 300,50.</small>{/if}
        {#if incomeWarn(l)}<small class="field-warn full">{incomeWarn(l)}</small>{/if}
        {#if !locked && measuredOf(l.person_id, l.kind) > 0 && !(l.person_id === null && selected.length)}
          {@const seen = measuredOf(l.person_id, l.kind)}
          {@const planned = monthly(l)}
          {#if Math.abs(seen - planned) > Math.max(50_00, planned * 0.1)}
            <small class="muted full">Tes relevés montrent {money0(seen)} par mois{periodLabel ? ` (${periodLabel})` : ""}.
              <button class="bridge" onclick={() => { const y = YEARLY_INCOME.includes(l.kind); l.amount_cents = round10(y ? seen * 12 : seen); l.frequency = y ? "annuel" : "mensuel"; }}>Prendre ce montant</button></small>
          {/if}
        {/if}
        {#if outOfScope(l)}<small class="muted full">Revenu de {personName(l.person_id)} : il ne compte pas dans les chiffres de ton filtre.</small>{/if}
      </div>
    {/each}
    <div><button class="btn ghost" onclick={addIncome}>+ Ajouter un revenu</button></div>
  </div>
</div>

<style>
  .editor { display: flex; flex-direction: column; gap: 14px; }
  .head { display: flex; justify-content: space-between; gap: 16px; align-items: flex-start; flex-wrap: wrap; }
  .head h3 { margin: 0 0 4px; font-size: 15px; }
  .head p { margin: 0; max-width: 640px; line-height: 1.5; }
  .head-actions { display: flex; gap: 8px; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { text-align: left; font-weight: 500; color: var(--text-secondary); font-size: 12px; padding: 4px 8px; white-space: nowrap; }
  td { padding: 5px 8px; border-bottom: 1px solid var(--border); vertical-align: middle; }
  tr.sub td { border-top: none; }
  tfoot td { border-bottom: none; padding-top: 10px; }
  .num { text-align: right; font-variant-numeric: tabular-nums; white-space: nowrap; }
  .center { text-align: center; }
  .kname { font-weight: 500; }
  .amount { position: relative; width: 130px; margin-left: auto; }
  .amount .input { width: 100%; padding-right: 30px; text-align: right; }
  .amount em { position: absolute; right: 12px; top: 50%; transform: translateY(-50%); font-style: normal; color: var(--text-muted); pointer-events: none; font-size: 12px; }
  td select.input { min-width: 130px; }
  .add { max-width: 260px; }
  .incomes { display: flex; flex-direction: column; gap: 8px; border-top: 1px solid var(--border); padding-top: 12px; }
  .sub-head { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; flex-wrap: wrap; }
  h4 { margin: 0; font-size: 14px; }
  .inc { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .inc .kind { display: flex; align-items: center; flex: 0 1 260px; }
  .inc .kind select { flex: 1; min-width: 0; }
  .inc .who, .inc .freq { flex: 0 1 150px; }
  .inc .amount { margin-left: 0; }
  .inc .full { flex-basis: 100%; }
  .tiny { padding: 2px 8px; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
</style>
