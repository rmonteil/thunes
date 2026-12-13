<script lang="ts">
  // Entry of a recurring expense (property tax, insurance…): amount, frequency,
  // next due date, where the envelope waits. The preview (today's envelope, effort
  // per month) comes from the single engine `projects::provision_status`.
  import { onMount, untrack } from "svelte";
  import DateField from "./DateField.svelte";
  import Seg from "./Seg.svelte";
  import Help from "./Help.svelte";
  import Autocomplete from "./Autocomplete.svelte";
  import SavedBadge from "./SavedBadge.svelte";
  import { backdrop } from "./backdrop";
  import { api, errorMessage, type Account, type Project, type ProjectStatus, type ProvisionSchedule } from "./api";
  import { KIND_LABELS, amountField, money0, parseAmount } from "./format";
  import { PROVISION_HELP } from "./help";
  import { loadPersons, people } from "./scope.svelte";
  import { DraftKeeper } from "./drafts.svelte";

  let {
    project = null,
    preset = null,
    accounts = [],
    schedules = [],
    onSaved,
    onClose,
  }: {
    project?: Project | null;
    /** Standing order to set aside for, or suggested name (empty-screen examples). */
    preset?: { schedule?: ProvisionSchedule; name?: string; period?: number } | null;
    accounts?: Account[];
    /** Infrequent standing orders not yet set aside for. */
    schedules?: ProvisionSchedule[];
    onSaved: () => void;
    onClose: () => void;
  } = $props();

  const PERIODS = [
    { value: 1, label: "Mois" },
    { value: 2, label: "2 mois" },
    { value: 3, label: "Trimestre" },
    { value: 4, label: "4 mois" },
    { value: 6, label: "Semestre" },
    { value: 12, label: "Année" },
  ];
  const NAMES = ["Taxe foncière", "Taxe d'habitation (résidence secondaire)", "Assurance auto", "Assurance habitation", "Assurance emprunteur", "Mutuelle", "Impôt sur le revenu (solde)", "Entretien de la chaudière", "Révision de la voiture", "Contrôle technique", "Cotisation de la carte bancaire", "Abonnement annuel", "Frais de scolarité", "Cotisation foncière des entreprises (CFE)", "Charges de copropriété"];

  const init = untrack(() => project);
  const pre = untrack(() => preset);
  const editing = init !== null && init.id > 0;
  let name = $state(init?.name ?? pre?.schedule?.label ?? pre?.name ?? "");
  let amount = $state(init?.target_cents ? amountField(init.target_cents) : pre?.schedule ? amountField(pre.schedule.amount_cents) : "");
  let period = $state<number>(init?.period_months || pre?.schedule?.period_months || pre?.period || 12);
  let due = $state(init?.target_date ?? pre?.schedule?.next_due ?? "");
  let accountId = $state<number | null>(init?.account_id ?? null);
  let standingId = $state<number | null>(init?.standing_id ?? pre?.schedule?.id ?? null);
  let personId = $state<number | null>(init?.person_id ?? null);
  let note = $state(init?.note ?? "");
  let error = $state("");
  let busy = $state(false);
  let checks = $state<string[]>([]);
  let preview = $state<ProjectStatus | null>(null);
  let confirmDelete = $state(false);

  /** The envelope waits on an available account: current account or livret. */
  const usable = $derived(accounts.filter((a) => !a.archived && (a.kind === "compte_courant" || ["livret_a", "ldds", "lep", "livret_jeune", "cel", "autre_livret"].includes(a.kind))));
  const household = $derived(people.list.filter((p) => p.in_household && !p.archived));
  const linked = $derived(standingId !== null);
  const linkable = $derived(schedules.filter((s) => s.id !== init?.standing_id));

  const draft = (): Project => ({
    id: init?.id ?? 0,
    name: name.trim() || "Dépense qui revient",
    kind: "provision",
    target_cents: parseAmount(amount) ?? 0,
    target_date: due || null,
    account_id: accountId,
    whole_account: false,
    saved_cents: 0,
    monthly_cents: null,
    person_id: personId,
    note: note.trim(),
    created_on: init?.created_on ?? null,
    done_on: init?.done_on ?? null,
    period_months: period,
    standing_id: standingId,
  });

  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const p = draft();
    clearTimeout(timer);
    timer = setTimeout(() => {
      api.projectChecks(p).then((c) => (checks = c.filter((x) => !x.startsWith("Donne un nom")))).catch(() => {});
      api.provisionPreview(p).then((s) => (preview = s)).catch(() => (preview = null));
    }, 250);
  });

  function pickSchedule(id: number | null) {
    standingId = id;
    const s = schedules.find((x) => x.id === id);
    if (!s) return;
    if (!name.trim()) name = s.label;
    amount = amountField(s.amount_cents);
    period = s.period_months;
    if (s.next_due) due = s.next_due;
  }

  const fields = () => ({ name, amount, period, due, accountId, standingId, personId, note });
  type Fields = ReturnType<typeof fields>;
  let pristine: Fields | null = null;
  const keeper = new DraftKeeper<Fields>({
    kind: `provision:${init?.id || "new"}`,
    title: () => (editing ? `Modification de « ${init!.name} »` : `Nouvelle dépense qui revient · ${name.trim() || "sans nom"}`),
    summary: () => (amount.trim() ? `${amount.trim()} € ${PERIODS.find((p) => p.value === period)?.label.toLowerCase() ?? ""}` : "Saisie commencée"),
    data: fields,
  });
  function restore(d: Fields) {
    ({ name, amount, period, due, accountId, standingId, personId, note } = d);
  }
  async function startOver() {
    await keeper.discard();
    if (pristine) restore(structuredClone(pristine));
    keeper.start();
  }

  onMount(async () => {
    if (!people.list.length) await loadPersons();
    pristine = $state.snapshot(fields()) as Fields;
    const d = await keeper.load();
    if (d) restore(d.data);
  });

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    if (!linked) {
      const c = parseAmount(amount);
      if (c === null || c <= 0) {
        error = "Indique le montant de chaque échéance, par exemple 1 200.";
        return;
      }
      if (!due) {
        error = "Indique la date de la prochaine échéance.";
        return;
      }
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

  const dateFr = (iso: string) => {
    const [y, m, d] = iso.split("-").map(Number);
    return new Date(y, m - 1, d).toLocaleDateString("fr-FR", { day: "numeric", month: "long", year: "numeric" });
  };
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" use:backdrop={onClose}>
  <form class="card modal" onsubmit={submit}>
    <h2>{editing ? "Modifier la dépense qui revient" : "Nouvelle dépense qui revient"} <Help entry={PROVISION_HELP.provisions} /></h2>

    {#if linkable.length || init?.standing_id}
      <label class="field">
        <span>Opération permanente liée <em class="opt">facultatif</em> <Help entry={PROVISION_HELP.standing} /></span>
        <select class="input" value={standingId} onchange={(e) => pickSchedule((e.currentTarget as HTMLSelectElement).value === "" ? null : Number((e.currentTarget as HTMLSelectElement).value))}>
          <option value="">Aucune, je saisis le montant et la date</option>
          {#if init?.standing_id}<option value={init.standing_id}>Celle déjà liée{preview && preview.project.standing_id === init.standing_id ? ` (${money0(preview.project.target_cents)})` : ""}</option>{/if}
          {#each linkable as s}<option value={s.id}>{s.label} · {money0(s.amount_cents)}</option>{/each}
        </select>
        {#if linked}<small class="suggest">Le montant, le rythme et la date viennent de l'opération permanente : modifie-la dans Budget pour les changer.</small>{/if}
      </label>
    {/if}

    <label class="field">
      <span>Nom <Help entry={PROVISION_HELP.name} /></span>
      <Autocomplete bind:value={name} options={NAMES.map((n) => ({ label: n }))} placeholder="Taxe foncière" autofocus={!linked} />
    </label>

    {#if !linked}
      <div class="row">
        <label class="field">
          <span class="req">Montant de chaque échéance <Help entry={PROVISION_HELP.amount} /></span>
          <span class="money"><input class="input" bind:value={amount} inputmode="decimal" placeholder="1 200"
            onblur={() => { const c = parseAmount(amount); if (c) amount = amountField(c); }} /></span>
        </label>
        <label class="field">
          <span class="req">Prochaine échéance <Help entry={PROVISION_HELP.due} /></span>
          <DateField bind:value={due} />
        </label>
      </div>
      <div class="field">
        <span>Tous les combien ? <Help entry={PROVISION_HELP.period} /></span>
        <Seg label="Rythme de la dépense" options={PERIODS} bind:value={period} />
      </div>
    {/if}

    <label class="field">
      <span>Où attend l'enveloppe ? <Help entry={PROVISION_HELP.account} /></span>
      <select class="input" bind:value={accountId}>
        <option value={null}>Sur mes comptes courants</option>
        {#each usable as a}<option value={a.id}>{a.name}{a.name !== KIND_LABELS[a.kind] ? ` · ${KIND_LABELS[a.kind]}` : ""}</option>{/each}
      </select>
    </label>

    {#if preview && preview.state === "provision" && preview.project.target_cents > 0 && preview.project.target_date}
      <p class="preview">
        Mets <b>{money0(preview.planned_monthly_cents)}</b> de côté par mois.
        Prochaine échéance le {dateFr(preview.project.target_date)} :
        l'enveloppe devrait déjà contenir <b>{money0(preview.saved_cents)}</b> <Help entry={PROVISION_HELP.envelope} />.
      </p>
    {/if}
    {#if preview}{#each preview.notes.filter((n) => !checks.some((c) => c.startsWith("Indique la date")) || !n.text.startsWith("Indique la date")) as n}<small class={n.level === "warning" ? "field-warn" : "suggest"}>{n.text}</small>{/each}{/if}

    {#if household.length > 1}
      <label class="field">
        <span>Pour qui ?</span>
        <select class="input" bind:value={personId}>
          <option value={null}>Tout le foyer</option>
          {#each household as p}<option value={p.id}>{p.name}</option>{/each}
        </select>
      </label>
    {/if}

    <label class="field">
      <span>Note <em class="opt">facultatif</em></span>
      <input class="input" bind:value={note} placeholder="Ex. numéro de contrat, référence de l'avis…" />
    </label>

    {#each checks as c}<small class="field-warn">{c}</small>{/each}
    {#if error}<p class="error">{error}</p>{/if}

    <div class="actions">
      {#if editing}
        <div class="left">
          {#if confirmDelete}
            <span class="small">Supprimer cette dépense ? Son enveloppe disparaît, l'argent reste sur ton compte.</span>
            <button type="button" class="btn danger" disabled={busy} onclick={remove}>Supprimer</button>
            <button type="button" class="btn ghost" onclick={() => (confirmDelete = false)}>Non</button>
          {:else}
            <button type="button" class="btn ghost danger" onclick={() => (confirmDelete = true)}>Supprimer</button>
          {/if}
        </div>
      {/if}
      <SavedBadge keeper={keeper as DraftKeeper<unknown>} onDiscard={startOver} />
      <button type="button" class="btn ghost" onclick={onClose}>Fermer</button>
      <button class="btn primary" disabled={busy}>{editing ? "Enregistrer" : "Créer l'enveloppe"}</button>
    </div>
  </form>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.5); display: grid; place-items: center; z-index: 20; }
  .modal { width: min(600px, 100%); max-height: 92vh; overflow: auto; display: flex; flex-direction: column; gap: 16px; box-shadow: var(--shadow); }
  h2 { margin: 0; display: flex; align-items: center; gap: 6px; }
  .row { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 12px; align-items: start; }
  .opt { font-style: normal; color: var(--text-muted); margin-left: 4px; }
  .preview { margin: 0; padding: 10px 12px; border-radius: 8px; background: var(--surface-2); font-size: 14px; line-height: 1.5; }
  .actions { display: flex; align-items: center; justify-content: flex-end; gap: 8px; flex-wrap: wrap; }
  .left { display: flex; align-items: center; gap: 8px; margin-right: auto; }
  .small { font-size: 13px; }
  .error { color: var(--bad); margin: 0; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .row { grid-template-columns: minmax(0, 1fr); }
  }
</style>
