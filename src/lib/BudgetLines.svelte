<script lang="ts">
  // Budget › Vue d'ensemble, carte « Dépenses par poste » en modification : la cible
  // de chaque poste se saisit à côté de ce qu'on dépense vraiment (comme YNAB ou
  // Monarch), puis les revenus prévus. Remplace le panneau « Mon budget » (v0.56).
  // Chaque frappe modifie `profile` ; CashFlow l'enregistre (différé) et recalcule.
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
    onDone,
  }: {
    profile: FinanceProfile;
    persons?: { id: number; name: string }[];
    /** Dépense réelle moyenne par mois et par poste, sur la période affichée. */
    real?: Partial<Record<ExpenseKind, number>>;
    /** Échéances des crédits saisis avec les biens (reprises si aucun poste « Crédit immobilier »). */
    autoLoanCents?: number;
    periodLabel?: string;
    onDone: () => void;
  } = $props();

  const PER_YEAR: Record<Frequency, number> = { mensuel: 12, trimestriel: 4, annuel: 1 };
  const monthly = (l: { amount_cents: number; frequency: Frequency }) => (l.amount_cents * PER_YEAR[l.frequency]) / 12;
  /** Postes qui tombent une ou deux fois par an : saisis par an par défaut. */
  const YEARLY: ExpenseKind[] = ["impots", "vacances", "dons"];
  const ALL_EXPENSES = Object.keys(EXPENSE_LABELS) as ExpenseKind[];
  const ALL_INCOMES = Object.keys(INCOME_LABELS) as IncomeKind[];
  const FREQS = Object.keys(FREQUENCY_LABELS) as Frequency[];
  const round10 = (c: number) => Math.round(c / 1000) * 1000;

  let added = $state<ExpenseKind[]>([]);
  /** Postes affichés : ceux qui ont du réel, une cible, ou qu'on vient d'ajouter. Les plus gros d'abord. */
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
  const totalIncome = $derived(profile.incomes.reduce((a, l) => a + monthly(l), 0));
  const totalReal = $derived(Object.values(real).reduce((a: number, v) => a + (v ?? 0), 0));

  let bad = $state<Record<string, boolean>>({});

  /** Saisie d'une cible sur un poste sans ligne : la ligne est créée. Vide : la ligne disparaît. */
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
    // L'unité ou « indispensable » choisis avant le montant s'appliquent à la ligne créée.
    else profile.expenses.push({ id: newId(), person_id: null, label: "", kind: k, amount_cents: c, frequency: freqFor[k] ?? (YEARLY.includes(k) ? "annuel" : "mensuel"), essential: essentialFor[k] ?? null } as ExpenseLine);
    e.currentTarget.value = amountField(c);
  }
  function setFreq(k: ExpenseKind, line: ExpenseLine | null, f: Frequency) {
    if (line) line.frequency = f;
    else freqFor[k] = f;
  }
  /** Unité choisie avant d'avoir saisi un montant. */
  let freqFor = $state<Partial<Record<ExpenseKind, Frequency>>>({});
  function setEssential(k: ExpenseKind, value: boolean) {
    for (const l of linesOf(k)) l.essential = value;
    if (!linesOf(k).length) essentialFor[k] = value;
  }
  let essentialFor = $state<Partial<Record<ExpenseKind, boolean>>>({});
  const isEssential = (k: ExpenseKind) => linesOf(k)[0]?.essential ?? essentialFor[k] ?? ESSENTIAL.includes(k);

  /** Remplit les postes sans cible avec la dépense réelle moyenne. */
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

  <table class="lines">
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
          <!-- Plusieurs lignes pour un même poste (une par personne, par exemple) : chacune garde la sienne. -->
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
      <span class="muted small num">{money0(totalIncome)} par mois en moyenne</span>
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
        {#if bad[l.id]}<small class="field-error full">Montant non reconnu : écris par exemple 3 300 ou 3 300,50.</small>{/if}
        {#if incomeWarn(l)}<small class="field-warn full">{incomeWarn(l)}</small>{/if}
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
  .sub-head { display: flex; justify-content: space-between; align-items: baseline; }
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
