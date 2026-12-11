<script lang="ts">
  // Famille › Transmission › Vue d'ensemble: on each death, what every person receives
  // through the estate, the marriage contract and life insurance, what they already
  // received as gifts, and the duties. The engines stay single sources: the clauses
  // and contracts live in « Assurances vie et PER », the envelopes and the simulator in
  // « Donations »; this page sums them up and links there.
  import {
    api, errorMessage,
    type DeathEvent, type Recipient, type SpouseOption, type TransmissionOverview,
  } from "./api";
  import Avatar from "./Avatar.svelte";
  import Help from "./Help.svelte";
  import Seg from "./Seg.svelte";
  import UnionNotice from "./UnionNotice.svelte";
  import { ESTATE_HELP, SUCCESSION_HELP } from "./help";
  import { money0, shareOf } from "./format";
  import { openPerson, openTransmission } from "./nav.svelte";
  import { people, personById, personColor } from "./scope.svelte";
  import { SPOUSE_OPTIONS, UNION_SHORT, isMarried } from "./union";

  let { refreshKey = 0 }: { refreshKey?: number } = $props();
  let data = $state<TransmissionOverview | null>(null);
  let error = $state("");
  let saving = $state(false);
  /** The scenario shown: index in `data.events`. */
  let picked = $state(0);

  async function load() {
    try {
      data = await api.transmissionOverview();
      error = "";
      if (picked >= data.events.length) picked = 0;
    } catch (e) {
      error = errorMessage(e);
    }
  }
  $effect(() => {
    void refreshKey;
    load();
  });

  const setup = $derived(data?.setup);
  const spouse = $derived(people.list.find((p) => !p.archived && p.relation === "conjoint" && !p.death_date));
  const married = $derived(!!spouse && (setup?.union === null || isMarried(setup?.union)));
  const event = $derived<DeathEvent | undefined>(data?.events[picked]);
  const name = (id: number | null | undefined) => (id === null || id === undefined ? "?" : (personById(id)?.name ?? "?"));
  const scenarios = $derived(
    (data?.events ?? []).map((e, i) => ({
      value: i,
      label: e.after_id !== null ? `Les deux décès (${name(e.after_id)} puis ${name(e.deceased_id)})` : `Décès de ${name(e.deceased_id)}`,
    })),
  );
  /** The option applied, read on the first death of the elder (where the choice happens). */
  const chosen = $derived(
    data?.events.find((e) => e.deceased_id === data?.first_id && e.after_id === null)?.succession?.estate.devolution?.option ?? null,
  );
  /** Lowest total duties over both deaths, to point it out. */
  const cheapest = $derived(
    data?.options.length
      ? data.options.reduce((a, b) => (b.first_duties_cents + b.second_duties_cents < a.first_duties_cents + a.second_duties_cents ? b : a)).option
      : null,
  );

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

  /** "1/4 en pleine propriété", "usufruit de tout", "nue-propriété de 1/2"… */
  function rights(r: Recipient): string {
    const parts: string[] = [];
    const f = (x: number) => (Math.abs(x - 1) < 1e-6 ? "tout" : Math.abs(x - 0.25) < 1e-6 ? "1/4" : Math.abs(x - 0.75) < 1e-6 ? "3/4" : Math.abs(x - 1 / 3) < 1e-6 ? "1/3" : Math.abs(x - 0.5) < 1e-6 ? "1/2" : shareOf(x));
    if (r.full > 0) parts.push(`${f(r.full)} en pleine propriété`);
    if (r.usufruct > 0) parts.push(`usufruit de ${f(r.usufruct)}`);
    if (r.bare > 0) parts.push(`nue-propriété de ${f(r.bare)}`);
    return parts.join(" + ");
  }
  /** "Emma", "Emma et Hugo", "Emma, Hugo et Jules", beyond: "ses 4 proches". */
  function names(ids: number[]): string {
    const n = ids.map((id) => name(id));
    if (n.length > 3) return `ses ${n.length} proches`;
    return n.length > 1 ? `${n.slice(0, -1).join(", ")} et ${n[n.length - 1]}` : (n[0] ?? "");
  }
  const colorOf = (r: Recipient) => (r.person_id !== null ? personColor(personById(r.person_id)) : "var(--text-muted)");
  const deceasedSetupLabel = $derived(setup?.union ? UNION_SHORT[setup.union] : "statut non précisé");
</script>

{#if error}<p class="error">{error}</p>{/if}

{#if data}
  <section class="card situation" aria-labelledby="sit-title">
    <h3 id="sit-title">Votre situation</h3>
    {#if spouse}
      <p class="line">
        <Avatar person={personById(people.list.find((p) => p.relation === "moi")?.id ?? -1)} size={20} />
        <Avatar person={spouse} size={20} />
        <span>Toi et {spouse.name} : <b>{deceasedSetupLabel}</b> <Help entry={ESTATE_HELP.union} /></span>
        <button class="btn ghost small" onclick={() => openPerson(spouse.id)}>Modifier</button>
      </p>
      <UnionNotice union={setup?.union ?? null} consequence="Pacsés ou en concubinage, ton conjoint n'hériterait de rien sans testament." />
      <label class="check">
        <input type="checkbox" checked={setup?.provision ?? false} disabled={saving}
          onchange={(e) => save(e.currentTarget.checked, setup?.option ?? null)} />
        {#if married}
          Vous avez fait une donation au dernier vivant (donation entre époux) <Help entry={ESTATE_HELP.provision_married} />
        {:else}
          Vous avez fait un testament l'un pour l'autre <Help entry={ESTATE_HELP.provision_will} />
        {/if}
      </label>
      {#if setup?.union === "marie_participation"}
        <p class="muted small">Participation aux acquêts : calculé comme une séparation de biens. Au décès, celui qui s'est le moins enrichi pendant le mariage reçoit une créance que le notaire calcule : elle peut changer les montants.</p>
      {/if}
    {:else}
      <p class="muted small">Pas de conjoint dans ton foyer : tes héritiers sont tes enfants, sinon tes parents et tes frères et sœurs.</p>
    {/if}
    {#if married && people.list.some((p) => p.relation === "enfant" && !p.archived)}
      <p class="muted small">Thunes suppose que tous les enfants sont communs au couple. Avec un enfant d'une autre union, le conjoint marié ne peut prendre que 1/4 en pleine propriété (sauf donation au dernier vivant).</p>
    {/if}

    {#if data.gifts.some((g) => g.donee_ids.length > 0)}
      <div class="gifts" aria-label="Donations">
        {#each data.gifts.filter((g) => g.donee_ids.length > 0) as g (g.donor_id)}
          <div class="gift">
            <Avatar person={personById(g.donor_id)} size={22} />
            <span>
              <b>{name(g.donor_id)}</b>
              {#if g.given_cents}a déjà donné <b class="num">{money0(g.given_cents)}</b> et peut encore donner{:else}n'a rien donné et peut donner{/if}
              <b class="num good">{money0(g.tax_free_left_cents)}</b> sans droits, en tout, à {names(g.donee_ids)}.
            </span>
          </div>
        {/each}
        <button class="bridge" onclick={() => openTransmission("donations")}>Le détail par proche et le simulateur : Donations</button>
      </div>
    {/if}
  </section>

  {#if data.options.length > 1 && data.first_id !== null}
    <section class="card" aria-labelledby="opt-title">
      <h3 id="opt-title">Si {name(data.first_id)} décède en premier : le choix de {spouse?.name ?? "son conjoint"} <Help entry={ESTATE_HELP.option} /></h3>
      <p class="muted small">Ce que chaque option donne sur les deux décès, en droits de succession (les droits d'assurance vie n'en dépendent presque pas). Choisis celle à appliquer dans les calculs ci-dessous.</p>
      <div class="table-wrap">
        <table class="options">
          <thead>
            <tr>
              <th></th>
              <th class="num">{spouse?.name ?? "Le conjoint"} reçoit (valeur fiscale)</th>
              <th class="num">Droits des enfants au 1<sup>er</sup> décès</th>
              <th class="num">au 2<sup>d</sup> décès</th>
              <th class="num">Les enfants reçoivent en tout, net</th>
            </tr>
          </thead>
          <tbody>
            {#each data.options as o (o.option)}
              <tr class:on={chosen === o.option}>
                <td>
                  <label class="opt">
                    <input type="radio" name="spouse-option" checked={chosen === o.option} disabled={saving}
                      onchange={() => save(setup?.provision ?? false, o.option)} />
                    <span>
                      <b>{SPOUSE_OPTIONS[o.option].label}</b>
                      {#if o.option === "usufruit"}<span class="tag">par défaut</span>{/if}
                      {#if cheapest === o.option}<span class="tag good">le moins de droits</span>{/if}
                      <span class="muted small block">{SPOUSE_OPTIONS[o.option].detail}</span>
                    </span>
                  </label>
                </td>
                <td class="num">{money0(o.spouse_cents)}</td>
                <td class="num" class:down={o.first_duties_cents > 0}>{money0(o.first_duties_cents)}</td>
                <td class="num" class:down={o.second_duties_cents > 0}>{money0(o.second_duties_cents)}</td>
                <td class="num strong">{money0(o.children_net_cents)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <p class="muted small">Le choix appartient au conjoint, au décès. « Par défaut » : s'il ne répond pas dans les 3 mois quand un héritier le lui demande, il a l'usufruit de tout.</p>
    </section>
  {/if}

  {#if scenarios.length}
    <section class="card event" aria-labelledby="ev-title">
      <div class="ev-head">
        <h3 id="ev-title">Ce que chacun recevrait <Help entry={ESTATE_HELP.recipients} /></h3>
        {#if scenarios.length > 1}<Seg label="Décès simulé" options={scenarios} bind:value={picked} small />{/if}
      </div>
      {#if event}
        {@const succ = event.succession}
        <p class="muted small">
          {#if event.after_id !== null}
            {name(event.after_id)} décède le premier, puis {name(event.deceased_id)}, aux valeurs d'aujourd'hui. <Help entry={ESTATE_HELP.second} />
            {#if event.inherited_from_first_cents}{name(event.deceased_id)} transmet aussi {money0(event.inherited_from_first_cents)} reçus au premier décès.{/if}
          {:else}
            Si le décès survenait aujourd'hui, sans testament{setup?.provision ? " (avec la disposition indiquée plus haut)" : ""}.
          {/if}
        </p>

        <div class="kpis">
          <div><span class="muted small">Transmis, net de droits</span><b class="num good">{money0(event.net_cents)}</b></div>
          <div><span class="muted small">Droits à payer</span><b class="num" class:down={event.duties_cents > 0}>{money0(event.duties_cents)}{succ && !succ.estate.complete ? " au moins" : ""}</b></div>
          {#if event.insurance_cents}<div><span class="muted small">dont assurance vie et PER</span><b class="num">{money0(event.insurance_cents)}</b></div>{/if}
          {#if event.gifts_cents}<div><span class="muted small">Déjà donné de son vivant</span><b class="num">{money0(event.gifts_cents)}</b></div>{/if}
        </div>

        {#if event.net_cents + event.duties_cents > 0}
          <div class="split" role="img" aria-label="Répartition : {event.recipients.filter((r) => r.net_cents > 0).map((r) => `${r.name} ${money0(r.net_cents)}`).join(', ')}{event.duties_cents ? `, droits ${money0(event.duties_cents)}` : ''}">
            {#each event.recipients as r (r.person_id ?? r.name)}
              {#if r.net_cents > 0}<span style:flex={r.net_cents} style:background={colorOf(r)}></span>{/if}
            {/each}
            {#if event.duties_cents > 0}<span class="tax" style:flex={event.duties_cents}></span>{/if}
          </div>
        {/if}

        <div class="table-wrap">
          <table class="who">
            <thead>
              <tr>
                <th>Personne</th>
                <th class="num">Déjà reçu en donation <Help entry={ESTATE_HELP.gifts} /></th>
                <th class="num">Héritage <Help entry={ESTATE_HELP.inheritance} /></th>
                {#if event.recipients.some((r) => r.matrimonial_cents)}<th class="num">Contrat de mariage <Help entry={ESTATE_HELP.matrimonial} /></th>{/if}
                <th class="num">Assurance vie et PER <Help entry={ESTATE_HELP.insurance} /></th>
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
                      <span>{r.name}{#if rights(r)}<span class="muted small block">{rights(r)}</span>{/if}</span>
                    </span>
                  </td>
                  <td class="num muted">{r.gifts_cents ? money0(r.gifts_cents) : "—"}</td>
                  <td class="num">{r.inheritance_cents ? money0(r.inheritance_cents) : "—"}</td>
                  {#if event.recipients.some((x) => x.matrimonial_cents)}<td class="num">{r.matrimonial_cents ? money0(r.matrimonial_cents) : "—"}</td>{/if}
                  <td class="num">{r.insurance_cents ? money0(r.insurance_cents) : "—"}</td>
                  {#if event.recipients.some((x) => x.recovered_cents)}<td class="num">{r.recovered_cents ? money0(r.recovered_cents) : "—"}</td>{/if}
                  <td class="num" class:down={r.duties_cents > 0}>{r.exempt && !r.duties_cents ? "exonéré" : money0(r.duties_cents)}</td>
                  <td class="num strong">{money0(r.net_cents)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>

        {#if event.insurance_to_estate_cents > 0}
          <p class="warning small" role="alert">{money0(event.insurance_to_estate_cents)} d'assurance vie n'ont pas de bénéficiaire qui puisse les recevoir : ils sont comptés dans l'héritage ci-dessus, sans l'abattement de 152 500 € par bénéficiaire. <button class="link" onclick={() => openTransmission("assurances")}>Désigner les bénéficiaires</button></p>
        {/if}
        {#if event.insurance_deferred_cents > 0}
          <p class="muted small">{money0(event.insurance_deferred_cents)} de contrats souscrits à deux continuent pour le survivant : rien n'est versé à ce décès.</p>
        {/if}
        {#if succ && !succ.estate.complete}
          <p class="muted small">Sans enfant, d'autres proches peuvent hériter (parents{succ.deceased_id === people.list.find((p) => p.relation === "moi")?.id ? "" : " de " + name(succ.deceased_id)}, frères et sœurs) : renseigne-les dans Mon foyer. Les droits sont un minimum.</p>
        {/if}

        {#if succ}
          {@const e = succ.estate}
          <details class="calc">
            <summary>Le calcul de l'héritage (hors assurance vie)</summary>
            <table>
              <tbody>
                <tr><td>Comptes et biens (sa part) <Help entry={SUCCESSION_HELP.gross} /></td><td class="num">{money0(e.gross_cents)}</td></tr>
                {#if e.main_home_allowance_cents}<tr><td>Abattement de 20 % sur la résidence principale <Help entry={SUCCESSION_HELP.main_home} /></td><td class="num">− {money0(e.main_home_allowance_cents)}</td></tr>{/if}
                {#if e.debts_cents}<tr><td>Dettes restant dues <Help entry={SUCCESSION_HELP.debts} /></td><td class="num">− {money0(e.debts_cents)}</td></tr>{/if}
                {#if e.funeral_cents}<tr><td>Frais d'obsèques (forfait) <Help entry={SUCCESSION_HELP.funeral} /></td><td class="num">− {money0(e.funeral_cents)}</td></tr>{/if}
                <tr class="total"><td>Actif net taxable</td><td class="num">{money0(e.value_cents)}</td></tr>
              </tbody>
            </table>
            {#if e.insurance_repaid_cents}<p class="muted small">L'assurance emprunteur rembourserait {money0(e.insurance_repaid_cents)} de crédit : cette dette disparaît, elle n'est pas déduite.</p>{/if}
            {#if e.matrimonial_cents}<p class="muted small">{money0(e.matrimonial_cents)} de biens communs vont au survivant par le contrat de mariage, hors succession.</p>{/if}
            {#if e.praslicka_cents}<p class="muted small">La moitié des contrats d'assurance vie du conjoint encore en cours ({money0(e.praslicka_cents)}) compte dans le partage entre héritiers, sans droits à payer maintenant.</p>{/if}
            <table>
              <thead><tr><th>Héritier</th><th class="num">Reçoit</th><th class="num">Abattement restant <Help entry={SUCCESSION_HELP.allowance} /></th><th class="num">Droits</th></tr></thead>
              <tbody>
                {#each succ.heirs as h (h.person_id)}
                  <tr>
                    <td>{h.name}</td>
                    <td class="num">{money0(h.share_cents)}</td>
                    <td class="num">{h.exempt ? "exonéré" : money0(h.allowance_cents)}{#if h.recalled_cents}<span class="muted small block">{money0(h.recalled_cents)} déjà donnés</span>{/if}</td>
                    <td class="num">{h.exempt ? "0 €" : money0(h.duties_cents)}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </details>
        {/if}

        <p class="links">
          <button class="bridge" onclick={() => openTransmission("assurances")}>Qui reçoit chaque contrat, et les clauses : Assurances vie et PER</button>
          <button class="bridge" onclick={() => openTransmission("donations")}>Donner de son vivant : Donations</button>
        </p>
      {/if}
    </section>
  {:else}
    <section class="card">
      <p class="muted">Ajoute-toi et tes proches dans Mon foyer pour voir qui hériterait de quoi.</p>
    </section>
  {/if}
  <p class="muted small">Estimation sans testament (sauf disposition indiquée), aux valeurs d'aujourd'hui, selon les règles du Code civil et le barème 2026. Le notaire fait foi.</p>
{/if}

<style>
  section { display: flex; flex-direction: column; gap: 10px; margin-bottom: 12px; }
  h3 { margin: 0; font-size: 15px; display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  p { margin: 0; }
  .line { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .check { display: flex; gap: 8px; align-items: center; font-size: 13px; }
  .gifts { display: flex; flex-direction: column; gap: 6px; padding-top: 8px; border-top: 1px solid var(--border); }
  .gift { display: flex; align-items: center; gap: 8px; font-size: 13px; }
  .ev-head { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 10px; }
  .kpis div { display: flex; flex-direction: column; gap: 2px; padding: 10px; background: var(--surface-2); border-radius: var(--radius-sm); }
  .kpis b { font-size: 18px; }
  .split { display: flex; height: 12px; border-radius: 6px; overflow: hidden; gap: 2px; }
  .split .tax { background: var(--bad); }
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
  .tag { font-size: 11px; padding: 1px 6px; border-radius: 8px; background: var(--surface-3); margin-left: 4px; }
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
</style>
