<script lang="ts">
  import type { ExpenseKind, ExpenseLine, FinanceProfile, Frequency, IncomeKind, IncomeLine } from "./api";
  import { ESSENTIAL, EXPENSE_LABELS, FREQUENCY_LABELS, INCOME_LABELS, newId } from "./financeLabels";
  import { money0 } from "./format";

  let {
    profile = $bindable(),
    persons = [],
  }: { profile: FinanceProfile; persons?: { id: number; name: string }[] } = $props();

  const INCOME_KINDS = Object.keys(INCOME_LABELS) as IncomeKind[];
  const EXPENSE_KINDS = Object.keys(EXPENSE_LABELS) as ExpenseKind[];
  const FREQS = Object.keys(FREQUENCY_LABELS) as Frequency[];
  const PER_YEAR: Record<Frequency, number> = { mensuel: 12, trimestriel: 4, annuel: 1 };

  const monthly = (l: { amount_cents: number; frequency: Frequency }) => (l.amount_cents * PER_YEAR[l.frequency]) / 12;
  const totalIncome = $derived(profile.incomes.reduce((a, l) => a + monthly(l), 0));
  const totalExpense = $derived(profile.expenses.reduce((a, l) => a + monthly(l), 0));

  const euros = (cents: number) => Math.round(cents) / 100;
  const toCents = (v: string) => Math.max(0, Math.round((parseFloat(v.replace(",", ".")) || 0) * 100));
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
  <p class="muted intro">
    Tout est chiffré dans ton coffre, rien ne sort de l'ordinateur. Saisis des montants <b>nets</b> (après prélèvements sociaux,
    avant impôt sur le revenu, qui se saisit comme une dépense). Les primes se saisissent par an : elles sont lissées sur 12 mois.
    Les mensualités des crédits immobiliers déjà saisis avec tes biens sont reprises automatiquement.
  </p>
  {#if profile.incomes.length === 0 && profile.expenses.length === 0}
    <button class="btn primary" onclick={starter}>Partir d'un modèle de budget</button>
  {/if}

  <section class="card">
    <div class="head">
      <h3>Revenus</h3>
      <span class="muted num">{money0(totalIncome)} / mois en moyenne</span>
    </div>
    <div class="rows">
      {#each profile.incomes as l, i (l.id)}
        <div class="row">
          <select class="input" bind:value={l.kind}>
            {#each INCOME_KINDS as k}<option value={k}>{INCOME_LABELS[k]}</option>{/each}
          </select>
          <input class="input" placeholder="Libellé (facultatif)" bind:value={l.label} />
          {#if persons.length > 1}
            <select class="input" value={personValue(l.person_id)} onchange={(e) => (l.person_id = toPerson(e.currentTarget.value))}>
              <option value="">Foyer</option>
              {#each persons as p}<option value={String(p.id)}>{p.name}</option>{/each}
            </select>
          {/if}
          <div class="amount"><input class="input num" inputmode="decimal" value={euros(l.amount_cents)} onchange={(e) => (l.amount_cents = toCents(e.currentTarget.value))} /><em>€</em></div>
          <select class="input" bind:value={l.frequency}>
            {#each FREQS as f}<option value={f}>{FREQUENCY_LABELS[f]}</option>{/each}
          </select>
          <button class="btn ghost tiny" title="Supprimer" onclick={() => profile.incomes.splice(i, 1)}>✕</button>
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
          <select class="input" bind:value={l.kind}>
            {#each EXPENSE_KINDS as k}<option value={k}>{EXPENSE_LABELS[k]}</option>{/each}
          </select>
          <input class="input" placeholder="Libellé (facultatif)" bind:value={l.label} />
          {#if persons.length > 1}
            <select class="input" value={personValue(l.person_id)} onchange={(e) => (l.person_id = toPerson(e.currentTarget.value))}>
              <option value="">Foyer</option>
              {#each persons as p}<option value={String(p.id)}>{p.name}</option>{/each}
            </select>
          {/if}
          <div class="amount"><input class="input num" inputmode="decimal" value={euros(l.amount_cents)} onchange={(e) => (l.amount_cents = toCents(e.currentTarget.value))} /><em>€</em></div>
          <select class="input" bind:value={l.frequency}>
            {#each FREQS as f}<option value={f}>{FREQUENCY_LABELS[f]}</option>{/each}
          </select>
          <label class="check" title="Dépense contrainte : difficile à réduire (sert au taux d'épargne maximal)">
            <input type="checkbox" checked={l.essential ?? ESSENTIAL.includes(l.kind)} onchange={(e) => (l.essential = e.currentTarget.checked)} />
            contrainte
          </label>
          <button class="btn ghost tiny" title="Supprimer" onclick={() => profile.expenses.splice(i, 1)}>✕</button>
        </div>
      {/each}
    </div>
    <button class="btn ghost" onclick={() => addExpense()}>+ Ajouter une dépense</button>
  </section>

  <section class="card settings">
    <h3>Réglages des indicateurs</h3>
    <div class="grid">
      <label class="field">
        <span>Taux de retrait « sûr » (règle des 4 %)</span>
        <div class="amount"><input class="input num" type="number" step="0.25" min="1" max="10" value={+(profile.withdrawal_rate * 100).toFixed(2)}
          onchange={(e) => (profile.withdrawal_rate = (parseFloat(e.currentTarget.value) || 4) / 100)} /><em>%</em></div>
      </label>
      <label class="field">
        <span>Dépenses annuelles visées à l'indépendance</span>
        <div class="amount"><input class="input num" type="number" step="1000" min="0" placeholder="= dépenses actuelles"
          value={profile.fire_annual_spending_cents ? profile.fire_annual_spending_cents / 100 : ""}
          onchange={(e) => (profile.fire_annual_spending_cents = e.currentTarget.value ? toCents(e.currentTarget.value) : null)} /><em>€</em></div>
      </label>
      <label class="field">
        <span>Épargne de précaution visée</span>
        <div class="amount"><input class="input num" type="number" step="1" min="0" max="60" bind:value={profile.emergency_target_months} /><em>mois</em></div>
      </label>
      <label class="field">
        <span>Inflation supposée</span>
        <div class="amount"><input class="input num" type="number" step="0.1" value={+(profile.inflation * 100).toFixed(2)}
          onchange={(e) => (profile.inflation = (parseFloat(e.currentTarget.value) || 0) / 100)} /><em>%</em></div>
      </label>
      <label class="field">
        <span>Épargne mensuelle utilisée pour la date d'indépendance</span>
        <select class="input" bind:value={profile.savings_source}>
          <option value="auto">Automatique (mesurée si possible)</option>
          <option value="declared">Celle de mon budget</option>
          <option value="measured">Celle mesurée sur mon patrimoine</option>
        </select>
      </label>
      <label class="check big">
        <input type="checkbox" bind:checked={profile.fire_include_main_residence} />
        Compter la résidence principale dans le patrimoine « indépendance »
      </label>
    </div>
  </section>
</div>

<style>
  .editor { display: flex; flex-direction: column; gap: 16px; }
  .intro { margin: 0; line-height: 1.5; font-size: 13px; }
  .head { display: flex; justify-content: space-between; align-items: baseline; margin-bottom: 10px; }
  h3 { margin: 0; font-size: 15px; }
  .rows { display: flex; flex-direction: column; gap: 8px; margin-bottom: 8px; }
  .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .row > select { flex: 0 1 190px; }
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
