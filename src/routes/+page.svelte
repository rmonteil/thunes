<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorMessage, type Account, type Dashboard as DashboardData, type Property, type VaultStatus } from "$lib/api";
  import Unlock from "$lib/Unlock.svelte";
  import Dashboard from "$lib/Dashboard.svelte";
  import AccountForm from "$lib/AccountForm.svelte";
  import AccountPanel from "$lib/AccountPanel.svelte";
  import PropertyForm from "$lib/PropertyForm.svelte";
  import PropertyPanel from "$lib/PropertyPanel.svelte";

  let status = $state<VaultStatus | null>(null);
  let data = $state<DashboardData | null>(null);
  let selected = $state<Account | null>(null);
  let form = $state<{ account: Account | null } | null>(null);
  let propertyForm = $state<{ account: Account | null } | null>(null);
  let properties = $state<Property[]>([]);
  const propertyOf = (a: Account | null) => (a ? properties.find((p) => p.account_id === a.id) ?? null : null);
  let error = $state("");

  async function refreshStatus() {
    status = await api.vaultStatus();
    if (status.unlocked) await refresh();
  }

  async function refresh() {
    try {
      [data, properties] = await Promise.all([api.dashboard(), api.listProperties()]);
      if (selected) selected = data.accounts.find((a) => a.account.id === selected!.id)?.account ?? null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function lock() {
    await api.lock();
    data = null;
    selected = null;
    await refreshStatus();
  }

  onMount(() => {
    refreshStatus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (form) form = null;
        else if (propertyForm) propertyForm = null;
        else selected = null;
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });
</script>

{#if !status}
  <div></div>
{:else if !status.unlocked}
  <Unlock exists={status.exists} onUnlocked={refreshStatus} />
{:else}
  <div class="app">
    <nav>
      <div class="brand"><span class="logo">€</span> Thunes</div>
      <a class="item active" href="/">Patrimoine</a>
      <span class="item soon" title="Étape 3">Projections</span>
      <span class="item soon" title="Étape 2">Imports</span>
      <div class="spacer"></div>
      <button class="btn ghost" onclick={lock}>Verrouiller</button>
    </nav>

    <main>
      <header class="top">
        <h1>Patrimoine</h1>
        <div class="top-actions">
          <button class="btn" onclick={() => (propertyForm = { account: null })}>+ Ajouter un bien immobilier</button>
          <button class="btn primary" onclick={() => (form = { account: null })}>+ Ajouter un compte</button>
        </div>
      </header>

      {#if error}<p class="error">{error}</p>{/if}

      {#if data && data.accounts.length === 0}
        <div class="card empty">
          <h2>Bienvenue 👋</h2>
          <p class="muted">
            Commence par ajouter tes comptes : Livret A, PEA, assurance vie, crypto… Pour chacun, saisis
            le solde actuel puis, si tu les as, quelques valeurs passées pour tracer l'historique.
          </p>
          <button class="btn primary" onclick={() => (form = { account: null })}>Ajouter mon premier compte</button>
        </div>
      {:else if data}
        <Dashboard {data} onOpen={(a) => (selected = a)} />
      {/if}
    </main>
  </div>

  {#if selected && propertyOf(selected)}
    <PropertyPanel
      account={selected}
      onChanged={refresh}
      onEdit={() => (propertyForm = { account: selected })}
      onClose={() => (selected = null)}
    />
  {:else if selected}
    <AccountPanel
      account={selected}
      onChanged={refresh}
      onEdit={() => (selected?.kind === "immobilier" ? (propertyForm = { account: selected }) : (form = { account: selected }))}
      onClose={() => (selected = null)}
    />
  {/if}

  {#if propertyForm}
    <PropertyForm
      account={propertyForm.account}
      property={propertyOf(propertyForm.account)}
      onClose={() => (propertyForm = null)}
      onSaved={async (id) => {
        propertyForm = null;
        await refresh();
        selected = data?.accounts.find((s) => s.account.id === id)?.account ?? null;
      }}
    />
  {/if}

  {#if form}
    <AccountForm
      account={form.account}
      onClose={() => (form = null)}
      onSaved={async (a) => {
        form = null;
        await refresh();
        selected = data?.accounts.find((s) => s.account.id === a.id)?.account ?? a;
      }}
    />
  {/if}
{/if}

<style>
  .app { display: grid; grid-template-columns: 220px 1fr; min-height: 100vh; }
  nav {
    background: var(--surface-1);
    border-right: 1px solid var(--border);
    padding: 20px 12px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    position: sticky;
    top: 0;
    height: 100vh;
  }
  .brand { display: flex; align-items: center; gap: 10px; font-weight: 650; font-size: 16px; padding: 0 8px 20px; }
  .logo {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    color: #fff;
    font-weight: 700;
    background: linear-gradient(135deg, var(--series-1), var(--series-3));
  }
  .item { padding: 8px 12px; border-radius: var(--radius-sm); color: var(--text-secondary); text-decoration: none; }
  .item.active { background: var(--surface-3); color: var(--text-primary); }
  .item.soon { opacity: 0.45; cursor: default; }
  .spacer { flex: 1; }
  main { padding: 28px 32px 48px; display: flex; flex-direction: column; gap: 20px; max-width: 1400px; width: 100%; }
  .top { display: flex; justify-content: space-between; align-items: center; }
  .top-actions { display: flex; gap: 8px; }
  h1 { font-size: 22px; }
  .empty { display: flex; flex-direction: column; gap: 12px; align-items: flex-start; padding: 32px; }
  .empty p { margin: 0; max-width: 560px; line-height: 1.6; }
</style>
