<script lang="ts">
  // Assurance vie et PER : clause bénéficiaire et fiscalité au décès (990 I, 757 B).
  // Vit dans l'écran Transmission : c'est la seule place où l'on modifie une clause.
  import { tick } from "svelte";
  import {
    api, errorMessage,
    type Account, type Beneficiary, type BeneficiaryKey, type InsuredEstimate, type Kinship,
    type LifeContract, type Person, type Right,
  } from "./api";
  import Avatar from "./Avatar.svelte";
  import { date, money0, parseEuros, shareOf } from "./format";
  import { nav } from "./nav.svelte";
  import { RIGHT_LABELS, ageOf, people, personById, personColor } from "./scope.svelte";

  let { accounts, refreshKey = 0 }: { accounts: Account[]; refreshKey?: number } = $props();

  const KINSHIP: Record<Kinship, string> = {
    epoux: "Époux / pacsé(e)",
    ligne_directe: "Enfant ou parent",
    petit_enfant: "Petit-enfant",
    arriere_petit_enfant: "Arrière-petit-enfant",
    frere_soeur: "Frère / sœur",
    neveu_niece: "Neveu / nièce",
    autre: "Autre (concubin, ami…)",
  };
  const SOURCE: Record<string, string> = {
    manuel: "saisi",
    versements: "d'après tes versements",
    estime: "versements inconnus",
  };
  const NUM = ["①", "②", "③", "④", "⑤"];

  let contracts = $state<LifeContract[]>([]);
  let estimates = $state<InsuredEstimate[]>([]);
  /** Personnes supposées prédécédées ou qui renoncent (simulation). */
  let absent = $state<number[]>([]);
  let error = $state("");

  interface Row { b: Beneficiary; pct: string; other: boolean }
  let edit = $state<{
    c: LifeContract; rows: Row[]; before: string; after: string; error: string;
    /** Modèle en attente de confirmation (il remplacerait la clause saisie). */
    pending: "standard" | "dismembered" | null;
    initial: string; confirmClose: boolean;
  } | null>(null);
  let opener: HTMLElement | null = null;

  async function load() {
    try {
      const r = await api.lifeInsuranceReport($state.snapshot(absent));
      contracts = r.contracts;
      estimates = r.estimates;
      // arrivée depuis la fiche d'un contrat : ouvre directement sa clause
      if (nav.lifeClauseFor !== null) {
        const id = nav.lifeClauseFor;
        nav.lifeClauseFor = null;
        open(id);
      }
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
  const isHeirs = (label: string) => /h[ée]ritier/i.test(label);

  /** Toutes les personnes nommées dans une clause, pour simuler leur absence. */
  const named = $derived.by(() => {
    const ids = new Set<number>();
    for (const c of contracts) for (const b of c.beneficiaries) if (b.person_id !== null) ids.add(b.person_id);
    return [...ids].map((id) => personById(id)).filter((p): p is Person => !!p && !p.archived);
  });
  const contractOf = (id: number) => contracts.find((c) => c.account_id === id);
  const withoutClause = $derived(
    estimates.flatMap((e) => e.contracts).filter((c) => !contractOf(c.account_id)?.beneficiaries.length),
  );
  const ranksOf = (c: LifeContract) => [...new Set(c.beneficiaries.map((b) => b.rank))].sort((a, b) => a - b);
  const absentNames = $derived(absent.map((id) => personById(id)?.name ?? "?").join(", "));

  function toggleAbsent(id: number) {
    absent = absent.includes(id) ? absent.filter((x) => x !== id) : [...absent, id];
  }

  /** Phrase lisible de la répartition, pour la légende et les lecteurs d'écran. */
  function splitLabel(est: InsuredEstimate): string {
    const parts = est.beneficiaries.filter((b) => b.net_cents > 0).map((b) => `${keyName(b.key, b.name)} ${money0(b.net_cents)}`);
    if (est.duties_cents > 0) parts.push(`droits ${money0(est.duties_cents)}`);
    if (est.to_estate_cents > 0) parts.push(`succession ${money0(est.to_estate_cents)}`);
    return parts.join(", ");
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
    if ((i === "moi" || i === "conjoint") && r === "petit_enfant") return "petit_enfant";
    if (i === "enfant" && r === "enfant") return "frere_soeur";
    if (pair("moi", "frere_soeur")) return "frere_soeur";
    if ((i === "moi" || i === "conjoint") && r === "neveu_niece") return "neveu_niece";
    return "autre";
  }

  const fmtPct = (x: number) => String(Math.round(x * 100) / 100).replace(".", ",");
  const toRow = (b: Beneficiary): Row => ({ b: { ...b }, pct: fmtPct(b.share_bp / 100), other: b.person_id === null });
  const euros = (c: number | null) => (c === null ? "" : String(c / 100).replace(".", ","));
  const snapshot = () => JSON.stringify(edit ? [edit.c, edit.rows, edit.before, edit.after] : null);

  function open(accountId: number) {
    const c = contractOf(accountId);
    if (!c) return;
    opener = document.activeElement as HTMLElement | null;
    edit = {
      c: { ...c, beneficiaries: [] },
      rows: c.beneficiaries.map(toRow),
      before: euros(c.premiums_before_70_cents),
      after: euros(c.premiums_after_70_cents),
      error: "",
      pending: null,
      initial: "",
      confirmClose: false,
    };
    edit.initial = snapshot();
    tick().then(() => document.getElementById("clause-title")?.focus());
  }

  function close(force = false) {
    if (!edit) return;
    if (!force && snapshot() !== edit.initial) {
      edit.confirmClose = true;
      return;
    }
    edit = null;
    opener?.focus();
  }

  const candidates = $derived(edit ? people.list.filter((p) => !p.archived && p.id !== edit!.c.insured_id) : []);
  const editRanks = $derived(edit ? [...new Set(edit.rows.map((r) => r.b.rank))].sort((a, b) => a - b) : []);
  const num = (s: string) => parseFloat(s.replace(",", ".")) || 0;

  function rankStatus(rank: number): { ok: boolean; text: string; missing: string } {
    if (!edit) return { ok: true, text: "", missing: "" };
    const sum = (r: Right) => edit!.rows.filter((x) => x.b.rank === rank && x.b.right === r).reduce((s, x) => s + num(x.pct), 0);
    const [pp, us, np] = [sum("pleine_propriete"), sum("usufruit"), sum("nue_propriete")];
    const label = rank === 1 ? "Premier rang" : `Rang ${rank}`;
    if (us + np === 0) {
      const ok = Math.abs(pp - 100) < 0.01;
      return { ok, text: `${fmtPct(pp)} %`, missing: ok ? "" : `${label} : ${fmtPct(pp)} % répartis sur 100 %` };
    }
    const ok = Math.abs(pp + us - 100) < 0.01 && Math.abs(pp + np - 100) < 0.01;
    return {
      ok,
      text: `usufruit ${fmtPct(pp + us)} % · nue-propriété ${fmtPct(pp + np)} %`,
      missing: ok ? "" : `${label} : l'usufruit et la nue-propriété doivent chacun totaliser 100 %`,
    };
  }
  const problems = $derived(editRanks.map(rankStatus).filter((s) => !s.ok).map((s) => s.missing));

  /** Répartit le rang à parts égales, droit par droit. */
  function equalize(rank: number) {
    if (!edit) return;
    const inRank = edit.rows.filter((r) => r.b.rank === rank);
    const dismembered = inRank.some((r) => r.b.right !== "pleine_propriete");
    const share = (rows: Row[], target: number) => {
      if (!rows.length) return;
      const each = Math.floor((target / rows.length) * 100) / 100;
      rows.forEach((r, i) => (r.pct = fmtPct(i === 0 ? target - each * (rows.length - 1) : each)));
    };
    const pp = inRank.filter((r) => r.b.right === "pleine_propriete");
    if (!dismembered) return share(pp, 100);
    const ppSum = pp.reduce((s, r) => s + num(r.pct), 0);
    share(inRank.filter((r) => r.b.right === "usufruit"), 100 - ppSum);
    share(inRank.filter((r) => r.b.right === "nue_propriete"), 100 - ppSum);
  }

  function blank(rank: number): Row {
    const p = candidates.find((c) => !edit!.rows.some((r) => r.b.person_id === c.id));
    return toRow({
      rank, person_id: p?.id ?? null, label: "", share_bp: 10000, right: "pleine_propriete",
      kinship: kinshipBetween(personById(edit!.c.insured_id), p), birth_date: null, accepted: false,
    });
  }

  function addRow(rank: number) {
    if (!edit) return;
    edit.rows.push(blank(rank));
    equalize(rank);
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

  /** Applique un modèle, après confirmation s'il remplace une clause déjà saisie. */
  async function template(kind: "standard" | "dismembered", confirmed = false) {
    if (!edit) return;
    if (edit.rows.length && !confirmed) return void (edit.pending = kind);
    edit.pending = null;
    if (kind === "standard") edit.rows = (await api.standardClause(edit.c.insured_id)).map(toRow);
    else dismembered();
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
      const pct = num(r.pct);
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
      close(true);
      await load();
    } catch (err) {
      if (edit) edit.error = errorMessage(err);
    }
  }

  const estimateOf = (accountId: number) => estimates.flatMap((e) => e.contracts).find((c) => c.account_id === accountId);
  const editEstimate = $derived(edit ? estimateOf(edit.c.account_id) : undefined);
  const insuredAge = $derived(edit ? ageOf(personById(edit.c.insured_id)?.birth_date ?? null) : null);

  /** Couleur d'un bénéficiaire dans la barre de répartition. */
  const keyColor = (k: BeneficiaryKey) => (k.person_id !== null ? personColor(personById(k.person_id)) : "var(--series-8)");
  const stale = (d: string | null) => !d || new Date(d + "T00:00:00").getTime() < Date.now() - 5 * 365.25 * 86400e3;
  const kindLabel = (k: string, name: string) => {
    const t = k === "per" ? "PER" : "Assurance vie";
    return name.toLowerCase() === t.toLowerCase() ? "" : `${t} · `;
  };
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && edit) { e.preventDefault(); close(); } }} />

<section class="card life" aria-labelledby="life-title">
  <div>
    <h3 id="life-title">Assurance vie et PER : au décès</h3>
    <p class="muted small">Qui reçoit chaque contrat et ce qui serait prélevé si le décès survenait aujourd'hui.</p>
  </div>

  {#if error}<p class="error">{error}</p>{/if}

  {#if !contracts.length}
    <p class="muted">Aucun contrat d'assurance vie ou de PER. Ajoute-en un depuis Patrimoine pour désigner ses bénéficiaires.</p>
  {:else}
    {#if withoutClause.length}
      <div class="alert" role="alert">
        <div>
          <b>{withoutClause.length} contrat{withoutClause.length > 1 ? "s" : ""} sans bénéficiaire</b> :
          {money0(withoutClause.reduce((s, c) => s + c.value_cents, 0))} iraient dans la succession, sans l'abattement de 152&nbsp;500&nbsp;€ par bénéficiaire.
        </div>
        <button class="btn primary small" onclick={() => open(withoutClause[0].account_id)}>Désigner les bénéficiaires</button>
      </div>
    {/if}

    {#if named.length}
      <div class="simulate" role="group" aria-label="Simulation">
        <span class="muted small">Et si…</span>
        {#each named as p (p.id)}
          <button class="chip" class:on={absent.includes(p.id)} aria-pressed={absent.includes(p.id)} onclick={() => toggleAbsent(p.id)}>
            <Avatar person={p} size={18} /> {p.name}
          </button>
        {/each}
        <span class="muted small">ne recevait rien (décès avant l'assuré ou refus du capital)</span>
      </div>
    {/if}
    {#if absent.length}
      <div class="sim-banner" role="status">
        <span><b>Simulation</b> : {absentNames} exclu{absent.length > 1 ? "s" : ""}. Les montants ci-dessous ne sont pas ta situation réelle.</span>
        <button class="btn ghost small" onclick={() => (absent = [])}>Revenir à la réalité</button>
      </div>
    {/if}

    {#each estimates as est (est.insured_id)}
      {@const insured = personById(est.insured_id)}
      {@const dismembered = est.beneficiaries.some((b) => b.restitution_cents > 0)}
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
          <div>
            <span class="muted small">Droits estimés</span>
            {#if est.to_estate_cents > 0 && est.to_estate_cents === est.value_cents}
              <b class="small">non calculés (succession)</b>
            {:else}
              <b class="num" class:down={est.duties_cents > 0}>{money0(est.duties_cents)}</b>
            {/if}
          </div>
          <div>
            <span class="muted small">{est.to_estate_cents > 0 ? "Net hors succession" : "Net transmis"}</span>
            <b class="num" class:good={est.net_cents > 0}>{money0(est.net_cents)}</b>
          </div>
          {#if est.to_estate_cents > 0}
            <div><span class="muted small">Rejoint la succession</span><b class="num warn">{money0(est.to_estate_cents)}</b></div>
          {:else if est.tax_free_room_cents}
            <div><span class="muted small">Versable sans droits avant 70 ans</span><b class="num">{money0(est.tax_free_room_cents)}</b></div>
          {/if}
        </div>

        {#if est.value_cents > 0}
          <div class="split" role="img" aria-label="Répartition : {splitLabel(est)}">
            {#each est.beneficiaries as b (b.key.person_id + b.key.label)}
              {#if b.net_cents > 0}<span style:flex={b.net_cents} style:background={keyColor(b.key)}></span>{/if}
            {/each}
            {#if est.duties_cents > 0}<span class="tax" style:flex={est.duties_cents}></span>{/if}
            {#if est.to_estate_cents > 0}<span class="estate" style:flex={est.to_estate_cents}></span>{/if}
          </div>
          <ul class="legend" aria-hidden="true">
            {#each est.beneficiaries.filter((b) => b.net_cents > 0) as b (b.key.person_id + b.key.label)}
              <li><i style:background={keyColor(b.key)}></i>{keyName(b.key, b.name)} <span class="num">{money0(b.net_cents)}</span></li>
            {/each}
            {#if est.duties_cents > 0}<li><i class="tax"></i>Droits <span class="num">{money0(est.duties_cents)}</span></li>{/if}
            {#if est.to_estate_cents > 0}<li><i class="estate"></i>Succession <span class="num">{money0(est.to_estate_cents)}</span></li>{/if}
          </ul>
        {/if}

        {#if est.beneficiaries.length}
          <table>
            <thead>
              <tr>
                <th>Bénéficiaire</th>
                <th class="right">Perçoit</th>
                {#if dismembered}<th class="right">Taxé sur</th>{/if}
                <th class="right">Abattement utilisé</th>
                <th class="right">Droits</th>
                <th class="right">Net</th>
                <th class="right">Abattement restant</th>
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
                        <div class="muted small">{KINSHIP[b.kinship]}{b.exempt ? " · exonéré" : ""}</div>
                      </span>
                    </span>
                  </td>
                  <td class="right num">
                    {money0(b.cash_cents)}
                    {#if b.restitution_cents > 0}<div class="muted small">+ créance de {money0(b.restitution_cents)}</div>{/if}
                  </td>
                  {#if dismembered}<td class="right num">{money0(b.gross_cents)}</td>{/if}
                  <td class="right num small">
                    {#if b.exempt}<span class="muted">—</span>
                    {:else}
                      {money0(b.allowance_990i_cents + b.allowance_757b_cents)}
                      {#if b.base_757b_cents > 0}<div class="muted">dont {money0(b.allowance_757b_cents)} après 70 ans</div>{/if}
                    {/if}
                  </td>
                  <td class="right num" class:down={b.duties_cents > 0}>
                    {money0(b.duties_cents)}
                    {#if b.base_757b_cents > 0}<div class="muted small">dont au moins {money0(b.duties_757b_cents)} de succession</div>{/if}
                  </td>
                  <td class="right num strong">{money0(b.net_cents)}</td>
                  <td class="right num small">{b.exempt ? "—" : money0(b.allowance_990i_left_cents)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}

        {#if est.hints.length === 1}
          <p class="hints">{est.hints[0]}</p>
        {:else if est.hints.length}
          <ul class="hints">{#each est.hints as h}<li>{h}</li>{/each}</ul>
        {/if}

        <ul class="contracts">
          {#each est.contracts as ce (ce.account_id)}
            {@const c = contractOf(ce.account_id)}
            {@const empty = !c?.beneficiaries.length}
            <li class:empty>
              <div class="c-head">
                <div>
                  <b>{ce.name}</b>
                  <span class="muted small">
                    {kindLabel(ce.kind, ce.name)}{money0(ce.value_cents)} · versé {money0(ce.premiums_before_70_cents)} avant 70 ans{ce.premiums_after_70_cents ? `, ${money0(ce.premiums_after_70_cents)} après` : ""} ({SOURCE[ce.premiums_source]})
                  </span>
                </div>
                <button class="btn small" class:primary={empty} class:ghost={!empty} onclick={() => open(ce.account_id)}>
                  {empty ? "Désigner les bénéficiaires" : "Modifier la clause"}
                </button>
              </div>
              {#if c && !empty}
                <ol class="clause" aria-label="Clause de {ce.name}">
                  {#each ranksOf(c) as r, i}
                    <li class="rank" class:used={ce.rank_used === r} class:skipped={ce.rank_used !== null && r < ce.rank_used}>
                      {#if i > 0}<span class="muted small">à défaut</span>{/if}
                      <span class="n" aria-hidden="true">{NUM[r - 1] ?? r}</span>
                      {c.beneficiaries.filter((b) => b.rank === r).map((b) =>
                        `${benName(b)}${b.right !== "pleine_propriete" ? ` (${RIGHT_LABELS[b.right].toLowerCase()})` : ""}${c.beneficiaries.filter((x) => x.rank === r && x.right === b.right).length > 1 ? ` ${shareOf(b.share_bp / 10000)}` : ""}${b.accepted ? ", a accepté" : ""}`,
                      ).join(" + ")}
                      {#if ce.rank_used === r}<span class="badge">appliqué</span>{/if}
                    </li>
                  {/each}
                </ol>
                {#if stale(c.reviewed_on)}
                  <p class="muted small">{c.reviewed_on ? `Clause relue le ${date(c.reviewed_on)}. ` : ""}Relis-la après chaque naissance, mariage, divorce ou décès.</p>
                {/if}
              {/if}
              {#each ce.warnings as w}<p class="warning small">{w}</p>{/each}
            </li>
          {/each}
        </ul>
      </div>
    {/each}
    <details class="method">
      <summary>Comment c'est calculé</summary>
      <ul>
        <li>Capital issu des versements faits avant 70 ans, gains compris (art. 990 I du CGI) : 152&nbsp;500&nbsp;€ d'abattement par bénéficiaire, tous contrats de l'assuré confondus, puis 20 % jusqu'à 700&nbsp;000&nbsp;€ taxables et 31,25 % au-delà.</li>
        <li>Versements faits après 70 ans (art. 757 B) : les gains sont exonérés ; les primes sont taxées au barème des successions au-delà de 30&nbsp;500&nbsp;€ au total, partagés entre les bénéficiaires taxables. Le reste de l'héritage n'est pas pris en compte : ces droits sont un minimum.</li>
        <li>Époux et partenaire de PACS exonérés (art. 796-0 bis) ; un concubin ne l'est pas. Clause démembrée : usufruit et nue-propriété taxés selon le barème de l'art. 669, abattement réparti dans les mêmes proportions.</li>
        <li>« Mes héritiers » est réparti à parts égales entre tes enfants. Non pris en compte : exonération des frères et sœurs (art. 796-0 ter) et des associations reconnues d'utilité publique, représentation, prélèvements sociaux sur les gains des unités de compte. L'assureur et le notaire font foi.</li>
      </ul>
    </details>
  {/if}
</section>

{#if edit}
  {@const e = edit}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={(ev) => ev.target === ev.currentTarget && close()}>
    <div class="card modal" role="dialog" aria-modal="true" aria-labelledby="clause-title">
    <form class="modal-form" onsubmit={save}>
      <h2 id="clause-title" tabindex="-1">Clause bénéficiaire · {accountName(e.c.account_id)}</h2>
      <div class="row">
        <label class="field"><span>Assuré</span>
          <select class="input" bind:value={e.c.insured_id}>
            {#each people.list.filter((p) => !p.archived) as p}<option value={p.id}>{p.name}</option>{/each}
          </select>
        </label>
        <div class="templates">
          <span class="muted small">Partir d'un modèle</span>
          {#if e.pending}
            <div class="confirm" role="alert">
              <span class="small">Remplacer la clause actuelle ?</span>
              <button type="button" class="btn primary small" onclick={() => template(e.pending!, true)}>Remplacer</button>
              <button type="button" class="btn ghost small" onclick={() => (e.pending = null)}>Garder</button>
            </div>
          {:else}
            <div>
              <button type="button" class="btn ghost small" onclick={() => template("standard")} title="Mon conjoint, à défaut mes enfants par parts égales, à défaut mes héritiers">Clause type</button>
              <button type="button" class="btn ghost small" onclick={() => template("dismembered")} title="Usufruit au conjoint, nue-propriété aux enfants">Démembrée</button>
            </div>
          {/if}
        </div>
      </div>

      {#each editRanks as rank (rank)}
        {@const st = rankStatus(rank)}
        <fieldset class="rank-box">
          <legend>{rank === 1 ? "Premier rang" : `À défaut (rang ${rank})`} <span class:bad={!st.ok} class="total">{st.text}</span></legend>
          {#each e.rows as row, i (row)}
            {#if row.b.rank === rank}
              {@const heirs = row.other && isHeirs(row.b.label)}
              <div class="ben-row">
                {#if row.other}
                  <input class="input" bind:value={row.b.label} placeholder="Ex. mes héritiers, une association…" aria-label="Nom du bénéficiaire" />
                {:else}
                  <select class="input" value={String(row.b.person_id)} onchange={(ev) => pickPerson(row, ev.currentTarget.value)} aria-label="Bénéficiaire">
                    {#each candidates as p}<option value={String(p.id)}>{p.name}</option>{/each}
                    <option value="other">Autre (texte libre)…</option>
                  </select>
                {/if}
                {#if heirs}
                  <span class="muted small heirs">Réparti entre tes enfants</span>
                {:else}
                  <select class="input" bind:value={row.b.kinship} aria-label="Lien avec l'assuré">
                    {#each Object.entries(KINSHIP) as [k, l]}<option value={k}>{l}</option>{/each}
                  </select>
                {/if}
                <select class="input" bind:value={row.b.right} aria-label="Droit reçu">
                  {#each Object.entries(RIGHT_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
                </select>
                <span class="pct"><input class="input num" bind:value={row.pct} inputmode="decimal" aria-label="Part de {benName(row.b) || 'ce bénéficiaire'} en %" /> %</span>
                <button type="button" class="btn ghost icon" onclick={() => removeRow(i)} aria-label="Retirer {benName(row.b) || 'ce bénéficiaire'} du rang {rank}">✕</button>
                <div class="ben-extra">
                  {#if row.b.kinship === "epoux" && !row.other}
                    <span class="muted small">Concubin non pacsé : choisis « Autre ».</span>
                  {/if}
                  <label class="check small" title="Un bénéficiaire qui a accepté doit donner son accord pour modifier la clause, et pour tout rachat ou avance (art. L132-9 du Code des assurances).">
                    <input type="checkbox" bind:checked={row.b.accepted} /> A accepté
                  </label>
                  {#if row.other && row.b.right === "usufruit"}
                    <label class="small">Né(e) le <input class="input" type="date" bind:value={row.b.birth_date} /></label>
                  {/if}
                  {#if row.other}<button type="button" class="link small" onclick={() => pickPerson(row, String(candidates[0]?.id ?? ""))} disabled={!candidates.length}>Choisir dans mes proches</button>{/if}
                </div>
              </div>
            {/if}
          {/each}
          <div class="rank-actions">
            <button type="button" class="btn ghost small" onclick={() => addRow(rank)}>+ Bénéficiaire dans ce rang</button>
            {#if !st.ok}<button type="button" class="btn ghost small" onclick={() => equalize(rank)}>Répartir à parts égales</button>{/if}
          </div>
        </fieldset>
      {/each}
      {#if editRanks.length < 5}
        <button type="button" class="btn ghost" onclick={addRank}>{editRanks.length ? "+ Rang « à défaut »" : "+ Premier bénéficiaire"}</button>
      {/if}
      {#if e.rows.some((r) => r.b.accepted)}
        <p class="muted small">Un bénéficiaire qui a accepté doit donner son accord pour toute modification qui le concerne, et pour tout rachat ou avance.</p>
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
        {#if e.confirmClose}
          <span class="small" role="alert">Abandonner les modifications ?</span>
          <button type="button" class="btn ghost danger small" onclick={() => close(true)}>Abandonner</button>
          <button type="button" class="btn ghost small" onclick={() => (e.confirmClose = false)}>Continuer</button>
        {:else if problems.length}
          <span class="small bad" role="status">{problems[0]}</span>
        {/if}
        <span class="spacer"></span>
        <button type="button" class="btn ghost" onclick={() => close()}>Annuler</button>
        <button class="btn primary" disabled={problems.length > 0}>Enregistrer</button>
      </div>
    </form>
    </div>
  </div>
{/if}

<style>
  .life { display: flex; flex-direction: column; gap: 14px; }
  h3 { font-size: 15px; margin-bottom: 4px; }
  p { margin: 0; }
  .small { font-size: 12px; }
  .alert {
    display: flex; gap: 12px; align-items: center; justify-content: space-between; padding: 10px 12px;
    border-radius: var(--radius-sm); border: 1px solid var(--warn); background: color-mix(in srgb, var(--warn) 10%, transparent);
    font-size: 13px; line-height: 1.45;
  }
  .simulate { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
  .chip {
    display: inline-flex; align-items: center; gap: 6px; border: 1px solid var(--border); background: none;
    color: inherit; font: inherit; font-size: 12px; padding: 3px 10px 3px 4px; border-radius: 999px; cursor: pointer;
  }
  .chip.on { border-color: var(--warn); background: color-mix(in srgb, var(--warn) 15%, transparent); text-decoration: line-through; }
  .sim-banner {
    display: flex; gap: 12px; align-items: center; justify-content: space-between; padding: 8px 12px; font-size: 13px;
    border-radius: var(--radius-sm); background: color-mix(in srgb, var(--warn) 14%, transparent);
  }
  .insured { display: flex; flex-direction: column; gap: 12px; padding-top: 12px; border-top: 1px solid var(--border); }
  .insured-head { display: flex; gap: 10px; align-items: center; }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 12px; }
  .kpis div { display: flex; flex-direction: column; gap: 2px; padding: 10px 12px; background: var(--surface-2); border-radius: var(--radius-sm); }
  .kpis b { font-size: 18px; }
  .kpis b.small { font-size: 13px; font-weight: 500; padding-top: 4px; }
  .good { color: var(--good); }
  .warn { color: var(--warn); }
  .down, .bad { color: var(--bad); }
  .split { display: flex; height: 10px; border-radius: 5px; overflow: hidden; gap: 2px; }
  .tax { background: var(--bad); }
  .estate { background: repeating-linear-gradient(45deg, var(--warn), var(--warn) 4px, transparent 4px, transparent 8px); }
  .legend { list-style: none; margin: -4px 0 0; padding: 0; display: flex; flex-wrap: wrap; gap: 4px 16px; font-size: 12px; color: var(--text-secondary); }
  .legend li { display: inline-flex; align-items: center; gap: 6px; }
  .legend i { width: 10px; height: 10px; border-radius: 3px; display: inline-block; }
  table { width: 100%; border-collapse: collapse; }
  th { text-align: left; font-weight: 500; font-size: 12px; color: var(--text-muted); padding: 8px; border-bottom: 1px solid var(--border); }
  td { padding: 8px; border-bottom: 1px solid var(--border); vertical-align: top; }
  .right { text-align: right; }
  .strong { font-weight: 650; }
  .who { display: inline-flex; gap: 8px; align-items: flex-start; }
  .dot { width: 22px; height: 22px; border-radius: 50%; background: var(--series-8); flex-shrink: 0; }
  .hints { margin: 0; padding: 10px 12px; background: color-mix(in srgb, var(--accent) 8%, transparent); border-radius: var(--radius-sm); font-size: 13px; line-height: 1.45; }
  ul.hints { padding-left: 28px; display: flex; flex-direction: column; gap: 4px; }
  .contracts { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  .contracts > li { border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 10px 12px; display: flex; flex-direction: column; gap: 6px; }
  .contracts > li.empty { border-color: var(--warn); }
  .c-head { display: flex; justify-content: space-between; gap: 12px; align-items: center; }
  .c-head > div { display: flex; flex-direction: column; gap: 2px; }
  .clause { list-style: none; margin: 0; padding: 0; display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
  .rank { display: inline-flex; flex-wrap: wrap; gap: 6px; align-items: center; padding: 3px 8px; border-radius: var(--radius-sm); background: var(--surface-2); font-size: 13px; }
  .rank .n { font-weight: 600; }
  .rank.used { outline: 1px solid var(--good); }
  .rank.skipped { color: var(--text-secondary); text-decoration: line-through; }
  .badge { font-size: 11px; color: var(--good); border: 1px solid currentColor; border-radius: 999px; padding: 0 6px; }
  .warning { color: var(--warn); }
  .method summary { cursor: pointer; color: var(--text-secondary); font-size: 12px; }
  .method ul { margin: 8px 0 0; padding-left: 18px; font-size: 12px; color: var(--text-secondary); line-height: 1.5; display: flex; flex-direction: column; gap: 4px; }
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.5); display: grid; place-items: center; z-index: 20; }
  .modal { width: 840px; max-width: 96vw; max-height: 92vh; overflow: auto; box-shadow: var(--shadow); padding-bottom: 0; }
  .modal-form { display: flex; flex-direction: column; gap: 12px; }
  h2:focus { outline: none; }
  .row { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .templates { display: flex; flex-direction: column; gap: 4px; justify-content: flex-end; }
  .templates div { display: flex; gap: 6px; align-items: center; }
  .rank-box { border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 8px 12px 12px; display: flex; flex-direction: column; gap: 8px; margin: 0; }
  legend { font-weight: 600; font-size: 13px; padding: 0 4px; }
  .total { font-weight: 400; color: var(--good); margin-left: 6px; font-size: 12px; }
  .total.bad { color: var(--bad); }
  .ben-row { display: grid; grid-template-columns: 1.3fr 1.2fr 1.4fr 84px 32px; gap: 6px; align-items: center; }
  .heirs { padding: 0 8px; }
  .ben-extra { grid-column: 1 / -1; display: flex; gap: 16px; align-items: center; color: var(--text-secondary); }
  .ben-extra input[type="date"] { width: auto; display: inline-block; }
  .rank-actions { display: flex; gap: 8px; }
  .pct { display: flex; align-items: center; gap: 4px; }
  .pct input { width: 64px; text-align: right; }
  .icon { padding: 4px 8px; }
  .check { display: flex; gap: 6px; align-items: center; }
  .link { background: none; border: none; color: var(--accent); cursor: pointer; padding: 0; font: inherit; }
  details[open] > :not(summary) { margin-top: 10px; }
  summary { cursor: pointer; color: var(--text-secondary); font-size: 13px; }
  .narrow { max-width: 220px; }
  textarea { resize: vertical; font: inherit; }
  .actions {
    display: flex; gap: 8px; align-items: center; position: sticky; bottom: 0; background: var(--surface-1);
    padding: 12px 0 16px; border-top: 1px solid var(--border); margin-top: 4px;
  }
  .spacer { flex: 1; }
</style>
