<script lang="ts">
  // Personnes du foyer (et tiers), leur patrimoine, et la transmission (donations, abattements).
  import { onMount } from "svelte";
  import {
    api, errorMessage,
    type Account, type AllowanceStatus, type Dashboard, type Donation, type DonationKind,
    type GiftPlan, type Kinship, type NewPerson, type Person, type Relation,
  } from "./api";
  import Avatar from "./Avatar.svelte";
  import LifeInsurance from "./LifeInsurance.svelte";
  import { go } from "./nav.svelte";
  import { date, money0, parseEuros, percent, shareOf, today } from "./format";
  import {
    RELATION_LABELS, RIGHT_LABELS, ageOf, loadPersons, people, personById, personColor, usufructRate,
  } from "./scope.svelte";

  /** `personnes` : la liste du foyer (Réglages) ; `transmission` : abattements et donations. */
  let {
    accounts,
    onChanged,
    mode = "personnes",
  }: { accounts: Account[]; onChanged: () => void; mode?: "personnes" | "transmission" } = $props();

  const KIND_LABELS: Record<DonationKind, string> = {
    donation_partage: "Donation-partage",
    donation_simple: "Donation simple",
    don_manuel: "Don manuel",
    don_familial_argent: "Don familial de sommes d'argent",
    don_logement: "Don pour un logement neuf / travaux",
    present_usage: "Présent d'usage",
  };
  const KINSHIP_LABELS: Record<Kinship, string> = {
    ligne_directe: "Parent → enfant",
    petit_enfant: "Grand-parent → petit-enfant",
    arriere_petit_enfant: "Arrière-petit-enfant",
    epoux: "Époux / PACS",
    frere_soeur: "Frère / sœur",
    neveu_niece: "Neveu / nièce",
    autre: "Autre",
  };

  let byPerson = $state<Dashboard["by_person"]>([]);
  let donations = $state<Donation[]>([]);
  let allowances = $state<AllowanceStatus[]>([]);
  /** Couples parent → enfant sans donation : abattement entier disponible. */
  let fresh = $state<AllowanceStatus[]>([]);
  let error = $state("");
  /** Recharge l'estimation au décès quand une donation change (rappel fiscal). */
  let lifeKey = $state(0);

  let editing = $state<{ id: number | null; form: NewPerson } | null>(null);
  let gift = $state<{ d: Donation; value: string; full: string; paid: string } | null>(null);

  // simulateur
  let simDonor = $state<number | null>(null);
  let simDonee = $state<number | null>(null);
  let simKind = $state<DonationKind>("don_manuel");
  let simAmount = $state("");
  let simResult = $state<GiftPlan | null>(null);

  const active = $derived(people.list.filter((p) => !p.archived));
  const archived = $derived(people.list.filter((p) => p.archived));
  const valueOf = (id: number) => byPerson.find((s) => s.key === id)?.value_cents ?? 0;
  const total = $derived(byPerson.reduce((s, x) => s + x.value_cents, 0));

  function guessKinship(donor?: Person, donee?: Person): Kinship {
    if (!donor || !donee) return "autre";
    const parent = (a: Relation, b: Relation) =>
      ((a === "moi" || a === "conjoint") && b === "enfant") || (a === "parent" && (b === "moi" || b === "conjoint"));
    if (parent(donor.relation, donee.relation)) return "ligne_directe";
    if (donor.relation === "parent" && donee.relation === "enfant") return "petit_enfant";
    if ((donor.relation === "moi" && donee.relation === "conjoint") || (donor.relation === "conjoint" && donee.relation === "moi"))
      return "epoux";
    return "autre";
  }

  async function load() {
    try {
      await loadPersons();
      const all = people.list.map((p) => p.id);
      const [db, report] = await Promise.all([
        api.dashboard({ persons: all, categories: [] }),
        api.transmissionReport(),
      ]);
      byPerson = db.by_person;
      donations = report.donations;
      lifeKey++;
      allowances = report.allowances;
      // parents du foyer → enfants sans donation enregistrée
      const parents = people.list.filter((p) => !p.archived && (p.relation === "moi" || p.relation === "conjoint"));
      const kids = people.list.filter((p) => !p.archived && p.relation === "enfant");
      const missing = parents.flatMap((d) =>
        kids
          .filter((k) => !allowances.some((a) => a.donor_id === d.id && a.donee_id === k.id))
          .map((k) => [d.id, k.id] as const),
      );
      fresh = (
        await Promise.all(missing.map(([d, k]) => api.simulateGift(d, k, "ligne_directe", "don_manuel", 0)))
      ).map((g) => g.status);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(load);

  function newPerson() {
    editing = {
      id: null,
      form: { name: "", relation: "enfant", birth_date: null, color: null, in_household: true, archived: false },
    };
  }

  function edit(p: Person) {
    editing = {
      id: p.id,
      form: {
        name: p.name, relation: p.relation, birth_date: p.birth_date, color: p.color ?? personColor(p),
        in_household: p.in_household, archived: p.archived,
      },
    };
  }

  async function savePerson(e: SubmitEvent) {
    e.preventDefault();
    if (!editing) return;
    error = "";
    try {
      const f = { ...editing.form, birth_date: editing.form.birth_date || null };
      if (editing.id === null) await api.createPerson(f);
      else await api.updatePerson(editing.id, f);
      editing = null;
      await load();
      onChanged();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  async function removePerson() {
    if (!editing?.id) return;
    error = "";
    try {
      await api.deletePerson(editing.id);
      editing = null;
      await load();
      onChanged();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  const euros = (c: number | null | undefined) => (c ? (c / 100).toString().replace(".", ",") : "");

  function newGift(donorId?: number, doneeId?: number) {
    const me = people.list.find((p) => p.relation === "moi");
    const donor = donorId ?? me?.id ?? active[0]?.id ?? 0;
    const donee = doneeId ?? active.find((p) => p.relation === "enfant")?.id ?? active.find((p) => p.id !== donor)?.id ?? 0;
    gift = {
      d: {
        id: 0, date: today(), donor_id: donor, donee_id: donee, kind: "donation_partage",
        kinship: guessKinship(personById(donor), personById(donee)), value_cents: 0,
        right: "pleine_propriete", account_id: null, duties_paid_cents: null, note: "",
      },
      value: "", full: "", paid: "",
    };
  }

  function editGift(d: Donation) {
    gift = { d: { ...d }, value: euros(d.value_cents), full: "", paid: euros(d.duties_paid_cents) };
  }

  /** Âge du donateur à la date de la donation, pour le barème de l'usufruit. */
  const donorAgeAtGift = $derived.by(() => {
    if (!gift) return null;
    const b = personById(gift.d.donor_id)?.birth_date;
    if (!b) return null;
    const bd = new Date(b + "T00:00:00");
    const gd = new Date(gift.d.date + "T00:00:00");
    let a = gd.getFullYear() - bd.getFullYear();
    if (gd.getMonth() < bd.getMonth() || (gd.getMonth() === bd.getMonth() && gd.getDate() < bd.getDate())) a--;
    return a;
  });

  function computeBare() {
    if (!gift) return;
    const full = parseEuros(gift.full);
    if (full === null || donorAgeAtGift === null) return;
    gift.value = euros(Math.round(full * (1 - usufructRate(donorAgeAtGift))));
  }

  async function saveGift(e: SubmitEvent) {
    e.preventDefault();
    if (!gift) return;
    error = "";
    const v = parseEuros(gift.value);
    if (v === null || v <= 0) return void (error = "Montant de la donation invalide.");
    const paid = gift.paid.trim() ? parseEuros(gift.paid) : null;
    try {
      await api.saveDonation({ ...gift.d, value_cents: v, duties_paid_cents: paid });
      gift = null;
      await load();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  async function removeGift() {
    if (!gift?.d.id) return;
    try {
      await api.deleteDonation(gift.d.id);
      gift = null;
      await load();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  async function simulate() {
    simResult = null;
    if (simDonor === null || simDonee === null || simDonor === simDonee) return;
    const v = parseEuros(simAmount || "0");
    if (v === null) return;
    try {
      simResult = await api.simulateGift(
        simDonor, simDonee, guessKinship(personById(simDonor), personById(simDonee)), simKind, v,
      );
    } catch (e) {
      error = errorMessage(e);
    }
  }

  $effect(() => {
    // recalcule dès qu'un paramètre change
    void [simDonor, simDonee, simKind, simAmount];
    simulate();
  });

  const pairName = (a: AllowanceStatus) => `${personById(a.donor_id)?.name ?? "?"} → ${personById(a.donee_id)?.name ?? "?"}`;
  const accountName = (id: number | null) => accounts.find((a) => a.id === id)?.name ?? "";
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") { editing = null; gift = null; } }} />

{#if error}<p class="error">{error}</p>{/if}

{#if mode === "personnes"}
<section class="people">
  {#each active as p (p.id)}
    <button class="card person" onclick={() => edit(p)}>
      <Avatar person={p} size={44} />
      <div class="who">
        <div class="name">{p.name}</div>
        <div class="muted small">
          {RELATION_LABELS[p.relation]}{ageOf(p.birth_date) !== null ? ` · ${ageOf(p.birth_date)} ans` : ""}{p.in_household ? "" : " · hors foyer"}
        </div>
      </div>
      <div class="worth">
        <div class="num">{money0(valueOf(p.id))}</div>
        {#if total > 0}<div class="muted small num">{shareOf(valueOf(p.id) / total)}</div>{/if}
      </div>
    </button>
  {/each}
  <button class="card person add" onclick={newPerson}>
    <span class="plus">+</span>
    <div class="who">
      <div class="name">Ajouter une personne</div>
      <div class="muted small">Conjoint, enfant, parent, co-indivisaire…</div>
    </div>
  </button>
</section>
<p class="muted small note">
  Les personnes servent de filtre sur tous les écrans et de titulaires des comptes. Le patrimoine de chacun est sa part économique : quote-part des comptes joints, valeur de l'usufruit ou de la
  nue-propriété selon le barème fiscal (art. 669 du CGI). Un compte sans titulaire renseigné est à toi.
  {#if archived.length}Archivées : {archived.map((p) => p.name).join(", ")}.{/if}
</p>

{:else}
<LifeInsurance {accounts} refreshKey={lifeKey} />

<section class="card">
  <div class="card-head">
    <div>
      <h3>Donations : ce que tu peux donner sans droits</h3>
      <p class="muted small">Abattements par donateur et bénéficiaire, qui se reconstituent 15 ans après chaque donation.</p>
    </div>
    <button class="btn primary" onclick={() => newGift()} disabled={active.length < 2}>+ Enregistrer une donation</button>
  </div>

  {#if allowances.length || fresh.length}
    <table>
      <thead>
        <tr>
          <th>Donateur → bénéficiaire</th>
          <th class="right">Déjà donné (15 ans)</th>
          <th class="right">Abattement restant</th>
          <th class="right">+ don d'argent</th>
          <th class="right">+ logement neuf</th>
          <th class="right">Sans droits aujourd'hui</th>
          <th class="right">Prochaine recharge</th>
        </tr>
      </thead>
      <tbody>
        {#each [...allowances, ...fresh] as a (a.donor_id + "-" + a.donee_id)}
          <tr>
            <td>
              <span class="pair">
                <Avatar person={personById(a.donor_id)} size={22} /> → <Avatar person={personById(a.donee_id)} size={22} />
                <span>{pairName(a)}</span>
              </span>
              <div class="muted small">{KINSHIP_LABELS[a.kinship]} · abattement {money0(a.allowance_cents)}</div>
            </td>
            <td class="right num">{money0(a.recalled_cents)}</td>
            <td class="right num">
              <div class="meter"><span style:width="{a.allowance_cents ? (a.allowance_left_cents / a.allowance_cents) * 100 : 0}%"></span></div>
              {money0(a.allowance_left_cents)}
            </td>
            <td class="right num" title={a.family_cash_note ?? "Don familial de sommes d'argent (art. 790 G)"}>
              {a.family_cash_left_cents ? money0(a.family_cash_left_cents) : "—"}
              {#if a.family_cash_note}<div class="small muted">non ouvert ⓘ</div>{/if}
            </td>
            <td class="right num" title="Don exonéré pour l'achat d'un logement neuf ou des travaux de rénovation énergétique, jusqu'au 31/12/2026">
              {a.housing_left_cents ? money0(a.housing_left_cents) : "—"}
            </td>
            <td class="right num strong">{money0(a.tax_free_left_cents)}</td>
            <td class="right small">
              {#if a.next_recharge}
                {date(a.next_recharge[0])}<div class="muted">+{money0(a.next_recharge[1])}</div>
              {:else}<span class="muted">—</span>{/if}
            </td>
          </tr>
          {#if a.duties_estimated_cents > 0}
            <tr class="sub"><td colspan="7" class="small">
              Droits estimés sur la période : <b class="num">{money0(a.duties_estimated_cents)}</b>
              {#if a.duties_paid_cents} · payés : {money0(a.duties_paid_cents)}{/if}
            </td></tr>
          {/if}
        {/each}
      </tbody>
    </table>
  {:else}
    <p class="muted">Ajoute tes enfants (ou d'autres proches) pour suivre ce que tu peux leur transmettre sans droits.
      <button class="btn ghost" onclick={() => go("reglages", "personnes")}>Gérer les personnes</button></p>
  {/if}
</section>

<section class="grid">
  <div class="card">
    <h3>Simuler une donation</h3>
    <div class="sim">
      <label class="field"><span>Donateur</span>
        <select class="input" bind:value={simDonor}>
          <option value={null}>—</option>
          {#each active as p}<option value={p.id}>{p.name}</option>{/each}
        </select>
      </label>
      <label class="field"><span>Bénéficiaire</span>
        <select class="input" bind:value={simDonee}>
          <option value={null}>—</option>
          {#each active.filter((p) => p.id !== simDonor) as p}<option value={p.id}>{p.name}</option>{/each}
        </select>
      </label>
      <label class="field"><span>Forme</span>
        <select class="input" bind:value={simKind}>
          {#each Object.entries(KIND_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
        </select>
      </label>
      <label class="field"><span>Montant</span>
        <input class="input num" bind:value={simAmount} placeholder="0 €" inputmode="decimal" />
      </label>
    </div>
    {#if simResult}
      <div class="sim-result">
        <div><span class="muted">Sans droits aujourd'hui</span><b class="num">{money0(simResult.status.tax_free_left_cents)}</b></div>
        <div><span class="muted">Part taxable</span><b class="num">{money0(simResult.simulation.taxable_cents)}</b></div>
        <div><span class="muted">Droits estimés</span>
          <span>
            {#if simResult.simulation.duties_cents > 0}<span class="muted small">{percent(simResult.simulation.effective_rate).replace("+", "")} du montant · </span>{/if}
            <b class="num" class:down={simResult.simulation.duties_cents > 0}>{money0(simResult.simulation.duties_cents)}</b>
          </span>
        </div>
        <div><span class="muted">Lien retenu</span><span>{KINSHIP_LABELS[simResult.status.kinship]}</span></div>
      </div>
    {/if}
    <p class="muted small">Estimation selon le barème 2026 (art. 777 et 779 du CGI). Le notaire fait foi.</p>
  </div>

  <div class="card">
    <h3>Donations enregistrées</h3>
    {#if donations.length}
      <ul class="gifts">
        {#each donations as d (d.id)}
          <li>
            <button class="gift" onclick={() => editGift(d)}>
              <span class="pair">
                <Avatar person={personById(d.donor_id)} size={20} /> → <Avatar person={personById(d.donee_id)} size={20} />
              </span>
              <span class="what">
                {KIND_LABELS[d.kind]}{d.right !== "pleine_propriete" ? ` · ${RIGHT_LABELS[d.right].toLowerCase()}` : ""}
                <span class="muted small">{date(d.date)}{d.account_id ? ` · ${accountName(d.account_id)}` : ""}</span>
              </span>
              <span class="num">{money0(d.value_cents)}</span>
            </button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="muted">Aucune donation pour l'instant.</p>
    {/if}
  </div>
</section>

{/if}

{#if editing}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={(e) => e.target === e.currentTarget && (editing = null)}>
    <form class="card modal" onsubmit={savePerson}>
      <h2>{editing.id === null ? "Nouvelle personne" : editing.form.name}</h2>
      <div class="row">
        <label class="field"><span>Prénom</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input class="input" bind:value={editing.form.name} autofocus />
        </label>
        <label class="field"><span>Lien</span>
          <select class="input" bind:value={editing.form.relation} disabled={editing.form.relation === "moi"}>
            {#each Object.entries(RELATION_LABELS) as [k, l]}
              {#if k !== "moi" || editing.form.relation === "moi"}<option value={k}>{l}</option>{/if}
            {/each}
          </select>
        </label>
      </div>
      <div class="row">
        <label class="field"><span>Date de naissance</span>
          <input class="input" type="date" bind:value={editing.form.birth_date} max={today()} />
        </label>
        <label class="field"><span>Couleur</span>
          <input class="input color" type="color" bind:value={editing.form.color} />
        </label>
      </div>
      <p class="muted small">
        La date de naissance sert à valoriser l'usufruit, à vérifier les conditions des dons d'argent (donateur de
        moins de 80 ans, bénéficiaire majeur) et, plus tard, aux projections (retraite, majorité des enfants).
      </p>
      {#if editing.form.relation !== "moi"}
        <label class="check">
          <input type="checkbox" bind:checked={editing.form.in_household} />
          Fait partie du foyer (comptée dans « Foyer »)
        </label>
        <label class="check">
          <input type="checkbox" bind:checked={editing.form.archived} />
          Archivée (n'apparaît plus dans les filtres)
        </label>
      {/if}
      <div class="actions">
        {#if editing.id !== null && editing.form.relation !== "moi"}
          <button type="button" class="btn ghost danger" onclick={removePerson}>Supprimer</button>
        {/if}
        <span class="spacer"></span>
        <button type="button" class="btn ghost" onclick={() => (editing = null)}>Annuler</button>
        <button class="btn primary" disabled={!editing.form.name.trim()}>Enregistrer</button>
      </div>
    </form>
  </div>
{/if}

{#if gift}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={(e) => e.target === e.currentTarget && (gift = null)}>
    <form class="card modal" onsubmit={saveGift}>
      <h2>{gift.d.id ? "Modifier la donation" : "Nouvelle donation"}</h2>
      <div class="row">
        <label class="field"><span>Donateur</span>
          <select class="input" bind:value={gift.d.donor_id}
            onchange={() => gift && (gift.d.kinship = guessKinship(personById(gift.d.donor_id), personById(gift.d.donee_id)))}>
            {#each people.list as p}<option value={p.id}>{p.name}</option>{/each}
          </select>
        </label>
        <label class="field"><span>Bénéficiaire</span>
          <select class="input" bind:value={gift.d.donee_id}
            onchange={() => gift && (gift.d.kinship = guessKinship(personById(gift.d.donor_id), personById(gift.d.donee_id)))}>
            {#each people.list as p}<option value={p.id}>{p.name}</option>{/each}
          </select>
        </label>
      </div>
      <div class="row">
        <label class="field"><span>Forme</span>
          <select class="input" bind:value={gift.d.kind}>
            {#each Object.entries(KIND_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
          </select>
        </label>
        <label class="field"><span>Lien de parenté</span>
          <select class="input" bind:value={gift.d.kinship}>
            {#each Object.entries(KINSHIP_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
          </select>
        </label>
      </div>
      <div class="row">
        <label class="field"><span>Date</span>
          <input class="input" type="date" bind:value={gift.d.date} max={today()} />
        </label>
        <label class="field"><span>Droit transmis</span>
          <select class="input" bind:value={gift.d.right}>
            {#each Object.entries(RIGHT_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
          </select>
        </label>
      </div>
      {#if gift.d.right === "nue_propriete"}
        <div class="row">
          <label class="field"><span>Valeur du bien entier transmis</span>
            <input class="input num" bind:value={gift.full} placeholder="0 €" inputmode="decimal" onblur={computeBare} />
          </label>
          <div class="hint-box small">
            {#if donorAgeAtGift !== null}
              Donateur de {donorAgeAtGift} ans : la nue-propriété vaut {shareOf(1 - usufructRate(donorAgeAtGift))} de la
              pleine propriété.
            {:else}
              Renseigne la date de naissance du donateur pour calculer la nue-propriété.
            {/if}
          </div>
        </div>
      {/if}
      <div class="row">
        <label class="field"><span>Valeur fiscale transmise</span>
          <input class="input num" bind:value={gift.value} placeholder="0 €" inputmode="decimal" />
        </label>
        <label class="field"><span>Droits payés (facultatif)</span>
          <input class="input num" bind:value={gift.paid} placeholder="0 €" inputmode="decimal" />
        </label>
      </div>
      <label class="field"><span>Compte ou bien concerné (facultatif)</span>
        <select class="input" bind:value={gift.d.account_id}>
          <option value={null}>—</option>
          {#each accounts as a}<option value={a.id}>{a.name}</option>{/each}
        </select>
      </label>
      <label class="field"><span>Note</span>
        <input class="input" bind:value={gift.d.note} placeholder="Ex. acte Me Dupont, réf. …" />
      </label>
      {#if gift.d.account_id && gift.d.right !== "pleine_propriete"}
        <p class="muted small">
          Pense à mettre à jour les titulaires de « {accountName(gift.d.account_id)} » (usufruit / nue-propriété) dans sa
          fiche : c'est ce qui répartit sa valeur entre les personnes.
        </p>
      {/if}
      <div class="actions">
        {#if gift.d.id}<button type="button" class="btn ghost danger" onclick={removeGift}>Supprimer</button>{/if}
        <span class="spacer"></span>
        <button type="button" class="btn ghost" onclick={() => (gift = null)}>Annuler</button>
        <button class="btn primary">Enregistrer</button>
      </div>
    </form>
  </div>
{/if}

<style>
  .people { display: grid; grid-template-columns: repeat(auto-fill, minmax(260px, 1fr)); gap: 12px; }
  .person {
    display: flex;
    align-items: center;
    gap: 12px;
    text-align: left;
    cursor: pointer;
    font: inherit;
    color: inherit;
    border: 1px solid var(--border);
  }
  .person:hover { background: var(--surface-2); }
  .person.add { border-style: dashed; background: transparent; }
  .plus {
    width: 44px; height: 44px; border-radius: 50%; display: grid; place-items: center;
    border: 1px dashed var(--border); color: var(--text-muted); font-size: 22px; flex-shrink: 0;
  }
  .who { flex: 1; min-width: 0; }
  .name { font-weight: 600; }
  .worth { text-align: right; }
  .note { margin: -8px 0 0; line-height: 1.5; }
  .small { font-size: 12px; }
  .card-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; margin-bottom: 12px; }
  .card-head p { margin: 4px 0 0; }
  h3 { font-size: 15px; margin-bottom: 4px; }
  table { width: 100%; border-collapse: collapse; }
  th { text-align: left; font-weight: 500; font-size: 12px; color: var(--text-muted); padding: 8px; border-bottom: 1px solid var(--border); }
  td { padding: 10px 8px; border-bottom: 1px solid var(--border); vertical-align: top; }
  tr.sub td { padding-top: 0; color: var(--text-secondary); }
  .right { text-align: right; }
  .strong { font-weight: 650; color: var(--good); }
  .pair { display: inline-flex; align-items: center; gap: 4px; }
  .pair span:last-child { margin-left: 6px; }
  .meter { height: 4px; background: var(--surface-3); border-radius: 2px; margin-bottom: 4px; overflow: hidden; }
  .meter span { display: block; height: 100%; background: var(--good); }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; }
  .sim { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; margin: 8px 0 12px; }
  .sim-result { display: flex; flex-direction: column; gap: 6px; padding: 12px; background: var(--surface-2); border-radius: var(--radius-sm); margin-bottom: 8px; }
  .sim-result div { display: flex; justify-content: space-between; gap: 8px; align-items: baseline; }
  .down { color: var(--bad); }
  .gifts { list-style: none; margin: 8px 0 0; padding: 0; display: flex; flex-direction: column; }
  .gift {
    width: 100%; display: grid; grid-template-columns: auto 1fr auto; gap: 12px; align-items: center;
    border: none; background: none; color: inherit; font: inherit; text-align: left; padding: 8px 4px;
    border-bottom: 1px solid var(--border); cursor: pointer;
  }
  .gift:hover { background: var(--surface-2); }
  .what { display: flex; flex-direction: column; }
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.5); display: grid; place-items: center; z-index: 20; }
  .modal { width: 560px; max-height: 92vh; overflow: auto; display: flex; flex-direction: column; gap: 14px; box-shadow: var(--shadow); }
  .row { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .check { display: flex; gap: 8px; align-items: center; color: var(--text-secondary); }
  .actions { display: flex; gap: 8px; }
  .spacer { flex: 1; }
  .color { padding: 2px 4px; }
  .hint-box { color: var(--text-secondary); align-self: end; line-height: 1.5; padding-bottom: 4px; }
  p { margin: 0; }
</style>
