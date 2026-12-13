<script lang="ts">
  // Standing-order entry form: account, name, I pay / I receive,
  // amount per occurrence, frequency, date, end, keyword from the bank label.
  import { onMount, untrack } from "svelte";
  import DateField from "./DateField.svelte";
  import Seg from "./Seg.svelte";
  import Help from "./Help.svelte";
  import { backdrop } from "./backdrop";
  import { api, errorMessage, FREQUENCIES, type Account, type StandingFrequency, type StandingOrder } from "./api";
  import { amountField, money0, parseAmount, today } from "./format";
  import { go } from "./nav.svelte";
  import { STANDING_HELP } from "./help";
  import { groupsFor, keyToCategory, ruleValue } from "./financeLabels";
  import { openNewCurrentAccount } from "./nav.svelte";

  let {
    order = null,
    accounts = [],
    onSaved,
    onClose,
  }: {
    /** Order to edit, or prefilled (id 0: suggestion, example). */
    order?: Partial<StandingOrder> | null;
    accounts?: Account[];
    onSaved: () => void;
    onClose: () => void;
  } = $props();

  const init = untrack(() => order);
  const editing = !!init?.id;
  const current = $derived(accounts.filter((a) => a.kind === "compte_courant" && !a.archived));
  let accountId = $state<number | null>(init?.account_id ?? untrack(() => accounts.find((a) => a.kind === "compte_courant" && !a.archived)?.id ?? null));
  let label = $state(init?.label ?? "");
  let direction = $state<"out" | "in">((init?.amount_cents ?? -1) > 0 ? "in" : "out");
  // An example (Loyer, Taxe foncière…) only provides the direction (±1): the amount is still to be entered.
  let amount = $state(init?.amount_cents && Math.abs(init.amount_cents) > 1 ? amountField(Math.abs(init.amount_cents)) : "");
  let frequency = $state<StandingFrequency>(init?.frequency ?? "mensuelle");
  let firstDate = $state(init?.first_date ?? today());
  let endDate = $state(init?.end_date ?? "");
  let matchLabel = $state(init?.match_label ?? "");
  let category = $state(init?.category ? ruleValue(init.category) : "");
  let paused = $state(init?.paused ?? false);
  let note = $state(init?.note ?? "");
  let error = $state("");
  let busy = $state(false);
  let checks = $state<string[]>([]);
  let confirmDelete = $state(false);
  let labelInput = $state<HTMLInputElement>();

  const amountCents = $derived(parseAmount(amount));
  const months = $derived(FREQUENCIES.find((f) => f.value === frequency)?.months ?? 1);

  const draft = (): StandingOrder => ({
    id: init?.id ?? 0,
    account_id: accountId ?? 0,
    label: label.trim(),
    amount_cents: (amountCents ?? 0) * (direction === "out" ? -1 : 1),
    category: category ? keyToCategory(category) : null,
    frequency,
    first_date: firstDate || today(),
    end_date: endDate || null,
    paused,
    note: note.trim(),
    match_label: matchLabel.trim(),
    created_on: init?.created_on ?? null,
  });

  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const o = draft();
    clearTimeout(timer);
    timer = setTimeout(() => api.standingChecks(o).then((c) => (checks = c)).catch(() => {}), 250);
  });

  onMount(() => labelInput?.focus());

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    if (accountId === null) {
      error = "Choisis le compte sur lequel l'opération passe.";
      return;
    }
    if (!label.trim()) {
      error = "Donne un nom à l'opération, par exemple « Loyer ».";
      return;
    }
    if (amountCents === null || amountCents <= 0) {
      error = "Indique le montant à chaque échéance, par exemple 900 ou 13,99.";
      return;
    }
    if (endDate && firstDate && endDate < firstDate) {
      error = "La date de fin est avant la première échéance.";
      return;
    }
    busy = true;
    try {
      await api.saveStandingOrder(draft());
      onSaved();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = false;
    }
  }

  async function remove() {
    if (!init?.id) return;
    busy = true;
    try {
      await api.deleteStandingOrder(init.id);
      onSaved();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = false;
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" use:backdrop={onClose}>
  <form class="card modal" onsubmit={submit}>
    <h2>{editing ? "Modifier l'opération permanente" : "Nouvelle opération permanente"}</h2>

    {#if current.length === 0}
      <p class="field-warn">Aucun compte courant enregistré : Thunes a besoin du compte sur lequel l'opération passe.
        <button type="button" class="bridge" onclick={() => { onClose(); openNewCurrentAccount(); }}>Ajouter mon compte courant</button></p>
    {:else if current.length > 1 || !accountId}
      <label class="field">
        <span class="req">Compte <Help entry={STANDING_HELP.account} /></span>
        <select class="input" bind:value={accountId}>
          <option value={null} disabled>Choisis le compte…</option>
          {#each current as a}<option value={a.id}>{a.name}{a.institution ? ` · ${a.institution}` : ""}</option>{/each}
        </select>
      </label>
    {/if}

    <div class="row">
      <label class="field">
        <span class="req">Nom <Help entry={STANDING_HELP.label} /></span>
        <input class="input" bind:value={label} bind:this={labelInput} placeholder="Loyer" />
      </label>
      <div class="field">
        <span>Sens <Help entry={STANDING_HELP.sens} /></span>
        <Seg label="Sens" options={[{ value: "out", label: "Je paie" }, { value: "in", label: "Je reçois" }]} bind:value={direction} />
      </div>
    </div>

    <div class="row">
      <label class="field">
        <span class="req">Montant à chaque échéance <Help entry={STANDING_HELP.amount} /></span>
        <span class="money"><input class="input" bind:value={amount} inputmode="decimal" placeholder="900"
          onblur={() => { const c = parseAmount(amount); if (c) amount = amountField(c); }} /></span>
        {#if amountCents && months > 1}<small class="suggest">Soit {money0(Math.round(amountCents / months))} par mois, {money0(amountCents * (12 / months))} par an.</small>{/if}
        {#if direction === "in"}<small class="muted">Sert seulement à prévoir ton solde (quel jour l'argent arrive). Tes revenus, eux, se lisent dans tes opérations et dans <button type="button" class="bridge" onclick={() => go("budget", "flux")}>Budget › Vue d'ensemble</button> : ne les saisis pas une deuxième fois.</small>{/if}
      </label>
      <label class="field">
        <span>Rythme <Help entry={STANDING_HELP.frequency} /></span>
        <select class="input" bind:value={frequency}>
          {#each FREQUENCIES as f}<option value={f.value}>{f.label}</option>{/each}
        </select>
      </label>
    </div>

    <div class="row">
      <label class="field">
        <span class="req">Prochaine échéance (ou une passée) <Help entry={STANDING_HELP.first_date} /></span>
        <DateField bind:value={firstDate} />
      </label>
      <label class="field">
        <span>Date de fin <em class="opt">facultatif</em> <Help entry={STANDING_HELP.end_date} /></span>
        <DateField bind:value={endDate} />
      </label>
    </div>

    <div class="row">
      <label class="field">
        <span>Mot du libellé bancaire <em class="opt">facultatif</em> <Help entry={STANDING_HELP.match_label} /></span>
        <input class="input" bind:value={matchLabel} placeholder={label.trim() ? label.trim().toUpperCase() : "DGFIP"} />
      </label>
      <label class="field">
        <span>Catégorie <em class="opt">facultatif</em> <Help entry={STANDING_HELP.category} /></span>
        <select class="input" bind:value={category}>
          <option value="">D'après mes règles de classement</option>
          {#each groupsFor(direction === "in" ? 1 : -1) as g}
            <optgroup label={g.label}>{#each g.choices as c}<option value={c.value}>{c.label}</option>{/each}</optgroup>
          {/each}
        </select>
      </label>
    </div>

    <label class="field">
      <span>Note <em class="opt">facultatif</em></span>
      <input class="input" bind:value={note} placeholder="Ex. bail jusqu'en 2028, contrat n°…" />
    </label>

    {#if editing}
      <label class="check"><input type="checkbox" bind:checked={paused} /> Suspendue : ne plus la prévoir pour l'instant <Help entry={STANDING_HELP.paused} /></label>
    {/if}

    {#each checks as c}<small class="field-warn">{c}</small>{/each}
    {#if error}<p class="error">{error}</p>{/if}

    <div class="actions">
      {#if editing}
        <div class="left">
          {#if confirmDelete}
            <span class="small">Supprimer cette opération permanente ? Tes opérations passées ne changent pas.</span>
            <button type="button" class="btn danger" disabled={busy} onclick={remove}>Supprimer</button>
            <button type="button" class="btn ghost" onclick={() => (confirmDelete = false)}>Non</button>
          {:else}
            <button type="button" class="btn ghost danger" onclick={() => (confirmDelete = true)}>Supprimer</button>
          {/if}
        </div>
      {/if}
      <button type="button" class="btn ghost" onclick={onClose}>Fermer</button>
      <button class="btn primary" disabled={busy || current.length === 0}>{editing ? "Enregistrer" : "Ajouter"}</button>
    </div>
  </form>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.5); display: grid; place-items: center; z-index: 20; }
  .modal { width: min(620px, 100%); max-height: 92vh; overflow: auto; display: flex; flex-direction: column; gap: 16px; box-shadow: var(--shadow); }
  h2 { margin: 0; }
  .row { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 12px; align-items: start; }
  .opt { font-style: normal; color: var(--text-muted); margin-left: 4px; }
  .check { display: flex; gap: 8px; align-items: center; font-size: 14px; }
  .actions { display: flex; align-items: center; justify-content: flex-end; gap: 8px; flex-wrap: wrap; }
  .left { display: flex; align-items: center; gap: 8px; margin-right: auto; }
  .small { font-size: 13px; }
  .error { color: var(--bad); margin: 0; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .row { grid-template-columns: minmax(0, 1fr); }
  }
</style>
