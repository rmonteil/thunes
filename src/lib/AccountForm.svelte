<script lang="ts">
  import { onMount, untrack } from "svelte";
  import OwnersEditor from "./OwnersEditor.svelte";
  import { loadPersons, ownersToRows, people, rowsToOwners, type OwnerRow } from "./scope.svelte";
  import { api, errorMessage, type Account, type AccountKind } from "./api";
  import { INVESTMENT_KINDS, KIND_LABELS, parseEuros, today } from "./format";

  let {
    account = null,
    onSaved,
    onClose,
  }: { account?: Account | null; onSaved: (a: Account) => void; onClose: () => void } = $props();

  const kinds = Object.keys(KIND_LABELS) as AccountKind[];
  // Le formulaire part d'une copie du compte : on ne suit pas ses changements ensuite.
  const initial = untrack(() => account);
  const editing = initial !== null;

  let name = $state(initial?.name ?? "");
  let institution = $state(initial?.institution ?? "");
  let kind = $state<AccountKind>(initial?.kind ?? "livret_a");
  let archived = $state(initial?.archived ?? false);
  let initialValue = $state("");
  let initialInvested = $state("");
  let error = $state("");
  let busy = $state(false);
  let owners = $state<OwnerRow[]>([]);

  onMount(async () => {
    if (!people.list.length) await loadPersons();
    if (editing) owners = ownersToRows(await api.accountOwners(initial!.id));
    else {
      const me = people.list.find((p) => p.relation === "moi");
      owners = me ? [{ person_id: me.id, pct: "100", right: "pleine_propriete" }] : [];
    }
  });

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    let cents: number | null = null;
    let invested: number | null = null;
    if (!editing && initialValue.trim()) {
      cents = parseEuros(initialValue);
      if (cents === null) {
        error = "Montant invalide.";
        return;
      }
    }
    if (!editing && initialInvested.trim() && INVESTMENT_KINDS.includes(kind)) {
      invested = parseEuros(initialInvested);
      if (invested === null) {
        error = "Montant versé invalide.";
        return;
      }
    }
    const ownerList = rowsToOwners(owners);
    if (typeof ownerList === "string") {
      error = ownerList;
      return;
    }
    busy = true;
    try {
      const input = { name, institution, kind };
      const saved = editing
        ? await api.updateAccount(initial!.id, input, archived)
        : await api.createAccount(input);
      await api.setAccountOwners(saved.id, ownerList);
      if (cents !== null) await api.setValuation(saved.id, today(), cents, invested);
      onSaved(saved);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = false;
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && onClose()}>
  <form class="card modal" onsubmit={submit}>
    <h2>{editing ? "Modifier le compte" : "Nouveau compte"}</h2>

    <label class="field">
      <span>Nom</span>
      <!-- svelte-ignore a11y_autofocus -->
      <input class="input" bind:value={name} placeholder="Ex. PEA Bourso" autofocus />
    </label>
    <div class="row">
      <label class="field">
        <span>Type</span>
        <select class="input" bind:value={kind}>
          {#each kinds as k}<option value={k}>{KIND_LABELS[k]}</option>{/each}
        </select>
      </label>
      <label class="field">
        <span>Établissement</span>
        <input class="input" bind:value={institution} placeholder="Ex. BoursoBank" list="institutions" />
        <datalist id="institutions">
          <option value="BoursoBank"></option>
          <option value="La Banque Postale"></option>
          <option value="Yomoni"></option>
          <option value="Coinbase"></option>
        </datalist>
      </label>
    </div>

    {#if owners.length}
      <OwnersEditor bind:rows={owners} />
    {/if}

    {#if editing}
      <label class="check">
        <input type="checkbox" bind:checked={archived} />
        Compte clôturé (archivé)
      </label>
    {:else}
      <div class="row">
        <label class="field">
          <span>Valeur actuelle (facultatif)</span>
          <input class="input num" bind:value={initialValue} placeholder="0,00 €" inputmode="decimal" />
        </label>
        {#if INVESTMENT_KINDS.includes(kind)}
          <label class="field">
            <span>Total versé (facultatif)</span>
            <input class="input num" bind:value={initialInvested} placeholder="0,00 €" inputmode="decimal" />
          </label>
        {/if}
      </div>
      {#if INVESTMENT_KINDS.includes(kind)}
        <p class="hint muted">
          Valeur actuelle : l'encours du jour, plus-values comprises. Total versé : la somme de tes
          versements, pour suivre ta plus-value latente.
        </p>
      {/if}
    {/if}

    {#if error}<p class="error">{error}</p>{/if}

    <div class="actions">
      <button type="button" class="btn ghost" onclick={onClose}>Annuler</button>
      <button class="btn primary" disabled={busy || !name.trim()}>
        {editing ? "Enregistrer" : "Créer le compte"}
      </button>
    </div>
  </form>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgb(0 0 0 / 0.5);
    display: grid;
    place-items: center;
    z-index: 20;
  }
  .modal {
    width: 600px;
    max-height: 92vh;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 16px;
    box-shadow: var(--shadow);
  }
  .row { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .hint { font-size: 12px; line-height: 1.5; }
  .check { display: flex; gap: 8px; align-items: center; color: var(--text-secondary); }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
  p { margin: 0; }
</style>
