<script lang="ts">
  import type { ExpenseKind, ExpenseLine, FinanceProfile, Frequency, IncomeKind, IncomeLine } from "./api";
  import { ESSENTIAL, EXPENSE_LABELS, FREQUENCY_LABELS, INCOME_LABELS, newId } from "./financeLabels";
  import { amountField, decimalField, money0, parseAmount, parseDecimal } from "./format";
  import Help from "./Help.svelte";
  import { EXPENSE_HELP, HYPOTHESIS_HELP, INCOME_HELP } from "./help";
  import { checkRate } from "./checks";
  import { go, openFreelance } from "./nav.svelte";

  const monthlyIncomeWarn = (l: IncomeLine) =>
    l.from_payslips || l.from_invoices ? "" : l.frequency === "mensuel" && ["salaire", "pension", "independant"].includes(l.kind) && l.amount_cents > 15_000_00
      ? "Plus de 15 000 € par mois : n'as-tu pas saisi un montant annuel ? Change la fréquence en « par an »."
      : ["prime", "treizieme_mois"].includes(l.kind) && l.frequency === "mensuel" && l.amount_cents > 0
        ? "Une prime se saisit en général « par an » : Thunes la lisse sur 12 mois."
        : "";

  /** `budget` : revenus et dépenses prévues ; `hypotheses` : réglages des calculs. */
  let {
    profile = $bindable(),
    persons = [],
    section = "budget",
    suggestion = null,
  }: {
    profile: FinanceProfile;
    persons?: { id: number; name: string }[];
    section?: "budget" | "hypotheses";
    /** Moyennes réelles par poste, pour préremplir le budget. */
    suggestion?: { incomes: Partial<Record<IncomeKind, number>>; expenses: Partial<Record<ExpenseKind, number>> } | null;
  } = $props();

  const INCOME_KINDS = Object.keys(INCOME_LABELS) as IncomeKind[];
  const EXPENSE_KINDS = Object.keys(EXPENSE_LABELS) as ExpenseKind[];
  const FREQS = Object.keys(FREQUENCY_LABELS) as Frequency[];
  const PER_YEAR: Record<Frequency, number> = { mensuel: 12, trimestriel: 4, annuel: 1 };

  const monthly = (l: { amount_cents: number; frequency: Frequency }) => (l.amount_cents * PER_YEAR[l.frequency]) / 12;
  const totalIncome = $derived(profile.incomes.reduce((a, l) => a + monthly(l), 0));
  const totalExpense = $derived(profile.expenses.reduce((a, l) => a + monthly(l), 0));

  const toCents = (v: string) => parseAmount(v) ?? 0;
  /** Lignes dont le montant saisi est illisible : on garde l'ancien montant et on le signale. */
  let badAmount = $state<Record<string, boolean>>({});
  function setAmount(l: { id: string; amount_cents: number }, e: Event & { currentTarget: HTMLInputElement }) {
    const c = parseAmount(e.currentTarget.value);
    badAmount[l.id] = c === null;
    if (c !== null) {
      l.amount_cents = c;
      e.currentTarget.value = amountField(c);
    }
  }
  const personValue = (id: number | null) => (id === null ? "" : String(id));
  const toPerson = (v: string) => (v === "" ? null : Number(v));

  function addIncome(kind: IncomeKind = "salaire") {
    const freq: Frequency = ["prime", "treizieme_mois", "interessement"].includes(kind) ? "annuel" : "mensuel";
    const me = persons[0]?.id ?? null;
    profile.incomes.push({ id: newId(), person_id: me, label: "", kind, amount_cents: 0, frequency: freq } as IncomeLine);
  }
  function addExpense(kind: ExpenseKind = "logement") {
    profile.expenses.push({
      id: newId(), person_id: null, label: "", kind, amount_cents: 0,
      frequency: kind === "impots" ? "annuel" : "mensuel", essential: null,
    } as ExpenseLine);
  }

  const round10 = (c: number) => Math.round(c / 1000) * 1000;
  /** Ajoute un poste pour chaque catégorie réelle encore absente du budget. */
  function fromOperations() {
    if (!suggestion) return;
    for (const [k, v] of Object.entries(suggestion.incomes) as [IncomeKind, number][]) {
      if (v > 0 && !profile.incomes.some((l) => l.kind === k)) {
        profile.incomes.push({ id: newId(), person_id: persons.length === 1 ? persons[0].id : null, label: "", kind: k, amount_cents: round10(v), frequency: "mensuel" } as IncomeLine);
      }
    }
    for (const [k, v] of Object.entries(suggestion.expenses) as [ExpenseKind, number][]) {
      if (v > 0 && !profile.expenses.some((l) => l.kind === k)) {
        profile.expenses.push({ id: newId(), person_id: null, label: "", kind: k, amount_cents: round10(v), frequency: "mensuel", essential: null } as ExpenseLine);
      }
    }
  }

  // Modèle de départ : les lignes que presque tout le monde a.
  function starter() {
    if (profile.incomes.length === 0) {
      addIncome("salaire");
      addIncome("prime");
    }
    if (profile.expenses.length === 0) {
      for (const k of ["logement", "impots", "assurances", "energie", "telecom", "transport", "alimentation", "abonnements", "loisirs", "vacances"] as ExpenseKind[]) addExpense(k);
    }
  }
</script>

<div class="editor">
  {#if section === "budget"}
  <p class="muted intro">
    Ton budget prévu, poste par poste : il sert de cible face aux dépenses réelles de tes comptes. Les revenus réguliers de chaque
    personne servent aussi au calcul des virements du compte commun. Saisis les salaires <b>nets versés</b>, après l'impôt prélevé à la source (ligne « Net à payer » de
    la fiche de paie) : c'est ce qui arrive sur ton compte. Les primes se saisissent par an : elles
    sont lissées sur 12 mois. Les mensualités des crédits immobiliers déjà saisis avec tes biens sont reprises automatiquement.
    Le « ? » à côté de chaque poste donne un exemple.
  </p>
  <div class="starters">
    {#if suggestion && (Object.keys(suggestion.expenses).length || Object.keys(suggestion.incomes).length)}
      <button class="btn" onclick={fromOperations} title="Ajoute un poste pour chaque catégorie de tes opérations, au montant moyen constaté">Proposer d'après mes opérations</button>
    {/if}
    {#if profile.incomes.length === 0 && profile.expenses.length === 0}
      <button class="btn ghost" onclick={starter}>Partir d'un modèle</button>
    {/if}
  </div>

  <section class="card">
    <div class="head">
      <h3>Revenus</h3>
      <span class="muted num">{money0(totalIncome)} / mois en moyenne</span>
    </div>
    <div class="rows">
      {#each profile.incomes as l, i (l.id)}
        <div class="row">
          <span class="kind">
            <select class="input" bind:value={l.kind} aria-label="Type de revenu">
              {#each INCOME_KINDS as k}<option value={k}>{INCOME_LABELS[k]}</option>{/each}
            </select>
            <Help entry={INCOME_HELP[l.kind] ?? null} label={INCOME_LABELS[l.kind]} />
          </span>
          <input class="input" placeholder="Libellé (facultatif)" bind:value={l.label} />
          {#if persons.length > 1}
            <select class="input" value={personValue(l.person_id)} onchange={(e) => (l.person_id = toPerson(e.currentTarget.value))}>
              <option value="">Foyer</option>
              {#each persons as p}<option value={String(p.id)}>{p.name}</option>{/each}
            </select>
          {/if}
          <div class="amount"><input class="input num" inputmode="decimal" aria-label="Montant" placeholder="0" aria-invalid={badAmount[l.id] ? "true" : undefined}
            readonly={l.from_payslips || l.from_invoices} title={l.from_payslips ? "Suivi par tes bulletins de paie : moyenne des 12 derniers mois, primes lissées" : l.from_invoices ? "Suivi par tes factures encaissées : net après URSSAF, moyenne des 12 derniers mois" : undefined}
            value={l.amount_cents ? amountField(l.amount_cents) : ""} onchange={(e) => setAmount(l, e)} /><em>€</em></div>
          <select class="input" bind:value={l.frequency} disabled={l.from_payslips || l.from_invoices}>
            {#each FREQS as f}<option value={f}>{FREQUENCY_LABELS[f]}</option>{/each}
          </select>
          <button class="btn ghost tiny" title="Supprimer" onclick={() => profile.incomes.splice(i, 1)}>✕</button>
          {#if l.from_payslips}<small class="muted full">Suivi par tes bulletins de paie (moyenne des 12 derniers mois, primes lissées) : ne saisis pas tes primes à part.
            <button class="bridge" onclick={() => go("revenus", "salaire")}>Voir mon salaire</button></small>{/if}
          {#if l.from_invoices}<small class="muted full">Suivi par tes factures encaissées (net après URSSAF et impôt libératoire, moyenne des 12 derniers mois).
            <button class="bridge" onclick={() => openFreelance()}>Voir mes factures</button></small>{/if}
          {#if badAmount[l.id]}<small class="field-error full">Montant non reconnu : écris par exemple 3 300 ou 3 300,50.</small>{/if}
          {#if monthlyIncomeWarn(l)}<small class="field-warn full">{monthlyIncomeWarn(l)}</small>{/if}
        </div>
      {/each}
    </div>
    <button class="btn ghost" onclick={() => addIncome()}>+ Ajouter un revenu</button>
  </section>

  <section class="card">
    <div class="head">
      <h3>Dépenses</h3>
      <span class="muted num">{money0(totalExpense)} / mois en moyenne</span>
    </div>
    <div class="rows">
      {#each profile.expenses as l, i (l.id)}
        <div class="row">
          <span class="kind">
            <select class="input" bind:value={l.kind} aria-label="Type de dépense">
              {#each EXPENSE_KINDS as k}<option value={k}>{EXPENSE_LABELS[k]}</option>{/each}
            </select>
            <Help entry={EXPENSE_HELP[l.kind] ?? null} label={EXPENSE_LABELS[l.kind]} />
          </span>
          <input class="input" placeholder="Libellé (facultatif)" bind:value={l.label} />
          {#if persons.length > 1}
            <select class="input" value={personValue(l.person_id)} onchange={(e) => (l.person_id = toPerson(e.currentTarget.value))}>
              <option value="">Foyer</option>
              {#each persons as p}<option value={String(p.id)}>{p.name}</option>{/each}
            </select>
          {/if}
          <div class="amount"><input class="input num" inputmode="decimal" aria-label="Montant" placeholder="0" aria-invalid={badAmount[l.id] ? "true" : undefined}
            value={l.amount_cents ? amountField(l.amount_cents) : ""} onchange={(e) => setAmount(l, e)} /><em>€</em></div>
          <select class="input" bind:value={l.frequency}>
            {#each FREQS as f}<option value={f}>{FREQUENCY_LABELS[f]}</option>{/each}
          </select>
          <label class="check" title="Dépense contrainte : difficile à réduire (sert au taux d'épargne maximal)">
            <input type="checkbox" checked={l.essential ?? ESSENTIAL.includes(l.kind)} onchange={(e) => (l.essential = e.currentTarget.checked)} />
            contrainte
          </label>
          <button class="btn ghost tiny" title="Supprimer" onclick={() => profile.expenses.splice(i, 1)}>✕</button>
          {#if badAmount[l.id]}<small class="field-error full">Montant non reconnu : écris par exemple 850 ou 1 100,50.</small>{/if}
        </div>
      {/each}
    </div>
    <button class="btn ghost" onclick={() => addExpense()}>+ Ajouter une dépense</button>
  </section>

  {:else}
  <section class="card settings">
    <h3>Hypothèses de calcul</h3>
    <p class="muted intro">Elles valent pour tous les écrans : indicateurs, indépendance financière et projections (un scénario peut garder sa propre inflation).</p>
    <div class="grid">
      <label class="field">
        <span>Taux de retrait « sûr » (règle des 4 %) <Help entry={HYPOTHESIS_HELP.withdrawal_rate} /></span>
        <div class="amount"><input class="input num" inputmode="decimal" value={decimalField(profile.withdrawal_rate * 100)}
          onchange={(e) => { const v = parseDecimal(e.currentTarget.value); if (v !== null && v > 0 && v <= 10) profile.withdrawal_rate = v / 100; else e.currentTarget.value = decimalField(profile.withdrawal_rate * 100); }} /><em>%</em></div>
      </label>
      <label class="field">
        <span>Dépenses annuelles visées à l'indépendance <Help entry={HYPOTHESIS_HELP.fire_spending} /></span>
        <div class="amount"><input class="input num" inputmode="decimal" placeholder="= dépenses actuelles"
          value={profile.fire_annual_spending_cents ? amountField(profile.fire_annual_spending_cents) : ""}
          onchange={(e) => (profile.fire_annual_spending_cents = e.currentTarget.value ? toCents(e.currentTarget.value) : null)} /><em>€</em></div>
      </label>
      <label class="field">
        <span>Épargne de précaution visée <Help entry={HYPOTHESIS_HELP.emergency} /></span>
        <div class="amount"><input class="input num" inputmode="numeric" value={decimalField(profile.emergency_target_months, 0)}
          onchange={(e) => { const v = parseDecimal(e.currentTarget.value); if (v !== null && v >= 0 && v <= 60) profile.emergency_target_months = Math.round(v); else e.currentTarget.value = decimalField(profile.emergency_target_months, 0); }} /><em>mois</em></div>
      </label>
      <label class="field">
        <span>Inflation supposée <Help entry={HYPOTHESIS_HELP.inflation} /></span>
        <div class="amount"><input class="input num" inputmode="decimal" value={decimalField(profile.inflation * 100)}
          onchange={(e) => { const v = parseDecimal(e.currentTarget.value); if (v !== null) profile.inflation = v / 100; else e.currentTarget.value = decimalField(profile.inflation * 100); }} /><em>%</em></div>
        {#each checkRate(profile.inflation * 100, "inflation") as c}<small class="field-warn">{c.message}</small>{/each}
      </label>
      <label class="field">
        <span>Épargne mensuelle utilisée pour la date d'indépendance <Help entry={HYPOTHESIS_HELP.savings_source} /></span>
        <select class="input" bind:value={profile.savings_source}>
          <option value="auto">Automatique (opérations, sinon patrimoine, sinon budget)</option>
          <option value="declared">Celle de mon budget prévu</option>
          <option value="measured">Celle mesurée sur mon patrimoine</option>
        </select>
      </label>
      <label class="check big">
        <input type="checkbox" bind:checked={profile.fire_include_main_residence} />
        Compter la résidence principale dans le patrimoine « indépendance » <Help entry={HYPOTHESIS_HELP.main_residence} />
      </label>
    </div>
  </section>
  {/if}
</div>

<style>
  .editor { display: flex; flex-direction: column; gap: 16px; }
  .starters { display: flex; gap: 8px; flex-wrap: wrap; }
  .intro { margin: 0; line-height: 1.5; font-size: 13px; }
  .head { display: flex; justify-content: space-between; align-items: baseline; margin-bottom: 10px; }
  h3 { margin: 0; font-size: 15px; }
  .rows { display: flex; flex-direction: column; gap: 8px; margin-bottom: 8px; }
  .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .row > select { flex: 0 1 190px; }
  .row > .kind { flex: 0 1 214px; display: flex; align-items: center; }
  .row > .kind select { flex: 1; min-width: 0; }
  .row > .full { flex-basis: 100%; }
  .row > input { flex: 1 1 140px; min-width: 120px; }
  .amount { position: relative; flex: 0 0 130px; }
  .amount .input { width: 100%; padding-right: 40px; text-align: right; }
  .amount em { position: absolute; right: 12px; top: 50%; transform: translateY(-50%); font-style: normal; color: var(--text-muted); pointer-events: none; font-size: 12px; }
  .check { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; color: var(--text-secondary); }
  .check.big { font-size: 13px; grid-column: 1 / -1; }
  .tiny { padding: 2px 8px; }
  .settings .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); gap: 14px; margin-top: 10px; }
  .settings .amount { flex: none; }
</style>
