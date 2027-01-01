<script lang="ts">
  import { cardsPhone } from "./cardsPhone";
  import SourceLink from "./SourceLink.svelte";
  import DateField from "./DateField.svelte";
  // Life insurance and PER: beneficiary clause and taxation on death (990 I, 757 B).
  // Lives in the Transmission screen: it is the only place where a clause is edited.
  import { tick } from "svelte";
  import {
    api, errorMessage,
    type Account, type Beneficiary, type BeneficiaryKey, type InsuredEstimate, type Kinship,
    type LifeContract, type Person, type Right, type Union, type Unwind,
  } from "./api";
  import Avatar from "./Avatar.svelte";
  import Prevoyance from "./Prevoyance.svelte";
  import { date, money0, parseDecimal, parseEuros, shareOf } from "./format";
  import Help from "./Help.svelte";
  import { DraftKeeper } from "./drafts.svelte";
  import SavedBadge from "./SavedBadge.svelte";
  import ResumeBanner from "./ResumeBanner.svelte";
  import UnionNotice from "./UnionNotice.svelte";
  import { isCommunity } from "./union";
  import { nav, openPerson, openTransmission } from "./nav.svelte";
  import { RIGHT_LABELS, ageOf, kinshipOf, people, personById, personColor } from "./scope.svelte";

  let { accounts, refreshKey = 0 }: { accounts: Account[]; refreshKey?: number } = $props();

  const KINSHIP: Record<Kinship, string> = {
    epoux: "Époux / pacsé(e)",
    ligne_directe: "Enfant ou parent",
    petit_enfant: "Petit-enfant",
    arriere_petit_enfant: "Arrière-petit-enfant",
    frere_soeur: "Frère / sœur",
    neveu_niece: "Neveu / nièce",
    petit_neveu: "Petit-neveu / petite-nièce",
    parent_4e_degre: "Oncle, cousin… (jusqu'au 4e degré)",
    autre: "Autre (concubin, ami…)",
  };
  const SOURCE: Record<string, string> = {
    manuel: "saisi",
    versements: "d'après tes versements",
    estime: "versements inconnus",
  };
  const NUM = ["①", "②", "③", "④", "⑤"];
  const UNWIND: Record<Unwind, string> = {
    premier_deces: "Au premier des deux décès",
    second_deces: "Au second décès (le survivant garde le contrat)",
  };
  const NO_EXTRA = { exemption: "aucune" as const, disabled: false, represented: false };

  let contracts = $state<LifeContract[]>([]);
  let estimates = $state<InsuredEstimate[]>([]);
  let union = $state<Union | null>(null);
  /** People assumed to have predeceased or who waive their rights (simulation). */
  let absent = $state<number[]>([]);
  let error = $state("");
  let prevoyance = $state<ReturnType<typeof Prevoyance>>();

  interface Row { b: Beneficiary; pct: string; other: boolean }
  let edit = $state<{
    c: LifeContract; rows: Row[]; before: string; after: string; early: string; uc: string; error: string;
    /** Template awaiting confirmation (it would replace the entered clause). */
    pending: "standard" | "dismembered" | null;
    initial: string; confirmClose: boolean;
  } | null>(null);
  let opener: HTMLElement | null = null;

  async function load() {
    try {
      const r = await api.lifeInsuranceReport($state.snapshot(absent));
      contracts = r.contracts;
      estimates = r.estimates;
      union = r.couple_union;
      // arriving from a contract's record: opens its clause directly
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

  /** The spouse of "Moi" (me), whose record holds the couple's situation. */
  const spouse = $derived(people.list.find((p) => !p.archived && p.relation === "conjoint"));
  const editCouple = () => spouse && openPerson(spouse.id);
  /** "After both deaths" scenarios last. */
  const ordered = $derived([...estimates].sort((a, b) => Number(a.second_death_of !== null) - Number(b.second_death_of !== null)));
  const anchor = (est: InsuredEstimate) => `second-${est.second_death_of}-${est.insured_id}`;

  const accountName = (id: number) => accounts.find((a) => a.id === id)?.name ?? "Contrat";
  const keyName = (k: BeneficiaryKey, fallback: string) =>
    k.person_id !== null ? (personById(k.person_id)?.name ?? fallback) : fallback;
  const benName = (b: Beneficiary) => (b.person_id !== null ? (personById(b.person_id)?.name ?? "?") : b.label);
  const isHeirs = (label: string) => /h[ée]ritier/i.test(label);

  /** Everyone named in a clause, to simulate their absence. */
  const named = $derived.by(() => {
    const ids = new Set<number>();
    for (const c of contracts) for (const b of c.beneficiaries) if (b.person_id !== null) ids.add(b.person_id);
    return [...ids].map((id) => personById(id)).filter((p): p is Person => !!p && !p.archived);
  });
  const contractOf = (id: number) => contracts.find((c) => c.account_id === id);
  const withoutClause = $derived(
    estimates
      .flatMap((e) => e.contracts)
      .filter((c, i, all) => all.findIndex((x) => x.account_id === c.account_id) === i)
      .filter((c) => !c.cover && !contractOf(c.account_id)?.beneficiaries.length),
  );
  const ranksOf = (c: LifeContract) => [...new Set(c.beneficiaries.map((b) => b.rank))].sort((a, b) => a - b);
  const absentNames = $derived(absent.map((id) => personById(id)?.name ?? "?").join(", "));

  function toggleAbsent(id: number) {
    absent = absent.includes(id) ? absent.filter((x) => x !== id) : [...absent, id];
  }

  /** Readable sentence describing the split, for the legend and screen readers. */
  function splitLabel(est: InsuredEstimate): string {
    const parts = est.beneficiaries.filter((b) => b.net_cents > 0).map((b) => `${keyName(b.key, b.name)} ${money0(b.net_cents)}`);
    if (est.duties_cents > 0) parts.push(`droits ${money0(est.duties_cents)}`);
    if (est.to_estate_cents > 0) parts.push(`succession ${money0(est.to_estate_cents)}`);
    return parts.join(", ");
  }

  // ----------------------------------------------------------- editor

  /** Tax relationship between the insured and a beneficiary (relationships defined relative to "Moi"). */
  function kinshipBetween(insured?: Person, b?: Person): Kinship {
    return kinshipOf(insured?.id, b?.id);
  }

  const fmtPct = (x: number) => String(Math.round(x * 100) / 100).replace(".", ",");
  const toRow = (b: Beneficiary): Row => ({ b: { ...b }, pct: fmtPct(b.share_bp / 100), other: b.person_id === null });
  const euros = (c: number | null) => (c === null ? "" : String(c / 100).replace(".", ","));
  const snapshot = () => JSON.stringify(edit ? [edit.c, edit.rows, edit.before, edit.after, edit.uc] : null);

  // Draft of the clause being edited (one per contract).
  type ClauseDraft = { c: LifeContract; rows: Row[]; before: string; after: string; uc: string };
  const clauseKeeper = new DraftKeeper<ClauseDraft | null>({
    kind: () => `clause:${edit?.c.account_id ?? 0}`,
    title: () => `Clause bénéficiaire · ${edit ? accountName(edit.c.account_id) : ""}`,
    summary: () => (edit ? `${edit.rows.length} bénéficiaire(s) saisi(s), pas encore enregistrée` : ""),
    data: () => (edit ? { c: edit.c, rows: edit.rows, before: edit.before, after: edit.after, uc: edit.uc } : null),
    empty: () => !edit || snapshot() === edit.initial,
    paused: () => edit === null,
  });
  async function startOverClause() {
    if (!edit) return;
    const id = edit.c.account_id;
    await clauseKeeper.discard();
    edit = null;
    open(id);
  }

  /** Opening date of the contract being edited (undefined while loading). */
  let openedOn = $state<string | null | undefined>(undefined);
  let showEarly = $state(false);

  function open(accountId: number) {
    const c = contractOf(accountId);
    if (!c) return;
    opener = document.activeElement as HTMLElement | null;
    edit = {
      c: { ...c, beneficiaries: [] },
      rows: c.beneficiaries.map(toRow),
      before: euros(c.premiums_before_70_cents),
      after: euros(c.premiums_after_70_cents),
      early: euros(c.premiums_before_1998_cents),
      uc: c.uc_share_bp === null ? "" : fmtPct(c.uc_share_bp / 100),
      error: "",
      pending: null,
      initial: "",
      confirmClose: false,
    };
    edit.initial = snapshot();
    openedOn = undefined;
    showEarly = false;
    api.accountMeta(accountId).then((m) => (openedOn = m.opened_on)).catch(() => (openedOn = null));
    tick().then(() => document.getElementById("clause-title")?.focus());
    clauseKeeper.load().then((d) => {
      if (!d?.data || !edit || edit.c.account_id !== accountId) return;
      Object.assign(edit, { c: d.data.c, rows: d.data.rows, before: d.data.before, after: d.data.after, uc: d.data.uc });
    });
  }

  /** Changes the insured; if it was the co-insured, the two are swapped. */
  function setInsured(id: number) {
    if (!edit) return;
    if (edit.c.co_insured_id === id) edit.c.co_insured_id = edit.c.insured_id;
    edit.c.insured_id = id;
  }

  // Closing loses nothing: an edited clause stays as a draft ("À reprendre").
  function close(_force = false) {
    if (!edit) return;
    edit = null;
    opener?.focus();
  }

  const candidates = $derived(edit ? people.list.filter((p) => !p.archived && p.id !== edit!.c.insured_id) : []);
  const editRanks = $derived(edit ? [...new Set(edit.rows.map((r) => r.b.rank))].sort((a, b) => a - b) : []);
  const num = (s: string) => parseDecimal(s) ?? 0;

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

  /** Splits the rank into equal shares, right by right. */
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
      ...NO_EXTRA,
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
    // renumbers the ranks without gaps
    const ranks = [...new Set(edit.rows.map((r) => r.b.rank))].sort((a, b) => a - b);
    for (const r of edit.rows) r.b.rank = ranks.indexOf(r.b.rank) + 1;
  }

  function pickPerson(row: Row, value: string) {
    if (!edit) return;
    if (value === "other") {
      row.other = true;
      row.b.person_id = null;
      row.b.represented = false;
      row.b.kinship = "autre";
      return;
    }
    row.other = false;
    row.b.person_id = Number(value);
    row.b.label = "";
    row.b.kinship = kinshipBetween(personById(edit.c.insured_id), personById(row.b.person_id));
    if (row.b.exemption === "organisme" || row.b.kinship !== "frere_soeur") row.b.exemption = "aucune";
  }

  /** Applies a template, after confirmation if it replaces a clause already entered. */
  async function template(kind: "standard" | "dismembered", confirmed = false) {
    if (!edit) return;
    if (edit.rows.length && !confirmed) return void (edit.pending = kind);
    edit.pending = null;
    if (kind === "standard") edit.rows = (await api.standardClause(edit.c.insured_id)).map(toRow);
    else dismembered();
  }

  /** Usufruct (usufruit) to the spouse, bare ownership (nue-propriété) to the children; failing that, the children; failing that, the heirs. */
  function dismembered() {
    if (!edit) return;
    const insured = personById(edit.c.insured_id);
    const spouse = candidates.find((p) => kinshipBetween(insured, p) === "epoux");
    const kids = candidates.filter((p) => p.relation === "enfant" && kinshipBetween(insured, p) === "ligne_directe");
    if (!spouse || !kids.length) {
      edit.error = "Il faut un conjoint et au moins un enfant dans Famille › Mon foyer pour une clause démembrée.";
      return;
    }
    const split = (rank: number, right: Right): Row[] =>
      kids.map((k, i) => toRow({
        rank, person_id: k.id, label: "", kinship: "ligne_directe", right, birth_date: null, accepted: false, ...NO_EXTRA, represented: true,
        share_bp: Math.floor(10000 / kids.length) + (i === 0 ? 10000 % kids.length : 0),
      }));
    edit.error = "";
    edit.rows = [
      toRow({ rank: 1, person_id: spouse.id, label: "", kinship: "epoux", share_bp: 10000, right: "usufruit", birth_date: null, accepted: false, ...NO_EXTRA }),
      ...split(1, "nue_propriete"),
      ...split(2, "pleine_propriete"),
      toRow({ rank: 3, person_id: null, label: "Mes héritiers", kinship: "ligne_directe", share_bp: 10000, right: "pleine_propriete", birth_date: null, accepted: false, ...NO_EXTRA }),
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
      const exemption = r.b.exemption === "frere_soeur" && r.b.kinship !== "frere_soeur" ? "aucune" : r.b.exemption;
      beneficiaries.push({ ...r.b, exemption, share_bp: Math.round(pct * 100), birth_date: r.other ? r.b.birth_date || null : null });
    }
    const uc = edit.uc.trim() ? num(edit.uc) : null;
    if (uc !== null && !(uc >= 0 && uc <= 100)) return void (edit.error = "La part en unités de compte doit être comprise entre 0 et 100 %.");
    const before = edit.before.trim() ? parseEuros(edit.before) : null;
    const after = edit.after.trim() ? parseEuros(edit.after) : null;
    const early = edit.early.trim() ? parseEuros(edit.early) : null;
    if (early !== null && early < 0) return void (edit.error = "Le montant versé avant le 13/10/1998 doit être positif.");
    // only one of the two entered: the other counts as 0
    const manual = before !== null || after !== null;
    try {
      await api.saveLifeContract({
        ...edit.c,
        reviewed_on: edit.c.reviewed_on || null,
        premiums_before_70_cents: manual ? (before ?? 0) : null,
        premiums_after_70_cents: manual ? (after ?? 0) : null,
        premiums_before_1998_cents: early || null,
        uc_share_bp: uc === null ? null : Math.round(uc * 100),
        co_insured_id: edit.c.co_insured_id === edit.c.insured_id ? null : edit.c.co_insured_id,
        beneficiaries,
      });
      await clauseKeeper.finish();
      close(true);
      await load();
    } catch (err) {
      if (edit) edit.error = errorMessage(err);
    }
  }

  const estimateOf = (accountId: number) => estimates.flatMap((e) => e.contracts).find((c) => c.account_id === accountId);
  const editEstimate = $derived(edit ? estimateOf(edit.c.account_id) : undefined);
  const insuredAge = $derived(edit ? ageOf(personById(edit.c.insured_id)?.birth_date ?? null) : null);

  /** Colour of a beneficiary in the split bar. */
  const keyColor = (k: BeneficiaryKey) => (k.person_id !== null ? personColor(personById(k.person_id)) : "var(--series-8)");
  const stale = (d: string | null) => !d || new Date(d + "T00:00:00").getTime() < Date.now() - 5 * 365.25 * 86400e3;
  const kindLabel = (k: string, name: string) => {
    const t = k === "per" ? "PER" : "Assurance vie";
    if (/pr[ée]voyance/i.test(name)) return "";
    return name.toLowerCase() === t.toLowerCase() ? "" : `${t} · `;
  };
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && edit) { e.preventDefault(); close(); } }} />

<ResumeBanner kinds={["clause"]} hide={edit ? [`clause:${edit.c.account_id}`] : []} onResume={(k) => open(Number(k.split(":")[1]))} />

<section class="card life" aria-labelledby="life-title">
  <div>
    <h3 id="life-title">Assurance vie, PER et prévoyance : au décès</h3>
    <p class="muted small">
      Qui reçoit chaque contrat et ce qui serait prélevé si le décès survenait aujourd'hui. Les contrats de prévoyance se saisissent plus bas.
    </p>
    <button class="bridge" onclick={() => openTransmission("ensemble")}>Ce que chacun reçoit au total, héritage compris : Vue d'ensemble</button>
  </div>

  {#if error}<p class="error">{error}</p>{/if}

  {#if !contracts.length && !estimates.some((e) => e.contracts.length)}
    <p class="muted">Aucun contrat d'assurance vie ou de PER. Ajoute-en un depuis Patrimoine pour désigner ses bénéficiaires, ou ajoute ta prévoyance ci-dessous.</p>
  {:else}
    <UnionNotice {union} consequence="Un concubin désigné bénéficiaire n'est pas exonéré : au-delà de 152 500 €, il paie des droits." />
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

    {#each ordered as est (`${est.insured_id}-${est.second_death_of}`)}
      {@const insured = personById(est.insured_id)}
      {@const dismembered = est.beneficiaries.some((b) => b.restitution_cents > 0)}
      {@const first = est.second_death_of !== null ? personById(est.second_death_of) : undefined}
      <div class="insured" class:second={est.second_death_of !== null} id={est.second_death_of !== null ? anchor(est) : undefined}>
        <div class="insured-head">
          <Avatar person={insured} size={28} />
          <div>
            {#if est.second_death_of !== null}
              <b>Après les deux décès <span class="muted">({first?.name ?? "?"}, puis {insured?.name ?? "?"})</span></b>
              <span class="tag">Scénario couple</span>
              <div class="muted small">
                Contrats co-souscrits : versés seulement quand les deux assurés sont décédés. On suppose que
                {first?.name ?? "?"} décède en premier.
              </div>
            {:else}
              <b>Au décès de {insured?.name ?? "?"}</b>
              <div class="muted small">
                {est.age !== null ? `${est.age} ans` : "âge inconnu"}{est.seventy_on ? ` · 70 ans le ${date(est.seventy_on)}` : ""}
                {#if est.contracts.length}· {est.contracts.length} contrat{est.contracts.length > 1 ? "s" : ""} versé{est.contracts.length > 1 ? "s" : ""}{/if}
              </div>
            {/if}
          </div>
        </div>

        {#if est.deferred.length}
          {@const target = ordered.find((x) => x.second_death_of !== null && (x.second_death_of === est.insured_id || x.insured_id === est.insured_id))}
          <div class="deferred" role="note" aria-label="Contrats non versés à ce décès">
            <b class="small">Pas versé à ce décès</b>
            <ul>
              {#each est.deferred as dc (dc.account_id)}
                <li>
                  <b>{dc.name}</b> ({money0(dc.value_cents)}) continue pour {personById(dc.survivor_id)?.name ?? "le survivant"} :
                  rien n'est versé ni taxé maintenant{isCommunity(union) ? " (la moitié compte dans le partage entre héritiers, sans droits)" : ""}.{#if target}{" "}Voir <a class="link" href="#{anchor(target)}">« Après les deux décès »</a>.{/if}
                </li>
              {/each}
            </ul>
          </div>
        {/if}

        {#if est.contracts.length}

        <div class="kpis">
          <div>
            <span class="muted small">Capital décès</span><b class="num">{money0(est.value_cents)}</b>
            {#if est.social_levies_cents > 0}<span class="muted small">dont {money0(est.social_levies_cents)} de prélèvements sociaux</span>{/if}
          </div>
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
          <table use:cardsPhone>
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
                    {#if b.base_757b_cents > 0}
                      <div class="muted small">
                        dont {est.estate?.complete ? "" : "au moins "}{money0(b.duties_757b_cents)} au barème des successions{b.estate_share_cents > 0 ? `, après ${money0(b.estate_share_cents)} d'héritage` : ""}
                      </div>
                    {/if}
                  </td>
                  <td class="right num strong">{money0(b.net_cents)}</td>
                  <td class="right num small">{b.exempt ? "—" : money0(b.allowance_990i_left_cents)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
          {#if dismembered && est.beneficiaries.some((b) => !b.exempt && b.allowance_990i_cents > 0)}
            <p class="field-warn" role="note">À confirmer auprès d'un notaire : l'abattement de 152&nbsp;500&nbsp;€ partagé entre usufruitier et nu-propriétaire.</p>
          {/if}
        {/if}

        {#if est.estate && est.estate.praslicka_cents > 0}
          <p class="muted small">
            Mariés en communauté : la moitié des contrats de {spouse && spouse.id !== est.insured_id ? spouse.name : "ton conjoint"} encore en cours
            ({money0(est.estate.praslicka_cents)}) compte dans le partage entre les héritiers, sans droits à payer maintenant.
          </p>
        {/if}

        {#if est.hints.length === 1}
          <p class="hints">{est.hints[0]}</p>
        {:else if est.hints.length}
          <ul class="hints">{#each est.hints as h}<li>{h}</li>{/each}</ul>
        {/if}

        <ul class="contracts">
          {#each est.contracts as ce (ce.account_id)}
            {@const c = ce.cover ? undefined : contractOf(ce.account_id)}
            {@const empty = !ce.cover && !c?.beneficiaries.length}
            <li class:empty>
              <div class="c-head">
                <div>
                  <span>
                    <b>{ce.name}</b>
                    {#if c?.co_insured_id}<span class="tag">À deux avec {personById(c.co_insured_id === est.insured_id ? c.insured_id : c.co_insured_id)?.name ?? "?"}</span>{/if}
                    {#if ce.social_levies_cents}<span class="tag">Prélèvements sociaux {money0(ce.social_levies_cents)}</span>{/if}
                  </span>
                  <span class="muted small">
                    {#if ce.cover}
                      Capital décès {money0(ce.value_cents)} · {ce.base_990i_cents || ce.base_757b_cents ? `contrat individuel, droits calculés sur la prime (${money0(ce.base_990i_cents + ce.base_757b_cents)})` : "contrat d'employeur, sans droits"}
                    {:else}
                    {kindLabel(ce.kind, ce.name)}{money0(ce.value_cents)} · versé {money0(ce.premiums_before_70_cents)} avant 70 ans{ce.premiums_after_70_cents ? `, ${money0(ce.premiums_after_70_cents)} après` : ""} ({SOURCE[ce.premiums_source]}){#if ce.exempt_1998_cents} · {money0(ce.exempt_1998_cents)} sans taxe (versés avant le 13/10/1998){/if}
                    {/if}
                  </span>
                </div>
                {#if ce.cover}
                  <button class="btn small ghost" onclick={() => prevoyance?.open(-ce.account_id)}>Modifier le contrat</button>
                {:else}
                <button class="btn small" class:primary={empty} class:ghost={!empty} onclick={() => open(ce.account_id)}>
                  {empty ? "Désigner les bénéficiaires" : "Modifier la clause"}
                </button>
                {/if}
              </div>
              {#if ce.cover}
                <ol class="clause" aria-label="Clause de {ce.name}">
                  {#each [...new Set(ce.shares.map((s) => s.key.person_id + s.key.label))] as k}
                    {@const sh = ce.shares.filter((s) => s.key.person_id + s.key.label === k)}
                    <li class="rank used">{sh[0].name} {ce.shares.length > 1 ? shareOf(sh.reduce((t, s) => t + s.fraction, 0)) : ""}<span class="badge">appliqué</span></li>
                  {/each}
                </ol>
              {:else if c && !empty}
                <ol class="clause" aria-label="Clause de {ce.name}">
                  {#each ranksOf(c) as r, i}
                    <li class="rank" class:used={ce.rank_used === r} class:skipped={ce.rank_used !== null && r < ce.rank_used}>
                      {#if i > 0}<span class="muted small">à défaut</span>{/if}
                      <span class="n" aria-hidden="true">{NUM[r - 1] ?? r}</span>
                      {c.beneficiaries.filter((b) => b.rank === r).map((b) =>
                        `${benName(b)}${b.right !== "pleine_propriete" ? ` (${RIGHT_LABELS[b.right].toLowerCase()})` : ""}${c.beneficiaries.filter((x) => x.rank === r && x.right === b.right).length > 1 ? ` ${shareOf(b.share_bp / 10000)}` : ""}${b.represented ? ", ou ses descendants" : ""}${b.accepted ? ", a accepté" : ""}`,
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
        {/if}
      </div>
    {/each}
    <details class="method">
      <summary>Comment c'est calculé</summary>
      <ul>
        <li><b>Avant 70 ans.</b> Capital issu des versements faits avant 70 ans, gains compris (art. 990 I du CGI) : 152&nbsp;500&nbsp;€ d'abattement par bénéficiaire, tous contrats de l'assuré confondus, puis 20 % jusqu'à 700&nbsp;000&nbsp;€ taxables et 31,25 % au-delà.</li>
        <li><b>Après 70 ans et héritage.</b> Assurance vie, versements faits après 70 ans (art. 757 B) : les gains sont exonérés ; les primes sont taxées au barème des successions au-delà de 30&nbsp;500&nbsp;€ au total, partagés entre les bénéficiaires taxables. PER d'assurance, décès après 70 ans : tout le capital est taxé ainsi, gains compris ; avant 70 ans, il suit la règle « avant 70 ans ». L'héritage hors assurance vie (comptes et biens de l'assuré, usufruit exclu) passe d'abord : il consomme l'abattement de succession et place ces primes dans les tranches suivantes. Héritiers retenus : ceux de la Vue d'ensemble, avec l'option du conjoint qui y est choisie (usufruit de tout par défaut) ; en communauté, les biens du couple comptent pour moitié.</li>
        <li><b>Qui est exonéré.</b> L'époux et le partenaire de PACS (art. 796-0 bis), mais pas le concubin ; le frère ou la sœur qui remplit les conditions de l'art. 796-0 ter ; les organismes listés à l'art. 795 (État, collectivités, associations et fondations reconnues d'utilité publique, fonds de dotation…), pas une simple association d'intérêt général. Bénéficiaire handicapé : 159&nbsp;325&nbsp;€ d'abattement en plus sur le 757 B. Clause démembrée : usufruit et nue-propriété taxés selon le barème de l'art. 669, avec un abattement de 152&nbsp;500&nbsp;€ à partager par couple usufruitier / nu-propriétaire (jamais plus d'un entier par personne).</li>
        <li><b>Couples et contrats à deux.</b> Dénouement au premier décès, le capital est versé au décès de chacun ; au second décès, le contrat continue pour le survivant et n'est taxé qu'à son décès (le plus jeune est supposé survivre). Contrats non dénoués en communauté (ceux du conjoint, ou co-souscrits au second décès) : la moitié entre dans le partage civil (Praslicka) sans être taxée (réponse Ciot, 2016).</li>
        <li><b>Prévoyance.</b> Le capital décès d'un contrat d'employeur (ou Madelin) n'est pas soumis au prélèvement de l'assurance vie ; pour un contrat individuel, seule la prime annuelle compte, pas le capital. Les rentes de conjoint et d'éducation ne sont pas comptées.</li>
        <li><b>Prélèvements sociaux et limites.</b> Au décès, 17,2 % sur les gains des unités de compte d'une assurance vie (estimés au prorata de la part en unités de compte), retenus avant les droits ; rien sur un PER. « Mes héritiers » est réparti selon les parts d'héritage : enfants à parts égales, conjoint marié pour un quart (exonéré). Petits-enfants venant à la place d'un enfant décédé, enfants d'une autre union, parents et frères et sœurs sans enfant : d'après les fiches de Mon foyer. L'assureur et le notaire font foi.</li>
      </ul>
      <p class="small muted">Sources officielles : <SourceLink id="assurance_vie" /> <SourceLink id="per" /> <SourceLink id="inheritance_tax" /> <SourceLink id="death_cover_tax" /></p>
    </details>
  {/if}
</section>

<Prevoyance bind:this={prevoyance} onChanged={load} />

{#if edit}
  {@const e = edit}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={(ev) => ev.target === ev.currentTarget && close()}>
    <div class="card modal" role="dialog" aria-modal="true" aria-labelledby="clause-title">
    <form class="modal-form" onsubmit={save}>
      <h2 id="clause-title" tabindex="-1">Clause bénéficiaire · {accountName(e.c.account_id)}</h2>
      <div class="row">
        <label class="field"><span>Assuré</span>
          <select class="input" value={e.c.insured_id} onchange={(ev) => setInsured(Number(ev.currentTarget.value))}>
            {#each people.list.filter((p) => !p.archived) as p}<option value={p.id}>{p.name}</option>{/each}
          </select>
        </label>
        <label class="field"><span>Contrat à deux ? <Help topic="life.coinsured" /></span>
          <select class="input" bind:value={e.c.co_insured_id}>
            <option value={null}>Non, un seul assuré</option>
            {#each people.list.filter((p) => !p.archived && p.id !== e.c.insured_id) as p}<option value={p.id}>Oui, avec {p.name}</option>{/each}
          </select>
        </label>
      </div>
      <div class="tpl-row">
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

      {#if e.c.co_insured_id !== null}
        {@const co = personById(e.c.co_insured_id)}
        <label class="field"><span>Quand le capital est versé <Help topic="life.unwind" /></span>
          <select class="input" bind:value={e.c.unwind} aria-describedby="unwind-desc">
            {#each Object.entries(UNWIND) as [k, l]}<option value={k}>{l}</option>{/each}
          </select>
        </label>
        {#if union !== null && !isCommunity(union)}
          <p class="warning small" role="alert">
            La co-souscription est en pratique réservée aux époux mariés sous le régime de la communauté. Vérifie ton contrat
            ou <button type="button" class="link" onclick={editCouple}>ta situation de couple</button>.
          </p>
        {/if}
        {#if e.c.unwind === "second_deces" && e.rows.some((r) => r.b.rank === 1 && (r.b.person_id === e.c.co_insured_id || r.b.person_id === e.c.insured_id))}
          <p class="warning small" role="alert">
            Au second décès, les deux assurés sont décédés : désigne plutôt tes enfants au premier rang.
          </p>
        {/if}
        <p class="muted small" id="unwind-desc">
          {e.c.unwind === "second_deces"
            ? "Les bénéficiaires ci-dessous reçoivent le capital au décès du second assuré. Au premier décès, rien n'est versé ni taxé ; en communauté, la moitié du contrat compte dans le partage entre héritiers."
            : `Le capital est versé au décès du premier des deux assurés ; ${co ? co.name + ", s'il ou elle est désigné(e)," : "le conjoint survivant, s'il est désigné,"} le reçoit sans droits.`}
        </p>
      {/if}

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
                  <span class="muted small heirs">Réparti entre tes héritiers</span>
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
                  {#if row.b.kinship === "epoux" && union === "concubin"}
                    <span class="muted small">En union libre : pas exonéré, droits au-delà de 152&nbsp;500&nbsp;€.</span>
                  {:else if row.b.kinship === "epoux" && union === null && spouse}
                    <span class="muted small">Situation de couple non précisée : supposé marié ou pacsé (exonéré).
                      <button type="button" class="link" onclick={editCouple}>Préciser</button></span>
                  {/if}
                  {#if row.b.kinship === "frere_soeur" && !heirs}
                    <span class="check small">
                      <label class="check">
                        <input type="checkbox" checked={row.b.exemption === "frere_soeur"}
                          onchange={(ev) => (row.b.exemption = ev.currentTarget.checked ? "frere_soeur" : "aucune")} />
                        Remplit les conditions d'exonération
                      </label>
                      <Help topic="life.siblingExempt" />
                    </span>
                  {/if}
                  {#if row.other && !heirs}
                    <span class="check small">
                      <label class="check">
                        <input type="checkbox" checked={row.b.exemption === "organisme"}
                          onchange={(ev) => (row.b.exemption = ev.currentTarget.checked ? "organisme" : "aucune")} />
                        Association ou fondation d'utilité publique
                      </label>
                      <Help topic="life.charity" />
                    </span>
                  {/if}
                  <label class="check small" title="Un bénéficiaire qui a accepté doit donner son accord pour modifier la clause, et pour tout rachat ou avance (art. L132-9 du Code des assurances).">
                    <input type="checkbox" bind:checked={row.b.accepted} /> A accepté
                  </label>
                  {#if !row.other && row.b.kinship !== "epoux"}
                    <span class="check small">
                      <label class="check"><input type="checkbox" bind:checked={row.b.represented} /> Vivant ou représenté</label>
                      <Help topic="life.represented" />
                    </span>
                  {/if}
                  {#if !heirs && row.b.exemption === "aucune" && row.b.kinship !== "epoux"}
                    <span class="check small">
                      <label class="check"><input type="checkbox" bind:checked={row.b.disabled} /> En situation de handicap</label>
                      <Help topic="life.disabled" />
                    </span>
                  {/if}
                  {#if row.other && row.b.right === "usufruit"}
                    <label class="small">Né(e) le <DateField bind:value={row.b.birth_date} /></label>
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
        <summary>Versements, unités de compte, texte exact et relecture</summary>
        <div class="row">
          <label class="field"><span>Versé avant les 70 ans de l'assuré <Help topic="life.before70" /></span>
            <input class="input num" bind:value={e.before} inputmode="decimal"
              placeholder={editEstimate ? money0(editEstimate.premiums_before_70_cents) : "auto"} />
          </label>
          <label class="field"><span>Versé après 70 ans <Help topic="life.after70" /></span>
            <input class="input num" bind:value={e.after} inputmode="decimal"
              placeholder={editEstimate ? money0(editEstimate.premiums_after_70_cents) : "auto"} />
          </label>
        </div>
        <!-- Only an old contract can hold premiums paid before 13/10/1998. -->
        {#if accounts.find((a) => a.id === e.c.account_id)?.kind !== "per"}
          {#if e.early.trim() || showEarly || (openedOn && openedOn < "1998-10-13")}
            <label class="field narrow"><span>Dont versé avant le 13/10/1998 <Help topic="life.before1998" /></span>
              <input class="input num" bind:value={e.early} inputmode="decimal" placeholder="0 €" />
            </label>
          {:else if openedOn === null}
            <p class="small"><button class="bridge" onclick={() => (showEarly = true)}>Contrat ouvert avant 1998 ?</button></p>
          {/if}
        {/if}
        <p class="muted small">
          Laisse vide pour les déduire des montants versés saisis sur le compte{insuredAge !== null && insuredAge < 70 ? " (tout est avant 70 ans pour l'instant)" : ""}.
        </p>
        {#if accounts.find((a) => a.id === e.c.account_id)?.kind !== "per"}
        <label class="field narrow"><span>Part en unités de compte <Help topic="life.uc" /></span>
          <span class="pct"><input class="input num" bind:value={e.uc} inputmode="decimal" placeholder="ex. 40" aria-describedby="uc-desc" /> %</span>
        </label>
        <p class="muted small" id="uc-desc">Vide : prélèvements sociaux non estimés.</p>
        {/if}
        <label class="field"><span>Texte de la clause chez l'assureur</span>
          <textarea class="input" rows="3" bind:value={e.c.clause_text} placeholder="Mon conjoint, à défaut mes enfants nés ou à naître, vivants ou représentés, par parts égales, à défaut mes héritiers."></textarea>
        </label>
        <label class="field narrow"><span>Relue le</span>
          <DateField bind:value={e.c.reviewed_on} />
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
        <SavedBadge keeper={clauseKeeper as DraftKeeper<unknown>} what="la clause" onDiscard={startOverClause} />
        <button type="button" class="btn ghost" onclick={() => close()}>Fermer</button>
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
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(150px, 100%), 1fr)); gap: 12px; }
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
  .modal { width: min(840px, 100%); max-width: 96vw; max-height: 92vh; overflow: auto; box-shadow: var(--shadow); padding-bottom: 0; }
  .modal-form { display: flex; flex-direction: column; gap: 12px; }
  h2:focus { outline: none; }
  .row { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 12px; }
  .tpl-row { display: flex; justify-content: flex-end; margin-top: -4px; }
  .insured.second { border-left: 3px solid var(--accent); padding-left: 12px; background: color-mix(in srgb, var(--surface-2) 50%, transparent); border-radius: var(--radius-sm); }
  .tag { display: inline-block; font-size: 11px; color: var(--text-secondary); border: 1px solid var(--border); border-radius: 999px; padding: 0 8px; margin-left: 6px; font-weight: 400; }
  .deferred ul { margin: 4px 0 0; padding-left: 18px; }
  .deferred { margin: 0; padding: 10px 12px; background: var(--surface-2); border-radius: var(--radius-sm); font-size: 13px; line-height: 1.45; }
  .templates { display: flex; flex-direction: column; gap: 4px; justify-content: flex-end; }
  .templates div { display: flex; gap: 6px; align-items: center; }
  .rank-box { border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 8px 12px 12px; display: flex; flex-direction: column; gap: 8px; margin: 0; }
  legend { font-weight: 600; font-size: 13px; padding: 0 4px; }
  .total { font-weight: 400; color: var(--good); margin-left: 6px; font-size: 12px; }
  .total.bad { color: var(--bad); }
  .ben-row { display: grid; grid-template-columns: minmax(0, 1.3fr) minmax(0, 1.2fr) minmax(0, 1.4fr) 84px 32px; gap: 6px; align-items: center; }
  .heirs { padding: 0 8px; }
  .ben-extra { grid-column: 1 / -1; display: flex; flex-wrap: wrap; gap: 6px 16px; align-items: center; color: var(--text-secondary); }
  .ben-extra :global(.date-field) { width: 150px; display: inline-block; vertical-align: middle; }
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
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .row { grid-template-columns: minmax(0, 1fr); }
    .ben-row { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
  }
</style>
