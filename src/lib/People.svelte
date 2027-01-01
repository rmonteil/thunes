<script lang="ts">
  import DateField from "./DateField.svelte";
  import { backdrop } from "./backdrop";
  // Household members (and third parties), their net worth, and transmission (gifts, allowances).
  import { onMount, untrack } from "svelte";
  import {
    api, errorMessage,
    type Account, type AllowanceStatus, type Dashboard, type Donation, type DonationKind,
    type GiftDeed, type GiftLine, type GiftPlan, type GiftSimulation, type Kinship, type NewPerson, type Person, type Relation, type Right,
    type Union,
  } from "./api";
  import Avatar from "./Avatar.svelte";
  import PhotoPicker, { type PhotoChange } from "./PhotoPicker.svelte";
  import Help from "./Help.svelte";
  import { GIFT_HELP, PEOPLE_HELP } from "./help";
  import { UNION_HELP, UNION_LABELS } from "./union";
  import { DraftKeeper } from "./drafts.svelte";
  import SavedBadge from "./SavedBadge.svelte";
  import ResumeBanner from "./ResumeBanner.svelte";
  import { go, nav, openPerson } from "./nav.svelte";
  import { date, money0, parseDecimal, parseEuros, percent, shareOf, today } from "./format";
  import {
    HAS_SIDE, PARENT_RELATION, RELATION_GROUPS, RELATION_HINTS, RELATION_LABELS, RIGHT_LABELS, ageOf, freeColor, kinshipOf,
    loadPersons, people, personById, personColor, setPhoto, usufructRate,
  } from "./scope.svelte";

  /** `personnes`: the household list (Settings); `transmission`: allowances and gifts. */
  let {
    accounts,
    onChanged,
    mode = "personnes",
  }: { accounts: Account[]; onChanged: () => void; mode?: "personnes" | "donations" } = $props();

  const KIND_LABELS: Record<DonationKind, string> = {
    donation_partage: "Donation-partage",
    donation_simple: "Donation simple",
    don_manuel: "Don manuel",
    don_familial_argent: "Don familial de sommes d'argent",
    don_logement: "Don pour un logement neuf / travaux",
    present_usage: "Présent d'usage",
  };
  const KIND_HELP: Partial<Record<DonationKind, string>> = {
    donation_partage:
      "Acte notarié qui répartit des biens entre les enfants. Les valeurs sont figées au jour de l'acte pour le partage de la succession : pas de remise en cause si le bien prend de la valeur. La forme conseillée pour donner à plusieurs enfants.",
    donation_simple:
      "Acte notarié. À la succession, le bien est rapporté à sa valeur au jour du partage (pas de la donation) : s'il a pris de la valeur, l'équilibre entre héritiers est recalculé. Pour figer les valeurs entre enfants, préfère la donation-partage.",
    don_manuel: "Remise d'argent ou de titres, à déclarer aux impôts (formulaire 2735 ou en ligne) dans le mois.",
  };
  const KINSHIP_LABELS: Record<Kinship, string> = {
    ligne_directe: "Parent → enfant",
    petit_enfant: "Grand-parent → petit-enfant",
    arriere_petit_enfant: "Arrière-petit-enfant",
    epoux: "Époux / PACS",
    frere_soeur: "Frère / sœur",
    neveu_niece: "Neveu / nièce",
    petit_neveu: "Petit-neveu / petite-nièce",
    parent_4e_degre: "Oncle, cousin… (jusqu'au 4e degré)",
    autre: "Au-delà du 4e degré ou sans lien",
  };

  let byPerson = $state<Dashboard["by_person"]>([]);
  let donations = $state<Donation[]>([]);
  let allowances = $state<AllowanceStatus[]>([]);
  let error = $state("");
  /** Reloads the estimate on death when a gift changes (tax lookback of prior gifts). */

  let editing = $state<{ id: number | null; form: NewPerson; union: Union | ""; wasSpouse: boolean; photo: PhotoChange } | null>(null);
  // Arriving via "Ma famille change" or "Ajouter une personne": blank record open.
  $effect(() => {
    if (nav.intent !== "new_person" || mode !== "personnes") return;
    nav.intent = null;
    untrack(newPerson);
  });
  // arriving from Transmission: opens the requested record directly
  $effect(() => {
    const id = nav.editPersonFor;
    if (mode !== "personnes" || id === null || !people.list.length) return;
    nav.editPersonFor = null;
    const p = personById(id);
    if (p) untrack(() => edit(p));
  });
  let gift = $state<{ d: Donation; value: string; full: string; paid: string } | null>(null);

  // simulator
  let simDonor = $state<number | null>(null);
  let simDonee = $state<number | null>(null);
  let simKind = $state<DonationKind>("don_manuel");
  // The simulator's kinship: inferred from the people, can be corrected (grandchild, nephew…).
  let simKinship = $state<Kinship>("autre");
  $effect(() => {
    void [simDonor, simDonee, coupleUnion];
    simKinship = untrack(() => guessKinship(personById(simDonor ?? -1), personById(simDonee ?? -1)));
  });
  let simAmount = $state("");
  /** The pair whose card shows the simulator ("donor-donee"), or null: the standalone card. */
  let simInline = $state<string | null>(null);
  /** The kinship comes from the people's records; it is only shown as a select once the user corrects it. */
  let kinshipEdit = $state(false);
  const pairKey = (a: AllowanceStatus) => `${a.donor_id}-${a.donee_id}`;
  function openSim(a: AllowanceStatus) {
    if (simInline === pairKey(a)) return void (simInline = null);
    simInline = pairKey(a);
    simDonor = a.donor_id;
    simDonee = a.donee_id;
    kinshipEdit = false;
  }
  const isMinorId = (id: number) => {
    const age = ageOf(personById(id)?.birth_date ?? null);
    return age !== null && age < 18;
  };
  /** Why the money-gift envelope is closed, when the engine gives no note. */
  function cashReason(a: AllowanceStatus): string {
    if (isMinorId(a.donee_id)) return "pas avant ses 18 ans";
    return "déjà utilisé";
  }
  /** Why the housing envelope is empty: not for this kinship, or used up. */
  function housingReason(a: AllowanceStatus): string {
    const donee = personById(a.donee_id)?.relation;
    const forKin = ["ligne_directe", "petit_enfant", "arriere_petit_enfant", "neveu_niece", "petit_neveu"].includes(a.kinship) && donee !== "parent" && donee !== "grand_parent";
    if ((a.kinship === "neveu_niece" || a.kinship === "petit_neveu") && a.family_cash_note) return a.family_cash_note;
    return forKin ? "déjà utilisé" : "réservé aux descendants, neveux et nièces";
  }
  /** Which envelope a gift of this form uses, in the engine's order. */
  const ENVELOPE_USED: Record<DonationKind, string> = {
    don_familial_argent: "Ce don d'argent utilise d'abord l'enveloppe « don d'argent » ; le reste est taxé à 6 % s'il est fait en 2027, sinon il entame l'abattement.",
    don_logement: "Ce don utilise d'abord l'enveloppe « logement neuf ou travaux », puis l'abattement.",
    present_usage: "Un présent d'usage n'utilise aucune enveloppe, s'il reste proportionné à tes revenus.",
    donation_partage: "Ce don utilise l'abattement.",
    donation_simple: "Ce don utilise l'abattement.",
    don_manuel: "Ce don utilise l'abattement.",
  };
  let simResult = $state<GiftPlan | null>(null);
  /** The 6 % of 2027 ignores the allowance in the law and in the official example; BOFiP has not confirmed: show both. */
  const unsure = (s: GiftSimulation) => s.duties_low_cents !== s.duties_cents;
  const range = (low: number, high: number) => (low === high ? money0(high) : `entre ${money0(low)} et ${money0(high)}`);
  /** Kinships the money-gift exemption exists for: elsewhere its line is not shown. */
  const cashKin = (k: Kinship) => ["ligne_directe", "petit_enfant", "arriere_petit_enfant", "neveu_niece", "petit_neveu"].includes(k);
  /** Cash of 2027 beyond the exemption: 6 % for sure, or the allowance first (unconfirmed). */
  const unsureLeft = (a: AllowanceStatus) => a.flat_rate_left_cents > 0 && a.allowance_left_cents > 0;
  const dutiesText = (s: GiftSimulation) => range(s.duties_low_cents, s.duties_cents);
  /** Cash beyond the exemption would be taxed at 6 % although some allowance is left. */
  const unsureCash = $derived(allowances.some(unsureLeft));

  const active = $derived(people.list.filter((p) => !p.archived));
  /** Household on one side ("Moi" first), relatives outside the household on the other: never mixed. */
  const household = $derived(active.filter((p) => p.relation === "moi" || p.in_household));
  const outsiders = $derived(active.filter((p) => p.relation !== "moi" && !p.in_household));
  const archived = $derived(people.list.filter((p) => p.archived));
  const valueOf = (id: number) => byPerson.find((s) => s.key === id)?.value_cents ?? 0;
  /** Shares computed on the household alone: a relative outside the household is not counted in the total. */
  const householdTotal = $derived(household.reduce((s, p) => s + valueOf(p.id), 0));

  const spouse = $derived(active.find((p) => p.relation === "conjoint"));
  const hasSpouse = $derived(!!spouse);
  const spouseName = $derived(spouse?.name ?? "");
  /** Kinship inferred from each person's relations with "Moi" (same rule as the engine). */
  /** Couple status (Famille › Mon foyer, spouse's record); null if not specified. */
  let coupleUnion = $state<Union | null>(null);
  $effect(() => {
    void editing;
    api.coupleUnion().then((u) => (coupleUnion = u)).catch(() => {});
  });

  /** Kinship computed by the engine from the people's records (same rule everywhere). */
  function guessKinship(donor?: Person, donee?: Person): Kinship {
    if (!donor || !donee) return "autre";
    const k = kinshipOf(donor.id, donee.id);
    // A cohabiting partner is not a spouse: 60 % duties, no allowance.
    return k === "epoux" && coupleUnion === "concubin" ? "autre" : k;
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
      allowances = report.allowances;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(load);

  /** "Fait partie du foyer" (part of the household) box ticked by hand: the kinship no longer changes it. */
  let householdTouched = false;
  /** Blank record: a child in the household, a parent outside it (editable). */
  function newPerson(inHousehold = true) {
    householdTouched = false;
    editing = {
      id: null,
      form: {
        name: "", relation: inHousehold ? "enfant" : "parent", birth_date: null, color: freeColor(), in_household: inHousehold, archived: false, death_date: null,
        parentage: "commun", disabled: false, sibling_exempt: false, family_side: null, parent_id: null,
      },
      union: "",
      wasSpouse: false,
      photo: { kind: "keep" },
    };
  }

  async function edit(p: Person) {
    const union = p.relation === "conjoint" ? ((await api.coupleUnion().catch(() => null)) ?? "") : "";
    editing = {
      union,
      wasSpouse: p.relation === "conjoint",
      photo: { kind: "keep" },
      id: p.id,
      form: {
        name: p.name, relation: p.relation, birth_date: p.birth_date, color: p.color ?? personColor(p),
        in_household: p.in_household, archived: p.archived, death_date: p.death_date,
        parentage: p.parentage ?? "commun", disabled: !!p.disabled, sibling_exempt: !!p.sibling_exempt,
        family_side: p.family_side ?? null, parent_id: p.parent_id ?? null,
      },
    };
  }

  async function savePerson(e: SubmitEvent) {
    e.preventDefault();
    if (!editing) return;
    error = "";
    try {
      const rel = editing.form.relation;
      const f = {
        ...editing.form,
        birth_date: editing.form.birth_date || null,
        death_date: editing.form.death_date || null,
        // only kept where they mean something
        family_side: HAS_SIDE.includes(rel) ? (editing.form.family_side ?? null) : null,
        parent_id: PARENT_RELATION[rel] ? (editing.form.parent_id ?? null) : null,
      };
      const saved = editing.id === null ? await api.createPerson(f) : await api.updatePerson(editing.id, f);
      // created: a failed photo must not create the person a second time on retry
      editing.id = saved.id;
      const photo = editing.photo;
      if (photo.kind === "set") {
        const pic = await api.setPersonPhoto(saved.id, photo.dataUrl);
        setPhoto(saved.id, pic.data_url);
      } else if (photo.kind === "remove") {
        await api.deletePersonPhoto(saved.id);
        setPhoto(saved.id, null);
      }
      if (f.relation === "conjoint") await api.setCoupleUnion(editing.union || null);
      else if (editing.wasSpouse) await api.setCoupleUnion(null);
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

  // ------------------------------------------------ new gift (one or more beneficiaries)
  type DoneeRow = { person_id: number; pct: string; paid: string };
  let deed = $state<{ d: GiftDeed; full: string; donees: DoneeRow[] } | null>(null);
  let deedLines = $state<GiftLine[]>([]);
  let deedError = $state("");

  const pctText = (n: number) => String(Math.round(n * 100) / 100).replace(".", ",");
  const evenRows = (ids: number[]): DoneeRow[] => ids.map((id) => ({ person_id: id, pct: pctText(100 / ids.length), paid: "" }));

  /** Default beneficiaries: the donor's children, as seen from "Moi". */
  function defaultDonees(donor: Person | undefined): number[] {
    const alive = active.filter((p) => p.id !== donor?.id);
    if (donor?.relation === "parent" || donor?.relation === "grand_parent") return alive.filter((p) => p.relation === "moi" || p.relation === "frere_soeur").map((p) => p.id);
    const kids = alive.filter((p) => p.relation === "enfant").map((p) => p.id);
    return kids.length ? kids : alive.slice(0, 1).map((p) => p.id);
  }

  async function newGift(accountId: number | null = null) {
    const me = people.list.find((p) => p.relation === "moi");
    let donor = me;
    let right: Right = "pleine_propriete";
    let full = "";
    let donees: number[] | null = null;
    if (accountId) {
      // a property already split (démembré): the usufructuary is the donor, the bare owners the beneficiaries
      const owners = await api.accountOwners(accountId).catch(() => []);
      const us = owners.find((o) => o.right === "usufruit");
      if (us) {
        donor = personById(us.person_id) ?? donor;
        right = "nue_propriete";
        donees = owners.filter((o) => o.right === "nue_propriete").map((o) => o.person_id);
      }
      const report = await api.propertyReport(accountId).catch(() => null);
      if (report) {
        full = euros(report.property.acquisition !== "achat" ? report.property.purchase_price_cents : report.market_value_cents);
        if (!us) right = "nue_propriete";
      }
    }
    const ids = donees?.length ? donees : defaultDonees(donor);
    const date = accountId ? ((await api.propertyReport(accountId).catch(() => null))?.property.purchase_date ?? today()) : today();
    deed = {
      d: {
        date, donor_id: donor?.id ?? 0, kind: ids.length > 1 ? "donation_partage" : "donation_simple", right,
        full_value_cents: 0, account_id: accountId, donees: [], update_owners: !!accountId, note: "", outside_share: false,
      },
      full,
      donees: evenRows(ids),
    };
    deedPristine = JSON.stringify(deed);
    deedLines = [];
    deedError = "";
  }

  // Draft of the gift being entered (window closed: kept, not erased).
  type DeedDraft = NonNullable<typeof deed>;
  let deedPristine = "";
  const deedKeeper = new DraftKeeper<DeedDraft | null>({
    kind: "donation",
    title: () => "Nouvelle donation",
    summary: () => {
      if (!deed) return "";
      const donor = personById(deed.d.donor_id)?.name ?? "?";
      const to = deed.donees.map((r) => personById(r.person_id)?.name ?? "?").join(", ");
      return `${donor} → ${to || "bénéficiaires à choisir"}`;
    },
    data: () => deed,
    empty: (d) => !d || JSON.stringify(d) === deedPristine,
    paused: () => deed === null,
  });
  deedKeeper.start();
  async function resumeDeed() {
    const d = await api.getDraft<DeedDraft | null>("donation");
    if (!d?.data) return;
    deedPristine = "";
    deed = d.data;
    deedLines = [];
    deedError = "";
  }
  async function startOverDeed() {
    await deedKeeper.discard();
    deed = null;
    deedKeeper.start();
  }
  $effect(() => {
    const r = nav.resume;
    if (r !== "donation" || mode !== "donations") return;
    nav.resume = null;
    resumeDeed();
  });

  /** Reads the input; returns the full deed or an error message. */
  function deedInput(): GiftDeed | string {
    if (!deed) return "";
    const full = parseEuros(deed.full || "0");
    if (full === null || full <= 0) return deed.d.account_id ? "Indique la valeur du bien au jour de l'acte." : "Indique le montant donné.";
    const donees = [];
    for (const r of deed.donees) {
      const v = parseDecimal(r.pct) ?? NaN;
      if (!Number.isFinite(v) || v <= 0 || v > 100) return "Chaque part doit être comprise entre 0 et 100 %.";
      const paid = r.paid.trim() ? parseEuros(r.paid) : null;
      donees.push({ person_id: r.person_id, share_bp: Math.round(v * 100), kinship: null, duties_paid_cents: paid });
    }
    if (!donees.length) return "Ajoute au moins un bénéficiaire.";
    return { ...$state.snapshot(deed.d), full_value_cents: full, donees } as GiftDeed;
  }

  $effect(() => {
    // preview recomputed on every input change
    const input = deedInput();
    if (typeof input === "string") {
      deedLines = [];
      deedError = input;
      return;
    }
    let stale = false;
    api.planGift(input)
      .then((l) => { if (!stale) { deedLines = l; deedError = ""; } })
      .catch((e) => { if (!stale) { deedLines = []; deedError = errorMessage(e); } });
    return () => { stale = true; };
  });

  async function saveDeed(e: SubmitEvent) {
    e.preventDefault();
    const input = deedInput();
    if (typeof input === "string") return void (deedError = input);
    try {
      await api.recordGift(input);
      deed = null;
      await deedKeeper.finish();
      deedKeeper.start();
      await load();
      onChanged();
    } catch (err) {
      deedError = errorMessage(err);
    }
  }

  // "Enregistrer la donation" from a property's record
  $effect(() => {
    const id = nav.giftAccountId;
    if (id === null || mode !== "donations") return;
    nav.giftAccountId = null;
    newGift(id || null);
  });

  function editGift(d: Donation) {
    gift = { d: { ...d }, value: euros(d.value_cents), full: "", paid: euros(d.duties_paid_cents) };
  }

  /** Donor's age at the gift date, for the usufruct scale. */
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
        simDonor, simDonee, simKinship, simKind, v,
      );
    } catch (e) {
      error = errorMessage(e);
    }
  }

  $effect(() => {
    // recompute as soon as a parameter changes
    void [simDonor, simDonee, simKind, simAmount, simKinship];
    simulate();
  });

  /** Donors with at least one pair, in the order of the people list. */
  const donors = $derived(active.filter((p) => allowances.some((a) => a.donor_id === p.id)));
  const pairsOf = (id: number) => allowances.filter((a) => a.donor_id === id);
  /** Days left for the housing gift (art. 790 A bis), open until 31/12/2026. */
  const housingDays = $derived(Math.ceil((Date.parse("2026-12-31T23:59:59") - Date.parse(today() + "T00:00:00")) / 86_400_000));
  const housingOpen = $derived(housingDays > 0);
  const KINSHIP_SHORT: Record<Kinship, string> = {
    ligne_directe: "parent → enfant",
    petit_enfant: "grand-parent → petit-enfant",
    arriere_petit_enfant: "arrière-petit-enfant",
    epoux: "entre époux",
    frere_soeur: "entre frères et sœurs",
    neveu_niece: "neveu ou nièce",
    petit_neveu: "petit-neveu ou petite-nièce",
    parent_4e_degre: "parent jusqu'au 4e degré",
    autre: "",
  };
  const pairName = (a: AllowanceStatus) => `${personById(a.donor_id)?.name ?? "?"} → ${personById(a.donee_id)?.name ?? "?"}`;
  const accountName = (id: number | null) => accounts.find((a) => a.id === id)?.name ?? "";
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && !e.defaultPrevented) { editing = null; gift = null; deed = null; } }} />

{#snippet unsureNote()}
  <p class="field-warn">À confirmer : au-delà de l'enveloppe « don d'argent », la loi taxe à 6 % sans citer l'abattement (montant haut). Le montant bas suppose que l'abattement passe avant. <Help entry={GIFT_HELP.family_cash} /></p>
{/snippet}

{#if error}<p class="error">{error}</p>{/if}

{#if mode === "personnes"}
{#snippet personCard(p: Person, showShare: boolean)}
  <button class="card person" onclick={() => edit(p)}>
    <Avatar person={p} size={44} />
    <div class="who">
      <div class="name">{p.name}</div>
      <div class="muted small">
        {RELATION_LABELS[p.relation]}{p.death_date ? ` · † ${date(p.death_date)}` : ageOf(p.birth_date) !== null ? ` · ${ageOf(p.birth_date)} ans` : ""}
      </div>
    </div>
    <div class="worth">
      {#if showShare || valueOf(p.id)}<div class="num">{money0(valueOf(p.id))}</div>{/if}
      {#if showShare && householdTotal > 0}<div class="muted small num">{shareOf(valueOf(p.id) / householdTotal)}</div>{/if}
      {#if !showShare && valueOf(p.id)}<div class="muted small" title="Sa part (usufruit, indivision, compte joint…) dans les comptes et biens que tu suis : pas tout son patrimoine">sa part dans tes biens</div>{/if}
    </div>
  </button>
{/snippet}
<h3 class="group-title">Ton foyer <Help entry={PEOPLE_HELP.household} />{#if householdTotal > 0}<span class="group-total muted">Total du foyer : {money0(householdTotal)}</span>{/if}</h3>
<section class="people" aria-label="Ton foyer">
  {#each household as p (p.id)}{@render personCard(p, true)}{/each}
  <button class="card person add" onclick={() => newPerson(true)}>
    <span class="plus">+</span>
    <div class="who">
      <div class="name">Ajouter au foyer</div>
      <div class="muted small">Conjoint, enfant à charge…</div>
    </div>
  </button>
</section>
<details class="more note"><summary>Qui compte dans le foyer ?</summary><p class="muted small">
  Le foyer, c'est ceux dont le patrimoine est additionné dans « Foyer » sur tous les écrans. Le patrimoine de chacun est sa part économique : quote-part des comptes joints, valeur de l'usufruit ou de la
  nue-propriété selon le barème fiscal (art. 669 du CGI). Un compte sans titulaire renseigné est à toi.
</p></details>

<h3 class="group-title">Tes proches, hors foyer <Help entry={PEOPLE_HELP.outsiders} /></h3>
<section class="people" aria-label="Tes proches, hors foyer">
  {#each outsiders as p (p.id)}{@render personCard(p, false)}{/each}
  <button class="card person add" onclick={() => newPerson(false)}>
    <span class="plus">+</span>
    <div class="who">
      <div class="name">Ajouter un proche</div>
      <div class="muted small">Parent, frère ou sœur, co-indivisaire, bénéficiaire…</div>
    </div>
  </button>
</section>
{#if archived.length}<p class="muted small note">Archivées : {archived.map((p) => p.name).join(", ")}.</p>{/if}

{:else}

{#snippet simulator(pickPeople: boolean)}
  <div class="sim">
    {#if pickPeople}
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
    {/if}
    <label class="field"><span>Montant <Help entry={GIFT_HELP.amount} /></span>
      <input class="input num" bind:value={simAmount} placeholder="0 €" inputmode="decimal" />
    </label>
    <label class="field"><span>Forme <Help topic="gift.form" /></span>
      <select class="input" bind:value={simKind}>
        {#each Object.entries(KIND_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
      </select>
    </label>
    {#if kinshipEdit}
      <label class="field"><span>Lien de parenté <Help topic="gift.kinship" /></span>
        <select class="input" bind:value={simKinship}>
          {#each Object.entries(KINSHIP_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
        </select>
      </label>
    {:else if simDonor !== null && simDonee !== null}
      <p class="muted small kin">Lien : {KINSHIP_LABELS[simKinship]} (d'après les fiches) <button class="link" onclick={() => (kinshipEdit = true)}>corriger</button></p>
    {/if}
  </div>
  {#if simResult}
    <div class="sim-result">
      <div><span class="muted">Encore possible sans droits avant ce don</span><b class="num">{simKind === "don_familial_argent" && unsureLeft(simResult.status) ? range(simResult.status.family_cash_left_cents, simResult.status.tax_free_left_cents) : money0(simKind === "don_familial_argent" ? simResult.status.tax_free_left_cents : simResult.status.allowance_left_cents + (simKind === "don_logement" ? simResult.status.housing_left_cents : 0))}</b></div>
      <div><span class="muted">Part taxable</span><b class="num">{unsure(simResult.simulation) ? range(Math.max(0, simResult.simulation.taxable_cents - simResult.status.allowance_left_cents), simResult.simulation.taxable_cents) : money0(simResult.simulation.taxable_cents)}</b></div>
      <div><span class="muted">Droits estimés</span>
        <span>
          {#if simResult.simulation.duties_cents > 0 && !unsure(simResult.simulation)}<span class="muted small">{percent(simResult.simulation.effective_rate).replace("+", "")} du montant · </span>{/if}
          <b class="num" class:down={simResult.simulation.duties_cents > 0}>{dutiesText(simResult.simulation)}</b>
        </span>
      </div>
      {#if unsure(simResult.simulation)}{@render unsureNote()}{/if}
      <p class="muted small">{simKind === "don_logement" && !housingOpen ? "Le don pour un logement neuf ou des travaux a pris fin le 31/12/2026 : fait aujourd'hui, ce don n'utilise que l'abattement." : ENVELOPE_USED[simKind]}{simKind === "don_manuel" && (simResult.status.family_cash_left_cents || simResult.status.flat_rate_left_cents) ? " Pour de l'argent, choisis plutôt « don d'argent » : l'enveloppe s'ajoute." : ""}</p>
    </div>
    {#if simKinship === "epoux" && coupleUnion === null}
      <p class="field-warn">Mariés, pacsés ou en concubinage ? Seuls l'époux et le partenaire de PACS ont l'abattement de 80 724 €. Un concubin est taxé à 60 % sans abattement : <button type="button" class="bridge" onclick={() => { const c = people.list.find((p) => p.relation === "conjoint"); if (c) openPerson(c.id); }}>précise-le dans sa fiche</button>.</p>
    {/if}
  {/if}
  <p class="muted small">Estimation selon le barème en vigueur (art. 777, 779 et 790 G du CGI). Le notaire fait foi.</p>
{/snippet}


<ResumeBanner kinds={["donation"]} hide={deed ? ["donation"] : []} onResume={resumeDeed} />

<section class="card">
  <div class="card-head">
    <div>
      <h3>Ce que tu peux encore donner sans droits</h3>
      <p class="muted small">Pour chaque proche, des enveloppes qui s'additionnent. L'abattement vaut pour tout don (argent, bien, titres) ; l'autre, seulement pour de l'argent. Elles se rechargent 15 ans après chaque donation.</p>
    </div>
    <button class="btn primary" onclick={() => newGift()} disabled={active.length < 2}>+ Enregistrer une donation</button>
  </div>

  {#if housingOpen}
    <p class="deadline" role="note">
      <b>Plus que {housingDays} jour{housingDays > 1 ? "s" : ""}</b> pour l'enveloppe « logement neuf ou travaux » : elle s'arrête le 31/12/2026 (l'argent doit être versé avant).
      <Help entry={GIFT_HELP.housing} />
    </p>
  {/if}

  {#if donors.length}
    {#each donors as d (d.id)}
      {@const rows = pairsOf(d.id)}
      <div class="donor">
        <div class="donor-head">
          <Avatar person={personById(d.id)} size={26} />
          <b>Ce que {d.id === people.list.find((p) => p.relation === "moi")?.id ? "tu peux" : `${d.name} peut`} donner</b>
        </div>
        {#each rows as a (a.donor_id + "-" + a.donee_id)}
          {@const donee = personById(a.donee_id)}
          <article class="pair-card" aria-label="{pairName(a)}">
            <header>
              <Avatar person={donee} size={22} />
              <span><b>{donee?.name ?? "?"}</b> <span class="muted small">{KINSHIP_LABELS[a.kinship]}{ageOf(donee?.birth_date ?? null) !== null ? ` · ${ageOf(donee?.birth_date ?? null)} ans` : ""}</span></span>
              <span class="grow"></span>
              <span class="upto">
                <span class="muted small">jusqu'à</span>
                <b class="num strong">{money0(a.tax_free_left_cents)}</b>
                {#if unsureLeft(a) && a.family_cash_left_cents}<span class="muted small block">tout en argent : {money0(a.family_cash_left_cents)} sûrs</span>{/if}
                {#if housingOpen && a.housing_left_cents && !isMinorId(a.donee_id)}<span class="muted small block">+ {money0(a.housing_left_cents)} si logement neuf</span>{/if}
              </span>
            </header>
            <ul class="envelopes">
              <li>
                <span class="env-name">Abattement {KINSHIP_SHORT[a.kinship]} (tous dons) <Help entry={GIFT_HELP.allowance} /></span>
                <span class="env-meter" aria-hidden="true"><span style:width="{a.allowance_cents ? (a.allowance_left_cents / a.allowance_cents) * 100 : 0}%"></span></span>
                <span class="num">{a.allowance_cents ? `${money0(a.allowance_left_cents)} sur ${money0(a.allowance_cents)}` : "aucun"}</span>
              </li>
              {#if cashKin(a.kinship)}
                <li class:closed={!a.family_cash_left_cents}>
                  <span class="env-name">Don d'argent à un majeur{a.family_cash_ceiling_cents > 3_186_500 ? " (en 2027)" : ", avant 80 ans"} <Help entry={GIFT_HELP.family_cash} /></span>
                  {#if a.family_cash_left_cents}
                    <span class="env-meter" aria-hidden="true"><span style:width="{(a.family_cash_left_cents / a.family_cash_ceiling_cents) * 100}%"></span></span>
                    <span class="num">{money0(a.family_cash_left_cents)} sur {money0(a.family_cash_ceiling_cents)}</span>
                  {:else}
                    <span class="muted small why">{a.family_cash_note ?? cashReason(a)}</span>
                  {/if}
                </li>
              {/if}
              {#if housingOpen}
                <li class="extra">
                  <span class="env-name">Logement neuf ou travaux (jusqu'au 31/12/2026) <Help entry={GIFT_HELP.housing} /></span>
                  <span class="env-meter" aria-hidden="true"><span style:width="{a.housing_left_cents ? 100 : 0}%"></span></span>
                  <span class="num">{a.housing_left_cents ? money0(a.housing_left_cents) : housingReason(a)}{#if a.housing_left_cents && isMinorId(a.donee_id)}<span class="muted small block">rarement utilisable avant 18 ans</span>{/if}</span>
                </li>
              {/if}
            </ul>
            <footer class="muted small">
              {#if a.total_given_cents}
                Déjà donné : {money0(a.total_given_cents)}{a.recalled_cents !== a.total_given_cents ? `, dont ${money0(a.recalled_cents)} qui comptent encore sur l'abattement` : ""} <Help entry={GIFT_HELP.recalled} />
                {#if a.next_recharge} · l'abattement revient à {money0(Math.min(a.allowance_cents, Math.max(0, a.allowance_cents - (a.recalled_cents - a.next_recharge[1]))))} le {date(a.next_recharge[0])}{/if}
                {#if a.duties_estimated_cents > 0} · droits estimés : <b class="num down">{range(a.duties_low_cents, a.duties_estimated_cents)}</b>{#if a.duties_low_cents !== a.duties_estimated_cents} (à confirmer){/if}{#if a.duties_paid_cents} (payés : {money0(a.duties_paid_cents)}){/if}{/if}
              {:else}
                Aucune donation enregistrée : tout est disponible.
              {/if}
              <button class="link" aria-expanded={simInline === pairKey(a)} onclick={() => openSim(a)}>{simInline === pairKey(a) ? "Fermer la simulation" : "Simuler un don"}</button>
            </footer>
            {#if simInline === pairKey(a)}
              <div class="inline-sim">{@render simulator(false)}</div>
            {/if}
          </article>
        {/each}
      </div>
    {/each}
    <p class="muted small">« Jusqu'à » additionne l'abattement et le don d'argent. Pour donner un bien (maison, titres), seul l'abattement compte.</p>
    {#if unsureCash}
      <p class="field-warn">En argent, seule l'enveloppe « don d'argent » est sûre en 2027 : au-delà, la loi taxe à 6 % sans citer l'abattement. À confirmer auprès des impôts ou d'un notaire. <Help entry={GIFT_HELP.family_cash} /></p>
    {/if}
  {:else}
    <p class="muted">Ajoute tes enfants (ou d'autres proches) pour suivre ce que tu peux leur transmettre sans droits.
      <button class="btn ghost" onclick={() => go("famille", "foyer")}>Gérer les personnes</button></p>
  {/if}
</section>

<section class="grid">
  <div class="card" id="gift-sim">
    <h3>Simuler une donation</h3>
    {#if simInline}
      <p class="muted small">La simulation est ouverte sous le proche choisi, plus haut. <button class="link" onclick={() => (simInline = null)}>La faire ici</button></p>
    {:else}
      <p class="muted small">Pour un proche listé plus haut, « Simuler un don » sur sa carte. Pour quelqu'un d'autre :</p>
      {@render simulator(true)}
    {/if}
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
      <p><button class="btn ghost small" onclick={() => newGift()} disabled={active.length < 2}>Enregistrer une donation</button></p>
    {/if}
  </div>
</section>

{/if}

{#if editing}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" use:backdrop={() => (editing = null)}>
    <form class="card modal" onsubmit={savePerson}>
      <h2>{editing.id === null ? (editing.form.in_household ? "Ajouter au foyer" : "Ajouter un proche") : editing.form.name}</h2>
      <PhotoPicker personId={editing.id} name={editing.form.name} color={editing.form.color ?? "#888"} bind:change={editing.photo} />
      <div class="row">
        <label class="field"><span>Prénom</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input class="input" bind:value={editing.form.name} autofocus />
        </label>
        <label class="field"><span>Lien avec toi <Help entry={PEOPLE_HELP.relation} /></span>
          <select class="input" bind:value={editing.form.relation} disabled={editing.form.relation === "moi"} aria-describedby="relation-desc"
            onchange={() => { if (editing && editing.id === null && !householdTouched) editing.form.in_household = editing.form.relation === "conjoint" || editing.form.relation === "enfant"; }}>
            {#if editing.form.relation === "moi"}<option value="moi">{RELATION_LABELS.moi}</option>{/if}
            {#each RELATION_GROUPS as g}
              <optgroup label={g.label}>
                {#each g.relations as k}<option value={k}>{RELATION_LABELS[k]}</option>{/each}
              </optgroup>
            {/each}
          </select>
        </label>
      </div>
      {#if RELATION_HINTS[editing.form.relation]}
        <p class="muted small" id="relation-desc">{RELATION_HINTS[editing.form.relation]}</p>
      {/if}
      {#if HAS_SIDE.includes(editing.form.relation)}
        <label class="field"><span>De quel côté <Help entry={PEOPLE_HELP.family_side} /></span>
          <select class="input" bind:value={editing.form.family_side}>
            <option value={null}>Je ne précise pas</option>
            <option value="paternel">{editing.form.relation === "parent" ? "Mon père" : "Côté de mon père"}</option>
            <option value="maternel">{editing.form.relation === "parent" ? "Ma mère" : "Côté de ma mère"}</option>
          </select>
        </label>
      {/if}
      {#if PARENT_RELATION[editing.form.relation]}
        {@const parentRel = PARENT_RELATION[editing.form.relation]!}
        {@const candidates = people.list.filter((p) => p.relation === parentRel && p.id !== editing?.id)}
        <label class="field"><span>Enfant de <Help entry={PEOPLE_HELP.parent_of} /></span>
          <select class="input" bind:value={editing.form.parent_id}>
            <option value={null}>{candidates.length ? "Je ne précise pas" : `Aucun(e) ${RELATION_LABELS[parentRel].toLowerCase()} enregistré(e)`}</option>
            {#each candidates as c}<option value={c.id}>{c.name}{c.death_date ? ` († ${date(c.death_date)})` : ""}</option>{/each}
          </select>
        </label>
        {@const linked = editing.form.parent_id != null ? personById(editing.form.parent_id) : undefined}
        {#if linked?.death_date}
          <p class="muted small">{linked.name} est décédé(e) : {editing.form.name || "cette personne"} hérite à sa place et prend son abattement.</p>
        {/if}
      {/if}
      <div class="row">
        <label class="field"><span>Date de naissance</span>
          <DateField bind:value={editing.form.birth_date} max={today()} />
        </label>
        <label class="field"><span>Couleur</span>
          <input class="input color" type="color" bind:value={editing.form.color} />
        </label>
      </div>
      {#if editing.form.relation === "conjoint"}
        <label class="field"><span>Situation du couple <Help topic="couple" /></span>
          <select class="input" bind:value={editing.union} aria-describedby="union-desc">
            <option value="">Non précisée</option>
            {#each Object.entries(UNION_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
          </select>
        </label>
        <p class="muted small" id="union-desc">{UNION_HELP[editing.union]}</p>
      {/if}
      {#if editing.form.relation === "enfant" && hasSpouse}
        <label class="field"><span>Enfant de <Help entry={PEOPLE_HELP.parentage} /></span>
          <select class="input" bind:value={editing.form.parentage}>
            <option value="commun">{spouseName ? `Toi et ${spouseName}` : "Vous deux"}</option>
            <option value="moi">Toi seulement (autre union)</option>
            <option value="conjoint">{spouseName ? `${spouseName} seulement` : "Ton conjoint seulement"} (autre union)</option>
          </select>
        </label>
      {/if}
      <label class="check">
        <input type="checkbox" bind:checked={editing.form.disabled} />
        En situation de handicap (abattement de plus sur dons et héritages) <Help entry={PEOPLE_HELP.disabled} />
      </label>
      {#if editing.form.relation === "frere_soeur"}
        <label class="check">
          <input type="checkbox" bind:checked={editing.form.sibling_exempt} />
          Exonéré sur ton héritage (vit avec toi depuis 5 ans, seul, plus de 50 ans) <Help entry={PEOPLE_HELP.sibling_exempt} />
        </label>
      {/if}
      {#if editing.form.relation !== "moi"}
        <label class="field"><span>Date de décès (le cas échéant)</span>
          <DateField bind:value={editing.form.death_date} max={today()} />
        </label>
      {/if}
      <p class="muted small">
        La date de naissance sert à valoriser l'usufruit, à vérifier les conditions des dons d'argent
        (bénéficiaire majeur, donateur de moins de 80 ans hors 2027) et, plus tard, aux projections (retraite, majorité des enfants).
        Le décès d'un usufruitier éteint son usufruit : les nus-propriétaires deviennent pleins propriétaires, sans
        droits de succession sur cette réunion (art. 1133 du CGI).
      </p>
      {#if editing.form.relation !== "moi"}
        <label class="check">
          <input type="checkbox" bind:checked={editing.form.in_household} onchange={() => (householdTouched = true)} />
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

{#if deed}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" use:backdrop={() => (deed = null)}>
    <form class="card modal wide" onsubmit={saveDeed}>
      <h2>Nouvelle donation</h2>
      <div class="row three">
        <label class="field"><span>Donateur</span>
          <select class="input" bind:value={deed.d.donor_id}
            onchange={() => deed && !deed.d.account_id && (deed.donees = evenRows(defaultDonees(personById(deed.d.donor_id))))}>
            {#each people.list.filter((p) => !p.archived) as p}<option value={p.id}>{p.name}</option>{/each}
          </select>
        </label>
        <label class="field"><span>Date de l'acte</span>
          <DateField bind:value={deed.d.date} max={today()} />
        </label>
        <label class="field"><span>Forme <Help topic="gift.form" /></span>
          <select class="input" bind:value={deed.d.kind}>
            {#each Object.entries(KIND_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
          </select>
        </label>
      </div>
      {#if KIND_HELP[deed.d.kind]}<p class="muted small help">{KIND_HELP[deed.d.kind]}</p>{/if}

      <div class="row">
        <label class="field"><span>Ce qui est donné <Help topic="gift.object" /></span>
          <select class="input" bind:value={deed.d.account_id}
            onchange={() => deed && (deed.d.update_owners = !!deed.d.account_id)}>
            <option value={null}>Une somme d'argent, des titres…</option>
            {#each accounts.filter((a) => !a.archived) as a}<option value={a.id}>{a.name}</option>{/each}
          </select>
        </label>
        <label class="field"><span>Droit transmis <Help topic="gift.right" /></span>
          <select class="input" bind:value={deed.d.right}>
            <option value="pleine_propriete">Pleine propriété</option>
            <option value="nue_propriete">Nue-propriété (le donateur garde l'usufruit)</option>
          </select>
        </label>
      </div>
      <label class="field"><span>{deed.d.account_id ? "Valeur du bien entier, en pleine propriété, au jour de l'acte" : "Montant total donné"}</span>
        <input class="input num" bind:value={deed.full} placeholder="0 €" inputmode="decimal" />
      </label>

      <div class="donees">
        <div class="donees-head">
          <span class="title">Bénéficiaires</span>
          <button type="button" class="link" onclick={() => deed && (deed.donees = evenRows(deed.donees.map((r) => r.person_id)))}>Parts égales</button>
        </div>
        {#each deed.donees as r, i}
          {@const line = deedLines.find((l) => l.donee_id === r.person_id)}
          <div class="donee">
            <Avatar person={personById(r.person_id)} size={24} />
            <select class="input" bind:value={r.person_id}>
              {#each people.list.filter((p) => !p.archived && p.id !== deed?.d.donor_id) as p}<option value={p.id}>{p.name}</option>{/each}
            </select>
            <span class="pct"><input class="input num" bind:value={r.pct} inputmode="decimal" aria-label="Part" /><em>%</em></span>
            <input class="input num" bind:value={r.paid} placeholder="droits payés" inputmode="decimal" aria-label="Droits payés" />
            <button type="button" class="x" aria-label="Retirer" onclick={() => deed && (deed.donees = deed.donees.filter((_, j) => j !== i))}>×</button>
          </div>
          {#if line}
            <div class="donee-calc small">
              <span>Reçoit <b class="num">{money0(line.value_cents)}</b>{deed.d.right === "nue_propriete" ? " en nue-propriété" : ""}</span>
              <span class="muted">{KINSHIP_LABELS[line.kinship]} · abattement restant {money0(line.status.allowance_left_cents)}</span>
              <span>Droits estimés <b class="num" class:down={line.simulation.duties_cents > 0}>{dutiesText(line.simulation)}</b></span>
            </div>
            {#if unsure(line.simulation)}{@render unsureNote()}{/if}
          {/if}
        {/each}
        <button type="button" class="link" onclick={() => {
          if (!deed) return;
          const used = new Set([deed.d.donor_id, ...deed.donees.map((r) => r.person_id)]);
          const next = active.find((p) => !used.has(p.id));
          if (next) deed.donees = [...deed.donees, { person_id: next.id, pct: "0", paid: "" }];
        }}>+ Ajouter un bénéficiaire</button>
      </div>

      {#if deed.d.right === "nue_propriete"}
        <p class="muted small help">
          La nue-propriété est évaluée selon l'âge du donateur au jour de l'acte (barème de l'art. 669 du CGI) : c'est
          sur elle que portent l'abattement de 100 000 € par parent et par enfant (renouvelé tous les 15 ans) et les
          droits. Au décès de l'usufruitier, la pleine propriété se reconstitue sans droits à payer.
        </p>
      {/if}
      {#if deed.d.account_id}
        <label class="check">
          <input type="checkbox" bind:checked={deed.d.update_owners} />
          Mettre à jour les titulaires de « {accountName(deed.d.account_id)} »
          {deed.d.right === "nue_propriete" ? `: ${personById(deed.d.donor_id)?.name ?? "le donateur"} usufruitier, bénéficiaires nus-propriétaires` : ": les bénéficiaires, à leur part"}
        </label>
      {/if}
      {#if deed.d.kind !== "donation_partage" && deed.d.kind !== "present_usage"}
        <label class="check">
          <input type="checkbox" bind:checked={deed.d.outside_share} />
          Faite hors part successorale <Help topic="gift.outside_share" />
        </label>
      {/if}
      <label class="field"><span>Note</span>
        <input class="input" bind:value={deed.d.note} placeholder="Ex. acte Me Dupont, réf. …" />
      </label>
      {#if deedError && (deed.full || deed.d.account_id)}<p class="error small">{deedError}</p>{/if}
      <div class="actions">
        <SavedBadge keeper={deedKeeper as DraftKeeper<unknown>} what="la donation" onDiscard={startOverDeed} />
        <button type="button" class="btn ghost" onclick={() => (deed = null)}>Fermer</button>
        <button class="btn primary" disabled={!deedLines.length}>Enregistrer</button>
      </div>
    </form>
  </div>
{/if}

{#if gift}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" use:backdrop={() => (gift = null)}>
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
        <label class="field"><span>Forme <Help topic="gift.form" /></span>
          <select class="input" bind:value={gift.d.kind}>
            {#each Object.entries(KIND_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
          </select>
        </label>
        <label class="field"><span>Lien de parenté <Help topic="gift.kinship" /></span>
          <select class="input" bind:value={gift.d.kinship}>
            {#each Object.entries(KINSHIP_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
          </select>
        </label>
      </div>
      <div class="row">
        <label class="field"><span>Date</span>
          <DateField bind:value={gift.d.date} max={today()} />
        </label>
        <label class="field"><span>Droit transmis <Help topic="gift.right" /></span>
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
      {#if gift.d.kind !== "donation_partage" && gift.d.kind !== "present_usage"}
        <label class="check">
          <input type="checkbox" bind:checked={gift.d.outside_share} />
          Faite hors part successorale <Help topic="gift.outside_share" />
        </label>
      {/if}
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
  .people { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(260px, 100%), 1fr)); gap: 12px; }
  .person {
    display: flex;
    flex-wrap: wrap;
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
  /* Narrow card: the amounts go under the name instead of squeezing it. */
  .who { flex: 1 1 9em; min-width: 0; }
  .name { font-weight: 600; }
  .worth { text-align: right; margin-left: auto; }
  .note { margin: -8px 0 0; line-height: 1.5; }
  .group-title { margin: 18px 0 10px; font-size: 15px; }
  .group-title:first-of-type { margin-top: 0; }
  .group-title { display: flex; align-items: center; gap: 6px; }
  .group-total { margin-left: auto; font-weight: 400; font-size: 13px; }
  .small { font-size: 12px; }
  .card-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; margin-bottom: 12px; }
  .card-head p { margin: 4px 0 0; }
  h3 { font-size: 15px; margin-bottom: 4px; }
  .strong { font-weight: 650; color: var(--good); }
  .pair { display: inline-flex; align-items: center; gap: 4px; }
  .deadline { margin: 0 0 12px; padding: 8px 12px; border-radius: var(--radius-sm); border: 1px solid var(--warn); background: color-mix(in srgb, var(--warn) 10%, transparent); font-size: 13px; }
  .donor { display: flex; flex-direction: column; gap: 8px; padding: 10px 0; border-top: 1px solid var(--border); }
  .donor:first-of-type { border-top: none; padding-top: 0; }
  .donor-head { display: flex; align-items: center; gap: 8px; }
  .grow { flex: 1; }
  .pair-card { border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 10px 12px; display: flex; flex-direction: column; gap: 8px; }
  .pair-card header { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .pair-card footer { display: flex; flex-wrap: wrap; gap: 4px 6px; align-items: center; }
  .envelopes { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; }
  .envelopes li { display: grid; grid-template-columns: minmax(0, 1fr) minmax(80px, 220px) 250px; grid-template-areas: "name meter amount"; gap: 4px 12px; align-items: center; font-size: 13px; }
  .envelopes .env-name { grid-area: name; }
  .envelopes .env-meter { grid-area: meter; }
  .envelopes li > .num { grid-area: amount; }
  /* Envelope closed for this person: the reason takes the rest of the line, under the name on a phone. */
  .envelopes li.closed { grid-template-columns: minmax(0, auto) minmax(0, 1fr); grid-template-areas: "name why"; }
  .envelopes .why { grid-area: why; text-align: right; }
  .upto { text-align: right; }
  .block { display: block; }
  .inline-sim { border-top: 1px dashed var(--border); padding-top: 8px; }
  .kin { grid-column: 1 / -1; margin: 0; }
  .envelopes li .num { text-align: right; white-space: normal; }
  .env-name { display: inline-flex; align-items: center; gap: 4px; }
  .env-meter { height: 6px; background: var(--surface-3); border-radius: 3px; overflow: hidden; }
  .env-meter span { display: block; height: 100%; background: var(--good); }
  @media (max-width: 720px) {
    .envelopes li { grid-template-columns: minmax(0, 1fr) auto; grid-template-areas: "name amount" "meter meter"; }
    .envelopes li.closed { grid-template-columns: minmax(0, 1fr); grid-template-areas: "name" "why"; }
    .envelopes .why { text-align: left; }
  }
  .grid { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 16px; }
  .sim { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 10px; margin: 8px 0 12px; }
  .sim-result { display: flex; flex-direction: column; gap: 6px; padding: 12px; background: var(--surface-2); border-radius: var(--radius-sm); margin-bottom: 8px; }
  .sim-result div { display: flex; justify-content: space-between; gap: 8px; align-items: baseline; }
  .down { color: var(--bad); }
  .gifts { list-style: none; margin: 8px 0 0; padding: 0; display: flex; flex-direction: column; }
  .gift {
    width: 100%; display: grid; grid-template-columns: auto minmax(0, 1fr) auto; gap: 12px; align-items: center;
    border: none; background: none; color: inherit; font: inherit; text-align: left; padding: 8px 4px;
    border-bottom: 1px solid var(--border); cursor: pointer;
  }
  .gift:hover { background: var(--surface-2); }
  .what { display: flex; flex-direction: column; }
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.5); display: grid; place-items: center; z-index: 20; }
  .modal { width: min(560px, 100%); max-height: 92vh; overflow: auto; display: flex; flex-direction: column; gap: 14px; box-shadow: var(--shadow); }
  .row { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 12px; }
  .check { display: flex; gap: 8px; align-items: center; color: var(--text-secondary); font-size: 13px; }
  .actions { display: flex; gap: 8px; }
  .spacer { flex: 1; }
  .color { padding: 2px 4px; }
  .modal.wide { width: min(640px, 100%); }
  .row.three { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) minmax(0, 1fr); }
  .help { margin: -6px 0 0; line-height: 1.5; }
  .donees { display: flex; flex-direction: column; gap: 6px; }
  .donees-head { display: flex; justify-content: space-between; align-items: baseline; }
  .donees-head .title { font-size: 12px; color: var(--text-secondary); }
  .donee { display: grid; grid-template-columns: 24px minmax(0, 1fr) 92px 130px 24px; gap: 8px; align-items: center; }
  .donee .pct { display: flex; align-items: center; gap: 4px; }
  .donee .pct em { font-style: normal; color: var(--text-muted); }
  .donee-calc { display: flex; flex-wrap: wrap; gap: 4px 14px; padding: 0 0 4px 32px; }
  .x { background: none; border: none; color: var(--text-muted); cursor: pointer; font-size: 16px; }
  .link { background: none; border: none; padding: 0; color: var(--accent); cursor: pointer; font: inherit; font-size: 13px; align-self: flex-start; }
  .hint-box { color: var(--text-secondary); align-self: end; line-height: 1.5; padding-bottom: 4px; }
  p { margin: 0; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .grid, .sim, .row, .row.three { grid-template-columns: minmax(0, 1fr); }
  }
</style>
