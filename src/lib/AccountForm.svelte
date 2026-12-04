<script lang="ts">
  import { onMount, untrack } from "svelte";
  import OwnersEditor from "./OwnersEditor.svelte";
  import { loadPersons, ownersToRows, people, rowsToOwners, type OwnerRow } from "./scope.svelte";
  import { api, errorMessage, type Account, type AccountKind } from "./api";
  import { INVESTMENT_KINDS, KIND_GROUPS, KIND_LABELS, isDebt, parseEuros, today } from "./format";

  let {
    account = null,
    preset = null,
    onSaved,
    onClose,
  }: {
    account?: Account | null;
    /** Valeurs proposées pour un nouveau compte (ex. « Ajouter mon PEA » depuis Connexions). */
    preset?: { kind: AccountKind; institution?: string; name?: string } | null;
    onSaved: (a: Account) => void;
    onClose: () => void;
  } = $props();

  // Le formulaire part d'une copie du compte : on ne suit pas ses changements ensuite.
  const initial = untrack(() => account);
  const editing = initial !== null;

  const start = untrack(() => preset);
  let name = $state(initial?.name ?? start?.name ?? "");
  let institution = $state(initial?.institution ?? start?.institution ?? "");
  let kind = $state<AccountKind>(initial?.kind ?? start?.kind ?? "livret_a");
  let archived = $state(initial?.archived ?? false);
  let initialValue = $state("");
  let initialInvested = $state("");
  let error = $state("");
  let errors = $state<{ name?: string; value?: string; invested?: string }>({});
  let busy = $state(false);

  /** Reformate un montant saisi (« 12345,6 » → « 12 345,60 ») à la sortie du champ. */
  function tidy(v: string): string {
    const c = parseEuros(v);
    return c === null ? v : (c / 100).toLocaleString("fr-FR", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  }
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
    errors = {};
    let cents: number | null = null;
    let invested: number | null = null;
    if (!name.trim()) errors.name = "Donne un nom au compte.";
    if (!editing && initialValue.trim()) {
      cents = parseEuros(initialValue);
      if (cents === null) errors.value = "Montant invalide : écris par exemple 12 345,67.";
      // Une dette se saisit en positif (restant dû) mais compte en négatif.
      else if (isDebt(kind)) cents = -Math.abs(cents);
    }
    if (!editing && initialInvested.trim() && INVESTMENT_KINDS.includes(kind)) {
      invested = parseEuros(initialInvested);
      if (invested === null) errors.invested = "Montant invalide : écris par exemple 10 000.";
    }
    if (Object.keys(errors).length) return;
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
      <span class="req">Nom</span>
      <!-- svelte-ignore a11y_autofocus -->
      <input class="input" bind:value={name} placeholder="Ex. PEA Bourso" autofocus
        aria-invalid={errors.name ? "true" : undefined} oninput={() => (errors.name = undefined)} />
      {#if errors.name}<small class="field-error">{errors.name}</small>{/if}
    </label>
    <div class="row">
      <label class="field">
        <span>Type</span>
        <select class="input" bind:value={kind}>
          {#each KIND_GROUPS as g}
            <optgroup label={g.label}>
              {#each g.kinds as k}<option value={k}>{KIND_LABELS[k]}</option>{/each}
            </optgroup>
          {/each}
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
          <span>{isDebt(kind) ? "Capital restant dû" : "Valeur actuelle"} <em class="opt">facultatif</em></span>
          <span class="money"><input class="input" bind:value={initialValue} inputmode="decimal"
            aria-invalid={errors.value ? "true" : undefined}
            onblur={() => (initialValue = tidy(initialValue))} oninput={() => (errors.value = undefined)} /></span>
          {#if errors.value}<small class="field-error">{errors.value}</small>{/if}
        </label>
        {#if INVESTMENT_KINDS.includes(kind)}
          <label class="field">
            <span>Total versé <em class="opt">facultatif</em></span>
            <span class="money"><input class="input" bind:value={initialInvested} inputmode="decimal"
              aria-invalid={errors.invested ? "true" : undefined}
              onblur={() => (initialInvested = tidy(initialInvested))} oninput={() => (errors.invested = undefined)} /></span>
            {#if errors.invested}<small class="field-error">{errors.invested}</small>{/if}
          </label>
        {/if}
      </div>
      {#if INVESTMENT_KINDS.includes(kind)}
        <p class="hint muted">
          Valeur actuelle : l'encours du jour, plus-values comprises. Total versé : la somme de tes
          versements, pour suivre ta plus-value latente.
        </p>
      {:else if isDebt(kind)}
        <p class="hint muted">
          Crédit conso, prêt étudiant, prêt familial… Saisis le montant restant à rembourser : il est déduit de
          ton patrimoine. Les crédits immobiliers se renseignent plutôt dans la fiche du bien.
        </p>
      {/if}
    {/if}

    {#if error}<p class="error">{error}</p>{/if}

    <div class="actions">
      <button type="button" class="btn ghost" onclick={onClose}>Annuler</button>
      <button class="btn primary" disabled={busy}>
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
  .opt { font-style: normal; color: var(--text-muted); margin-left: 4px; }
  .check { display: flex; gap: 8px; align-items: center; color: var(--text-secondary); }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
  p { margin: 0; }
</style>
