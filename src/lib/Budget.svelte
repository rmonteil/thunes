<script lang="ts">
  // Budget : vue d'ensemble (flux et budget prévu), salaire, liste des opérations, compte commun.
  // La sous-page se choisit dans le menu de gauche.
  import type { Account, Person, Scope } from "./api";
  import CashFlow from "./CashFlow.svelte";
  import JointAccount from "./JointAccount.svelte";
  import Operations from "./Operations.svelte";
  import PassiveIncome from "./PassiveIncome.svelte";
  import Salary from "./Salary.svelte";
  import { nav, openImport } from "./nav.svelte";

  let {
    scope,
    accounts,
    persons = [],
    version = 0,
    onChanged,
  }: { scope: Scope; accounts: Account[]; persons?: Person[]; version?: number; onChanged: () => void } = $props();

</script>

<div class="wrap">
  {#if nav.budgetTab === "flux"}
    <CashFlow {scope} {persons} {version} {onChanged} />
  {:else if nav.budgetTab === "salaire"}
    <Salary {scope} {persons} {version} {onChanged} />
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
