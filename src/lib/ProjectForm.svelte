<script lang="ts">
  import DateField from "./DateField.svelte";
  // Saisie d'un projet d'épargne : quoi, combien, pour quand, où est l'argent,
  // combien par mois. L'effort nécessaire se calcule pendant la frappe.
  import { onMount, untrack } from "svelte";
  import { backdrop } from "./backdrop";
  import { api, errorMessage, type Account, type Project, type ProjectKind } from "./api";
  import { KIND_LABELS, amountField, money0, parseAmount, today } from "./format";
  import Help from "./Help.svelte";
  import { PROJECT_HELP } from "./help";
  import { loadPersons, people } from "./scope.svelte";
  import { DraftKeeper } from "./drafts.svelte";
  import SavedBadge from "./SavedBadge.svelte";

  let {
    project = null,
    preset = null,
    accounts = [],
    reserved = {},
    onSaved,
    onClose,
  }: {
    project?: Project | null;
    /** Sorte de projet choisie avant d'ouvrir (exemples de l'écran vide, menu « + »). */
    preset?: ProjectKind | null;
    accounts?: Account[];
    /** Argent déjà réservé par compte, pour dire ce qui reste libre. */
    reserved?: Record<string, number>;
    onSaved: () => void;
    onClose: () => void;
  } = $props();

  const KINDS: { kind: ProjectKind; label: string; hint: string }[] = [
    { kind: "voyage", label: "Voyage", hint: "Voyage au Japon" },
    { kind: "voiture", label: "Voiture", hint: "Nouvelle voiture" },
    { kind: "apport", label: "Apport immobilier", hint: "Apport maison" },
    { kind: "travaux", label: "Travaux", hint: "Rénovation cuisine" },
    { kind: "mariage", label: "Mariage ou pacs", hint: "Mariage" },
    { kind: "naissance", label: "Naissance", hint: "Arrivée de bébé" },
    { kind: "etudes", label: "Études", hint: "Études des enfants" },
    { kind: "equipement", label: "Équipement", hint: "Ordinateur" },
    { kind: "autre", label: "Autre", hint: "Mon projet" },
  ];

  // La fenêtre travaille sur une copie : le projet ouvert ne change pas pendant la saisie.
  const init = untrack(() => project);
  const editing = init !== null && init.id > 0;
  let name = $state(init?.name ?? "");
  let kind = $state<ProjectKind>(init?.kind ?? untrack(() => preset) ?? "autre");
  let target = $state(init ? amountField(init.target_cents) : "");
  let date = $state(init?.target_date ?? "");
  let funding = $state<"whole" | "part" | "none">(init?.account_id ? (init.whole_account ? "whole" : "part") : "none");
  let accountId = $state<number | null>(init?.account_id ?? null);
  let saved = $state(init && !init.whole_account && init.saved_cents ? amountField(init.saved_cents) : "");
  let monthly = $state(init?.monthly_cents ? amountField(init.monthly_cents) : "");
  let personId = $state<number | null>(init?.person_id ?? null);
  let note = $state(init?.note ?? "");
  let error = $state("");
  let busy = $state(false);
  let checks = $state<string[]>([]);
  let nameInput = $state<HTMLInputElement>();
  let confirmDelete = $state(false);

  const usable = $derived(accounts.filter((a) => !a.archived && a.kind !== "credit" && a.kind !== "immobilier"));
  const household = $derived(people.list.filter((p) => p.in_household && !p.archived));
  const placeholder = $derived(KINDS.find((k) => k.kind === kind)?.hint ?? "Mon projet");

  // Valeur actuelle du compte choisi (dernière valeur connue).
  let accountValue = $state<number | null>(null);
  $effect(() => {
    const id = accountId;
    if (id === null || funding === "none") {
      accountValue = null;
      return;
    }
    api.listValuations(id).then((v) => (accountValue = v.length ? v[0].value_cents : null)).catch(() => (accountValue = null));
  });
  /** Déjà réservé par d'autres projets sur ce compte. */
  const reservedElsewhere = $derived.by(() => {
    if (accountId === null) return 0;
    const all = reserved[String(accountId)] ?? 0;
    const mine = init && init.account_id === accountId && !init.done_on ? (init.whole_account ? all : init.saved_cents) : 0;
    return Math.max(0, all - mine);
  });

  const targetCents = $derived(parseAmount(target));
  const savedCents = $derived(funding === "whole" ? (accountValue ?? 0) : parseAmount(saved) ?? 0);
  const monthlyCents = $derived(monthly.trim() ? parseAmount(monthly) : null);

  /** Mois pleins jusqu'à la date. */
  function monthsUntil(iso: string): number {
    const a = new Date(today() + "T00:00:00");
    const b = new Date(iso + "T00:00:00");
    let m = (b.getFullYear() - a.getFullYear()) * 12 + b.getMonth() - a.getMonth();
    if (b.getDate() < a.getDate()) m -= 1;
    return Math.max(0, m);
  }
  const remaining = $derived(Math.max(0, (targetCents ?? 0) - savedCents));
  const monthsLeft = $derived(date ? monthsUntil(date) : null);
  const needed = $derived(monthsLeft === null || !targetCents ? null : Math.ceil(remaining / Math.max(1, monthsLeft) / 100) * 100);

  const draft = (): Project => ({
    id: init?.id ?? 0,
    name: name.trim() || placeholder,
    kind,
    target_cents: targetCents ?? 0,
    target_date: date || null,
    account_id: funding === "none" ? null : accountId,
    whole_account: funding === "whole",
    saved_cents: funding === "whole" ? 0 : (parseAmount(saved) ?? 0),
    monthly_cents: monthlyCents && monthlyCents > 0 ? monthlyCents : null,
    person_id: personId,
    note: note.trim(),
    created_on: init?.created_on ?? null,
    done_on: init?.done_on ?? null,
  });

  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const p = draft();
    clearTimeout(timer);
    timer = setTimeout(() => api.projectChecks(p).then((c) => (checks = c.filter((x) => !x.startsWith("Donne un nom")))).catch(() => {}), 250);
  });

  // Brouillon (gardé si la fenêtre est fermée avant la fin).
  const fields = () => ({ name, kind, target, date, funding, accountId, saved, monthly, personId, note });
  type Fields = ReturnType<typeof fields>;
  let pristine: Fields | null = null;
  const keeper = new DraftKeeper<Fields>({
    kind: `project:${init?.id || "new"}`,
    title: () => (editing ? `Modification du projet « ${init!.name} »` : `Nouveau projet · ${name.trim() || placeholder}`),
    summary: () => (target.trim() ? `${target.trim()} €${date ? ` pour le ${date.split("-").reverse().join("/")}` : ""}` : "Saisie commencée"),
    data: fields,
  });
  function restore(d: Fields) {
    ({ name, kind, target, date, funding, accountId, saved, monthly, personId, note } = d);
  }
  async function startOver() {
    await keeper.discard();
    if (pristine) restore(structuredClone(pristine));
    keeper.start();
  }

  onMount(async () => {
    nameInput?.focus();
    if (!people.list.length) await loadPersons();
    pristine = $state.snapshot(fields()) as Fields;
    const d = await keeper.load();
    if (d) restore(d.data);
  });

  function pickKind(k: ProjectKind) {
    kind = k;
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    if (targetCents === null || targetCents <= 0) {
      error = "Indique le montant à réunir, par exemple 3 000.";
      return;
    }
    if (funding !== "none" && accountId === null) {
      error = "Choisis le compte qui porte l'argent du projet, ou « Pas de compte précis ».";
      return;
    }
    if (parseAmount(saved) === null || (monthly.trim() && parseAmount(monthly) === null)) {
      error = "Montant illisible : écris par exemple 1 500 ou 1 500,50.";
      return;
    }
    busy = true;
    try {
      await api.saveProject(draft());
      await keeper.finish();
      onSaved();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = false;
    }
  }

  async function remove() {
    if (!init) return;
    busy = true;
    try {
      await api.deleteProject(init.id);
      await keeper.finish();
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
    <h2>{editing ? "Modifier le projet" : "Nouveau projet"}</h2>

    <div class="field">
      <span>C'est pour…</span>
      <div class="chips" role="radiogroup" aria-label="Sorte de projet">
        {#each KINDS as k}
          <button type="button" class="chip" class:on={kind === k.kind} role="radio" aria-checked={kind === k.kind} onclick={() => pickKind(k.kind)}>{k.label}</button>
        {/each}
      </div>
    </div>

    <label class="field">
      <span>Nom <Help entry={PROJECT_HELP.name} /></span>
      <input class="input" bind:value={name} bind:this={nameInput} placeholder={placeholder} />
      {#if !name.trim()}<small class="suggest">Laissé vide, il s'appellera « {placeholder} ».</small>{/if}
    </label>

    <div class="row">
      <label class="field">
        <span class="req">Montant à réunir <Help entry={PROJECT_HELP.target} /></span>
        <span class="money"><input class="input" bind:value={target} inputmode="decimal" placeholder="3 000"
          onblur={() => { const c = parseAmount(target); if (c) target = amountField(c); }} /></span>
        {#if kind === "apport"}<small class="suggest">Repère : au moins les frais de notaire et de garantie, 8 à 10 % du prix dans l'ancien.</small>{/if}
      </label>
      <label class="field">
        <span>Pour quand ? <em class="opt">facultatif</em> <Help entry={PROJECT_HELP.date} /></span>
        <DateField min={today()} bind:value={date} />
      </label>
    </div>

    <fieldset class="field">
      <legend>Où est l'argent du projet ? <Help entry={PROJECT_HELP.funding} /></legend>
      <label class="radio"><input type="radio" bind:group={funding} value="whole" /> Un compte qui lui est dédié en entier</label>
      <label class="radio"><input type="radio" bind:group={funding} value="part" /> Une part d'un compte que je partage</label>
      <label class="radio"><input type="radio" bind:group={funding} value="none" /> Pas de compte précis</label>
      {#if funding !== "none"}
        {#if usable.length}
          <select class="input" bind:value={accountId} aria-label="Compte du projet">
            <option value={null} disabled>Choisis le compte…</option>
            {#each usable as a}<option value={a.id}>{a.name}{a.name !== KIND_LABELS[a.kind] ? ` · ${KIND_LABELS[a.kind]}` : ""}</option>{/each}
          </select>
          {#if accountValue !== null}
            <small class="suggest">
              {funding === "whole" ? `Il contient ${money0(accountValue)} : c'est ce qui est déjà réuni.` : `Il contient ${money0(accountValue)}${reservedElsewhere ? `, dont ${money0(reservedElsewhere)} déjà réservés à d'autres projets` : ""}.`}
            </small>
          {/if}
        {:else}
          <small class="suggest">Aucun compte enregistré : choisis « Pas de compte précis » ou ajoute d'abord ton livret dans Patrimoine.</small>
        {/if}
      {/if}
    </fieldset>

    <div class="row">
      {#if funding !== "whole"}
        <label class="field">
          <span>{funding === "part" ? "Part réservée au projet" : "Déjà mis de côté"} <Help entry={PROJECT_HELP.saved} /></span>
          <span class="money"><input class="input" bind:value={saved} inputmode="decimal" placeholder="0"
            onblur={() => { const c = parseAmount(saved); if (c) saved = amountField(c); }} /></span>
          {#if funding === "part" && accountValue !== null && (parseAmount(saved) ?? 0) + reservedElsewhere > accountValue}
            <small class="field-warn">Plus que ce que contient le compte ({money0(Math.max(0, accountValue - reservedElsewhere))} encore libres).</small>
          {/if}
        </label>
      {/if}
      <label class="field">
        <span>Effort par mois <em class="opt">facultatif</em> <Help entry={PROJECT_HELP.monthly} /></span>
        <span class="money"><input class="input" bind:value={monthly} inputmode="decimal" placeholder={needed !== null ? amountField(needed) : "200"}
          onblur={() => { const c = parseAmount(monthly); if (c) monthly = amountField(c); }} /></span>
        {#if needed !== null && remaining > 0}
          <small class="suggest">
            Il manque {money0(remaining)} : {money0(needed)} par mois pendant {monthsLeft} mois tiennent la date.
            {#if monthlyCents && monthlyCents > 0 && monthlyCents < needed}<b class="late">Avec {money0(monthlyCents)}, la date ne sera pas tenue.</b>{/if}
          </small>
        {:else if needed !== null && remaining === 0 && targetCents}
          <small class="suggest">Le montant est déjà réuni.</small>
        {:else if !date && monthlyCents && remaining > 0}
          <small class="suggest">À ce rythme, il faut {Math.ceil(remaining / monthlyCents)} mois.</small>
        {/if}
      </label>
    </div>

    {#if household.length > 1}
      <label class="field">
        <span>Pour qui ? <Help entry={PROJECT_HELP.person} /></span>
        <select class="input" bind:value={personId}>
          <option value={null}>Tout le foyer</option>
          {#each household as p}<option value={p.id}>{p.name}</option>{/each}
        </select>
      </label>
    {/if}

    <label class="field">
      <span>Note <em class="opt">facultatif</em></span>
      <input class="input" bind:value={note} placeholder="Ex. devis du garage, dates de vacances…" />
    </label>

    {#each checks as c}<small class="field-warn">{c}</small>{/each}
    {#if error}<p class="error">{error}</p>{/if}

    <div class="actions">
      {#if editing}
        <div class="left">
          {#if confirmDelete}
            <span class="small">Supprimer ce projet ? L'argent reste sur ton compte.</span>
            <button type="button" class="btn danger" disabled={busy} onclick={remove}>Supprimer</button>
            <button type="button" class="btn ghost" onclick={() => (confirmDelete = false)}>Non</button>
          {:else}
            <button type="button" class="btn ghost danger" onclick={() => (confirmDelete = true)}>Supprimer</button>
          {/if}
        </div>
      {/if}
      <SavedBadge keeper={keeper as DraftKeeper<unknown>} onDiscard={startOver} />
      <button type="button" class="btn ghost" onclick={onClose}>Fermer</button>
      <button class="btn primary" disabled={busy}>{editing ? "Enregistrer" : "Créer le projet"}</button>
    </div>
  </form>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.5); display: grid; place-items: center; z-index: 20; }
  .modal { width: 620px; max-height: 92vh; overflow: auto; display: flex; flex-direction: column; gap: 16px; box-shadow: var(--shadow); }
  h2 { margin: 0; }
  .row { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; align-items: start; }
  .opt { font-style: normal; color: var(--text-muted); margin-left: 4px; }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip { border: 1px solid var(--border); background: var(--surface-2); color: var(--text-primary); border-radius: 999px; padding: 4px 12px; font: inherit; font-size: 13px; cursor: pointer; }
  .chip.on { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 15%, transparent); }
  fieldset { border: 0; padding: 0; margin: 0; }
  legend { color: var(--text-secondary); font-size: 13px; margin-bottom: 6px; padding: 0; }
  .radio { display: flex; gap: 8px; align-items: center; font-size: 14px; }
  .late { color: var(--warn); font-weight: 600; }
  .actions { display: flex; align-items: center; justify-content: flex-end; gap: 8px; flex-wrap: wrap; }
  .left { display: flex; align-items: center; gap: 8px; margin-right: auto; }
  .small { font-size: 13px; }
  .error { color: var(--bad); margin: 0; }
</style>
