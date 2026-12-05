<script lang="ts">
  // Budget : vue d'ensemble (flux et budget prévu), salaire, liste des opérations, compte commun.
  // La sous-page se choisit dans le menu de gauche.
  import type { Account, Person, Scope } from "./api";
  import CashFlow from "./CashFlow.svelte";
  import JointAccount from "./JointAccount.svelte";
  import Operations from "./Operations.svelte";
  import Freelance from "./Freelance.svelte";
  import PassiveIncome from "./PassiveIncome.svelte";
  import Salary from "./Salary.svelte";
  import { api } from "./api";
  import { nav, openImport } from "./nav.svelte";

  let {
    scope,
    accounts,
    persons = [],
    version = 0,
    onChanged,
  }: { scope: Scope; accounts: Account[]; persons?: Person[]; version?: number; onChanged: () => void } = $props();

  // Revenus : salaire (bulletins) ou indépendant (factures). Sans choix, la page
  // s'ouvre sur l'indépendant pour qui n'a qu'un revenu d'indépendant.
  $effect(() => {
    if (nav.budgetTab !== "salaire" || nav.incomeTab !== null) return;
    Promise.all([api.financeProfile(), api.freelanceOverview(scope)])
      .then(([p, f]) => {
        if (nav.incomeTab !== null) return;
        const salaried = p.incomes.some((l) => ["salaire", "prime", "treizieme_mois", "interessement"].includes(l.kind));
        const freelance = f.activities.length > 0 || p.incomes.some((l) => l.kind === "independant");
        nav.incomeTab = freelance && !salaried ? "independant" : "salaire";
      })
      .catch(() => (nav.incomeTab = "salaire"));
  });

</script>

<div class="wrap">
  {#if nav.budgetTab === "flux"}
    <CashFlow {scope} {persons} {version} {onChanged} />
  {:else if nav.budgetTab === "salaire"}
    <div class="tabs" role="tablist" aria-label="Revenus">
      <button class="tab" role="tab" class:active={nav.incomeTab !== "independant"} aria-selected={nav.incomeTab !== "independant"} onclick={() => (nav.incomeTab = "salaire")}>Salaire et impôt</button>
      <button class="tab" role="tab" class:active={nav.incomeTab === "independant"} aria-selected={nav.incomeTab === "independant"} onclick={() => (nav.incomeTab = "independant")}>Indépendant (factures)</button>
    </div>
    {#if nav.incomeTab === "independant"}
      <Freelance {scope} {persons} {version} {onChanged} />
    {:else if nav.incomeTab === "salaire"}
      <Salary {scope} {persons} {version} {onChanged} />
    {/if}
  {:else if nav.budgetTab === "passifs"}
    <PassiveIncome {scope} {version} />
  {:else if nav.budgetTab === "operations"}
    <Operations {scope} {accounts} {version} {onChanged} />
  {:else}
    <p class="muted small">Le compte commun ne dépend pas du filtre de personnes : il concerne tout le foyer.</p>
    <JointAccount {accounts} {persons} {version} onImport={openImport} />
  {/if}
</div>

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; margin: 0; }
</style>
