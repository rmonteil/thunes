<script lang="ts">
  // Assurance vie et PER : clause bénéficiaire et fiscalité au décès (990 I, 757 B).
  // Vit dans l'écran Transmission : c'est la seule place de cette information.
  import {
    api, errorMessage,
    type Account, type Beneficiary, type BeneficiaryKey, type InsuredEstimate, type Kinship,
    type LifeContract, type Person, type Right,
  } from "./api";
  import Avatar from "./Avatar.svelte";
  import { date, money0, parseEuros, shareOf } from "./format";
  import { RIGHT_LABELS, ageOf, people, personById, personColor } from "./scope.svelte";

  let { accounts, refreshKey = 0 }: { accounts: Account[]; refreshKey?: number } = $props();

  const KINSHIP: Record<Kinship, string> = {
    epoux: "Conjoint / PACS",
    ligne_directe: "Enfant ou parent",
    petit_enfant: "Petit-enfant",
    arriere_petit_enfant: "Arrière-petit-enfant",
    frere_soeur: "Frère / sœur",
    neveu_niece: "Neveu / nièce",
    autre: "Autre (tiers)",
  };
  const SOURCE: Record<string, string> = {
    manuel: "saisi",
    versements: "d'après tes versements",
    estime: "versements inconnus",
  };

  let contracts = $state<LifeContract[]>([]);
  let estimates = $state<InsuredEstimate[]>([]);
  /** Personnes supposées prédécédées ou qui renoncent (simulation). */
  let absent = $state<number[]>([]);
  let error = $state("");

  interface Row { b: Beneficiary; pct: string; other: boolean }
  let edit = $state<{ c: LifeContract; rows: Row[]; before: string; after: string; error: string } | null>(null);

  async function load() {
    try {
      const r = await api.lifeInsuranceReport($state.snapshot(absent));
      contracts = r.contracts;
      estimates = r.estimates;
    } catch (e) {
      error = errorMessage(e);
    }
  }
  $effect(() => {
    void refreshKey;
    void absent.length;
    load();
  });

  const accountName = (id: number) => accounts.find((a) => a.id === id)?.name ?? "Contrat";
  const keyName = (k: BeneficiaryKey, fallback: string) =>
    k.person_id !== null ? (personById(k.person_id)?.name ?? fallback) : fallback;
  const benName = (b: Beneficiary) => (b.person_id !== null ? (personById(b.person_id)?.name ?? "?") : b.label);
  const pctLabel = (bp: number) => shareOf(bp / 10000);

  /** Toutes les personnes nommées dans une clause, pour simuler leur absence. */
  const named = $derived.by(() => {
    const ids = new Set<number>();
    for (const c of contracts) for (const b of c.beneficiaries) if (b.person_id !== null) ids.add(b.person_id);
    return [...ids].map((id) => personById(id)).filter((p): p is Person => !!p && !p.archived);
  });

  const contractOf = (id: number) => contracts.find((c) => c.account_id === id);

  function ranksOf(c: LifeContract): number[] {
    return [...new Set(c.beneficiaries.map((b) => b.rank))].sort((a, b) => a - b);
  }

  function toggleAbsent(id: number) {
    absent = absent.includes(id) ? absent.filter((x) => x !== id) : [...absent, id];
  }

  // ----------------------------------------------------------- éditeur

  /** Lien fiscal entre l'assuré et un bénéficiaire (relations définies par rapport à « Moi »). */
  function kinshipBetween(insured?: Person, b?: Person): Kinship {
    if (!insured || !b) return "autre";
    const [i, r] = [insured.relation, b.relation];
    const pair = (x: string, y: string) => (i === x && r === y) || (i === y && r === x);
    if (pair("moi", "conjoint")) return "epoux";
    if ((i === "moi" || i === "conjoint") && r === "enfant") return "ligne_directe";
    if (i === "enfant" && (r === "moi" || r === "conjoint")) return "ligne_directe";
    if (pair("moi", "parent")) return "ligne_directe";
    if (i === "parent" && r === "enfant") return "petit_enfant";
    if (i === "enfant" && r === "enfant") return "frere_soeur";
    return "autre";
  }

  const toRow = (b: Beneficiary): Row => ({
    b: { ...b },
    pct: String(b.share_bp / 100).replace(".", ","),
    other: b.person_id === null,
  });
  const euros = (c: number | null) => (c === null ? "" : String(c / 100).replace(".", ","));

  function open(accountId: number) {
    const c = contractOf(accountId);
    if (!c) return;
    edit = {
      c: { ...c, beneficiaries: [] },
      rows: c.beneficiaries.map(toRow),
      before: euros(c.premiums_before_70_cents),
      after: euros(c.premiums_after_70_cents),
      error: "",
    };
  }

  const candidates = $derived(edit ? people.list.filter((p) => !p.archived && p.id !== edit!.c.insured_id) : []);
  const editRanks = $derived(edit ? [...new Set(edit.rows.map((r) => r.b.rank))].sort((a, b) => a - b) : []);

  function rankStatus(rank: number): { ok: boolean; text: string } {
    if (!edit) return { ok: true, text: "" };
    const sum = (r: Right) =>
      edit!.rows.filter((x) => x.b.rank === rank && x.b.right === r).reduce((s, x) => s + (parseFloat(x.pct.replace(",", ".")) || 0), 0);
    const [pp, us, np] = [sum("pleine_propriete"), sum("usufruit"), sum("nue_propriete")];
    if (us + np === 0) return { ok: Math.abs(pp - 100) < 0.01, text: `${Math.round(pp * 100) / 100} %` };
    const ok = Math.abs(pp + us - 100) < 0.01 && Math.abs(pp + np - 100) < 0.01;
    return { ok, text: `usufruit ${pp + us} % · nue-propriété ${pp + np} %` };
  }

  function blank(rank: number): Row {
    const p = candidates.find((c) => !edit!.rows.some((r) => r.b.person_id === c.id));
    return toRow({
      rank, person_id: p?.id ?? null, label: p ? "" : "", share_bp: 10000, right: "pleine_propriete",
      kinship: kinshipBetween(personById(edit!.c.insured_id), p), birth_date: null, accepted: false,
    });
  }

  function addRow(rank: number) {
    if (!edit) return;
    const row = blank(rank);
    // nouvelle personne dans un rang : parts égales
    const same = edit.rows.filter((r) => r.b.rank === rank && r.b.right === "pleine_propriete");
    const n = same.length + 1;
    for (const r of same) r.pct = String(Math.round((100 / n) * 100) / 100).replace(".", ",");
    row.pct = String(Math.round((100 - Math.round((100 / n) * 100) / 100 * (n - 1)) * 100) / 100).replace(".", ",");
    edit.rows.push(row);
  }

  function addRank() {
    if (!edit) return;
    const next = (editRanks.at(-1) ?? 0) + 1;
    if (next > 5) return;
    edit.rows.push(blank(next));
  }

  function removeRow(i: number) {
    if (!edit) return;
    edit.rows.splice(i, 1);
    // renumérote les rangs sans trou
    const ranks = [...new Set(edit.rows.map((r) => r.b.rank))].sort((a, b) => a - b);
    for (const r of edit.rows) r.b.rank = ranks.indexOf(r.b.rank) + 1;
  }

  function pickPerson(row: Row, value: string) {
    if (!edit) return;
    if (value === "other") {
      row.other = true;
      row.b.person_id = null;
      row.b.kinship = "autre";
      return;
    }
    row.other = false;
    row.b.person_id = Number(value);
    row.b.label = "";
    row.b.kinship = kinshipBetween(personById(edit.c.insured_id), personById(row.b.person_id));
  }

  async function standard() {
    if (!edit) return;
    edit.rows = (await api.standardClause(edit.c.insured_id)).map(toRow);
  }

  /** Usufruit au conjoint, nue-propriété aux enfants ; à défaut enfants, à défaut héritiers. */
  function dismembered() {
    if (!edit) return;
    const insured = personById(edit.c.insured_id);
    const spouse = candidates.find((p) => kinshipBetween(insured, p) === "epoux");
    const kids = candidates.filter((p) => p.relation === "enfant" && kinshipBetween(insured, p) === "ligne_directe");
    if (!spouse || !kids.length) {
      edit.error = "Il faut un conjoint et au moins un enfant dans Réglages › Personnes pour une clause démembrée.";
      return;
    }
    const split = (rank: number, right: Right): Row[] =>
      kids.map((k, i) => toRow({
        rank, person_id: k.id, label: "", kinship: "ligne_directe", right, birth_date: null, accepted: false,
        share_bp: Math.floor(10000 / kids.length) + (i === 0 ? 10000 % kids.length : 0),
      }));
    edit.error = "";
    edit.rows = [
      toRow({ rank: 1, person_id: spouse.id, label: "", kinship: "epoux", share_bp: 10000, right: "usufruit", birth_date: null, accepted: false }),
      ...split(1, "nue_propriete"),
      ...split(2, "pleine_propriete"),
      toRow({ rank: 3, person_id: null, label: "Mes héritiers", kinship: "ligne_directe", share_bp: 10000, right: "pleine_propriete", birth_date: null, accepted: false }),
    ];
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!edit) return;
    edit.error = "";
    const beneficiaries: Beneficiary[] = [];
    for (const r of edit.rows) {
      const pct = parseFloat(r.pct.replace(",", "."));
      if (!(pct > 0 && pct <= 100)) return void (edit.error = "Chaque part doit être comprise entre 0 et 100 %.");
      beneficiaries.push({ ...r.b, share_bp: Math.round(pct * 100), birth_date: r.other ? r.b.birth_date || null : null });
    }
    const before = edit.before.trim() ? parseEuros(edit.before) : null;
    const after = edit.after.trim() ? parseEuros(edit.after) : null;
    // une seule des deux saisie : l'autre vaut 0
    const manual = before !== null || after !== null;
    try {
      await api.saveLifeContract({
        ...edit.c,
        reviewed_on: edit.c.reviewed_on || null,
        premiums_before_70_cents: manual ? (before ?? 0) : null,
        premiums_after_70_cents: manual ? (after ?? 0) : null,
        beneficiaries,
      });
      edit = null;
      await load();
    } catch (err) {
      if (edit) edit.error = errorMessage(err);
    }
  }

  const estimateOf = (accountId: number) =>
    estimates.flatMap((e) => e.contracts).find((c) => c.account_id === accountId);
  const editEstimate = $derived(edit ? estimateOf(edit.c.account_id) : undefined);
  const insuredAge = $derived(edit ? ageOf(personById(edit.c.insured_id)?.birth_date ?? null) : null);

  /** Couleur d'un bénéficiaire dans la barre de répartition. */
  const keyColor = (k: BeneficiaryKey) => (k.person_id !== null ? personColor(personById(k.person_id)) : "var(--series-8)");
  const stale = (d: string | null) => !d || new Date(d + "T00:00:00").getTime() < Date.now() - 5 * 365.25 * 86400e3;
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") edit = null; }} />

<section class="card life">
  <div class="card-head">
    <div>
      <h3>Assurance vie et PER : bénéficiaires</h3>
      <p class="muted small">
        Qui reçoit chaque contrat, et ce qui serait prélevé si le décès survenait aujourd'hui. Hors succession :
        152 500 € d'abattement par bénéficiaire sur les versements faits avant 70 ans, 30 500 € au total après.
      </p>
    </div>
  </div>

  {#if error}<p class="error">{error}</p>{/if}

  {#if !contracts.length}
    <p class="muted">Aucun contrat d'assurance vie ou de PER. Ajoute-en un depuis Patrimoine pour désigner ses bénéficiaires.</p>
  {:else}
    {#if named.length}
      <div class="simulate" role="group" aria-label="Simuler un renoncement ou un prédécès">
        <span class="muted small">Simuler l'absence (prédécès ou renoncement) de</span>
        {#each named as p (p.id)}
          <button class="chip" class:on={absent.includes(p.id)} aria-pressed={absent.includes(p.id)} onclick={() => toggleAbsent(p.id)}>
            <Avatar person={p} size={18} /> {p.name}
          </button>
        {/each}
        {#if absent.length}<button class="btn ghost small" onclick={() => (absent = [])}>Réinitialiser</button>{/if}
      </div>
    {/if}

    {#each estimates as est (est.insured_id)}
      {@const insured = personById(est.insured_id)}
      <div class="insured">
        <div class="insured-head">
          <Avatar person={insured} size={28} />
          <div>
            <b>Au décès de {insured?.name ?? "?"}</b>
            <div class="muted small">
              {est.age !== null ? `${est.age} ans` : "âge inconnu"}{est.seventy_on ? ` · 70 ans le ${date(est.seventy_on)}` : ""}
              · {est.contracts.length} contrat{est.contracts.length > 1 ? "s" : ""}
            </div>
          </div>
        </div>

        <div class="kpis">
          <div><span class="muted small">Capital décès</span><b class="num">{money0(est.value_cents)}</b></div>
          <div><span class="muted small">Droits estimés</span><b class="num" class:down={est.duties_cents > 0}>{money0(est.duties_cents)}</b></div>
          <div><span class="muted small">Net transmis</span><b class="num good">{money0(est.net_cents)}</b></div>
          {#if est.to_estate_cents > 0}
            <div><span class="muted small">Rejoint la succession</span><b class="num warn">{money0(est.to_estate_cents)}</b></div>
          {/if}
        </div>

        {#if est.value_cents > 0}
          <div class="split" aria-hidden="true">
            {#each est.beneficiaries as b (b.key.person_id + b.key.label)}
              {#if b.net_cents > 0}<span style:flex={b.net_cents} style:background={keyColor(b.key)} title="{keyName(b.key, b.name)} : {money0(b.net_cents)}"></span>{/if}
            {/each}
            {#if est.duties_cents > 0}<span class="tax" style:flex={est.duties_cents} title="Droits : {money0(est.duties_cents)}"></span>{/if}
            {#if est.to_estate_cents > 0}<span class="estate" style:flex={est.to_estate_cents} title="Succession : {money0(est.to_estate_cents)}"></span>{/if}
          </div>
        {/if}

        {#if est.beneficiaries.length}
          <table>
            <thead>
              <tr>
                <th>Bénéficiaire</th>
                <th class="right">Reçoit</th>
                <th class="right" title="Abattements utilisés : 152 500 € (art. 990 I) et part des 30 500 € (art. 757 B)">Abattements</th>
                <th class="right">Droits</th>
                <th class="right">Net</th>
                <th class="right" title="Abattement de 152 500 € pas encore utilisé : marge pour des versements avant 70 ans">Marge avant 70 ans</th>
              </tr>
            </thead>
            <tbody>
              {#each est.beneficiaries as b (b.key.person_id + b.key.label)}
                <tr>
                  <td>
                    <span class="who">
                      {#if b.key.person_id !== null}<Avatar person={personById(b.key.person_id)} size={22} />{:else}<span class="dot"></span>{/if}
                      <span>
                        {keyName(b.key, b.name)}
                        <div class="muted small">{KINSHIP[b.kinship]}</div>
                      </span>
                    </span>
                  </td>
                  <td class="right num">{money0(b.gross_cents)}</td>
                  <td class="right num small">
                    {#if b.exempt}<span class="muted">exonéré</span>
                    {:else}
                      {money0(b.allowance_990i_cents + b.allowance_757b_cents)}
                      {#if b.base_757b_cents > 0}<div class="muted">dont {money0(b.allowance_757b_cents)} après 70 ans</div>{/if}
                    {/if}
                  </td>
                  <td class="right num" class:down={b.duties_cents > 0}>
                    {money0(b.duties_cents)}
                    {#if b.duties_757b_cents > 0}<div class="muted small">dont {money0(b.duties_757b_cents)} en succession</div>{/if}
                  </td>
                  <td class="right num strong">{money0(b.net_cents)}</td>
                  <td class="right num small">{b.exempt ? "—" : money0(b.allowance_990i_left_cents)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}

        {#if est.hints.length}
          <ul class="hints">{#each est.hints as h}<li>{h}</li>{/each}</ul>
        {/if}

        <ul class="contracts">
          {#each est.contracts as ce (ce.account_id)}
            {@const c = contractOf(ce.account_id)}
            <li>
              <div class="c-head">
                <div>
                  <b>{ce.name}</b>
                  <span class="muted small">
                    {ce.kind === "per" ? "PER" : "Assurance vie"} · {money0(ce.value_cents)} · versé {money0(ce.premiums_before_70_cents)} avant 70 ans{ce.premiums_after_70_cents ? `, ${money0(ce.premiums_after_70_cents)} après` : ""} ({SOURCE[ce.premiums_source]})
                  </span>
                </div>
                <button class="btn ghost" onclick={() => open(ce.account_id)}>{c?.beneficiaries.length ? "Modifier la clause" : "Désigner les bénéficiaires"}</button>
              </div>
              {#if c?.beneficiaries.length}
                <div class="clause">
                  {#each ranksOf(c) as r}
                    <span class="rank" class:used={ce.rank_used === r} class:skipped={ce.rank_used !== null && r < ce.rank_used}>
                      <span class="muted small">{r === 1 ? "1er rang" : "à défaut"}</span>
                      {#each c.beneficiaries.filter((b) => b.rank === r) as b}
                        <span class="ben" class:gone={b.person_id !== null && absent.includes(b.person_id)}>
                          {benName(b)} {pctLabel(b.share_bp)}{b.right !== "pleine_propriete" ? ` en ${RIGHT_LABELS[b.right].toLowerCase()}` : ""}{b.accepted ? " · a accepté" : ""}
                        </span>
                      {/each}
                    </span>
                  {/each}
                </div>
                {#if stale(c.reviewed_on)}
                  <p class="muted small">{c.reviewed_on ? `Clause relue le ${date(c.reviewed_on)} : ` : ""}pense à la relire après chaque naissance, mariage, divorce ou décès.</p>
                {/if}
              {/if}
              {#each ce.warnings as w}<p class="warning small">{w}</p>{/each}
            </li>
          {/each}
        </ul>
      </div>
    {/each}
    <p class="muted small">
      Estimation 2026 (art. 990 I, 757 B et 796-0 bis du CGI) : gains répartis au prorata des primes, droits de
      succession de l'art. 757 B calculés sans le reste de la succession, frères et sœurs non exonérés. L'assureur et
      le notaire font foi.
    </p>
  {/if}
</section>

{#if edit}
  {@const e = edit}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={(ev) => ev.target === ev.currentTarget && (edit = null)}>
    <form class="card modal" onsubmit={save}>
      <h2>Clause bénéficiaire · {accountName(e.c.account_id)}</h2>
      <div class="row">
        <label class="field"><span>Assuré</span>
          <select class="input" bind:value={e.c.insured_id}>
            {#each people.list.filter((p) => !p.archived) as p}<option value={p.id}>{p.name}</option>{/each}
          </select>
        </label>
        <div class="templates">
          <span class="muted small">Partir d'un modèle</span>
          <div>
            <button type="button" class="btn ghost small" onclick={standard} title="Mon conjoint, à défaut mes enfants par parts égales, à défaut mes héritiers">Clause type</button>
            <button type="button" class="btn ghost small" onclick={dismembered} title="Usufruit au conjoint, nue-propriété aux enfants">Démembrée</button>
          </div>
        </div>
      </div>

      {#each editRanks as rank (rank)}
        {@const st = rankStatus(rank)}
        <fieldset class="rank-box">
          <legend>{rank === 1 ? "Premier rang" : `À défaut (rang ${rank})`} <span class:bad={!st.ok} class="total">{st.text}</span></legend>
          {#each e.rows as row, i (row)}
            {#if row.b.rank === rank}
              <div class="ben-row">
                {#if row.other}
                  <input class="input" bind:value={row.b.label} placeholder="Ex. mes héritiers, une association…" aria-label="Nom du bénéficiaire" />
                {:else}
                  <select class="input" value={String(row.b.person_id)} onchange={(ev) => pickPerson(row, ev.currentTarget.value)} aria-label="Bénéficiaire">
                    {#each candidates as p}<option value={String(p.id)}>{p.name}</option>{/each}
                    <option value="other">Autre (texte libre)…</option>
                  </select>
                {/if}
                <select class="input" bind:value={row.b.kinship} aria-label="Lien avec l'assuré">
                  {#each Object.entries(KINSHIP) as [k, l]}<option value={k}>{l}</option>{/each}
                </select>
                <select class="input" bind:value={row.b.right} aria-label="Droit reçu">
                  {#each Object.entries(RIGHT_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
                </select>
                <span class="pct"><input class="input num" bind:value={row.pct} inputmode="decimal" aria-label="Part en %" /> %</span>
                <button type="button" class="btn ghost icon" onclick={() => removeRow(i)} aria-label="Retirer">✕</button>
                <div class="ben-extra">
                  <label class="check small"><input type="checkbox" bind:checked={row.b.accepted} /> A accepté le bénéfice</label>
                  {#if row.other && row.b.right === "usufruit"}
                    <label class="small">Né(e) le <input class="input" type="date" bind:value={row.b.birth_date} /></label>
                  {/if}
                  {#if row.other}<button type="button" class="link small" onclick={() => pickPerson(row, String(candidates[0]?.id ?? ""))} disabled={!candidates.length}>Choisir une personne suivie</button>{/if}
                </div>
              </div>
            {/if}
          {/each}
          <button type="button" class="btn ghost small" onclick={() => addRow(rank)}>+ Bénéficiaire dans ce rang</button>
        </fieldset>
      {/each}
      {#if editRanks.length < 5}
        <button type="button" class="btn ghost" onclick={addRank}>{editRanks.length ? "+ Rang « à défaut »" : "+ Premier bénéficiaire"}</button>
      {/if}
      {#if e.rows.some((r) => r.b.accepted)}
        <p class="muted small">Un bénéficiaire qui a accepté doit donner son accord pour toute modification qui le concerne.</p>
      {/if}

      <details>
        <summary>Versements, texte exact et relecture</summary>
        <div class="row">
          <label class="field"><span>Versé avant les 70 ans de l'assuré</span>
            <input class="input num" bind:value={e.before} inputmode="decimal"
              placeholder={editEstimate ? money0(editEstimate.premiums_before_70_cents) : "auto"} />
          </label>
          <label class="field"><span>Versé après 70 ans</span>
            <input class="input num" bind:value={e.after} inputmode="decimal"
              placeholder={editEstimate ? money0(editEstimate.premiums_after_70_cents) : "auto"} />
          </label>
        </div>
        <p class="muted small">
          Laisse vide pour les déduire des montants versés saisis sur le compte{insuredAge !== null && insuredAge < 70 ? " (tout est avant 70 ans pour l'instant)" : ""}.
        </p>
        <label class="field"><span>Texte de la clause chez l'assureur</span>
          <textarea class="input" rows="3" bind:value={e.c.clause_text} placeholder="Mon conjoint, à défaut mes enfants nés ou à naître, vivants ou représentés, par parts égales, à défaut mes héritiers."></textarea>
        </label>
        <label class="field narrow"><span>Relue le</span>
          <input class="input" type="date" bind:value={e.c.reviewed_on} />
        </label>
      </details>

      {#if e.error}<p class="error">{e.error}</p>{/if}
      <div class="actions">
        <span class="spacer"></span>
        <button type="button" class="btn ghost" onclick={() => (edit = null)}>Annuler</button>
        <button class="btn primary" disabled={editRanks.some((r) => !rankStatus(r).ok)}>Enregistrer</button>
      </div>
    </form>
  </div>
{/if}

<style>
  .life { display: flex; flex-direction: column; gap: 14px; }
  .card-head p { margin: 4px 0 0; max-width: 72ch; }
  h3 { font-size: 15px; margin-bottom: 4px; }
  p { margin: 0; }
  .small { font-size: 12px; }
  .simulate { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
  .chip {
    display: inline-flex; align-items: center; gap: 6px; border: 1px solid var(--border); background: none;
    color: inherit; font: inherit; font-size: 12px; padding: 3px 10px 3px 4px; border-radius: 999px; cursor: pointer;
  }
  .chip.on { border-color: var(--warn); background: color-mix(in srgb, var(--warn) 15%, transparent); text-decoration: line-through; }
  .insured { display: flex; flex-direction: column; gap: 12px; padding-top: 12px; border-top: 1px solid var(--border); }
  .insured-head { display: flex; gap: 10px; align-items: center; }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 12px; }
  .kpis div { display: flex; flex-direction: column; gap: 2px; padding: 10px 12px; background: var(--surface-2); border-radius: var(--radius-sm); }
  .kpis b { font-size: 18px; }
  .good { color: var(--good); }
  .warn { color: var(--warn); }
  .down { color: var(--bad); }
  .split { display: flex; height: 10px; border-radius: 5px; overflow: hidden; gap: 2px; }
  .split .tax { background: var(--bad); }
  .split .estate { background: repeating-linear-gradient(45deg, var(--warn), var(--warn) 4px, transparent 4px, transparent 8px); }
  table { width: 100%; border-collapse: collapse; }
  th { text-align: left; font-weight: 500; font-size: 12px; color: var(--text-muted); padding: 8px; border-bottom: 1px solid var(--border); }
  td { padding: 8px; border-bottom: 1px solid var(--border); vertical-align: top; }
  .right { text-align: right; }
  .strong { font-weight: 650; }
  .who { display: inline-flex; gap: 8px; align-items: flex-start; }
  .dot { width: 22px; height: 22px; border-radius: 50%; background: var(--series-8); flex-shrink: 0; }
  .hints { margin: 0; padding: 10px 12px 10px 28px; background: color-mix(in srgb, var(--accent) 8%, transparent); border-radius: var(--radius-sm); display: flex; flex-direction: column; gap: 4px; font-size: 13px; line-height: 1.45; }
  .contracts { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  .contracts li { border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 10px 12px; display: flex; flex-direction: column; gap: 6px; }
  .c-head { display: flex; justify-content: space-between; gap: 12px; align-items: center; }
  .c-head > div { display: flex; flex-direction: column; gap: 2px; }
  .clause { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
  .rank { display: inline-flex; flex-wrap: wrap; gap: 6px; align-items: center; padding: 3px 8px; border-radius: var(--radius-sm); background: var(--surface-2); font-size: 13px; }
  .rank.used { outline: 1px solid var(--good); }
  .rank.skipped { opacity: 0.55; }
  .ben.gone { text-decoration: line-through; color: var(--text-muted); }
  .warning { color: var(--warn); }
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.5); display: grid; place-items: center; z-index: 20; }
  .modal { width: 820px; max-width: 96vw; max-height: 92vh; overflow: auto; display: flex; flex-direction: column; gap: 12px; box-shadow: var(--shadow); }
  .row { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .templates { display: flex; flex-direction: column; gap: 4px; justify-content: flex-end; }
  .templates div { display: flex; gap: 6px; }
  .rank-box { border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 8px 12px 12px; display: flex; flex-direction: column; gap: 8px; margin: 0; }
  legend { font-weight: 600; font-size: 13px; padding: 0 4px; }
  .total { font-weight: 400; color: var(--good); margin-left: 6px; font-size: 12px; }
  .total.bad { color: var(--bad); }
  .ben-row { display: grid; grid-template-columns: 1.3fr 1.1fr 1.2fr 84px 32px; gap: 6px; align-items: center; }
  .ben-extra { grid-column: 1 / -1; display: flex; gap: 16px; align-items: center; color: var(--text-secondary); }
  .ben-extra input[type="date"] { width: auto; display: inline-block; }
  .pct { display: flex; align-items: center; gap: 4px; }
  .pct input { width: 64px; text-align: right; }
  .icon { padding: 4px 8px; }
  .check { display: flex; gap: 6px; align-items: center; }
  .link { background: none; border: none; color: var(--accent); cursor: pointer; padding: 0; font: inherit; }
  details { display: flex; flex-direction: column; gap: 10px; }
  details[open] > :not(summary) { margin-top: 10px; }
  summary { cursor: pointer; color: var(--text-secondary); font-size: 13px; }
  .narrow { max-width: 220px; }
  textarea { resize: vertical; font: inherit; }
  .actions { display: flex; gap: 8px; }
  .spacer { flex: 1; }
</style>
