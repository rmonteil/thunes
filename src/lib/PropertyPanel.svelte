<script lang="ts">
  import { api, errorMessage, type Account, type CapitalGain, type Dismemberment as DM, type PropertyReport, type Valuation } from "./api";
  import Dismemberment from "./Dismemberment.svelte";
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

  /** Bien démembré : part économique du foyer (la nue-propriété au barème, pas le bien entier). */
  const householdShare = $derived(
    dm ? dm.shares.filter(([id]) => people.list.find((p) => p.id === id)?.in_household).reduce((s, [, x]) => s + x, 0) : null,
  );
  /** Vente d'un bien démembré : plus-value de chaque personne du foyer. */
  const ownGains = $derived(
    (report?.owner_gains ?? []).filter((g) => people.list.find((p) => p.id === g.person_id)?.in_household),
  );
  const personName = (id: number) => people.list.find((p) => p.id === id)?.name ?? "?";
  const netWhole = $derived(report ? report.market_value_cents - report.loan_remaining_cents : 0);

  const loanPct = $derived(
    report?.property.loan ? 1 - report.loan_remaining_cents / report.property.loan.amount_cents : null,
  );
</script>

{#snippet gainRows(g: CapitalGain)}
  <div class="kv sub"><span>Prix de vente (ta part)</span><span class="num">{money0(g.sale_price_cents)}</span></div>
  <div class="kv sub"><span>Coût total (acquisition + frais)</span><span class="num">{money0(g.total_cost_cents)}</span></div>
  <div class="kv">
    <span>Plus-value brute</span>
    <b class="num" class:good={g.gross_gain_cents > 0} class:bad={g.gross_gain_cents < 0}>{signedMoney(g.gross_gain_cents)}</b>
  </div>
  {#if g.exempt}
    <div class="kv sub"><span>Impôt</span><span>exonérée (résidence principale)</span></div>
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
      <div class="kv sub"><span>Surtaxe (plus-value &gt; 50 000 €)</span><span class="num">{money0(g.surtax_cents)}</span></div>
    {/if}
  {/if}
  <div class="kv">
    <span>Plus-value nette d'impôt</span>
    <b class="num" class:good={g.net_gain_cents > 0} class:bad={g.net_gain_cents < 0}>{signedMoney(g.net_gain_cents)}</b>
  </div>
  <p class="muted small">
    Détention : {g.years_held} an{g.years_held > 1 ? "s" : ""} pleins. Exonération d'impôt sur le revenu après
    22 ans, de prélèvements sociaux après 30 ans.
  </p>
{/snippet}

<aside class="panel">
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

      <section>
        <h3>Valeur du bien</h3>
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
      </section>

      {#if dm}
        <Dismemberment {dm} fullValueCents={netWhole} accountId={account.id} {hasDonation} />
      {/if}

      {#if report.property.loan}
        <section>
          <h3>Crédit</h3>
          <div class="kv">
            <span>Capital restant dû</span>
            <b class="num">{money0(report.loan_remaining_cents)}</b>
          </div>
          {#if loanPct !== null}
            <div class="bar"><div style:width={`${Math.max(0, Math.min(1, loanPct)) * 100}%`}></div></div>
            <div class="kv sub">
              <span>Remboursé</span><span class="num">{percent(loanPct).replace("+", "")}</span>
            </div>
          {/if}
          {#if report.loan_payment_cents}
            <div class="kv sub">
              <span>Mensualité (hors assurance)</span><span class="num">{money0(report.loan_payment_cents)}</span>
            </div>
          {/if}
        </section>
      {/if}

      <section>
        <h3>Plus-value si tu vendais aujourd'hui</h3>
        {#if ownGains.length}
          <p class="muted small">
            Bien démembré : le prix de vente se répartit selon le barème fiscal à l'âge actuel de l'usufruitier, et
            chacun calcule sa plus-value sur sa part (prix d'acquisition ventilé au même barème, au jour de l'acte).
          </p>
          {#each ownGains as og (og.person_id)}
            <div class="owner-gain">
              <div class="kv"><span class="who-gain">{personName(og.person_id)} · {og.right === "nue_propriete" ? "nue-propriété" : "pleine propriété"}</span>
                <span class="muted small">{shareOf(og.sale_fraction)} du prix</span></div>
              {@render gainRows(og.gain)}
            </div>
          {/each}
        {:else}
          {@render gainRows(report.gain)}
        {/if}
      </section>

      {#if report.index}
        <section>
          <h3>
            Marché : {report.index.level === "commune" ? report.index.name : `département ${report.index.code}`}
            ({report.index.housing === "maison" ? "maisons" : "appartements"})
          </h3>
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
          <p class="muted small">Prix médian au m² des ventes réelles (DVF, data.gouv.fr).</p>
        </section>
      {/if}

      {#each report.notes as n}<p class="note">{n}</p>{/each}

      <section>
        <h3>Ajuster la valeur</h3>
        <p class="muted small">Une estimation d'agence ou de notaire ? Elle remplace l'estimation automatique à cette date, qui repart ensuite de ta valeur.</p>
        <form class="add" onsubmit={add}>
          <input class="input" type="date" bind:value={newDate} max={today()} />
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
      </section>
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
  .panel {
    position: fixed;
    top: 0;
    right: 0;
    bottom: 0;
    width: 460px;
    background: var(--surface-1);
    border-left: 1px solid var(--border);
    box-shadow: var(--shadow);
    padding: 24px;
    display: flex;
    flex-direction: column;
    gap: 16px;
    z-index: 10;
    animation: slide 160ms ease-out;
  }
  @keyframes slide { from { transform: translateX(24px); opacity: 0; } }
  header { display: flex; justify-content: space-between; align-items: flex-start; }
  .kind { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 12px; margin-bottom: 6px; }
  .value { font-size: 26px; font-weight: 600; margin-top: 6px; }
  .scroll { flex: 1; overflow-y: auto; display: flex; flex-direction: column; gap: 18px; margin-right: -8px; padding-right: 8px; }
  section { display: flex; flex-direction: column; gap: 6px; }
  h3 { font-size: 12px; font-weight: 500; color: var(--text-secondary); margin: 0 0 4px; }
  .owner-gain { display: flex; flex-direction: column; gap: 4px; padding: 8px 0; border-top: 1px solid var(--border); }
  .who-gain { font-weight: 500; }
  .kv { display: flex; justify-content: space-between; gap: 12px; align-items: baseline; }
  .kv.sub { color: var(--text-secondary); font-size: 13px; }
  .small { font-size: 12px; }
  .good { color: var(--good); }
  .bad { color: var(--bad); }
  .bar { height: 6px; border-radius: 3px; background: var(--surface-3); overflow: hidden; }
  .bar > div { height: 100%; background: var(--series-6); }
  .market { display: grid; grid-template-columns: auto 1fr auto auto; gap: 4px 14px; font-size: 13px; }
  .note {
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-secondary);
    background: var(--surface-2);
    border-left: 3px solid var(--series-4);
    padding: 8px 10px;
    border-radius: 4px;
  }
  .add { display: grid; grid-template-columns: 1fr 1fr auto; gap: 8px; }
  .item { display: grid; grid-template-columns: 1fr auto auto; align-items: center; gap: 12px; padding: 4px 8px; }
  .small-btn { padding: 2px 8px; }
  footer { display: flex; justify-content: space-between; border-top: 1px solid var(--border); padding-top: 16px; }
  p { margin: 0; }
</style>
