<script lang="ts">
  // Budget : vue d'ensemble (flux et budget prévu), salaire, liste des opérations, compte commun.
  import type { Account, Person, Scope } from "./api";
  import CashFlow from "./CashFlow.svelte";
  import JointAccount from "./JointAccount.svelte";
  import Operations from "./Operations.svelte";
  import Salary from "./Salary.svelte";
  import { nav, openImport, type BudgetTab } from "./nav.svelte";

  let {
    scope,
    accounts,
    persons = [],
    version = 0,
    onChanged,
  }: { scope: Scope; accounts: Account[]; persons?: Person[]; version?: number; onChanged: () => void } = $props();

  const TABS: [BudgetTab, string][] = [
    ["flux", "Vue d'ensemble"],
    ["salaire", "Salaire"],
    ["operations", "Opérations"],
    ["commun", "Compte commun"],
  ];
</script>

<div class="wrap">
  <div class="tabs" role="tablist">
    {#each TABS as [k, label]}
      <button role="tab" class="tab" aria-selected={nav.budgetTab === k} class:active={nav.budgetTab === k} onclick={() => (nav.budgetTab = k)}>{label}</button>
    {/each}
  </div>
  {#if nav.budgetTab === "flux"}
    <CashFlow {scope} {persons} {version} {onChanged} />
  {:else if nav.budgetTab === "salaire"}
    <Salary {scope} {persons} {version} {onChanged} />
  {:else if nav.budgetTab === "operations"}
    <Operations {scope} {accounts} {version} {onChanged} />
  {:else}
    <p class="muted small">Le compte commun ne dépend pas du filtre de personnes : il concerne tout le foyer.</p>
    <JointAccount {accounts} {persons} {version} onImport={openImport} />
  {/if}
</div>

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .tabs { display: flex; gap: 4px; border-bottom: 1px solid var(--border); }
  .tab { border: none; background: none; padding: 8px 14px; cursor: pointer; color: var(--text-secondary); border-bottom: 2px solid transparent; margin-bottom: -1px; font: inherit; }
  .tab.active { color: var(--text-primary); border-bottom-color: var(--accent); }
  .tab:hover:not(.active) { color: var(--text-primary); }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; margin: 0; }
</style>
