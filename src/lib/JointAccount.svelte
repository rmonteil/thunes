<script lang="ts">
  import { cardsPhone } from "./cardsPhone";
  import { withAmounts } from "./discreet.svelte";
  import { parseAmount } from "./format";
  import Seg from "./Seg.svelte";
  // Joint account: each person enters their income for the month, the budget is set, and
  // the app computes each person's transfer. It also suggests the budget
  // based on the account's actual spending, after a sync.
  import { onMount, untrack } from "svelte";
  import {
    api, errorMessage,
    type Account, type JointOverview, type JointPlan, type JointSettings, type Person, type PlanInput, type SplitMode,
  } from "./api";
  import Avatar from "./Avatar.svelte";
  import ExceptionalBox from "./ExceptionalBox.svelte";
  import Help from "./Help.svelte";
  import { EXCEPTIONAL_HELP, JOINT_HELP } from "./help";
  import { openOperations } from "./nav.svelte";
  import { date, decimalField, money, money0, parseDecimal, shareOf, signedMoney } from "./format";

  let {
    accounts = [],
    persons = [],
    version = 0,
    onImport = () => {},
    onChanged = () => {},
  }: { accounts?: Account[]; persons?: Person[]; version?: number; onImport?: () => void; onChanged?: () => void } = $props();

  const MODES: { key: SplitMode; label: string; help: string }[] = [
    { key: "prorata", label: "Au prorata des revenus", help: "Chacun verse la même part de ses revenus : qui gagne 60 % des revenus du foyer paie 60 % du budget." },
    { key: "egal", label: "À parts égales", help: "Chacun verse la même somme, quels que soient ses revenus." },
    { key: "parts", label: "Parts fixes", help: "Vous fixez vous-mêmes la part de chacun (par exemple 70 / 30)." },
    { key: "reste_a_vivre", label: "Reste à vivre égal", help: "Après les virements, il reste à chacun la même somme pour lui. Le plus redistributif." },
  ];
  const monthLabel = (m: string) => new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "long", year: "numeric" });
  const lastDay = (m: string) => {
    const [y, mo] = m.split("-").map(Number);
    return `${m}-${String(new Date(y, mo, 0).getDate()).padStart(2, "0")}`;
  };
  const ROUNDINGS: [number, string][] = [[1, "au centime"], [100, "à l'euro"], [1000, "à 10 €"], [5000, "à 50 €"]];

  let ov = $state<JointOverview | null>(null);
  let draft = $state<PlanInput | null>(null);
  let preview = $state<JointPlan | null>(null);
  let previewError = $state("");
  let error = $state("");
  let saving = $state(false);
  let showSettings = $state(false);
  let settings = $state<JointSettings | null>(null);
  /** Income entered by hand for this month (otherwise: the budget's). */
  let editingIncome = $state<Set<number>>(new Set());
  let copied = $state(false);
  /** Input as saved, to know whether there are unsaved changes. */
  let savedJson = $state("");

  const personById = (id: number) => persons.find((p) => p.id === id);
  const nameOf = (id: number) => personById(id)?.name ?? "?";
  const household = $derived(persons.filter((p) => !p.archived && p.in_household));
  const accountChoices = $derived(
    accounts.filter((a) => !a.archived && a.kind !== "immobilier").sort((a, b) =>
      Number(b.kind === "compte_courant") - Number(a.kind === "compte_courant") || a.name.localeCompare(b.name),
    ),
  );

  const monthTitle = (m: string) =>
    new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "long", year: "numeric" });
  const monthShort = (m: string) =>
    new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "short", year: "2-digit" });
  function shiftMonth(m: string, n: number) {
    const [y, mo] = m.split("-").map(Number);
    const d = new Date(y, mo - 1 + n, 1);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
  }
  const euros = (cents: number) => (Math.round(cents) / 100).toString().replace(".", ",");
  const toCents = (v: string) => parseAmount(v) ?? 0;
  const pct = (x: number | null) => (x === null ? "—" : `${(x * 100).toLocaleString("fr-FR", { maximumFractionDigits: 1 })} %`);

  function apply(o: JointOverview) {
    ov = o;
    draft = structuredClone(o.draft);
    savedJson = o.plan ? JSON.stringify(o.draft) : "";
    settings = structuredClone(o.settings);
  }

  async function load(month: string | null = ov?.month ?? null) {
    try {
      apply(await api.jointOverview(month));
      error = "";
    } catch (e) {
      error = errorMessage(e);
    }
  }

  // Balances and transactions are refreshed by the global sync
  // (sidebar, every 6 h): no network call on opening.
  onMount(() => load(null));

  const dirty = $derived(!!draft && JSON.stringify(draft) !== savedJson);

  // Data changed elsewhere (sync, import…): reload, unless an entry
  // is in progress, so as not to overwrite it.
  let seenVersion = untrack(() => version);
  $effect(() => {
    if (version === seenVersion) return;
    seenVersion = version;
    if (!untrack(() => dirty)) load();
  });

  // Live preview on every change to the input.
  let previewTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    if (!draft) return;
    const snap = $state.snapshot(draft) as PlanInput;
    clearTimeout(previewTimer);
    previewTimer = setTimeout(async () => {
      try {
        preview = await api.jointPreview(snap);
        previewError = "";
      } catch (e) {
        previewError = errorMessage(e);
      }
    }, 120);
  });

  function setMode(mode: SplitMode) {
    if (!draft) return;
    draft.mode = mode;
    if (mode === "parts" && draft.participants.some((p) => p.share_bp === null)) {
      // Starting point: the preview's current shares, otherwise equal shares.
      const n = draft.participants.length;
      let left = 10000;
      draft.participants.forEach((p, i) => {
        const fromPreview = preview?.contributions.find((c) => c.person_id === p.person_id)?.share;
        const bp = i === n - 1 ? left : Math.round((fromPreview ?? 1 / n) * 100) * 100;
        p.share_bp = bp;
        left -= bp;
      });
    }
  }

  const partsTotal = $derived(draft ? draft.participants.reduce((a, p) => a + (p.share_bp ?? 0), 0) : 0);

  function toggleParticipant(id: number) {
    if (!draft) return;
    const i = draft.participants.findIndex((p) => p.person_id === id);
    if (i >= 0) draft.participants.splice(i, 1);
    else draft.participants.push({ person_id: id, income_cents: ov?.profile_incomes[id] ?? 0, share_bp: null, paid: false });
  }

  async function save() {
    if (!draft || !ov) return;
    saving = true;
    try {
      const d = $state.snapshot(draft) as PlanInput;
      // The month's choices (split, rounding, cushion) become the defaults.
      const s = $state.snapshot(ov.settings) as JointSettings;
      if (s.mode !== d.mode || s.rounding_cents !== d.rounding_cents || s.cushion_cents !== d.cushion_cents || s.deduct_balance !== d.deduct_balance) {
        await api.saveJointSettings({ ...s, mode: d.mode, rounding_cents: d.rounding_cents, cushion_cents: d.cushion_cents, deduct_balance: d.deduct_balance });
      }
      apply(await api.saveJointPlan(d, ov.recommendation?.budget_cents ?? null));
      error = "";
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      saving = false;
    }
  }

  async function remove() {
    if (!ov?.plan) return;
    try {
      apply(await api.deleteJointPlan(ov.month));
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function togglePaid(personId: number, paid: boolean) {
    if (!ov?.plan) return;
    try {
      await api.setJointPaid(ov.month, personId, paid);
      const p = draft?.participants.find((x) => x.person_id === personId);
      if (p) p.paid = paid;
      await load();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function saveSettings() {
    if (!settings) return;
    try {
      await api.saveJointSettings($state.snapshot(settings) as JointSettings);
      showSettings = false;
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Transfer day entered by hand; empty = guessed again. The entry in progress is kept. */
  async function setTransferDay(personId: number, input: HTMLInputElement) {
    if (!ov) return;
    const text = input.value.trim();
    const day = Number(text);
    if (text && !(Number.isInteger(day) && day >= 1 && day <= 31)) {
      error = "Le jour du virement doit être compris entre 1 et 31.";
      return;
    }
    const s = $state.snapshot(ov.settings) as JointSettings;
    const days = { ...(s.transfer_days ?? {}) };
    if (text) days[personId] = day;
    else delete days[personId];
    try {
      await api.saveJointSettings({ ...s, transfer_days: days });
      const fresh = await api.jointOverview(ov.month);
      ov.settings = fresh.settings;
      ov.transfer_days = fresh.transfer_days;
      if (settings) settings.transfer_days = structuredClone(fresh.settings.transfer_days);
      error = "";
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }
  const dayOf = (id: number) => ov?.transfer_days?.find((d) => d.person_id === id) ?? null;

  async function copySummary() {
    if (!preview || !ov) return;
    const p = preview;
    const lines = withAmounts(() => [
      `Compte commun — ${monthTitle(ov!.month)}`,
      `Budget : ${money0(p.budget_cents)}${p.balance_used_cents ? ` (solde déjà sur le compte : ${signedMoney(-p.balance_used_cents)})` : ""}`,
      ...p.contributions.map((c) => `• ${nameOf(c.person_id)} : ${money(c.amount_cents)}`),
      `Total à virer : ${money(p.total_cents)}`,
    ]);
    try {
      await navigator.clipboard.writeText(lines.join("\n"));
      copied = true;
      setTimeout(() => (copied = false), 2000);
    } catch {
      error = "Impossible de copier dans le presse-papiers.";
    }
  }

  const rec = $derived(ov?.recommendation ?? null);
  const delta = $derived(rec && draft ? draft.budget_cents - rec.budget_cents : 0);
  const contributionOf = (id: number) => preview?.contributions.find((c) => c.person_id === id);
  const savedContribution = (id: number) => ov?.plan?.contributions.find((c) => c.person_id === id);
  const currentActivity = $derived(ov?.activity.find((a) => a.month === ov?.month) ?? null);

</script>

<div class="wrap">
  <div class="toolbar">
    {#if ov}
      <div class="months" role="group" aria-label="Mois">
        <button class="btn ghost" aria-label="Mois précédent" onclick={() => load(shiftMonth(ov!.month, -1))}>‹</button>
        <strong class="month">{monthTitle(ov.month)}</strong>
        <button class="btn ghost" aria-label="Mois suivant" onclick={() => load(shiftMonth(ov!.month, 1))}>›</button>
      </div>
    {/if}
    <div class="sync-state">
      {#if ov?.account && !ov.account.link_id}
        <span class="muted small" title="Les chiffres viennent des relevés importés et des soldes saisis.">Compte non connecté</span>
      {/if}
    </div>
    <button class="btn" aria-expanded={showSettings} onclick={() => (showSettings = !showSettings)}>⚙ Compte et personnes</button>
  </div>

  {#if error}<p class="error">{error}</p>{/if}

  {#if showSettings && settings}
    <div class="card settings">
      <h3>Réglages du compte commun</h3>
      <div class="grid">
        <label class="field">
          <span>Compte commun</span>
          <select class="input" value={settings.account_id ?? ""} onchange={(e) => (settings!.account_id = e.currentTarget.value ? Number(e.currentTarget.value) : null)}>
            <option value="">— Aucun (pas de suivi des dépenses) —</option>
            {#each accountChoices as a}<option value={a.id}>{a.name}{a.institution ? ` · ${a.institution}` : ""}</option>{/each}
          </select>
        </label>
      </div>
      <div class="field">
        <span>Personnes qui alimentent le compte</span>
        <div class="chips">
          {#each household as p}
            <label class="chip">
              <input type="checkbox" checked={settings.persons.includes(p.id)}
                onchange={(e) => (settings!.persons = e.currentTarget.checked ? [...settings!.persons, p.id] : settings!.persons.filter((x) => x !== p.id))} />
              <Avatar person={p} size={20} /> {p.name}
            </label>
          {/each}
        </div>
      </div>
      <p class="muted small">La répartition, l'arrondi et le matelas se règlent directement dans le calcul du mois : ceux du dernier mois enregistré servent pour le suivant.</p>
      <div class="row">
        <button class="btn primary" onclick={saveSettings}>Enregistrer</button>
        <button class="btn ghost" onclick={() => { showSettings = false; settings = structuredClone($state.snapshot(ov!.settings)); }}>Annuler</button>
      </div>
    </div>
  {/if}

  {#if ov && draft}
    {#if !ov.account}
      <div class="callout">
        <span class="icon">💡</span>
        <div>
          <p>Choisis ton compte commun dans les réglages : Thunes suivra ses dépenses pour te conseiller le bon budget chaque mois.
            Sans compte, le calcul des virements fonctionne quand même.</p>
          <div class="actions"><button class="btn" onclick={() => (showSettings = true)}>Choisir le compte commun</button></div>
        </div>
      </div>
    {/if}

    <div class="cols">
      <!-- Month calculation -->
      <section class="card plan" aria-labelledby="plan-title">
        <div class="card-head">
          <h3 id="plan-title">Virements de {monthTitle(ov.month)}</h3>
          {#if ov.plan && !dirty}<span class="badge good">Enregistré</span>
          {:else if ov.plan}<span class="badge">Modifié</span>
          {:else}<span class="badge muted-badge">Brouillon</span>{/if}
        </div>

        <div class="budget">
          <label class="field grow">
            <span>Budget du mois sur le compte commun</span>
            <span class="money big-input"><input class="input" inputmode="decimal" value={euros(draft.budget_cents)}
              onchange={(e) => (draft!.budget_cents = toCents(e.currentTarget.value))} /></span>
          </label>
        </div>

        <Seg label="Répartition" options={MODES.map((m) => ({ value: m.key, label: m.label, title: m.help }))} value={draft.mode} onchange={setMode} />
        <p class="muted small help">{MODES.find((m) => m.key === draft!.mode)?.help}</p>

        <table class="tbl" use:cardsPhone>
          <thead>
            <tr>
              <th>Personne</th>
              <th class="right">Revenus du mois</th>
              {#if draft.mode === "parts"}<th class="right">Part</th>{/if}
              <th class="right">À virer</th>
              <th class="right" title="Part de ses revenus versée sur le compte commun">Effort</th>
              <th class="right" title="Revenus − virement">Reste</th>
              {#if ov.plan}<th class="center">Viré</th>{/if}
            </tr>
          </thead>
          <tbody>
            {#each draft.participants as p (p.person_id)}
              {@const c = contributionOf(p.person_id)}
              {@const saved = savedContribution(p.person_id)}
              {@const fromBudget = ov.profile_incomes[p.person_id] ?? null}
              <tr>
                <td>
                  <span class="who"><Avatar person={personById(p.person_id)} size={24} /> {nameOf(p.person_id)}
                    {#if draft.participants.length > 1}
                      <button class="remove" title="Retirer {nameOf(p.person_id)} du calcul de ce mois" aria-label="Retirer {nameOf(p.person_id)}" onclick={() => toggleParticipant(p.person_id)}>×</button>
                    {/if}
                  </span>
                </td>
                <td class="right">
                  {#if fromBudget !== null && fromBudget === p.income_cents && !editingIncome.has(p.person_id)}
                    <span class="num">{money0(p.income_cents)}</span>
                    <button class="link small" title="Revenus réguliers de ton budget prévu (Budget › Vue d'ensemble, « Modifier mon budget »). Clique pour les changer pour ce mois seulement."
                      aria-label="Changer les revenus de {nameOf(p.person_id)} pour ce mois"
                      onclick={() => (editingIncome = new Set([...editingIncome, p.person_id]))}>✎</button>
                  {:else}
                    <span class="money inline"><input class="input sm" inputmode="decimal" aria-label="Revenus de {nameOf(p.person_id)}"
                      value={euros(p.income_cents)} onchange={(e) => (p.income_cents = toCents(e.currentTarget.value))} /></span>
                    {#if fromBudget !== null && fromBudget !== p.income_cents}
                      <button class="link small" title="Revenus réguliers de ton budget prévu (Budget › Vue d'ensemble, « Modifier mon budget »)"
                        onclick={() => { p.income_cents = fromBudget; editingIncome = new Set([...editingIncome].filter((x) => x !== p.person_id)); }}>budget : {money0(fromBudget)}</button>
                    {:else if fromBudget === null}
                      <div class="muted small">à saisir dans ton budget prévu (Budget › Vue d'ensemble)</div>
                    {/if}
                  {/if}
                </td>
                {#if draft.mode === "parts"}
                  <td class="right">
                    <span class="pct inline"><input class="input sm" inputmode="decimal" aria-label="Part de {nameOf(p.person_id)}"
                      value={decimalField((p.share_bp ?? 0) / 100)}
                      onchange={(e) => { const v = parseDecimal(e.currentTarget.value); if (v !== null && v >= 0 && v <= 100) p.share_bp = Math.round(v * 100); else e.currentTarget.value = decimalField((p.share_bp ?? 0) / 100); }} /></span>
                  </td>
                {/if}
                <td class="right amount">{c ? money(c.amount_cents) : "—"}<small class="muted">{c ? shareOf(c.share) : ""}</small></td>
                <td class="right">{c ? pct(c.effort) : "—"}</td>
                <td class="right muted">{c ? money0(c.remaining_cents) : "—"}</td>
                {#if ov.plan}
                  <td class="center">
                    {#if saved?.received_on}
                      <span class="up small" title="Crédit du même montant repéré sur le compte commun">✓ reçu le {date(saved.received_on)}</span>
                    {:else if saved}
                      <input type="checkbox" aria-label="Virement de {nameOf(p.person_id)} fait" checked={saved.paid} onchange={(e) => togglePaid(p.person_id, e.currentTarget.checked)} />
                    {/if}
                  </td>
                {/if}
              </tr>
            {/each}
          </tbody>
          {#if preview}
            <tfoot>
              <tr>
                <td>Total</td>
                <td class="right muted">{money0(draft.participants.reduce((a, p) => a + p.income_cents, 0))}</td>
                {#if draft.mode === "parts"}<td class="right" class:down={partsTotal !== 10000}>{partsTotal / 100} %</td>{/if}
                <td class="right amount total">{money(preview.total_cents)}</td>
                <td colspan={ov.plan ? 3 : 2}></td>
              </tr>
            </tfoot>
          {/if}
        </table>

        <div class="people-toggle">
          {#each household.filter((h) => !draft!.participants.some((p) => p.person_id === h.id)) as h}
            <button class="btn ghost tiny" onclick={() => toggleParticipant(h.id)}>+ {h.name}</button>
          {/each}
        </div>

        {#if ov.account}
          <div class="options">
            <span class="small">Jour des virements <Help entry={JOINT_HELP.days} /></span>
            {#each draft.participants as p (p.person_id)}
              {@const d = dayOf(p.person_id)}
              <label class="inline-field">
                {nameOf(p.person_id)}, le
                <input class="input sm day" inputmode="numeric" maxlength="2" aria-label="Jour du virement de {nameOf(p.person_id)}"
                  value={d?.source === "saisi" ? d.day : ""} placeholder={d?.day ? String(d.day) : "?"}
                  onchange={(e) => setTransferDay(p.person_id, e.currentTarget)} />
                {#if !d?.day}<span class="warn small">jour à indiquer</span>
                {:else if d.source === "historique"}<span class="muted small">d'habitude</span>
                {:else if d.source === "salaire"}<span class="muted small">jour du salaire</span>{/if}
              </label>
            {/each}
          </div>
        {/if}

        <div class="options">
          <label class="check">
            <input type="checkbox" bind:checked={draft.deduct_balance} disabled={!ov.balance} />
            Tenir compte du solde déjà sur le compte
            {#if ov.balance}<span class="muted">({money0(ov.balance.cents)} au {date(ov.balance.date)})</span>{:else}<span class="muted">(solde inconnu)</span>{/if}
          </label>
          {#if draft.deduct_balance}
            <label class="inline-field">
              Matelas à garder
              <span class="money inline"><input class="input sm" inputmode="decimal" value={euros(draft.cushion_cents)} onchange={(e) => (draft!.cushion_cents = toCents(e.currentTarget.value))} /></span>
            </label>
          {/if}
          <label class="inline-field">
            Arrondi
            <select class="input sm" bind:value={draft.rounding_cents}>
              {#each ROUNDINGS as [v, l]}<option value={v}>{l}</option>{/each}
            </select>
          </label>
        </div>

        {#if preview && preview.balance_used_cents !== 0}
          <p class="small muted">
            {#if preview.balance_used_cents > 0}
              {money0(preview.balance_used_cents)} sont déjà sur le compte au-delà du matelas : il reste {money0(preview.to_transfer_cents)} à virer.
            {:else}
              Le solde est sous le matelas : {money0(-preview.balance_used_cents)} de plus à virer pour le reconstituer.
            {/if}
          </p>
        {/if}
        {#if previewError}<p class="error">{previewError}</p>{/if}

        <label class="field">
          <span>Note (facultatif)</span>
          <input class="input" placeholder="Ex. : cadeaux de Noël, assurance annuelle…" bind:value={draft.note} />
        </label>

        <div class="row">
          <button class="btn primary" disabled={saving || !!previewError || !dirty} onclick={save}>
            {ov.plan ? "Mettre à jour" : "Enregistrer le mois"}
          </button>
          <button class="btn" disabled={!preview} onclick={copySummary}>{copied ? "✓ Copié" : "Copier le récapitulatif"}</button>
          {#if ov.plan}<button class="btn ghost danger" onclick={remove}>Supprimer ce mois</button>{/if}
        </div>
      </section>

      <!-- Advice -->
      <section class="card advice" aria-labelledby="rec-title">
        <h3 id="rec-title">Budget conseillé</h3>
        {#if rec}
          <div class="rec-head">
            <span class="big num">{money0(rec.budget_cents)}</span>
            <span class="muted small">dépenses probables entre {money0(rec.low_cents)} et {money0(rec.high_cents)} · fiabilité {rec.confidence} ({rec.months_used} mois)</span>
          </div>
          <!-- The calculation, on demand (audit v19, R8). -->
          <details class="more"><summary>Comment c'est calculé</summary>
          <ul class="factors">
            {#each rec.factors as f}
              <li>
                <div class="row-between"><span>{f.label}</span><b class="num">{f.amount_cents >= 0 && f !== rec.factors[0] ? "+" : ""}{money0(f.amount_cents)}</b></div>
                <small class="muted">{f.detail}</small>
              </li>
            {/each}
          </ul>
          </details>
          {#if rec.advice.length}
            <ul class="tips">
              {#each rec.advice as a}<li>💡 {a}</li>{/each}
            </ul>
          {/if}
          {#if rec.adjusted?.length}
            <p class="small muted adjusted">
              Comptés à leur niveau habituel <Help entry={rec.adjusted.some((a) => a.capped) ? EXCEPTIONAL_HELP.capped : EXCEPTIONAL_HELP.what} /> :
              {#each rec.adjusted.slice(0, 4) as a, i (a.month)}{i ? " · " : ""}{monthLabel(a.month)} {money0(a.counted_cents)} au lieu de {money0(a.spent_cents)}{#if a.exceptional_cents > 0} (<button class="bridge small" onclick={() => openOperations({ exceptional: true, accountIds: ov?.account ? [ov.account.id] : [], from: `${a.month}-01`, to: lastDay(a.month) })}>{money0(a.exceptional_cents)} exceptionnels</button>){/if}{/each}
            </p>
          {/if}
          {#if ov.exceptional?.length}
            <ExceptionalBox items={ov.exceptional} compact onChanged={() => load()} />
          {/if}
          {#if draft && delta !== 0}
            <div class="row">
              <p class="small {delta > 0 ? 'muted' : 'warn'}">
                Ton budget est {delta > 0 ? "supérieur" : "inférieur"} de {money0(Math.abs(delta))} au conseil.
              </p>
              <button class="btn tiny" onclick={() => (draft!.budget_cents = rec!.budget_cents)}>Appliquer {money0(rec.budget_cents)}</button>
            </div>
          {:else if draft}
            <p class="small up">✓ Ton budget suit le conseil.</p>
          {/if}
        {:else if ov.account}
          <p class="muted">
            Pas encore assez d'opérations sur « {ov.account.name} » pour conseiller un budget. Il faut au moins un mois complet :
            synchronise le compte ou importe un relevé.
          </p>
          <div class="row"><button class="btn" onclick={onImport}>Importer un relevé</button></div>
        {:else}
          <p class="muted">Choisis ton compte commun dans les réglages pour obtenir un conseil basé sur vos dépenses réelles.</p>
        {/if}
        {#if currentActivity && currentActivity.partial}
          <div class="now">
            <span class="muted small">Dépensé ce mois-ci</span>
            <b class="num">{money0(currentActivity.spent_cents)}</b>
            {#if draft.budget_cents > 0}
              <div class="progress" title="{shareOf(currentActivity.spent_cents / draft.budget_cents)} du budget">
                <i class:over={currentActivity.spent_cents > draft.budget_cents} style:width="{Math.min(100, (currentActivity.spent_cents / draft.budget_cents) * 100)}%"></i>
              </div>
            {/if}
          </div>
        {/if}
      </section>
    </div>

    <!-- History: planned budget vs actual spending -->
    <section class="card">
      <h3>Historique</h3>
      {#if ov.plans.length === 0 && ov.reviews.length === 0}
        <p class="muted">Enregistre ce mois pour commencer l'historique.</p>
      {:else}
        <table class="tbl history" use:cardsPhone>
          <thead>
            <tr>
              <th>Mois</th>
              <th class="right">Budget</th>
              <th>Virements</th>
              <th class="right">Dépensé</th>
              <th class="bar-col" aria-hidden="true"></th>
              <th class="right" title="Budget − dépenses">Écart</th>
            </tr>
          </thead>
          <tbody>
            {#each ov.reviews as r (r.month)}
              {@const plan = ov.plans.find((p) => p.month === r.month)}
              <tr class:current={r.month === ov.month} onclick={() => load(r.month)} tabindex="0" onkeydown={(e) => e.key === "Enter" && load(r.month)}>
                <td>{monthTitle(r.month)}{#if r.partial}&nbsp;<small class="muted">(en cours)</small>{/if}</td>
                <td class="right num">{r.budget_cents === null ? "—" : money0(r.budget_cents)}</td>
                <td>
                  {#if plan}
                    <span class="contribs">
                      {#each plan.contributions as c}
                        <span class="contrib" title={c.received_on ? `reçu le ${date(c.received_on)}` : c.paid ? "viré" : "pas encore repéré"}>
                          <Avatar person={personById(c.person_id)} size={18} />
                          <span class="num">{money0(c.amount_cents)}</span>
                          {#if c.received_on || c.paid}<span class="up">✓</span>{/if}
                        </span>
                      {/each}
                    </span>
                  {:else}<span class="muted small">non enregistré</span>{/if}
                </td>
                <td class="right num">{ov.account ? money0(r.spent_cents) : "—"}</td>
                <td class="bar-col">
                  {#if ov.account && r.budget_cents}
                    <div class="progress" title="{shareOf(r.spent_cents / r.budget_cents)} du budget">
                      <i class:over={r.spent_cents > r.budget_cents} style:width="{Math.min(100, (r.spent_cents / r.budget_cents) * 100)}%"></i>
                    </div>
                  {/if}
                </td>
                <td class="right num" class:up={(r.gap_cents ?? 0) > 0} class:down={(r.gap_cents ?? 0) < 0}>
                  {r.gap_cents === null || r.partial ? "—" : signedMoney(r.gap_cents)}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
    </section>
  {:else if !error}
    <p class="muted">Chargement…</p>
  {/if}
</div>

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .toolbar { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
  .months { display: flex; align-items: center; gap: 4px; }
  .month { min-width: 150px; text-align: center; font-size: 16px; text-transform: capitalize; }
  .bar-col { width: 120px; }
  .sync-state { flex: 1; display: flex; align-items: center; gap: 8px; font-size: 13px; color: var(--text-secondary); }
  .tiny { padding: 2px 8px; font-size: 12px; }
  .small { font-size: 12px; }
  h3 { font-size: 15px; margin: 0 0 12px; }
  p { margin: 0 0 8px; }
  .row { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; }
  .row-between { display: flex; justify-content: space-between; gap: 8px; }
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; }
  .cols { display: grid; grid-template-columns: minmax(0, 1.6fr) minmax(280px, 1fr); gap: 16px; align-items: start; }
  @media (max-width: 1100px) { .cols { grid-template-columns: minmax(0, 1fr); } }

  .settings { display: flex; flex-direction: column; gap: 14px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(220px, 100%), 1fr)); gap: 12px; }
  .chips { display: flex; gap: 8px; flex-wrap: wrap; }
  .chip { display: inline-flex; align-items: center; gap: 6px; padding: 4px 10px 4px 6px; border: 1px solid var(--border); border-radius: 999px; cursor: pointer; font-size: 13px; }
  .check { display: inline-flex; align-items: center; gap: 8px; font-size: 13px; flex-wrap: wrap; }

  .plan { display: flex; flex-direction: column; gap: 14px; }
  .badge { font-size: 12px; padding: 2px 8px; border-radius: 999px; background: var(--surface-3); color: var(--text-secondary); }
  .badge.good { color: var(--good); background: color-mix(in srgb, var(--good) 14%, transparent); }
  .muted-badge { opacity: 0.8; }
  .budget { display: flex; gap: 16px; align-items: flex-end; flex-wrap: wrap; }
  .grow { flex: 1; min-width: 200px; }
  .big-input .input { height: 46px; font-size: 22px; font-weight: 600; }
  .help { margin-top: -6px; }

  .tbl { width: 100%; border-collapse: collapse; }
  .tbl th { text-align: left; font-weight: 500; font-size: 12px; color: var(--text-muted); padding: 6px 8px; border-bottom: 1px solid var(--border); }
  .tbl td { padding: 8px; border-bottom: 1px solid var(--border); font-size: 13px; vertical-align: middle; }
  .tbl tfoot td { border-bottom: none; font-weight: 600; }
  .tbl th.right, .right { text-align: right; }
  .tbl th.center, .center { text-align: center; }
  .who { display: inline-flex; align-items: center; gap: 8px; }
  .remove { border: none; background: none; color: var(--text-muted); cursor: pointer; font-size: 15px; padding: 0 4px; opacity: 0; }
  tr:hover .remove, .remove:focus-visible { opacity: 1; }
  .remove:hover { color: var(--bad); }
  .input.sm { height: 30px; line-height: 28px; font-size: 13px; padding: 0 8px; }
  .money.inline { display: inline-block; width: 120px; }
  .money.inline .input { padding-right: 24px; }
  .money.inline::after { right: 8px; font-size: 12px; }
  .pct { position: relative; display: inline-block; width: 76px; }
  .pct .input { text-align: right; padding-right: 22px; }
  .pct::after { content: "%"; position: absolute; right: 8px; top: 50%; transform: translateY(-50%); color: var(--text-secondary); font-size: 12px; }
  .amount { font-weight: 600; font-variant-numeric: tabular-nums; font-size: 15px; white-space: nowrap; }
  .amount small { display: block; font-weight: 400; font-size: 12px; }
  .amount.total { font-size: 16px; }
  .link { display: block; margin-left: auto; border: none; background: none; color: var(--link); cursor: pointer; padding: 2px 0 0; }
  .link:hover { text-decoration: underline; }
  .people-toggle { display: flex; gap: 4px; flex-wrap: wrap; margin-top: -8px; }
  .people-toggle:empty { display: none; }
  .options { display: flex; gap: 16px; align-items: center; flex-wrap: wrap; }
  .inline-field { display: inline-flex; align-items: center; gap: 8px; font-size: 13px; color: var(--text-secondary); }
  .inline-field select.input { width: auto; }
  .input.day { width: 44px; text-align: center; }

  .advice { display: flex; flex-direction: column; gap: 12px; }
  .advice h3 { margin: 0; }
  .rec-head { display: flex; flex-direction: column; gap: 4px; }
  .big { font-size: 30px; font-weight: 650; letter-spacing: -0.02em; }
  .factors, .tips { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 10px; }
  .factors li { display: flex; flex-direction: column; gap: 2px; font-size: 13px; padding-bottom: 8px; border-bottom: 1px dashed var(--border); }
  .tips li { font-size: 13px; line-height: 1.5; }
  .now { display: flex; flex-direction: column; gap: 4px; padding-top: 4px; }
  .now b { font-size: 18px; }
  .progress { height: 8px; background: var(--surface-3); border-radius: 4px; overflow: hidden; }
  .progress i { display: block; height: 100%; background: var(--accent); border-radius: 4px; }
  .progress i.over { background: var(--bad); }

  .history tbody tr { cursor: pointer; }
  .history tbody tr:hover, .history tbody tr:focus-visible { background: var(--surface-2); }
  .history tr.current { background: color-mix(in srgb, var(--accent) 8%, transparent); }
  .contribs { display: inline-flex; gap: 12px; flex-wrap: wrap; }
  .contrib { display: inline-flex; align-items: center; gap: 6px; }
  @media (max-width: 640px) {
    .sync-state { flex: 1 1 100%; order: 3; font-size: 12px; }
    .history th, .history td { padding-left: 3px; padding-right: 3px; }
  }
</style>
