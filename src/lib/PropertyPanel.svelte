<script lang="ts">
  import { sidePanel } from "./sidePanel";
  import DateField from "./DateField.svelte";
  import { api, errorMessage, type Account, type CapitalGain, type Dismemberment as DM, type PropertyReport, type Valuation } from "./api";
  import Dismemberment from "./Dismemberment.svelte";
  import LoanCard from "./LoanCard.svelte";
  import DocumentList from "./DocumentList.svelte";
  import SheetSection from "./SheetSection.svelte";
  import { go, openOperations } from "./nav.svelte";
  import { loadPersons, people } from "./scope.svelte";
  import {
    PROPERTY_TYPE_LABELS,
    USAGE_LABELS,
    categoryColorVar,
    date,
    money0,
    parseEuros,
    perM2,
    percent,
    shareOf,
    signedMoney,
    today,
  } from "./format";
  import Chart from "./Chart.svelte";
  import SourceLink from "./SourceLink.svelte";
  import { cssVar } from "./theme.svelte";

  let {
    account,
    onChanged,
    onEdit,
    onClose,
  }: { account: Account; onChanged: () => void; onEdit: () => void; onClose: () => void } = $props();

  let report = $state<PropertyReport | null>(null);
  let dm = $state<DM | null>(null);
  let hasDonation = $state(true);
  let manual = $state<Valuation[]>([]);
  let newDate = $state(today());
  let newValue = $state("");
  let error = $state("");
  let confirmDelete = $state(false);

  async function load() {
    if (!people.list.length) await loadPersons();
    [report, dm] = await Promise.all([api.propertyReport(account.id), api.accountDismemberment(account.id)]);
    hasDonation = dm ? (await api.transmissionReport()).donations.some((d) => d.account_id === account.id) : true;
    manual = (await api.listValuations(account.id)).filter((v) => v.source !== "estimation" && v.source !== "achat");
  }

  $effect(() => {
    void account.id;
    void account.name;
    confirmDelete = false;
    load();
  });

  async function add(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    const cents = parseEuros(newValue);
    if (cents === null) return void (error = "Montant invalide.");
    try {
      await api.setValuation(account.id, newDate, cents);
      newValue = "";
      await load();
      onChanged();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  async function remove(id: number) {
    await api.deleteValuation(id);
    await load();
    onChanged();
  }

  async function deleteAccount() {
    await api.deleteAccount(account.id);
    onChanged();
    onClose();
  }

  const SOURCE_LABELS: Record<string, string> = {
    achat: "prix d'achat",
    estimation: "estimation marché",
    manual: "ta saisie",
  };

  const color = cssVar(categoryColorVar("immobilier"));

  const option = $derived.by(() => {
    const pts = report?.history ?? [];
    const muted = cssVar("var(--text-muted)");
    return {
      animation: false,
      grid: { left: 8, right: 8, top: 8, bottom: 8 },
      tooltip: {
        trigger: "axis",
        backgroundColor: cssVar("var(--surface-2)"),
        borderColor: cssVar("var(--border)"),
        textStyle: { color: cssVar("var(--text-primary)") },
        formatter: (ps: { data: [string, number, string] }[]) => {
          const [d, v, s] = ps[0].data;
          return `${date(d)}<br/><b>${money0(v * 100)}</b><br/><span style="color:${muted}">${SOURCE_LABELS[s] ?? s}</span>`;
        },
      },
      xAxis: { type: "time", show: false },
      yAxis: { type: "value", show: false, scale: true },
      series: [
        {
          type: "line",
          showSymbol: true,
          symbolSize: 7,
          lineStyle: { width: 2, color },
          itemStyle: { color },
          areaStyle: { color, opacity: 0.12 },
          data: pts.map(([d, v, s]) => [d, v / 100, s]),
        },
      ],
    };
  });

  /** Split-ownership (démembré) property: the household's economic share (bare ownership per the scale, not the whole property). */
  const householdShare = $derived(
    dm ? dm.shares.filter(([id]) => people.list.find((p) => p.id === id)?.in_household).reduce((s, [, x]) => s + x, 0) : null,
  );
  /** Sale of a split-ownership property: capital gain for each household member. */
  const ownGains = $derived(
    (report?.owner_gains ?? []).filter((g) => people.list.find((p) => p.id === g.person_id)?.in_household),
  );
  /** Usufruct still running with a usufructuary in the household: their own capital gain is not computed. */
  const ownUsufruct = $derived(
    !!dm && !dm.ended_on && dm.usufruct_rate > 0 &&
      dm.usufructuaries.some((u) => !u.death_date && people.list.find((p) => p.id === u.person_id)?.in_household),
  );
  const personName = (id: number) => people.list.find((p) => p.id === id)?.name ?? "?";
  /** Summaries of the collapsed sections. */
  const gainSummary = $derived.by(() => {
    if (!report) return "";
    if (ownUsufruct && !ownGains.length) return "non calculée pour un usufruit";
    const gains = ownGains.length ? ownGains.map((g) => g.gain) : [report.gain];
    if (gains.every((g) => g.exempt)) return "exonérée";
    const net = gains.reduce((s, g) => s + g.net_gain_cents, 0);
    const tax = gains.reduce((s, g) => s + g.ir_cents + g.ps_cents + (g.surtax_cents ?? 0), 0);
    return `${signedMoney(net)} après ${money0(tax)} d'impôt${ownUsufruct ? ", hors usufruit" : ""}`;
  });
  const marketSummary = $derived.by(() => {
    const pts = report?.index?.points ?? [];
    const last = pts[pts.length - 1];
    const prev = pts[pts.length - 2];
    if (!last) return "";
    return `${perM2(last.median_m2)} en ${last.year}${prev ? ` (${percent(last.median_m2 / prev.median_m2 - 1)} sur un an)` : ""}`;
  });
  const netWhole = $derived(report ? report.market_value_cents - report.loan_remaining_cents : 0);

</script>

{#snippet gainRows(g: CapitalGain)}
  <div class="kv sub"><span>Prix de vente (ta part)</span><span class="num">{money0(g.sale_price_cents)}</span></div>
  <div class="kv sub"><span>Coût total (acquisition + frais)</span><span class="num">{money0(g.total_cost_cents)}</span></div>
  <div class="kv">
    <span>Plus-value brute</span>
    <b class="num" class:good={g.gross_gain_cents > 0} class:bad={g.gross_gain_cents < 0}>{signedMoney(g.gross_gain_cents)}</b>
  </div>
  {#if g.exempt}
    <div class="kv sub"><span>Impôt</span><span>exonérée ({g.exemption === "petit_prix" ? "prix de vente de 15 000 € ou moins par vendeur" : "résidence principale"})</span></div>
  {:else}
    <div class="kv sub">
      <span>Impôt sur le revenu 19 % (abattement {Math.round(g.ir_allowance_pct)} %)</span>
      <span class="num">{money0(g.ir_cents)}</span>
    </div>
    <div class="kv sub">
      <span>Prélèvements sociaux 17,2 % (abattement {g.ps_allowance_pct.toFixed(1).replace(".", ",")} %)</span>
      <span class="num">{money0(g.ps_cents)}</span>
    </div>
    {#if g.surtax_cents}
      <div class="kv sub"><span>Surtaxe (plus de 50 000 € de plus-value par vendeur)</span><span class="num">{money0(g.surtax_cents)}</span></div>
    {/if}
  {/if}
  <div class="kv">
    <span>Plus-value nette d'impôt</span>
    <b class="num" class:good={g.net_gain_cents > 0} class:bad={g.net_gain_cents < 0}>{signedMoney(g.net_gain_cents)}</b>
  </div>
  <p class="muted small">
    Détention : {g.years_held ? `${g.years_held} an${g.years_held > 1 ? "s" : ""} révolu${g.years_held > 1 ? "s" : ""}` : "moins d'un an"}. Exonération d'impôt sur le revenu après
    22 ans, de prélèvements sociaux après 30 ans.
  </p>
  {#if !g.exempt && g.total_tax_cents > 0}
    <details class="more"><summary>D'autres exonérations existent</summary>
      <p>Non calculées ici : première vente d'un logement autre que ta résidence principale si tu réinvestis dans celle-ci sous 24 mois sans avoir été propriétaire de la tienne depuis 4 ans ; retraités et personnes invalides aux revenus modestes ; départ en maison de retraite. Les diagnostics et frais de vente se déduisent aussi.
        <SourceLink id="property_capital_gains" /></p>
    </details>
  {/if}
{/snippet}

<aside class="panel" use:sidePanel={onClose} aria-label={account.name}>
  <header>
    <div>
      <div class="kind">
        <span class="dot" style:background={categoryColorVar("immobilier")}></span>
        {#if report}
          {PROPERTY_TYPE_LABELS[report.property.property_type]} · {USAGE_LABELS[report.property.usage]}
          {#if report.property.commune_name} · {report.property.commune_name}{/if}
        {/if}
      </div>
      <h2>{account.name}</h2>
      {#if report && householdShare !== null}
        <div class="value num">{money0(netWhole * householdShare)}</div>
        <div class="muted small">
          Part économique du foyer ({shareOf(householdShare)}), démembrement au barème fiscal{report.loan_remaining_cents
            ? ", crédit déduit"
            : ""}
        </div>
      {:else if report}
        <div class="value num">{money0(report.net_value_cents)}</div>
        <div class="muted small">
          Part nette des propriétaires suivis{report.property.share_pct !== 100 ? ` (${report.property.share_pct} %)` : ""}{report.loan_remaining_cents
            ? ", crédit déduit"
            : ""}
        </div>
      {/if}
    </div>
    <button class="btn ghost" onclick={onClose} aria-label="Fermer">✕</button>
  </header>

  {#if report}
    <div class="scroll">
      {#if report.history.length > 1}
        <Chart {option} height="130px" />
      {/if}

      <SheetSection title="Valeur du bien">
        <div class="kv">
          <span>Valeur estimée (bien entier)</span>
          <b class="num">{money0(report.market_value_cents)}</b>
        </div>
        {#if report.low_cents !== null && report.high_cents !== null}
          <div class="kv sub">
            <span>Fourchette probable</span>
            <span class="num">{money0(report.low_cents)} – {money0(report.high_cents)}</span>
          </div>
        {/if}
        <div class="kv sub">
          <span>Source</span>
          <span>{SOURCE_LABELS[report.value_source] ?? report.value_source}, {date(report.value_date)}</span>
        </div>
        {#if report.median_value_cents !== null && report.index}
          <div class="kv sub">
            <span>Prix médian du secteur × surface</span>
            <span class="num">{money0(report.median_value_cents)}</span>
          </div>
        {/if}
      </SheetSection>

      {#if dm}
        <div class="card-wrap"><Dismemberment {dm} fullValueCents={netWhole} accountId={account.id} {hasDonation} /></div>
      {/if}

      {#if report.loans.length}
        <LoanCard loans={report.loans} month={report.loan_month} {onEdit} accountId={account.id} />
        <div class="bridges">
          <button class="bridge" onclick={() => { openOperations({ category: "depense:credit_immo" }); onClose(); }}>Échéances prélevées dans tes opérations</button>
          <button class="bridge" onclick={() => { go("objectifs", "projections"); onClose(); }}>Fin du crédit dans tes projections</button>
        </div>
      {/if}

      <SheetSection title="Si tu vendais aujourd'hui" id="property-gain" collapsible open={false} summary={gainSummary}>
        {#if ownGains.length}
          <p class="muted small">
            Bien démembré : le prix de vente se répartit selon le barème fiscal à l'âge actuel de l'usufruitier, et
            chacun calcule sa plus-value sur sa part (prix d'acquisition ventilé au même barème, au jour de l'acte).
          </p>
          {#if ownUsufruct}<p class="field-warn">Non calculé : la plus-value de l'usufruitier, imposé lui aussi sur sa part du prix. Le total ci-dessous ne la compte pas.</p>{/if}
          {#each ownGains as og (og.person_id)}
            <div class="owner-gain">
              <div class="kv"><span class="who-gain">{personName(og.person_id)} · {og.right === "nue_propriete" ? "nue-propriété" : "pleine propriété"}</span>
                <span class="muted small">{shareOf(og.sale_fraction)} du prix</span></div>
              {@render gainRows(og.gain)}
            </div>
          {/each}
        {:else if ownUsufruct}
          <p class="muted small">
            Tu n'as que l'usufruit de ce bien : Thunes ne calcule pas ta plus-value. À la vente, le notaire partage le prix
            entre usufruit et nue-propriété, et chacun est imposé sur sa part. <SourceLink id="property_capital_gains" />
          </p>
        {:else}
          {@render gainRows(report.gain)}
        {/if}
      </SheetSection>

      {#if report.index}
        <SheetSection title="Prix du marché" id="property-market" collapsible open={false} summary={marketSummary}>
          <p class="muted small">
            {report.index.level === "commune" ? report.index.name : `Département ${report.index.code}`}, {report.index.housing === "maison" ? "maisons" : "appartements"} : prix médian au m² des ventes réelles (DVF, data.gouv.fr).
          </p>
          <div class="market">
            {#each report.index.points as p, i (p.year)}
              {@const prev = report.index.points[i - 1]}
              <span class="muted">{p.year}</span>
              <span class="num">{perM2(p.median_m2)}</span>
              <span class="num" class:good={prev && p.median_m2 > prev.median_m2} class:bad={prev && p.median_m2 < prev.median_m2}>
                {prev ? percent(p.median_m2 / prev.median_m2 - 1) : ""}
              </span>
              <span class="muted num small">{p.sales} ventes</span>
            {/each}
          </div>
        </SheetSection>
      {/if}

      {#each report.notes as n}<p class="note">{n}</p>{/each}

      <SheetSection title="Ajuster la valeur" id="property-adjust" collapsible open={false}
        summary={manual.length ? `${manual.length} estimation${manual.length > 1 ? "s" : ""} saisie${manual.length > 1 ? "s" : ""}` : "estimation d'agence ou de notaire"}>
        <p class="muted small">Elle remplace l'estimation automatique à cette date, qui repart ensuite de ta valeur.</p>
        <form class="add" onsubmit={add}>
          <DateField bind:value={newDate} max={today()} />
          <input class="input num" bind:value={newValue} placeholder="Valeur €" inputmode="decimal" />
          <button class="btn primary" disabled={!newValue.trim()}>Ajouter</button>
        </form>
        {#if error}<p class="error">{error}</p>{/if}
        {#each manual as v (v.id)}
          <div class="item">
            <span class="muted">{date(v.date)}</span>
            <span class="num">{money0(v.value_cents)}</span>
            <button class="btn ghost small-btn" onclick={() => remove(v.id)} aria-label="Supprimer">✕</button>
          </div>
        {/each}
      </SheetSection>

      <SheetSection title="Documents" id="docs" collapsible open={false} summary="acte, prêt, taxe foncière…">
        <DocumentList accountId={account.id} compact />
      </SheetSection>
    </div>
  {/if}

  <footer>
    <button class="btn" onclick={onEdit}>Modifier</button>
    {#if confirmDelete}
      <button class="btn danger" onclick={deleteAccount}>Confirmer la suppression</button>
    {:else}
      <button class="btn ghost danger" onclick={() => (confirmDelete = true)}>Supprimer…</button>
    {/if}
  </footer>
</aside>

<style>
  .bridges { display: flex; flex-wrap: wrap; gap: 6px 16px; }
  .panel {
    position: fixed;
    top: 0;
    right: 0;
    bottom: 0;
    width: min(460px, 100%);
    background: var(--surface-1);
    border-left: 1px solid var(--border);
    box-shadow: var(--shadow);
    padding: 24px;
    display: flex;
    flex-direction: column;
    gap: 16px;
    z-index: 10;
    overflow-x: hidden;
    animation: slide 160ms ease-out;
  }
  /* Phone: the sheet takes the whole screen, its close button stays in reach. */
  @media (max-width: 640px) {
    .panel { padding: 16px; border-left: none; }
  }
  @keyframes slide { from { transform: translateX(24px); opacity: 0; } }
  header { display: flex; justify-content: space-between; align-items: flex-start; }
  .kind { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 12px; margin-bottom: 6px; }
  .value { font-size: 26px; font-weight: 600; margin-top: 6px; }
  /* overflow-x hidden: a sheet never slides sideways under the finger (phone). */
  .scroll { flex: 1; overflow-y: auto; overflow-x: hidden; display: flex; flex-direction: column; gap: 12px; margin-right: -8px; padding-right: 8px; }
  .card-wrap { border: 1px solid var(--border); border-radius: var(--radius); padding: 12px 14px; flex: none; }
  .owner-gain { display: flex; flex-direction: column; gap: 4px; padding: 8px 0; border-top: 1px solid var(--border); }
  .who-gain { font-weight: 500; }
  .kv { display: flex; justify-content: space-between; gap: 12px; align-items: baseline; }
  .kv.sub { color: var(--text-secondary); font-size: 13px; }
  .small { font-size: 12px; }
  .good { color: var(--good); }
  .bad { color: var(--bad); }
  .market { display: grid; grid-template-columns: auto minmax(0, 1fr) auto auto; gap: 4px 14px; font-size: 13px; }
  .note {
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-secondary);
    background: var(--surface-2);
    border-left: 3px solid var(--series-4);
    padding: 8px 10px;
    border-radius: 4px;
  }
  .add { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto; gap: 8px; }
  .item { display: grid; grid-template-columns: minmax(0, 1fr) auto auto; align-items: center; gap: 12px; padding: 4px 8px; }
  .small-btn { padding: 2px 8px; }
  footer { display: flex; justify-content: space-between; border-top: 1px solid var(--border); padding-top: 16px; }
  p { margin: 0; }
</style>
