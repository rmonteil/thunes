<script lang="ts">
  import { cardsPhone } from "./cardsPhone";
  // Famille › Transmission › Vue d'ensemble: on each death, what every person receives
  // through the estate, the marriage contract and life insurance, what they already
  // received as gifts, and the duties. The engines stay single sources: the clauses
  // and contracts live in « Assurance vie, PER, prévoyance », the envelopes and the simulator in
  // « Donations »; this page sums them up and links there.
  import {
    api, errorMessage,
    type DeathEvent, type OptionOutcome, type Recipient, type SpouseOption, type TransmissionOverview,
  } from "./api";
  import Avatar from "./Avatar.svelte";
  import Bequests from "./Bequests.svelte";
  import Help from "./Help.svelte";
  import Seg from "./Seg.svelte";
  import UnionNotice from "./UnionNotice.svelte";
  import { ESTATE_HELP, SUCCESSION_HELP } from "./help";
  import { date, money0, shareOf } from "./format";
  import { go, openPerson, openTransmission } from "./nav.svelte";
  import { ageOf, people, personById, personColor } from "./scope.svelte";
  import { SPOUSE_OPTIONS, UNION_SHORT, isMarried } from "./union";

  let { refreshKey = 0 }: { refreshKey?: number } = $props();
  let data = $state<TransmissionOverview | null>(null);
  let error = $state("");
  let saving = $state(false);
  /** The scenario shown: index in `data.events`. */
  let picked = $state(0);
  /** Deaths simulated today, or in 10, 20 or 30 years (values grown at their expected return). */
  let years = $state(0);
  /** Heirs assumed to renounce the estate (simulation): their descendants take their place. */
  let renounced = $state<number[]>([]);
  const values = $derived(years ? `aux valeurs estimées dans ${years} ans` : "aux valeurs d'aujourd'hui");

  async function load() {
    try {
      data = await api.transmissionOverview(years, $state.snapshot(renounced));
      error = "";
      if (picked >= data.events.length) picked = 0;
    } catch (e) {
      error = errorMessage(e);
    }
  }
  $effect(() => {
    void refreshKey;
    void years;
    void renounced.length;
    load();
  });

  const setup = $derived(data?.setup);
  const me = $derived(people.list.find((p) => p.relation === "moi"));
  const spouse = $derived(people.list.find((p) => !p.archived && p.relation === "conjoint" && !p.death_date));
  const lateSpouse = $derived(spouse ? undefined : people.list.find((p) => p.relation === "conjoint" && p.death_date));
  const married = $derived(!!spouse && (setup?.union === null || isMarried(setup?.union)));
  const event = $derived<DeathEvent | undefined>(data?.events[picked]);
  /** Who can renounce at the death shown: its heirs, and those already ticked. */
  const canRenounce = $derived([
    ...new Set([...renounced, ...(event?.succession?.estate.devolution?.heirs ?? []).filter((h) => h.represents === null).map((h) => h.person_id)]),
  ]);
  /** Heirs whose duties rest on an unsettled reading: the engine counts the higher amount. */
  const unsureHeirs = $derived((event?.succession?.heirs ?? []).filter((h) => h.duties_low_cents < h.duties_cents));
  const unsureGap = $derived(unsureHeirs.reduce((s, h) => s + h.duties_cents - h.duties_low_cents, 0));
  const toggleRenounce = (id: number) =>
    (renounced = renounced.includes(id) ? renounced.filter((x) => x !== id) : [...renounced, id]);
  const name = (id: number | null | undefined) => (id === null || id === undefined ? "?" : (personById(id)?.name ?? "?"));
  /** Short labels ("Décès de Robin", "Robin puis Léa"); the full order is said in the sentence below. */
  const scenarios = $derived(
    (data?.events ?? []).map((e, i) => ({
      value: i,
      label: e.after_id !== null ? `${name(e.after_id)} puis ${name(e.deceased_id)}` : `Décès de ${name(e.deceased_id)}`,
    })),
  );
  /** The death where the survivor's choice happens: the first one of the scenario shown. */
  const firstId = $derived(event ? (event.after_id ?? event.deceased_id) : null);
  const optionSet = $derived(data?.options.find((o) => o.first_id === firstId));
  const firstEvent = $derived(data?.events.find((e) => e.deceased_id === firstId && e.after_id === null));
  const devolution = $derived(firstEvent?.succession?.estate.devolution ?? null);
  const total = (o: OptionOutcome) => o.first_duties_cents + o.spouse_duties_cents + o.second_duties_cents;
  /** Lowest total duties over both deaths, to point it out. */
  const cheapest = $derived(optionSet?.rows.length ? optionSet.rows.reduce((a, b) => (total(b) < total(a) ? b : a)) : null);
  /** Most kept by the children over both deaths (can differ: more goes through the survivor). */
  const richest = $derived(optionSet?.rows.length ? optionSet.rows.reduce((a, b) => (b.children_net_cents > a.children_net_cents ? b : a)) : null);
  /** Tax-free gifts still possible from the couple (money, outside the housing envelope). */
  const giftable = $derived((data?.gifts ?? []).filter((g) => g.donee_ids.length > 0).reduce((s, g) => s + g.tax_free_left_cents, 0));

  async function save(provision: boolean, option: SpouseOption | null) {
    saving = true;
    try {
      await api.setCoupleSetup(provision, option);
      await load();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      saving = false;
    }
  }
  function pick(o: OptionOutcome) {
    if (o.option) save(setup?.provision ?? false, o.option);
    else save(o.provision, setup?.option ?? null);
  }
  function rowLabel(o: OptionOutcome): string {
    if (o.option) return SPOUSE_OPTIONS[o.option].label;
    return o.provision ? "Avec un testament l'un pour l'autre" : "Sans testament";
  }
  function rowDetail(o: OptionOutcome): string {
    if (o.option) return SPOUSE_OPTIONS[o.option].detail;
    return o.provision
      ? "Le partenaire reçoit la quotité disponible : la moitié avec 1 enfant, un tiers avec 2, un quart avec 3 ou plus."
      : "Le partenaire n'hérite de rien : il garde ses propres biens et l'assurance vie dont il est bénéficiaire.";
  }

  const frac = (x: number) =>
    Math.abs(x - 1) < 1e-6 ? "tout" : Math.abs(x - 0.25) < 1e-6 ? "1/4" : Math.abs(x - 0.75) < 1e-6 ? "3/4" : Math.abs(x - 1 / 3) < 1e-6 ? "1/3" : Math.abs(x - 0.5) < 1e-6 ? "1/2" : shareOf(x);
  /** "1/4 en pleine propriété", "usufruit de tout", "nue-propriété de 1/2"… */
  function rights(r: Recipient): string {
    const parts: string[] = [];
    if (r.full > 0) parts.push(`${frac(r.full)} en pleine propriété`);
    if (r.usufruct > 0) parts.push(`usufruit de ${frac(r.usufruct)}`);
    if (r.bare > 0) parts.push(`nue-propriété de ${frac(r.bare)}`);
    return parts.join(" + ");
  }
  /** The usufructuary of the scenario, for "tout à lui au décès de …". */
  const usufructuary = $derived(event?.recipients.find((r) => r.usufruct > 0));
  const isMinor = (r: Recipient) => {
    const a = r.person_id !== null ? ageOf(personById(r.person_id)?.birth_date ?? null) : null;
    return a !== null && a < 18;
  };
  const colorOf = (r: Recipient) => (r.person_id !== null ? personColor(personById(r.person_id)) : "var(--text-muted)");
  const list = (s: string[]) => (s.length > 1 ? `${s.slice(0, -1).join(", ")} et ${s[s.length - 1]}` : (s[0] ?? ""));

  /** One-sentence answer at the top of « Ce que chacun recevrait ». */
  const synthesis = $derived.by(() => {
    if (!event) return "";
    const survivor = event.after_id === null && spouse ? event.recipients.find((r) => r.person_id === spouse.id || (r.person_id === me?.id && event.deceased_id === spouse.id)) : undefined;
    const others = event.recipients.filter((r) => r !== survivor && r.net_cents > 0);
    const bits: string[] = [];
    if (survivor) {
      const s: string[] = [];
      if (survivor.keeps_cents > 0) s.push(`garde ${money0(survivor.keeps_cents)} qui lui appartiennent déjà`);
      const owned = Math.round(survivor.inheritance_cents * (survivor.full / Math.max(1e-9, survivor.full + survivor.usufruct))) + survivor.matrimonial_cents;
      if (owned > 0) s.push(`reçoit ${money0(owned)} en pleine propriété`);
      if (survivor.usufruct_base_cents > 0) s.push(`a l'usage de ${money0(survivor.usufruct_base_cents)} de biens`);
      if (survivor.insurance_cents > 0) s.push(`touche ${money0(survivor.insurance_cents)} d'assurance${survivor.cover_cents === survivor.insurance_cents ? " (prévoyance)" : survivor.cover_cents > 0 ? " vie et de prévoyance" : " vie"}`);
      if (s.length) bits.push(`${survivor.name} ${list(s)}`);
    }
    if (others.length) {
      const net = others.reduce((t, r) => t + r.net_cents, 0);
      const who = others.length <= 2 ? list(others.map((r) => r.name)) : `${others.length} proches`;
      bits.push(`${who} ${others.length === 1 ? "reçoit" : "reçoivent"} ${money0(net)} net de droits`);
    }
    return bits.length ? bits.join(" ; ") + "." : "";
  });
</script>

{#if error}<p class="error">{error}</p>{/if}

{#if data}
  {#if scenarios.length}
    <section class="card event" aria-labelledby="ev-title">
      <div class="ev-head">
        <h3 id="ev-title">Ce que chacun recevrait <Help entry={ESTATE_HELP.recipients} /></h3>
        {#if scenarios.length > 1}<div class="scenario"><Seg label="Décès simulé" options={scenarios} bind:value={picked} small /></div>{/if}
        <div class="scenario horizon">
          <span class="muted small">Décès simulé</span>
          <Seg label="Décès simulé" small bind:value={years}
            options={[{ value: 0, label: "Aujourd'hui" }, { value: 10, label: "Dans 10 ans" }, { value: 20, label: "Dans 20 ans" }, { value: 30, label: "Dans 30 ans" }]} />
          <Help entry={ESTATE_HELP.horizon} />
        </div>
      </div>
      {#if event}
        {@const succ = event.succession}
        <p class="muted small">
          {#if event.after_id !== null}
            {name(event.after_id)} décède le premier, puis {name(event.deceased_id)}, les deux {values}. <Help entry={ESTATE_HELP.second} />
            {#if event.inherited_from_first_cents}{name(event.deceased_id)} transmet aussi {money0(event.inherited_from_first_cents)} reçus au premier décès.{/if}
          {:else}
            Si {name(event.deceased_id)} décédait aujourd'hui, {setup?.provision ? (married ? "avec la donation au dernier vivant indiquée" : "avec le testament indiqué") : "sans testament"}.
          {/if}
        </p>
        {#if renounced.length}
          <p class="warning small" role="status">
            Simulation : {list(renounced.map((id) => name(id)))} {renounced.length > 1 ? "renoncent" : "renonce"} à l'héritage.
            <button class="link" onclick={() => (renounced = [])}>Revenir à la réalité</button>
          </p>
        {/if}
        {#if synthesis}<p class="synthesis">{synthesis}</p>{/if}

        <div class="kpis">
          <div>
            <span class="muted small">Transmis, net de droits</span><b class="num good">{money0(event.net_cents)}</b>
            {#if event.insurance_cents}<span class="muted small">dont {money0(event.insurance_cents)} d'assurance vie et PER{event.cover_cents ? ` (prévoyance comprise : ${money0(event.cover_cents)})` : ""}</span>{/if}
          </div>
          <div>
            <span class="muted small">Droits à payer</span><b class="num" class:down={event.duties_cents > 0}>{money0(event.duties_cents)}{succ && !succ.estate.complete ? " au moins" : ""}</b>
            {#if unsureGap}<span class="field-warn">à confirmer : {money0(event.duties_cents - unsureGap)} selon une autre lecture</span>{/if}
          </div>
          {#if event.gifts_cents}<div><span class="muted small">Déjà donné de son vivant</span><b class="num">{money0(event.gifts_cents)}</b></div>{/if}
        </div>

        {#if event.net_cents + event.duties_cents > 0}
          <div class="split" aria-hidden="true">
            {#each event.recipients as r (r.person_id ?? r.name)}
              {#if r.net_cents > 0}<span style:flex={r.net_cents} style:background={colorOf(r)}></span>{/if}
            {/each}
            {#if event.duties_cents > 0}<span class="tax" style:flex={event.duties_cents}></span>{/if}
          </div>
          <ul class="legend">
            {#each event.recipients.filter((r) => r.net_cents > 0) as r (r.person_id ?? r.name)}
              <li><i style:background={colorOf(r)}></i>{r.name} <span class="num">{money0(r.net_cents)}</span></li>
            {/each}
            {#if event.duties_cents > 0}<li><i class="tax"></i>Droits <span class="num">{money0(event.duties_cents)}</span></li>{/if}
          </ul>
        {/if}

        <div class="table-wrap">
          <table class="who" use:cardsPhone>
            <thead>
              <tr>
                <th>Personne</th>
                {#if event.recipients.some((r) => r.keeps_cents)}<th class="num">Garde déjà <Help entry={ESTATE_HELP.keeps} /></th>{/if}
                <th class="num">Déjà reçu en donation <Help entry={ESTATE_HELP.gifts} /></th>
                <th class="num">Héritage <Help entry={ESTATE_HELP.inheritance} /></th>
                {#if event.recipients.some((r) => r.matrimonial_cents)}<th class="num">Contrat de mariage <Help entry={ESTATE_HELP.matrimonial} /></th>{/if}
                <th class="num">{event.cover_cents ? "Assurance vie, PER, prévoyance" : "Assurance vie et PER"} <Help entry={ESTATE_HELP.insurance} /></th>
                {#if event.recipients.some((r) => r.recovered_cents)}<th class="num">Récupère sans droits <Help entry={ESTATE_HELP.recovered} /></th>{/if}
                <th class="num">Droits</th>
                <th class="num">Reçoit, net</th>
              </tr>
            </thead>
            <tbody>
              {#each event.recipients as r (r.person_id ?? r.name)}
                <tr>
                  <td>
                    <span class="person">
                      {#if r.person_id !== null}<Avatar person={personById(r.person_id)} size={22} />{:else}<span class="dot"></span>{/if}
                      <span>
                        {r.name}{r.represents !== null ? ` (à la place de ${name(r.represents)})` : ""}
                        {#if rights(r)}<span class="muted small block">{rights(r)}</span>{/if}
                        {#if r.usufruct > 0 && r.usufruct_base_cents > 0}<span class="muted small block">usage de {money0(r.usufruct_base_cents)} de biens, sa vie durant</span>{/if}
                        {#if r.bare > 0 && usufructuary && usufructuary !== r}<span class="muted small block">tout lui revient au décès de {usufructuary.name}</span>{/if}
                        {#if isMinor(r) && r.net_cents > 0}<span class="muted small block">mineur : géré par ses parents jusqu'à 18 ans</span>{/if}
                      </span>
                    </span>
                  </td>
                  {#if event.recipients.some((x) => x.keeps_cents)}<td class="num muted">{r.keeps_cents ? money0(r.keeps_cents) : "—"}</td>{/if}
                  <td class="num muted">{r.gifts_cents ? money0(r.gifts_cents) : "—"}</td>
                  <td class="num">{r.inheritance_cents ? money0(r.inheritance_cents) : "—"}</td>
                  {#if event.recipients.some((x) => x.matrimonial_cents)}<td class="num">{r.matrimonial_cents ? money0(r.matrimonial_cents) : "—"}</td>{/if}
                  <td class="num">
                    {r.insurance_cents ? money0(r.insurance_cents) : "—"}
                    {#if r.cover_cents > 0 && r.cover_cents < r.insurance_cents}<span class="muted small block">dont {money0(r.cover_cents)} de prévoyance</span>{:else if r.cover_cents > 0}<span class="muted small block">prévoyance</span>{/if}
                  </td>
                  {#if event.recipients.some((x) => x.recovered_cents)}<td class="num">{r.recovered_cents ? money0(r.recovered_cents) : "—"}</td>{/if}
                  <td class="num" class:down={r.duties_cents > 0}>
                    {r.exempt && !r.duties_cents ? "exonéré" : money0(r.duties_cents)}
                    {#if unsureHeirs.some((h) => h.person_id === r.person_id)}<span class="muted small block">à confirmer</span>{/if}
                  </td>
                  <td class="num strong">{money0(r.net_cents)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>

        {#each unsureHeirs as h (h.person_id)}
          <p class="field-warn" role="note">À confirmer : {h.name} paierait entre {money0(h.duties_low_cents)} et {money0(h.duties_cents)} sur l'héritage. Thunes compte le plus élevé. <Help entry={SUCCESSION_HELP.unsure} /></p>
        {/each}
        {#if event.after_id === null && spouse && setup?.union !== "concubin"}
          <p class="muted small">Le logement : {married ? "le conjoint peut y rester au moins un an, et toute sa vie s'il le demande dans l'année" : "le partenaire de PACS peut y rester un an"}. <Help entry={ESTATE_HELP.housing_right} /></p>
        {/if}
        {#if devolution?.step_children && event.after_id === null}
          <p class="warning small" role="note">Un enfant n'est pas celui des deux : {name(devolution.partner_id)} reçoit 1/4 en pleine propriété, sans le choix de l'usufruit. <Help entry={ESTATE_HELP.step_children} /></p>
        {/if}
        {#if event.insurance_to_estate_cents > 0}
          <p class="warning small" role="alert">{money0(event.insurance_to_estate_cents)} d'assurance vie n'ont pas de bénéficiaire qui puisse les recevoir : ils sont comptés dans l'héritage ci-dessus, sans l'abattement de 152 500 € par bénéficiaire. <button class="link" onclick={() => openTransmission("assurances")}>Désigner les bénéficiaires</button></p>
        {/if}
        {#if event.insurance_deferred_cents > 0}
          <p class="muted small">{money0(event.insurance_deferred_cents)} de contrats souscrits à deux continuent pour le survivant : rien n'est versé à ce décès.</p>
        {/if}
        {#if succ && !succ.estate.complete}
          <p class="muted small">
            {#if succ.deceased_id === me?.id}
              Sans enfant, d'autres proches peuvent hériter : tes parents, frères et sœurs (ou leurs enfants), sinon tes grands-parents, et si aucun n'est en vie tes oncles, tantes et cousins. Renseigne-les, avec leur côté. Les droits sont un minimum.
            {:else}
              Sans enfant, d'autres proches de {name(succ.deceased_id)} peuvent hériter (ses parents, frères et sœurs) : Thunes ne suit que ta famille. Les droits sont un minimum.
            {/if}
            <button class="link" onclick={() => go("famille", "foyer")}>Mon foyer</button>
          </p>
        {/if}

        {#if succ}
          {@const e = succ.estate}
          <details class="calc">
            <summary>Le calcul de l'héritage (hors assurance vie)</summary>
            {#if e.lines.length}
              <table>
                <thead><tr><th>Compte ou bien</th><th class="num">Part comptée</th><th class="num">Montant</th></tr></thead>
                <tbody>
                  {#each e.lines as l (l.account_id)}
                    <tr>
                      <td>{l.name}{l.matrimonial ? " (au survivant par le contrat de mariage)" : ""}</td>
                      <td class="num">{shareOf(l.factor)}</td>
                      <td class="num">{money0(l.cents)}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {/if}
            <table>
              <tbody>
                <tr><td>Comptes et biens (sa part) <Help entry={SUCCESSION_HELP.gross} /></td><td class="num">{money0(e.gross_cents - Math.max(0, e.participation_cents))}</td></tr>
                {#if e.main_home_allowance_cents}<tr><td>Abattement de 20 % sur la résidence principale <Help entry={SUCCESSION_HELP.main_home} /></td><td class="num">− {money0(e.main_home_allowance_cents)}</td></tr>{/if}
                {#if e.participation_cents > 0}<tr><td>Créance de participation sur {name(devolution?.partner_id)} <Help entry={ESTATE_HELP.participation} /></td><td class="num">{money0(e.participation_cents)}</td></tr>{/if}
                {#if e.participation_cents < 0}<tr><td>Créance de participation due à {name(devolution?.partner_id)} <Help entry={ESTATE_HELP.participation} /></td><td class="num">− {money0(-e.participation_cents)}</td></tr>{/if}
                {#if e.debts_cents + Math.min(0, e.participation_cents)}<tr><td>Dettes restant dues <Help entry={SUCCESSION_HELP.debts} /></td><td class="num">− {money0(e.debts_cents + Math.min(0, e.participation_cents))}</td></tr>{/if}
                {#if e.funeral_cents}<tr><td>Frais d'obsèques (forfait) <Help entry={SUCCESSION_HELP.funeral} /></td><td class="num">− {money0(e.funeral_cents)}</td></tr>{/if}
                <tr class="total"><td>Actif net taxable</td><td class="num">{money0(e.value_cents)}</td></tr>
                {#each succ.bequests as b (b.bequest_id)}
                  <tr><td>dont legs à {personById(b.beneficiary_id)?.name ?? "?"} ({b.label}) <Help entry={ESTATE_HELP.bequests} /></td><td class="num">{money0(b.cents)}</td></tr>
                {/each}
              </tbody>
            </table>
            {#if e.insurance_repaid_cents}<p class="muted small">L'assurance emprunteur rembourserait {money0(e.insurance_repaid_cents)} de crédit : cette dette disparaît, elle n'est pas déduite.</p>{/if}
            {#if e.matrimonial_cents}<p class="muted small">{money0(e.matrimonial_cents)} de biens communs vont au survivant par le contrat de mariage, hors succession.</p>{/if}
            {#if e.praslicka_cents}<p class="muted small">La moitié des contrats d'assurance vie du conjoint encore en cours ({money0(e.praslicka_cents)}) compte dans le partage entre héritiers, sans droits à payer maintenant.</p>{/if}
            {#if succ.bequests_reduced_cents}
              <p class="warning small" role="note">
                Les legs dépassent la quotité disponible : réduits de {money0(succ.bequests_reduced_cents)}, la part réservée
                aux enfants restant intacte. <Help entry={ESTATE_HELP.bequests} />
              </p>
            {/if}
            {#if succ.civil_recall.length}
              <p class="muted small">
                Ce que chacun a déjà reçu en donation est compté dans sa part, pour que les héritiers soient traités à égalité. <Help entry={SUCCESSION_HELP.civil_recall} />
              </p>
              <table use:cardsPhone>
                <thead><tr><th>Donations rapportées</th><th class="num">Déjà reçu de son vivant</th><th class="num">Part s'il n'y avait pas eu de dons</th><th class="num">Reçoit à la succession</th></tr></thead>
                <tbody>
                  {#each succ.civil_recall as r (r.person_id)}
                    <tr>
                      <td>{personById(r.person_id)?.name ?? "?"}</td>
                      <td class="num">{money0(r.gifts_cents)}</td>
                      <td class="num">{money0(r.legal_cents)}</td>
                      <td class="num">{money0(r.after_cents)}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
              {#if succ.civil_recall.some((r) => r.exceeds)}
                {@const over = succ.civil_recall.filter((r) => r.exceeds)}
                <p class="muted small">
                  {over.map((r) => personById(r.person_id)?.name ?? "?").join(" et ")} {over.length > 1 ? "ont" : "a"} déjà
                  reçu plus que sa part : rien de plus dans la succession, et le notaire règle la différence avec les autres
                  héritiers.
                </p>
              {/if}
            {/if}
            {#if succ.outside_share_excess_cents}
              <p class="warning small" role="note">
                Les donations « hors part successorale » dépassent la quotité disponible de {money0(succ.outside_share_excess_cents)} :
                les enfants pourraient demander à réduire cet excédent. <Help topic="gift.outside_share" />
              </p>
            {/if}
            {#if succ.heirs.some((h) => !h.exempt)}
              <table>
                <thead><tr><th>Héritier</th><th class="num">Abattement restant <Help entry={SUCCESSION_HELP.allowance} /></th></tr></thead>
                <tbody>
                  {#each succ.heirs.filter((h) => !h.exempt) as h (h.person_id)}
                    <tr>
                      <td>{h.name}</td>
                      <td class="num">{money0(h.allowance_cents)}{#if h.recalled_cents}<span class="muted small block">{money0(h.recalled_cents)} déjà donnés</span>{/if}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {/if}
          </details>
        {/if}

        <p class="links">
          <button class="bridge" onclick={() => openTransmission("assurances")}>Qui reçoit chaque contrat, et les clauses : Assurance vie, PER, prévoyance</button>
        </p>
      {/if}
    </section>
  {:else}
    <section class="card">
      <p class="muted">Ajoute-toi et tes proches dans Mon foyer pour voir qui hériterait de quoi.</p>
      <p><button class="btn primary small" onclick={() => go("famille", "foyer")}>Mon foyer</button></p>
    </section>
  {/if}

  <section class="card situation" aria-labelledby="sit-title">
    <h3 id="sit-title">Les hypothèses</h3>
    <div class="chips">
      {#if spouse}
        <span class="chip">
          <Avatar person={me} size={18} /><Avatar person={spouse} size={18} />
          Toi et {spouse.name} : <b>{setup?.union ? UNION_SHORT[setup.union] : "statut non précisé"}</b>
          <Help entry={ESTATE_HELP.union} />
          <button class="link" onclick={() => openPerson(spouse.id)}>Modifier</button>
        </span>
        <label class="chip check">
          <input type="checkbox" checked={setup?.provision ?? false} disabled={saving}
            onchange={(e) => save(e.currentTarget.checked, setup?.option ?? null)} />
          {#if married}
            Toi et {spouse.name} avez fait une donation au dernier vivant <Help entry={ESTATE_HELP.provision_married} />
          {:else}
            Toi et {spouse.name} avez fait un testament l'un pour l'autre <Help entry={ESTATE_HELP.provision_will} />
          {/if}
        </label>
        {#if married && devolution?.option}
          <span class="chip">Choix de {name(devolution.partner_id)} : <b>{SPOUSE_OPTIONS[devolution.option].label.toLowerCase()}</b></span>
        {/if}
      {:else if lateSpouse}
        <span class="chip">Depuis le décès de {lateSpouse.name} ({date(lateSpouse.death_date ?? "")}) : tes héritiers sont tes enfants.</span>
        <button class="link" onclick={() => go("patrimoine")}>Ce que tu as reçu en usufruit s'éteint avec toi, hors de ta succession : vérifie les propriétaires de tes comptes</button>
      {:else}
        <span class="chip">Pas de conjoint dans ton foyer : tes héritiers sont tes enfants (ou leurs enfants), sinon tes parents et tes frères et sœurs (ou leurs enfants), sinon tes grands-parents, oncles, tantes et cousins.</span>
      {/if}
      {#if canRenounce.length}
        <span class="chip" role="group" aria-label="Simuler une renonciation">
          Simuler une renonciation à l'héritage <Help entry={ESTATE_HELP.renounce} />
          {#each canRenounce as id (id)}
            <button class="link" aria-pressed={renounced.includes(id)} onclick={() => toggleRenounce(id)}>{renounced.includes(id) ? "✓ " : ""}{name(id)}</button>
          {/each}
        </span>
      {/if}
      {#if giftable > 0}
        <span class="chip">
          Encore donnable sans droits : <b class="num good">{money0(giftable)}</b>
          <button class="link" onclick={() => openTransmission("donations")}>Donations</button>
        </span>
      {/if}
    </div>
    {#if spouse}<UnionNotice union={setup?.union ?? null} consequence="Pacsés ou en concubinage, ton conjoint n'hériterait de rien sans testament." />{/if}
    {#if setup?.union === "marie_participation"}
      <p class="muted small">Participation aux acquêts : celui qui s'est le moins enrichi pendant le mariage reçoit la moitié de la différence au premier décès. Indique « bien propre » dans la fiche des comptes que vous aviez avant le mariage ou avez reçus. <Help entry={ESTATE_HELP.participation} /></p>
    {/if}
  </section>

  <Bequests onChange={load} />

  <!-- two deaths compared: meaningless while one person renounces -->
  {#if optionSet && optionSet.rows.length > 1 && !renounced.length}
    <section class="card" aria-labelledby="opt-title">
      <h3 id="opt-title">
        Si {name(optionSet.first_id)} décède en premier : {married ? `le choix de ${name(optionSet.survivor_id)}` : "avec ou sans testament"}
        <Help entry={married ? ESTATE_HELP.option : ESTATE_HELP.provision_will} />
      </h3>
      <p class="muted small">Les droits de succession sur les deux décès, {values}. {married ? "Choisis l'option à appliquer dans les calculs." : "Coche votre situation."}{unsureGap ? " Là où les droits sont à confirmer, le montant le plus élevé." : ""}</p>
      <fieldset>
        <legend class="sr-only">{married ? "Option du conjoint" : "Testament"}</legend>
        <div class="table-wrap">
          <table class="options" use:cardsPhone>
            <thead>
              <tr>
                <th>{married ? "Option" : "Situation"}</th>
                <th class="num">{name(optionSet.survivor_id)} reçoit</th>
                <th class="num">Droits 1<sup>er</sup> décès</th>
                <th class="num">Droits 2<sup>e</sup> décès</th>
                <th class="num">Total des droits</th>
                <th class="num">Les enfants gardent</th>
              </tr>
            </thead>
            <tbody>
              {#each optionSet.rows as o (`${o.option}-${o.provision}`)}
                <tr class:on={o.current}>
                  <td>
                    <label class="opt">
                      <input type="radio" name="spouse-option" checked={o.current} disabled={saving} onchange={() => pick(o)} />
                      <span>
                        <b>{rowLabel(o)}</b>
                        <Help entry={{ title: rowLabel(o), text: rowDetail(o) }} />
                        {#if o.option === "usufruit" && !setup?.provision}<span class="tag">par défaut</span>{/if}
                        {#if cheapest === o}<span class="tag good">le moins de droits</span>{/if}
                        {#if richest === o}<span class="tag good">le plus pour les enfants</span>{/if}
                      </span>
                    </label>
                  </td>
                  <td class="num">{money0(o.spouse_cents)}</td>
                  <td class="num" class:down={o.first_duties_cents + o.spouse_duties_cents > 0}>{money0(o.first_duties_cents + o.spouse_duties_cents)}</td>
                  <td class="num" class:down={o.second_duties_cents > 0}>{money0(o.second_duties_cents)}</td>
                  <td class="num strong">{money0(total(o))}</td>
                  <td class="num strong">{money0(o.children_net_cents)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </fieldset>
      {#if married}
        <p class="muted small">Le choix appartient au conjoint, au décès. « Par défaut » : s'il ne répond pas dans les 3 mois quand un héritier le lui demande, il a l'usufruit de tout. Les deux décès sont comptés {values} : plus le second est lointain, moins l'usufruit pèse pour les enfants.</p>
      {/if}
    </section>
  {/if}

  <p class="muted small">
    Estimation {setup?.provision ? "avec la disposition indiquée" : "sans testament"}, {values}{years ? ` (le ${date(data.as_of)}, sans nouveaux versements ni donations)` : ""}, selon les règles du Code civil et le barème des droits actuel. Le notaire fait foi.
    Ce que Thunes ne calcule pas <Help entry={ESTATE_HELP.limits} />
  </p>
{/if}

<style>
  section { display: flex; flex-direction: column; gap: 10px; margin-bottom: 12px; }
  h3 { margin: 0; font-size: 15px; display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  p { margin: 0; }
  fieldset { border: 0; margin: 0; padding: 0; min-width: 0; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
  .synthesis { font-size: 14px; }
  .chips { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .chip { display: inline-flex; align-items: center; gap: 6px; flex-wrap: wrap; padding: 4px 10px; border-radius: 14px; background: var(--surface-2); font-size: 13px; }
  .check { cursor: pointer; }
  .horizon { display: flex; align-items: center; gap: 6px; }
  .link { background: none; border: none; padding: 0; color: var(--accent); cursor: pointer; font: inherit; text-align: left; }
  .link:hover { text-decoration: underline; }
  .ev-head { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 10px; }
  .kpis div { display: flex; flex-direction: column; gap: 2px; padding: 10px; background: var(--surface-2); border-radius: var(--radius-sm); }
  .kpis b { font-size: 18px; }
  .split { display: flex; height: 12px; border-radius: 6px; overflow: hidden; gap: 2px; }
  .split .tax, .legend .tax { background: var(--bad); }
  .legend { list-style: none; margin: -4px 0 0; padding: 0; display: flex; flex-wrap: wrap; gap: 4px 16px; font-size: 12px; color: var(--text-secondary); }
  .legend li { display: inline-flex; align-items: center; gap: 6px; }
  .legend i { width: 10px; height: 10px; border-radius: 3px; display: inline-block; }
  .table-wrap { overflow-x: auto; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  td, th { padding: 6px; border-bottom: 1px solid var(--border); text-align: left; vertical-align: top; }
  th { color: var(--text-secondary); font-weight: 500; font-size: 12px; }
  .num { text-align: right; font-variant-numeric: tabular-nums; white-space: nowrap; }
  .options tr.on { background: color-mix(in srgb, var(--accent) 8%, transparent); }
  .opt { display: flex; gap: 8px; align-items: flex-start; cursor: pointer; }
  .opt input { margin-top: 3px; }
  .person { display: inline-flex; align-items: flex-start; gap: 6px; }
  .dot { width: 22px; height: 22px; border-radius: 50%; background: var(--surface-3); display: inline-block; }
  .block { display: block; }
  .tag { white-space: nowrap; display: inline-block; font-size: 11px; padding: 1px 6px; border-radius: 8px; background: var(--surface-3); margin-left: 4px; }
  .tag.good { background: color-mix(in srgb, var(--good) 18%, transparent); }
  .total td { font-weight: 600; border-bottom: none; }
  .calc summary { cursor: pointer; font-size: 13px; color: var(--text-secondary); }
  .calc[open] { display: flex; flex-direction: column; gap: 8px; }
  .links { display: flex; flex-direction: column; gap: 4px; align-items: flex-start; }
  .strong { font-weight: 650; }
  .good { color: var(--good); }
  .down { color: var(--bad); }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  .warning { color: var(--warn); }
  @media (max-width: 720px) {
    .scenario { width: 100%; overflow-x: auto; }
  }
</style>
