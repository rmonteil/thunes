<script lang="ts">
  import DateField from "./DateField.svelte";
  import { backdrop } from "./backdrop";
  import { onMount, untrack } from "svelte";
  import OwnersEditor from "./OwnersEditor.svelte";
  import { loadPersons, ownersToRows, people, rowsToOwners, type OwnerRow } from "./scope.svelte";
  import { api, errorMessage, type Account, type AccountKind, type CurrencyInfo, type FeeEstimate } from "./api";
  import { INVESTMENT_KINDS, KIND_GROUPS, KIND_LABELS, isDebt, money, parseEuros, today } from "./format";
  import Help from "./Help.svelte";
  import Autocomplete from "./Autocomplete.svelte";
  import { findInstitution, institutionSuggestions } from "./institutions";
  import { KIND_HINTS, KIND_SOURCES } from "./help";
  import SourceLink from "./SourceLink.svelte";
  import { checkFee, checkUnique, checkValuation } from "./checks";
  import { openImport } from "./nav.svelte";
  import { DraftKeeper } from "./drafts.svelte";
  import SavedBadge from "./SavedBadge.svelte";

  let {
    account = null,
    preset = null,
    onSaved,
    onClose,
    onProperty = undefined,
    accounts = [],
  }: {
    /** Existing accounts, to detect a second Livret A or PEA. */
    accounts?: Account[];
    /** Switches to a property's form (mortgage, property). */
    onProperty?: () => void;
    account?: Account | null;
    /** Suggested values for a new account (e.g. « Ajouter mon PEA » from Connexions). */
    preset?: { kind: AccountKind; institution?: string; name?: string } | null;
    onSaved: (a: Account) => void;
    onClose: () => void;
  } = $props();

  // The form starts from a copy of the account: later changes to it are not followed.
  const initial = untrack(() => account);
  const editing = initial !== null;

  const start = untrack(() => preset);
  let name = $state(initial?.name ?? start?.name ?? "");
  let institution = $state(initial?.institution ?? start?.institution ?? "");
  let kind = $state<AccountKind>(initial?.kind ?? start?.kind ?? "livret_a");
  let archived = $state(initial?.archived ?? false);
  /** Account currency: euros unless it is a foreign account (`thunes_core::fx` engine). */
  let currency = $state(initial?.currency ?? "EUR");
  const initialCurrency = initial?.currency ?? "EUR";
  /** Currency change on an existing account: the entered amounts were in the old currency. */
  let convertExisting = $state(true);
  let currencies = $state<CurrencyInfo[]>([]);
  /** Kinds that can be held in another currency (like `fx::allows_currency`). */
  const FX_KINDS: AccountKind[] = ["compte_courant", "autre_livret", "cto", "autre"];
  const curSuffix = $derived(currency !== "EUR" ? currency : undefined);
  $effect(() => {
    if (!FX_KINDS.includes(kind) && currency !== "EUR") currency = "EUR";
  });
  let initialValue = $state("");
  let initialInvested = $state("");
  let valueDate = $state(today());
  // Characteristics entered at creation (they are edited later in the account's detail page).
  let feePct = $state("");
  let feeTouched = $state(false);
  let openedOn = $state("");
  let usedInstitutions = $state<string[]>([]);
  let kindSelect: HTMLSelectElement | undefined = $state();
  let nameInput: HTMLInputElement | undefined = $state();
  const FEE_KINDS: AccountKind[] = ["pea", "pea_pme", "cto", "assurance_vie", "per", "epargne_salariale", "crypto", "scpi", "metaux", "autre"];
  const OPENED_KINDS: AccountKind[] = ["assurance_vie", "pea", "pea_pme", "per", "pel"];

  /** Name suggested if the user enters none: « PEA BoursoBank ». */
  const defaultName = $derived(`${KIND_LABELS[kind]}${institution.trim() ? " " + institution.trim() : ""}`);
  const instOptions = $derived(
    institutionSuggestions(usedInstitutions, kind).map((n) => {
      const known = findInstitution(n);
      return { label: n, keys: known?.aliases, hint: usedInstitutions.includes(n) ? "déjà utilisé" : undefined };
    }),
  );
  // Fees used if the field stays empty: the engine's single estimate (finance::fee).
  // Nothing is prefilled: an empty field follows the estimate, a filled one overrides it.
  let estimate = $state<FeeEstimate | null>(null);
  $effect(() => {
    const [inst, k] = [institution, kind];
    if (!FEE_KINDS.includes(k)) return;
    api.typicalFee(inst, k).then((e) => { if (inst === institution && k === kind) estimate = e; }).catch(() => (estimate = null));
  });
  const estimateText = $derived(estimate && estimate.rate > 0 ? `${(estimate.rate * 100).toLocaleString("fr-FR", { maximumFractionDigits: 2 })} %` : null);
  const valueChecks = $derived(
    checkValuation({
      kind,
      date: valueDate,
      today: today(),
      value: initialValue.trim() ? parseEuros(initialValue) : null,
      invested: initialInvested.trim() ? parseEuros(initialInvested) : null,
    }),
  );
  const uniqueChecks = $derived(
    editing ? [] : checkUnique(kind, accounts.filter((a) => a.kind === kind && !a.archived).length, Math.max(1, people.list.filter((p) => p.in_household && !p.archived).length)),
  );
  const feeNum = $derived(feePct.trim() ? Number(feePct.replace(",", ".")) : null);
  const feeChecks = $derived(checkFee(feeNum !== null && Number.isFinite(feeNum) ? feeNum : null));

  /** Picking an institution that offers only one kind (Coinbase → Crypto) sets the kind. */
  function pickInstitution(n: string) {
    const known = findInstitution(n);
    if (!editing && known && known.kinds.length === 1) kind = known.kinds[0];
  }

  let error = $state("");
  let errors = $state<{ name?: string; value?: string; invested?: string }>({});
  let busy = $state(false);

  /** Reformats an entered amount (« 12345,6 » → « 12 345,60 ») on field blur. */
  function tidy(v: string): string {
    const c = parseEuros(v);
    return c === null ? v : (c / 100).toLocaleString("fr-FR", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  }
  let owners = $state<OwnerRow[]>([]);
  let reversion = $state(false);
  let ownersSince = $state("");

  onMount(async () => {
    // `autofocus` is ignored by WebKitGTK in an already displayed window: focus stays
    // behind the modal, and Enter would activate a button on the screen.
    (editing ? nameInput : kindSelect)?.focus();
    api.fxCurrencies().then((c) => (currencies = c)).catch(() => {});
    api.listAccounts().then((list) => {
      usedInstitutions = [...new Set(list.map((a) => a.institution.trim()).filter(Boolean))];
    });
    if (!people.list.length) await loadPersons();
    if (editing) {
        owners = ownersToRows(await api.accountOwners(initial!.id));
        reversion = await api.usufructReversion(initial!.id);
      }
    else {
      const me = people.list.find((p) => p.relation === "moi");
      owners = me ? [{ person_id: me.id, pct: "100", right: "pleine_propriete" }] : [];
    }
    pristine = $state.snapshot(fields()) as Fields;
    const d = await keeper.load();
    if (d) restore(d.data);
  });

  // Draft of the input (kept if the dialog is closed before finishing).
  const fields = () => ({ name, institution, kind, archived, currency, initialValue, initialInvested, valueDate, feePct, feeTouched, openedOn, owners });
  type Fields = ReturnType<typeof fields>;
  let pristine: Fields | null = null;
  const keeper = new DraftKeeper<Fields>({
    kind: `account:${initial?.id ?? "new"}`,
    title: () => (editing ? `Modification du compte « ${initial!.name} »` : `Nouveau compte · ${name.trim() || defaultName}`),
    summary: () => (initialValue.trim() ? `valeur ${initialValue.trim()} ${currency === "EUR" ? "€" : currency}` : "Saisie commencée"),
    data: fields,
  });
  function restore(d: Fields) {
    ({ name, institution, kind, archived, currency, initialValue, initialInvested, valueDate, feePct, feeTouched, openedOn, owners } = d);
  }
  async function startOver() {
    await keeper.discard();
    if (pristine) restore(structuredClone(pristine));
    keeper.start();
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    errors = {};
    let cents: number | null = null;
    let invested: number | null = null;
    const finalName = name.trim() || defaultName;
    if (!editing && initialValue.trim()) {
      cents = parseEuros(initialValue);
      if (cents === null) errors.value = "Montant invalide : écris par exemple 12 345,67.";
      // A debt is entered as a positive amount (outstanding balance) but counts as negative.
      else if (isDebt(kind)) cents = -Math.abs(cents);
    }
    if (!editing && initialInvested.trim() && INVESTMENT_KINDS.includes(kind)) {
      invested = parseEuros(initialInvested);
      if (invested === null) errors.invested = "Montant invalide : écris par exemple 10 000.";
    }
    if (valueChecks.some((c) => c.level === "block") || feeChecks.some((c) => c.level === "block")) return;
    if (Object.keys(errors).length) return;
    const ownerList = rowsToOwners(owners);
    if (typeof ownerList === "string") {
      error = ownerList;
      return;
    }
    busy = true;
    try {
      const input = { name: finalName, institution: institution.trim(), kind };
      let saved = editing
        ? await api.updateAccount(initial!.id, input, archived)
        : await api.createAccount(input);
      // Currency first: the value entered below is in this currency.
      if (currency !== initialCurrency) saved = await api.setAccountCurrency(saved.id, currency, editing && convertExisting);
      await api.setAccountOwners(saved.id, ownerList, ownerList.filter((o) => o.right === "usufruit").length >= 2 ? reversion : false, ownersSince || null);
      if (cents !== null) await api.setValuation(saved.id, valueDate || today(), cents, invested);
      if (!editing && (FEE_KINDS.includes(kind) || OPENED_KINDS.includes(kind))) {
        const fee = FEE_KINDS.includes(kind) && feeNum !== null && Number.isFinite(feeNum) ? feeNum / 100 : null;
        const opened = OPENED_KINDS.includes(kind) && openedOn ? openedOn : null;
        if (fee !== null || opened) await api.setAccountMeta(saved.id, { annual_fee: fee, opened_on: opened });
      }
      await keeper.finish();
      onSaved(saved);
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
    <h2>{editing ? "Modifier le compte" : "Nouveau compte"}</h2>

    <div class="row">
      <label class="field">
        <span>Type <Help topic="account.kind" /></span>
        <select class="input" bind:value={kind} bind:this={kindSelect}>
          {#each KIND_GROUPS as g}
            <optgroup label={g.label}>
              {#each g.kinds as k}<option value={k}>{KIND_LABELS[k]}</option>{/each}
            </optgroup>
          {/each}
        </select>
        {#if KIND_HINTS[kind]}<small class="suggest">{KIND_HINTS[kind]}{#if KIND_SOURCES[kind]}<SourceLink id={KIND_SOURCES[kind]!} />{/if}</small>{/if}
        {#each uniqueChecks as c}<small class="field-warn">{c.message}</small>{/each}
      </label>
      <div class="field">
        <span><label for="acc-inst">Établissement</label> <Help topic="account.institution" /></span>
        <Autocomplete id="acc-inst" bind:value={institution} options={instOptions} placeholder="Ex. BoursoBank" onpick={pickInstitution} />
      </div>
    </div>
    <label class="field">
      <span>Nom <Help topic="account.name" /></span>
      <input class="input" bind:value={name} bind:this={nameInput} placeholder={defaultName}
        aria-invalid={errors.name ? "true" : undefined} oninput={() => (errors.name = undefined)} />
      {#if !name.trim()}<small class="suggest">Laissé vide, il s'appellera « {defaultName} ».</small>{/if}
      {#if errors.name}<small class="field-error">{errors.name}</small>{/if}
    </label>

    {#if FX_KINDS.includes(kind)}
      <label class="field">
        <span>Devise <Help topic="account.currency" /></span>
        <select class="input" bind:value={currency}>
          {#each currencies.length ? currencies : [{ code: "EUR", name: "euro", symbol: "€" }] as c}
            <option value={c.code}>{c.code} · {c.name}</option>
          {/each}
        </select>
        {#if currency !== "EUR"}<small class="suggest">Montants saisis et affichés en {currency} ; ton patrimoine les compte en euros au taux du jour de la BCE. <SourceLink id="ecb_rates" /></small>{/if}
      </label>
      {#if editing && currency !== initialCurrency}
        <fieldset class="convert">
          <legend>Les montants déjà enregistrés pour ce compte sont en :</legend>
          <label class="check"><input type="radio" name="convert" value={true} bind:group={convertExisting} /> {initialCurrency} : les convertir en {currency} au taux BCE de leur date</label>
          <label class="check"><input type="radio" name="convert" value={false} bind:group={convertExisting} /> {currency} : ils sont déjà justes, ne rien changer</label>
        </fieldset>
      {/if}
    {/if}

    {#if owners.length}
      <OwnersEditor bind:rows={owners} bind:reversion bind:since={ownersSince} accountId={editing ? initial!.id : null} />
    {/if}

    {#if editing}
      <label class="check">
        <input type="checkbox" bind:checked={archived} />
        Compte clôturé (archivé)
      </label>
    {:else}
      <div class="row">
        <label class="field">
          <span>{isDebt(kind) ? "Capital restant dû" : "Valeur actuelle"} <em class="opt">facultatif</em> <Help topic="account.value" ctx={{ kind, institution }} /></span>
          <span class="money" data-cur={curSuffix}><input class="input" bind:value={initialValue} inputmode="decimal"
            aria-invalid={errors.value ? "true" : undefined}
            onblur={() => (initialValue = tidy(initialValue))} oninput={() => (errors.value = undefined)} /></span>
          <span class="at">au <DateField class="date-sm" max={today()} bind:value={valueDate} aria-label="Date de cette valeur" /></span>
          {#if errors.value}<small class="field-error">{errors.value}</small>{/if}
        </label>
        {#if INVESTMENT_KINDS.includes(kind)}
          <label class="field">
            <span>Total versé <em class="opt">facultatif</em> <Help topic="account.invested" ctx={{ kind, institution }} /></span>
            <span class="money" data-cur={curSuffix}><input class="input" bind:value={initialInvested} inputmode="decimal"
              aria-invalid={errors.invested ? "true" : undefined}
              onblur={() => (initialInvested = tidy(initialInvested))} oninput={() => (errors.invested = undefined)} /></span>
            {#if errors.invested}<small class="field-error">{errors.invested}</small>{/if}
            {#if kind === "crypto"}
              <small class="suggest">
                Plutôt que de le calculer : <button type="button" onclick={() => openImport()}>importe ton historique Coinbase ou Binance</button>,
                Thunes en tire le prix de revient et la plus-value.
              </small>
            {/if}
          </label>
        {/if}
      </div>
      {#each valueChecks as c}<small class={c.level === "block" ? "field-error" : "field-warn"}>{c.message}</small>{/each}
      {#if FEE_KINDS.includes(kind) || OPENED_KINDS.includes(kind)}
        <div class="row">
          {#if FEE_KINDS.includes(kind)}
            <label class="field">
              <span>Frais annuels <em class="opt">facultatif</em> <Help topic="account.fee" ctx={{ kind, institution, fee: estimate }} /></span>
              <span class="pct"><input class="input num" bind:value={feePct} inputmode="decimal" placeholder={estimateText ? `${estimateText.replace(" %", "")} estimés` : "estimés"}
                oninput={() => (feeTouched = true)} /><em>%</em></span>
              {#if estimate && estimateText && !feePct.trim()}<small class="suggest">Laissé vide : Thunes retient {estimateText} ({estimate.label}).</small>{/if}
              {#each feeChecks as c}<small class={c.level === "block" ? "field-error" : "field-warn"}>{c.message}</small>{/each}
            </label>
          {/if}
          {#if OPENED_KINDS.includes(kind)}
            <label class="field">
              <span>Ouvert le <em class="opt">facultatif</em> <Help topic="account.opened" /></span>
              <DateField max={today()} bind:value={openedOn} />
            </label>
          {/if}
        </div>
      {/if}
      {#if isDebt(kind)}
        <p class="hint muted">
          Crédit conso, prêt étudiant, prêt familial… Saisis le montant restant à rembourser : il est déduit de
          ton patrimoine. Les crédits immobiliers se renseignent plutôt dans la fiche du bien.
          {#if onProperty}<button type="button" class="bridge" onclick={onProperty}>C'est un crédit immobilier : ajouter le bien</button>{/if}
        </p>
      {/if}
    {/if}

    {#if error}<p class="error">{error}</p>{/if}

    <div class="actions">
      <SavedBadge keeper={keeper as DraftKeeper<unknown>} onDiscard={startOver} />
      <button type="button" class="btn ghost" onclick={onClose}>Fermer</button>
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
    width: min(600px, 100%);
    max-height: 92vh;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 16px;
    box-shadow: var(--shadow);
  }
  .row { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 12px; }
  .hint { font-size: 12px; line-height: 1.5; }
  .opt { font-style: normal; color: var(--text-muted); margin-left: 4px; }
  .pct { position: relative; display: block; }
  .pct .input { padding-right: 28px; text-align: right; }
  .pct em { position: absolute; right: 10px; top: 50%; transform: translateY(-50%); font-style: normal; color: var(--text-muted); font-size: 12px; }
  .at { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--text-secondary); }
  .at :global(.date-sm) { display: inline-block; width: 140px; vertical-align: middle; }
  .at :global(.date-sm .input) { height: 30px; font-size: 12px; padding: 0 28px 0 8px; }
  .field > span label { color: inherit; }
  .convert { border: 1px solid var(--border); border-radius: 8px; padding: 8px 12px; display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
  .convert legend { color: var(--text-secondary); padding: 0 4px; }
  .check { display: flex; gap: 8px; align-items: center; color: var(--text-secondary); }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
  p { margin: 0; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .row { grid-template-columns: minmax(0, 1fr); }
  }
</style>
