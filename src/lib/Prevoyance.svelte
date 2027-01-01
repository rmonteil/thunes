<script lang="ts">
  // Death covers (prévoyance): the capital an insurer pays on death, usually through
  // the employer's group contract. Entered here; the capital then counts in the
  // life-insurance estimate above and in Vue d'ensemble, like a life insurance.
  import { api, errorMessage, type Beneficiary, type CoverView, type DeathCover, type Kinship } from "./api";
  import Avatar from "./Avatar.svelte";
  import DateField from "./DateField.svelte";
  import Help from "./Help.svelte";
  import Seg from "./Seg.svelte";
  import { COVER_HELP } from "./help";
  import { amountField, date, money0, parseDecimal, parseEuros } from "./format";
  import { kinshipOf, people, personById } from "./scope.svelte";

  let { onChanged }: { onChanged?: () => void } = $props();

  let covers = $state<CoverView[]>([]);
  let provident = $state<[number, number][]>([]);
  let error = $state("");
  let loaded = $state(false);

  /** Beneficiary row as typed: a tracked person, « Mes héritiers » or another name. */
  interface Row { who: number | "heirs" | "other"; label: string; pct: string; rank: number }
  interface Form {
    c: DeathCover;
    capital: string; share: string; child: string; salary: string; dependents: string;
    premium: string; spouse: string; education: string; until: string;
    clause: "type" | "designated"; rows: Row[];
  }
  let form = $state<Form | null>(null);
  let formEl = $state<HTMLElement>();
  /** Two-step delete, as on the account and property sheets. */
  let confirmDelete = $state(false);
  /** What Thunes uses when the reference salary is left empty (shown as the placeholder). */
  let salaryHint = $state("D'après les bulletins");
  let dependentsHint = $state("Enfants mineurs");

  async function load() {
    try {
      const r = await api.deathCoverReport();
      covers = r.covers;
      provident = r.provident;
    } catch (e) {
      error = errorMessage(e);
    } finally {
      loaded = true;
    }
  }
  $effect(() => {
    load();
  });

  const name = (id: number | null) => (id === null ? "?" : (personById(id)?.name ?? "?"));
  const insurable = $derived(people.list.filter((p) => !p.archived && !p.death_date && p.in_household));
  /** People whose payslips show a prévoyance contribution but who have no cover here yet. */
  const hinted = $derived(provident.filter(([id]) => !covers.some((v) => v.cover.insured_id === id) && personById(id)));
  const euros = (c: number | null) => (c === null ? "" : amountField(c));
  const pctField = (bp: number | null) => (bp === null ? "" : String(bp / 100).replace(".", ","));

  const SALARY_SOURCE: Record<CoverView["capital"]["salary_source"], string> = {
    saisi: "salaire saisi",
    bulletins: "salaire des 12 derniers bulletins",
    bulletins_partiels: "salaire estimé d'après tes bulletins",
    inconnu: "salaire inconnu",
  };

  function clauseText(v: CoverView): string {
    const ranks = [...new Set(v.clause.map((b) => b.rank))].sort((a, b) => a - b);
    return ranks
      .map((r) =>
        v.clause
          .filter((b) => b.rank === r)
          .map((b) => (b.person_id !== null ? name(b.person_id) : b.label))
          .join(" et "),
      )
      .map((t, i) => (i > 0 && /^Mes h/.test(t) ? t.charAt(0).toLowerCase() + t.slice(1) : t))
      .join(", à défaut ");
  }

  function blank(insured: number): DeathCover {
    return {
      id: 0, insured_id: insured, insurer: "", kind: "collectif", capital_mode: "salaire",
      capital_cents: null, salary_share_bp: null, child_share_bp: null, salary_cents: null, dependents: null,
      annual_premium_cents: null, ends_on: null, spouse_annuity_cents: null, education_annuity_cents: null,
      education_until_age: null, notes: "", reviewed_on: null, beneficiaries: [],
    };
  }

  function toRow(b: Beneficiary): Row {
    const who = b.person_id !== null ? b.person_id : /h[ée]ritier/i.test(b.label) ? "heirs" : "other";
    return { who, label: b.label, pct: pctField(b.share_bp), rank: b.rank };
  }

  /** Opens the form: a cover by id, or a new one for a person. */
  export function open(id: number | null, insured?: number) {
    const v = id !== null ? covers.find((x) => x.cover.id === id) : undefined;
    const c: DeathCover = v ? structuredClone($state.snapshot(v.cover)) : blank(insured ?? insurable[0]?.id ?? 0);
    form = {
      c,
      capital: euros(c.capital_cents),
      share: pctField(c.salary_share_bp),
      child: pctField(c.child_share_bp),
      salary: euros(c.salary_cents),
      dependents: c.dependents === null ? "" : String(c.dependents),
      premium: euros(c.annual_premium_cents),
      spouse: euros(c.spouse_annuity_cents),
      education: euros(c.education_annuity_cents),
      until: c.education_until_age === null ? "" : String(c.education_until_age),
      clause: c.beneficiaries.length > 0 ? "designated" : "type",
      rows: (c.beneficiaries.length ? c.beneficiaries : (v?.clause ?? [])).map(toRow),
    };
    if (!form.rows.length) form.rows = [{ who: "heirs", label: "Mes héritiers", pct: "100", rank: 1 }];
    error = "";
    confirmDelete = false;
    const auto = v && v.cover.salary_cents === null && v.capital.salary_cents !== null ? v.capital.salary_cents : null;
    dependentsHint = v && v.cover.dependents === null ? `Enfants mineurs : ${v.capital.dependents}` : "Enfants mineurs";
    salaryHint = auto !== null ? `D'après les bulletins : ${money0(auto)}` : "D'après les bulletins";
    setTimeout(() => formEl?.scrollIntoView({ block: "nearest", behavior: "smooth" }));
  }

  const optEuros = (s: string) => (s.trim() === "" ? null : parseEuros(s));

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!form) return;
    const f = form;
    const c: DeathCover = { ...$state.snapshot(f.c) };
    const bad = (m: string) => void (error = m);
    if (c.capital_mode === "montant") {
      c.capital_cents = parseEuros(f.capital);
      if (!c.capital_cents || c.capital_cents <= 0) return bad("Indique le montant du capital décès.");
    } else {
      const share = parseDecimal(f.share);
      if (share === null || share <= 0) return bad("Indique le pourcentage du salaire versé (par exemple 300 %).");
      c.salary_share_bp = Math.round(share * 100);
      const child = f.child.trim() ? parseDecimal(f.child) : 0;
      if (child === null || child < 0) return bad("Majoration par enfant : un pourcentage, par exemple 100 %.");
      c.child_share_bp = child ? Math.round(child * 100) : null;
      c.salary_cents = optEuros(f.salary);
      const deps = f.dependents.trim() ? Number(f.dependents) : null;
      if (deps !== null && (!Number.isInteger(deps) || deps < 0)) return bad("Enfants à charge : un nombre entier.");
      c.dependents = deps;
    }
    c.annual_premium_cents = c.kind === "individuel" ? optEuros(f.premium) : null;
    c.spouse_annuity_cents = optEuros(f.spouse);
    c.education_annuity_cents = optEuros(f.education);
    const until = f.until.trim() ? Number(f.until) : null;
    if (until !== null && (!Number.isInteger(until) || until <= 0 || until > 30)) return bad("Âge de fin de la rente éducation : entre 1 et 30 ans.");
    c.education_until_age = until;
    c.beneficiaries = [];
    if (f.clause === "designated") {
      for (const r of f.rows) {
        const pct = parseDecimal(r.pct);
        if (pct === null || pct <= 0 || pct > 100) return bad("Chaque part va de 1 à 100 %.");
        const person = typeof r.who === "number" ? r.who : null;
        const label = r.who === "heirs" ? "Mes héritiers" : r.who === "other" ? r.label.trim() : "";
        if (r.who === "other" && !label) return bad("Donne un nom au bénéficiaire.");
        const kinship: Kinship = person !== null ? kinshipOf(c.insured_id, person) : r.who === "heirs" ? "ligne_directe" : "autre";
        c.beneficiaries.push({
          rank: r.rank, person_id: person, label, kinship, share_bp: Math.round(pct * 100), right: "pleine_propriete",
          birth_date: null, accepted: false, exemption: "aucune", disabled: false, represented: false,
        });
      }
    }
    c.reviewed_on = new Date().toISOString().slice(0, 10);
    try {
      await api.saveDeathCover(c);
      form = null;
      await load();
      onChanged?.();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  async function remove() {
    if (!form?.c.id) return;
    try {
      await api.deleteDeathCover(form.c.id);
      form = null;
      await load();
      onChanged?.();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  const candidates = $derived(people.list.filter((p) => !p.archived && !p.death_date && p.id !== form?.c.insured_id));
  const rankTotal = (rank: number) => form?.rows.filter((r) => r.rank === rank).reduce((s, r) => s + (parseDecimal(r.pct) ?? 0), 0) ?? 0;
</script>

<section class="card cover" aria-labelledby="cover-title">
  <div>
    <h3 id="cover-title">Prévoyance : capital décès <Help entry={COVER_HELP.what} /></h3>
    <p class="muted small">
      L'assurance de ton employeur (ou la tienne) qui verse un capital à tes proches si tu décèdes. Elle s'ajoute aux contrats
      ci-dessus et à la Vue d'ensemble.
    </p>
  </div>

  {#if error && !form}<p class="error small">{error}</p>{/if}

  {#each hinted as [id, yearly] (id)}
    <div class="hint" role="note">
      <span>Les bulletins de paie de <b>{name(id)}</b> montrent {money0(yearly)} de cotisation prévoyance sur un an : il y a donc un capital décès.</span>
      <button class="btn small primary" onclick={() => open(null, id)}>Ajouter ce contrat</button>
    </div>
  {/each}

  {#if covers.length}
    <ul class="list">
      {#each covers as v (v.cover.id)}
        <li class:ended={!v.active}>
          <div class="head">
            <Avatar person={personById(v.cover.insured_id)} size={24} />
            <div class="grow">
              <b>{v.cover.insurer || "Prévoyance"}</b>
              <span class="muted small">
                · {v.cover.kind === "collectif" ? "contrat collectif" : "contrat individuel"} · assuré : {name(v.cover.insured_id)}
              </span>
              {#if !v.active}<span class="tag">Terminé le {date(v.cover.ends_on ?? "")}</span>{/if}
            </div>
            <button class="btn small ghost" onclick={() => open(v.cover.id)}>Modifier</button>
          </div>
          <div class="facts">
            <div>
              <span class="muted small">Capital décès</span>
              <b class="num">{v.capital.capital_cents ? money0(v.capital.capital_cents) : "à compléter"}</b>
              {#if v.cover.capital_mode === "salaire"}
                <span class="muted small">
                  {(v.cover.salary_share_bp ?? 0) / 100} % {v.cover.child_share_bp ? `+ ${v.cover.child_share_bp / 100} % × ${v.capital.dependents} enfant${v.capital.dependents > 1 ? "s" : ""} ` : ""}du salaire
                  {#if v.capital.salary_cents !== null}({money0(v.capital.salary_cents)}, {SALARY_SOURCE[v.capital.salary_source]}){/if}
                </span>
              {/if}
            </div>
            <div>
              <span class="muted small">Droits au décès</span>
              <b class="num">{v.cover.kind === "collectif" ? "aucun" : "en pratique aucun"}</b>
              <span class="muted small">{v.cover.kind === "collectif" ? "contrat d'employeur, hors prélèvement de l'assurance vie" : "seule la prime annuelle est comptée"}</span>
            </div>
            <div>
              <span class="muted small">Versé à</span>
              <b>{clauseText(v)}</b>
              <span class="muted small">{v.default_clause ? "clause type du contrat (à vérifier dans ta notice)" : "bénéficiaires désignés"}</span>
            </div>
          </div>
          {#if v.annuities.spouse_yearly_cents || v.annuities.education.length}
            <p class="small">
              En plus du capital :
              {#if v.annuities.spouse_yearly_cents}rente de conjoint de {money0(v.annuities.spouse_yearly_cents)} par an pour {name(v.annuities.spouse_id)}{v.annuities.education.length ? " ; " : ""}{/if}
              {#each v.annuities.education as e, i (e.child_id)}
                {i ? ", " : "rente éducation : "}{name(e.child_id)} {money0(e.yearly_cents)} par an{e.years !== null ? ` pendant ${e.years} an${e.years > 1 ? "s" : ""} (${money0(e.total_cents ?? 0)})` : ""}
              {/each}.
            </p>
          {/if}
          {#each v.warnings as w}<p class="warning small">{w}</p>{/each}
          {#if v.cover.notes}<p class="muted small">{v.cover.notes}</p>{/if}
        </li>
      {/each}
    </ul>
  {:else if loaded && !form && !hinted.length}
    <p class="muted small">
      Salarié du privé ? Ton employeur a presque toujours un contrat de prévoyance : ta cotisation apparaît sur ta fiche de paie.
      Ajoute-le pour savoir combien recevraient tes proches et qui.
    </p>
  {/if}

  {#if form}
    {@const f = form}
    <form class="form" onsubmit={save} bind:this={formEl} aria-label="Contrat de prévoyance">
      <div class="grid">
        <label class="field"><span>Assuré</span>
          <select class="input" bind:value={f.c.insured_id}>
            {#each insurable as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
          </select>
        </label>
        <label class="field"><span>Assureur ou nom du contrat</span>
          <input class="input" bind:value={f.c.insurer} placeholder="Ex. Malakoff Humanis" />
        </label>
      </div>
      <div class="row-help">
        <Seg label="Type de contrat" bind:value={f.c.kind}
          options={[{ value: "collectif", label: "Contrat de mon employeur" }, { value: "individuel", label: "Contrat individuel" }]} />
        <Help entry={COVER_HELP.kind} />
      </div>
      <div class="row-help">
        <Seg label="Capital décès" bind:value={f.c.capital_mode}
          options={[{ value: "salaire", label: "En % du salaire" }, { value: "montant", label: "Montant fixe" }]} />
        <Help entry={COVER_HELP.capital} />
      </div>
      {#if f.c.capital_mode === "montant"}
        <label class="field"><span>Capital versé au décès</span>
          <input class="input num" bind:value={f.capital} placeholder="0 €" inputmode="decimal" />
        </label>
      {:else}
        <div class="grid">
          <label class="field"><span>Capital (% du salaire brut annuel)</span>
            <input class="input num" bind:value={f.share} placeholder="Ex. 300 %" inputmode="decimal" />
          </label>
          <label class="field"><span>Majoration par enfant à charge (%)</span>
            <input class="input num" bind:value={f.child} placeholder="Facultatif, ex. 100 %" inputmode="decimal" />
          </label>
          <label class="field"><span>Salaire de référence (brut annuel) <Help entry={COVER_HELP.salary} /></span>
            <input class="input num" bind:value={f.salary} placeholder={salaryHint} inputmode="decimal" />
          </label>
          <label class="field"><span>Enfants à charge <Help entry={COVER_HELP.dependents} /></span>
            <input class="input num" bind:value={f.dependents} placeholder={dependentsHint} inputmode="numeric" />
          </label>
        </div>
      {/if}
      <div class="grid">
        {#if f.c.kind === "individuel"}
          <label class="field"><span>Prime annuelle <Help entry={COVER_HELP.premium} /></span>
            <input class="input num" bind:value={f.premium} placeholder="0 €" inputmode="decimal" />
          </label>
        {/if}
        <label class="field"><span>Fin de la garantie <Help entry={COVER_HELP.ends} /></span>
          <DateField bind:value={f.c.ends_on} />
        </label>
      </div>
      <fieldset class="sub">
        <legend>Rentes, s'il y en a <Help entry={COVER_HELP.annuities} /></legend>
        <div class="grid">
          <label class="field"><span>Rente de conjoint (par an)</span>
            <input class="input num" bind:value={f.spouse} placeholder="Aucune" inputmode="decimal" />
          </label>
          <label class="field"><span>Rente éducation (par an et par enfant)</span>
            <input class="input num" bind:value={f.education} placeholder="Aucune" inputmode="decimal" />
          </label>
          <label class="field"><span>Rente éducation versée jusqu'à (âge)</span>
            <input class="input num" bind:value={f.until} placeholder="Ex. 18 ans" inputmode="numeric" />
          </label>
        </div>
      </fieldset>
      <fieldset class="sub">
        <legend>Bénéficiaires du capital <Help entry={COVER_HELP.clause} /></legend>
        <Seg label="Bénéficiaires" bind:value={f.clause}
          options={[{ value: "type", label: "Clause type du contrat" }, { value: "designated", label: "J'ai désigné des bénéficiaires" }]} />
        {#if f.clause === "designated"}
          {#each f.rows as r, i (i)}
            <div class="ben">
              <select class="input" bind:value={r.rank} aria-label="Rang">
                <option value={1}>①</option><option value={2}>② à défaut</option><option value={3}>③ à défaut</option>
              </select>
              <select class="input" bind:value={r.who} aria-label="Bénéficiaire">
                {#each candidates as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
                <option value="heirs">Mes héritiers</option>
                <option value="other">Autre personne…</option>
              </select>
              {#if r.who === "other"}<input class="input" bind:value={r.label} placeholder="Nom" aria-label="Nom" />{/if}
              <input class="input num pct" bind:value={r.pct} inputmode="decimal" aria-label="Part (%)" />
              <span class="muted small">%</span>
              <button type="button" class="btn ghost small" aria-label="Retirer" onclick={() => (f.rows = f.rows.filter((_, j) => j !== i))}>✕</button>
            </div>
          {/each}
          {#each [...new Set(f.rows.map((r) => r.rank))] as rank}
            {#if Math.abs(rankTotal(rank) - 100) > 0.01}<p class="warning small">Rang {rank} : les parts font {rankTotal(rank)} %, il faut 100 %.</p>{/if}
          {/each}
          <p><button type="button" class="btn small ghost" onclick={() => (f.rows = [...f.rows, { who: candidates[0]?.id ?? "heirs", label: "", pct: "100", rank: Math.max(1, ...f.rows.map((r) => r.rank)) }])}>+ Bénéficiaire</button></p>
        {:else}
          <p class="muted small">Le plus souvent : ton conjoint ou partenaire de PACS, à défaut tes enfants à parts égales, à défaut tes héritiers. Vérifie dans ta notice.</p>
        {/if}
      </fieldset>
      <label class="field"><span>Notes (arrêt de travail, invalidité, doublement en cas d'accident…)</span>
        <input class="input" bind:value={f.c.notes} placeholder="Ex. invalidité : rente de 80 % du salaire" />
      </label>
      {#if error}<p class="error small" role="alert">{error}</p>{/if}
      <div class="actions">
        {#if f.c.id}
          {#if confirmDelete}
            <button type="button" class="btn danger" onclick={remove}>Confirmer la suppression</button>
          {:else}
            <button type="button" class="btn ghost danger" onclick={() => (confirmDelete = true)}>Supprimer…</button>
          {/if}
        {/if}
        <span class="spacer"></span>
        <button type="button" class="btn ghost" onclick={() => (form = null)}>Annuler</button>
        <button class="btn primary">Enregistrer</button>
      </div>
    </form>
  {:else if insurable.length}
    <p><button class="btn small" onclick={() => open(null)}>+ Ajouter un contrat de prévoyance</button></p>
  {/if}
</section>

<style>
  .cover { display: flex; flex-direction: column; gap: 10px; margin-top: 12px; }
  h3 { margin: 0; font-size: 15px; display: flex; align-items: center; gap: 6px; }
  p { margin: 0; }
  .hint { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; padding: 8px 10px; border-radius: 8px; background: var(--surface-2); }
  .hint span { flex: 1; min-width: min(240px, 100%); }
  .list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 10px; }
  .list > li { border: 1px solid var(--border); border-radius: 8px; padding: 10px; display: flex; flex-direction: column; gap: 8px; }
  .list > li.ended { opacity: 0.7; }
  .head { display: flex; align-items: center; gap: 8px; }
  .grow { flex: 1; min-width: 0; }
  .facts { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(200px, 100%), 1fr)); gap: 10px; }
  .facts > div { display: flex; flex-direction: column; gap: 2px; }
  .tag { font-size: 11px; padding: 1px 6px; border-radius: 6px; background: var(--surface-2); margin-left: 6px; }
  .form { display: flex; flex-direction: column; gap: 10px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(200px, 100%), 1fr)); gap: 10px; }
  .field { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-secondary); }
  .field > span { display: flex; align-items: center; gap: 4px; }
  .row-help { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .sub { border: 1px solid var(--border); border-radius: 8px; padding: 8px 10px; display: flex; flex-direction: column; gap: 8px; margin: 0; }
  legend { font-size: 12px; color: var(--text-secondary); display: flex; align-items: center; gap: 4px; padding: 0 4px; }
  .ben { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .ben .input { width: auto; min-width: 0; }
  .ben .pct { width: 72px; }
  .actions { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .spacer { flex: 1; }
  .small { font-size: 12px; }
</style>
