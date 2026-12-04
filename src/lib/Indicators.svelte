<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorMessage, type FinanceProfile, type Indicators, type ScopeFilter } from "./api";
  import Chart from "./Chart.svelte";
  import FinanceProfileEditor from "./FinanceProfileEditor.svelte";
  import { EXPENSE_LABELS, INCOME_LABELS, RULE_CHOICES, categoryLabel } from "./financeLabels";
  import { CATEGORY_LABELS, KIND_LABELS, date, money0, moneyCompact, shareOf } from "./format";
  import { cssVar } from "./theme";

  let {
    scope = null,
    persons = [],
  }: { scope?: ScopeFilter | null; persons?: { id: number; name: string }[] } = $props();

  type Tab = "synthese" | "budget" | "depenses" | "independance" | "placements" | "profil";
  const TABS: [Tab, string][] = [
    ["synthese", "Synthèse"],
    ["budget", "Budget & épargne"],
    ["depenses", "Dépenses réelles"],
    ["independance", "Indépendance"],
    ["placements", "Placements & plafonds"],
    ["profil", "Mon profil"],
  ];
  let tab = $state<Tab>("synthese");
  let ind = $state<Indicators | null>(null);
  let profile = $state<FinanceProfile | null>(null);
  let error = $state("");

  async function load() {
    try {
      ind = await api.financeIndicators(scope ? $state.snapshot(scope) as ScopeFilter : null);
      error = "";
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(async () => {
    try {
      profile = await api.financeProfile();
      if (profile.incomes.length === 0) tab = "profil";
    } catch (e) {
      error = errorMessage(e);
    }
  });

  // Recalcul à chaque changement de périmètre.
  $effect(() => {
    JSON.stringify(scope);
    load();
  });

  // Sauvegarde différée du profil, puis recalcul.
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let firstSnapshot = true;
  $effect(() => {
    if (!profile) return;
    const snap = $state.snapshot(profile) as FinanceProfile;
    if (firstSnapshot) {
      firstSnapshot = false;
      return;
    }
    clearTimeout(saveTimer);
    saveTimer = setTimeout(async () => {
      try {
        await api.saveFinanceProfile(snap);
        await load();
      } catch (e) {
        error = errorMessage(e);
      }
    }, 500);
  });

  const pct = (x: number | null | undefined, digits = 0) =>
    x === null || x === undefined ? "—" : `${(x * 100).toLocaleString("fr-FR", { maximumFractionDigits: digits, minimumFractionDigits: digits })} %`;
  const months = (x: number | null | undefined) =>
    x === null || x === undefined ? "—" : `${x.toLocaleString("fr-FR", { maximumFractionDigits: 1 })} mois`;
  const monthLabel = (m: string) =>
    new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "short", year: "2-digit" });
  const yearsMonths = (m: number) => {
    const y = Math.floor(m / 12);
    const r = m % 12;
    return [y ? `${y} an${y > 1 ? "s" : ""}` : "", r ? `${r} mois` : ""].filter(Boolean).join(" et ") || "maintenant";
  };

  const tooltip = () => ({
    backgroundColor: cssVar("var(--surface-2)"),
    borderColor: cssVar("var(--border)"),
    textStyle: { color: cssVar("var(--text-primary)") },
  });
  const axis = () => ({
    axisLine: { lineStyle: { color: cssVar("var(--grid)") } },
    axisLabel: { color: cssVar("var(--text-muted)") },
  });

  // Épargne mesurée mois par mois : une seule série, barres sous zéro si le patrimoine a fondu.
  const savingsOption = $derived.by(() => {
    if (!ind) return {};
    const ms = ind.measured.months;
    const accent = cssVar("var(--series-1)");
    return {
      animation: false,
      grid: { left: 8, right: 8, top: 12, bottom: 4, containLabel: true },
      tooltip: {
        trigger: "axis",
        axisPointer: { type: "shadow" },
        ...tooltip(),
        formatter: (p: { dataIndex: number }[]) => {
          const m = ms[p[0].dataIndex];
          if (m.unknown) return `${monthLabel(m.month)}<br/><span style="opacity:.7">pas encore de données</span>`;
          return `${monthLabel(m.month)}<br/><b>${money0(m.savings_cents)}</b> épargnés${m.rate !== null ? ` · ${pct(m.rate)} des revenus` : ""}`;
        },
      },
      xAxis: { type: "category", data: ms.map((m) => monthLabel(m.month)), ...axis(), axisTick: { show: false } },
      yAxis: {
        type: "value",
        axisLabel: { color: cssVar("var(--text-muted)"), formatter: (v: number) => moneyCompact(v * 100) },
        splitLine: { lineStyle: { color: cssVar("var(--grid)") } },
      },
      series: [
        {
          type: "bar",
          barMaxWidth: 28,
          itemStyle: { color: accent, borderRadius: [4, 4, 0, 0] },
          data: ms.map((m) => (m.unknown ? null : m.savings_cents / 100)),
        },
      ],
    };
  });

  // Dépenses moyennes par poste, d'après les relevés.
  const spendOption = $derived.by(() => {
    if (!ind) return {};
    const rows = [...ind.spending.avg_by_expense].reverse();
    return {
      animation: false,
      grid: { left: 8, right: 56, top: 4, bottom: 4, containLabel: true },
      tooltip: { trigger: "item", ...tooltip(), formatter: (p: { name: string; value: number }) => `${p.name}<br/><b>${money0(p.value * 100)}</b> / mois` },
      xAxis: { type: "value", show: false },
      yAxis: { type: "category", data: rows.map((r) => EXPENSE_LABELS[r.kind]), ...axis(), axisTick: { show: false } },
      series: [
        {
          type: "bar",
          barMaxWidth: 16,
          itemStyle: { color: cssVar("var(--series-2)"), borderRadius: [0, 4, 4, 0] },
          label: { show: true, position: "right", color: cssVar("var(--text-secondary)"), formatter: (p: { value: number }) => money0(p.value * 100) },
          data: rows.map((r) => r.amount_cents / 100),
        },
      ],
    };
  });

  // Revenus et dépenses constatés : deux séries côte à côte, une légende.
  const flowsOption = $derived.by(() => {
    if (!ind) return {};
    const ms = ind.spending.months;
    const inc = cssVar("var(--series-3)");
    const exp = cssVar("var(--series-2)");
    return {
      animation: false,
      legend: { top: 0, right: 0, textStyle: { color: cssVar("var(--text-secondary)") }, itemWidth: 10, itemHeight: 10 },
      grid: { left: 8, right: 8, top: 32, bottom: 4, containLabel: true },
      tooltip: { trigger: "axis", axisPointer: { type: "shadow" }, ...tooltip(),
        valueFormatter: (v: number) => money0(v * 100) },
      xAxis: { type: "category", data: ms.map((m) => monthLabel(m.month)), ...axis(), axisTick: { show: false } },
      yAxis: { type: "value", axisLabel: { color: cssVar("var(--text-muted)"), formatter: (v: number) => moneyCompact(v * 100) }, splitLine: { lineStyle: { color: cssVar("var(--grid)") } } },
      series: [
        { name: "Revenus", type: "bar", barGap: "8%", barMaxWidth: 18, itemStyle: { color: inc, borderRadius: [4, 4, 0, 0] }, data: ms.map((m) => m.income_cents / 100) },
        { name: "Dépenses", type: "bar", barMaxWidth: 18, itemStyle: { color: exp, borderRadius: [4, 4, 0, 0] }, data: ms.map((m) => m.expense_cents / 100) },
      ],
    };
  });

  const level = (score: number) => (score >= 0.75 ? "good" : score >= 0.4 ? "mid" : "low");
  const scoreWord = (s: number) => (s >= 80 ? "Excellente" : s >= 65 ? "Solide" : s >= 50 ? "Correcte" : s >= 35 ? "Fragile" : "À renforcer");

  // Règle de catégorisation ajoutée depuis la liste des libellés inconnus.
  function addRule(label: string, value: string) {
    const choice = RULE_CHOICES.find((c) => c.value === value);
    if (!profile || !choice) return;
    profile.category_rules.push({ pattern: label, category: choice.category });
  }

  function meta(id: number) {
    if (!profile) return { annual_fee: null, opened_on: null };
    profile.accounts[id] ??= { annual_fee: null, opened_on: null };
    return profile.accounts[id];
  }
</script>

<div class="wrap">
  <div class="tabs">
    {#each TABS as [k, label]}
      <button class="tab" class:active={tab === k} onclick={() => (tab = k)}>{label}</button>
    {/each}
  </div>

  {#if error}<p class="error">{error}</p>{/if}

  {#if tab === "profil"}
    {#if profile}<FinanceProfileEditor bind:profile {persons} />{/if}
  {:else if !ind}
    <p class="muted">Calcul…</p>
  {:else if tab === "synthese"}
    {@const b = ind.budget}
    <div class="hero card">
      <div class="score">
        {#if ind.health.score !== null}
          <div class="ring" style:--p={ind.health.score}>
            <span class="num">{ind.health.score}</span>
          </div>
          <div>
            <div class="muted small">Santé financière</div>
            <div class="mid">{scoreWord(ind.health.score)}</div>
          </div>
        {:else}
          <div class="muted">Renseigne ton profil pour obtenir un score de santé financière.</div>
        {/if}
      </div>
      <div class="parts">
        {#each ind.health.parts as p}
          <div class="part" title={p.detail}>
            <span class="plabel">{p.label}</span>
            <span class="bar"><i class="{level(p.score)}" style:width="{Math.round(p.score * 100)}%"></i></span>
            <span class="muted small">{p.detail}</span>
          </div>
        {/each}
      </div>
    </div>

    <div class="kpis">
      <div class="card kpi">
        <div class="muted label">Taux d'épargne effectif</div>
        <div class="big num">{pct(ind.measured.months_known >= 3 ? ind.measured.rate : b.savings_rate)}</div>
        <div class="muted small">
          {#if ind.measured.months_known >= 3 && ind.measured.rate !== null}mesuré sur ton patrimoine ({ind.measured.months_known} mois) · budget : {pct(b.savings_rate)}
          {:else}d'après ton budget{/if}
        </div>
      </div>
      <div class="card kpi">
        <div class="muted label">Taux d'épargne max théorique</div>
        <div class="big num">{pct(b.max_savings_rate)}</div>
        <div class="muted small">si tu ne gardais que les dépenses contraintes</div>
      </div>
      <div class="card kpi">
        <div class="muted label">Reste à vivre</div>
        <div class="big num">{money0(b.remaining_to_live_monthly_cents)}</div>
        <div class="muted small">par mois après dépenses contraintes</div>
      </div>
      <div class="card kpi">
        <div class="muted label">Épargne de précaution</div>
        <div class="big num" class:down={(ind.emergency.months ?? 99) < 3}>{months(ind.emergency.months)}</div>
        <div class="muted small">{money0(ind.emergency.liquid_cents)} disponibles · cible {months(ind.emergency.target_months)}</div>
      </div>
      <div class="card kpi">
        <div class="muted label">Taux d'endettement</div>
        <div class="big num" class:down={(ind.debt.ratio ?? 0) > ind.debt.limit}>{pct(ind.debt.ratio, 1)}</div>
        <div class="muted small">{money0(ind.debt.monthly_payments_cents)} / mois · limite {pct(ind.debt.limit)}</div>
      </div>
      <div class="card kpi">
        <div class="muted label">Indépendance financière</div>
        <div class="big num">{pct(ind.fire.progress)}</div>
        <div class="muted small">{ind.fire.fire_date ? `atteinte vers ${new Date(ind.fire.fire_date).getFullYear()}` : `objectif ${moneyCompact(ind.fire.target_cents)}`}</div>
      </div>
    </div>

    <div class="card">
      <h3>Ce qu'il faut retenir</h3>
      {#if ind.insights.length === 0}<p class="muted">Rien à signaler.</p>{/if}
      <ul class="insights">
        {#each ind.insights as i}
          <li class={i.level}>
            <span class="icon" aria-hidden="true">{i.level === "warning" ? "⚠" : i.level === "good" ? "✓" : "ℹ"}</span>
            <div><b>{i.title}</b><div class="muted small">{i.detail}</div></div>
          </li>
        {/each}
      </ul>
    </div>
  {:else if tab === "budget"}
    {@const b = ind.budget}
    {@const w = ind.wealth}
    <div class="kpis">
      <div class="card kpi"><div class="muted label">Revenus</div><div class="big num">{money0(b.income_monthly_cents)}</div>
        <div class="muted small">dont {money0(b.variable_income_monthly_cents)} de primes lissées · {money0(b.passive_income_monthly_cents)} passifs</div></div>
      <div class="card kpi"><div class="muted label">Dépenses</div><div class="big num">{money0(b.expenses_monthly_cents)}</div>
        <div class="muted small">{money0(b.essential_monthly_cents)} contraintes · {money0(b.discretionary_monthly_cents)} libres</div></div>
      <div class="card kpi"><div class="muted label">Capacité d'épargne</div><div class="big num" class:down={b.savings_capacity_monthly_cents < 0}>{money0(b.savings_capacity_monthly_cents)}</div>
        <div class="muted small">par mois{b.loan_principal_monthly_cents ? ` + ${money0(b.loan_principal_monthly_cents)} de capital remboursé` : ""} · taux {pct(b.savings_rate)}</div></div>
      <div class="card kpi"><div class="muted label">Sans les primes</div><div class="big num">{pct(b.savings_rate_without_bonus)}</div>
        <div class="muted small">taux d'épargne sur les seuls revenus réguliers</div></div>
    </div>

    <div class="card">
      <div class="card-head"><h3>Épargne réellement constituée</h3>
        <span class="muted small num">{money0(ind.measured.last_12m_cents)} sur 12 mois · {pct(ind.measured.rate)} des revenus</span></div>
      <p class="muted small">Versements sur tes livrets et placements, et capital de crédit remboursé, mois par mois. Les plus-values ne comptent pas : c'est ton effort d'épargne, pas la performance des marchés.</p>
      <Chart option={savingsOption} height="240px" />
      {#if ind.measured.excluded_accounts.length}
        <p class="muted small">Non mesurés faute de « montant versé » : {ind.measured.excluded_accounts.join(", ")}.</p>
      {/if}
    </div>

    <div class="cols">
      <div class="card">
        <h3>Revenus par mois</h3>
        <table class="tbl">
          <tbody>
            {#each b.income_by_kind as k}<tr><td>{INCOME_LABELS[k.kind]}</td><td class="right num">{money0(k.amount_cents)}</td></tr>{/each}
            {#if b.income_by_kind.length === 0}<tr><td class="muted">Aucun revenu saisi</td></tr>{/if}
          </tbody>
        </table>
      </div>
      <div class="card">
        <h3>Dépenses par mois</h3>
        <table class="tbl">
          <tbody>
            {#each b.expenses_by_kind as k}
              <tr><td>{EXPENSE_LABELS[k.kind]}{#if k.kind === "credit_immo" && b.auto_loan_monthly_cents}<span class="muted small"> · repris de tes biens</span>{/if}</td>
                <td class="right num">{money0(k.amount_cents)}</td></tr>
            {/each}
            {#if b.expenses_by_kind.length === 0}<tr><td class="muted">Aucune dépense saisie</td></tr>{/if}
          </tbody>
        </table>
      </div>
    </div>

    <div class="card">
      <h3>Patrimoine</h3>
      <div class="wealth">
        <div><span class="muted small">Brut</span><b class="num">{money0(w.gross_cents)}</b></div>
        <div><span class="muted small">Dettes</span><b class="num down">−{money0(w.debt_cents)}</b></div>
        <div><span class="muted small">Net</span><b class="num">{money0(w.net_cents)}</b></div>
        <div><span class="muted small">Liquide</span><b class="num">{money0(w.liquid_cents)}</b></div>
        <div><span class="muted small">Financier (hors immobilier)</span><b class="num">{money0(w.financial_cents)}</b></div>
        <div><span class="muted small">Immobilier net</span><b class="num">{money0(w.real_estate_net_cents)}</b></div>
      </div>
    </div>
  {:else if tab === "depenses"}
    {@const s = ind.spending}
    {#if s.operations === 0}
      <div class="card"><p class="muted">Aucune opération bancaire sur les 12 derniers mois. Connecte ta banque ou importe un relevé : les dépenses seront catégorisées automatiquement.</p></div>
    {:else}
      <div class="kpis">
        <div class="card kpi"><div class="muted label">Revenus constatés</div><div class="big num">{money0(s.avg_income_cents)}</div><div class="muted small">par mois, sur {s.months.length} mois</div></div>
        <div class="card kpi"><div class="muted label">Dépenses constatées</div><div class="big num">{money0(s.avg_expense_cents)}</div>
          <div class="muted small">par mois{ind.budget.has_expenses ? ` · budget : ${money0(ind.budget.expenses_monthly_cents)}` : ""}</div></div>
        <div class="card kpi"><div class="muted label">Non catégorisé</div><div class="big num">{pct(s.unknown_share)}</div><div class="muted small">des dépenses</div></div>
      </div>
      <div class="card">
        <h3>Revenus et dépenses de tes comptes courants</h3>
        <p class="muted small">Les virements entre tes propres comptes et vers tes placements sont exclus.</p>
        <Chart option={flowsOption} height="240px" />
      </div>
      <div class="cols">
        <div class="card">
          <h3>Dépenses moyennes par poste</h3>
          <Chart option={spendOption} height={`${Math.max(160, s.avg_by_expense.length * 28)}px`} />
        </div>
        <div class="card">
          <h3>Abonnements et prélèvements réguliers</h3>
          <table class="tbl">
            <tbody>
              {#each s.recurring.slice(0, 15) as r}
                <tr><td>{r.label}<div class="muted small">{categoryLabel(r.category)} · {r.months} mois</div></td><td class="right num">{money0(r.monthly_cents)}</td></tr>
              {/each}
              {#if s.recurring.length === 0}<tr><td class="muted">Aucun prélèvement régulier détecté.</td></tr>{/if}
            </tbody>
          </table>
          {#if s.recurring.length}<p class="muted small">Soit {money0(s.recurring.reduce((a, r) => a + r.monthly_cents, 0) * 12)} par an.</p>{/if}
        </div>
      </div>
      {#if s.top_unknown.length}
        <div class="card">
          <h3>Libellés à classer</h3>
          <p class="muted small">Choisis une catégorie : la règle s'appliquera à toutes les opérations qui contiennent ce libellé.</p>
          <table class="tbl">
            <tbody>
              {#each s.top_unknown as u}
                <tr>
                  <td>{u.label}<div class="muted small">{u.count} opération{u.count > 1 ? "s" : ""}</div></td>
                  <td class="right num">{money0(u.total_cents)}</td>
                  <td class="right"><select class="input sm" onchange={(e) => addRule(u.label, e.currentTarget.value)}>
                    <option value="">Classer…</option>
                    {#each RULE_CHOICES as c}<option value={c.value}>{c.label}</option>{/each}
                  </select></td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
      {#if profile && profile.category_rules.length}
        <div class="card">
          <h3>Mes règles</h3>
          <table class="tbl"><tbody>
            {#each profile.category_rules as r, i}
              <tr><td>« {r.pattern} »</td><td>{categoryLabel(r.category)}</td>
                <td class="right"><button class="btn ghost tiny" onclick={() => profile!.category_rules.splice(i, 1)}>✕</button></td></tr>
            {/each}
          </tbody></table>
        </div>
      {/if}
    {/if}
  {:else if tab === "independance"}
    {@const f = ind.fire}
    <div class="card fire">
      <div class="card-head"><h3>Indépendance financière (règle des {pct(f.withdrawal_rate, 1)})</h3>
        <span class="muted small">objectif = dépenses annuelles ÷ {pct(f.withdrawal_rate, 1)}</span></div>
      <div class="progress"><i style:width="{Math.min(100, (f.progress ?? 0) * 100)}%"></i></div>
      <div class="wealth">
        <div><span class="muted small">Patrimoine retenu</span><b class="num">{money0(f.assets_cents)}</b></div>
        <div><span class="muted small">Objectif</span><b class="num">{money0(f.target_cents)}</b></div>
        <div><span class="muted small">Dépenses annuelles</span><b class="num">{money0(f.annual_spending_cents)}</b></div>
        <div><span class="muted small">Revenu passif possible</span><b class="num">{money0(f.passive_income_monthly_cents)} / mois</b></div>
      </div>
      <p class="lead">
        {#if (f.progress ?? 0) >= 1}
          Tu as atteint l'indépendance financière : ton patrimoine peut couvrir tes dépenses indéfiniment selon cette règle.
        {:else if f.months_to_fire !== null && f.fire_date}
          En épargnant <b>{money0(f.monthly_savings_cents)}</b> par mois ({f.savings_source === "measured" ? "ton rythme mesuré" : "ton budget"}) avec un rendement réel de
          <b>{pct(f.expected_real_return, 1)}</b>, tu l'atteins dans <b>{yearsMonths(f.months_to_fire)}</b>, vers <b>{date(f.fire_date)}</b>{f.fire_age ? `, à ${f.fire_age} ans` : ""}.
          {#if f.months_saved_per_100}100 € de plus par mois t'y amèneraient {f.months_saved_per_100} mois plus tôt.{/if}
        {:else}
          Au rythme actuel, l'objectif n'est pas atteignable : il faut une épargne mensuelle positive (renseigne revenus et dépenses).
        {/if}
      </p>
      {#if f.coast_target_cents}
        <p class="muted small">« Coast FIRE » : avec {money0(f.coast_target_cents)} placés aujourd'hui, sans plus rien verser, tu atteindrais l'objectif à 64 ans.
          {f.assets_cents >= f.coast_target_cents ? "C'est déjà le cas." : `Il manque ${money0(f.coast_target_cents - f.assets_cents)}.`}</p>
      {/if}
    </div>
    <div class="kpis">
      <div class="card kpi"><div class="muted label">Autonomie avec tes liquidités</div><div class="big num">{months(ind.runway.liquid_months)}</div><div class="muted small">sans revenu, au train de vie actuel</div></div>
      <div class="card kpi"><div class="muted label">Autonomie avec tout le financier</div><div class="big num">{ind.runway.financial_months !== null ? yearsMonths(Math.round(ind.runway.financial_months)) : "—"}</div><div class="muted small">en ne gardant que les dépenses contraintes</div></div>
      {#if ind.debt.borrowing_capacity_25y_cents !== null}
        <div class="card kpi"><div class="muted label">Capacité d'emprunt (25 ans)</div><div class="big num">{moneyCompact(ind.debt.borrowing_capacity_25y_cents)}</div>
          <div class="muted small">{money0(ind.debt.extra_capacity_monthly_cents ?? 0)} / mois de marge à {pct(ind.debt.assumed_rate, 1)}</div></div>
      {/if}
      {#if ind.peers}
        <div class="card kpi"><div class="muted label">Face aux ménages de {ind.peers.bracket}</div><div class="big num">{pct(ind.peers.ratio)}</div>
          <div class="muted small">de la médiane Insee ({moneyCompact(ind.peers.median_gross_cents)} brut)</div></div>
      {:else}
        <div class="card kpi"><div class="muted label">Comparaison par âge</div><div class="muted small">Ajoute ta date de naissance dans les personnes pour te comparer aux ménages de ton âge (Insee 2024).</div></div>
      {/if}
    </div>
    {#if ind.debt.loans.length}
      <div class="card">
        <h3>Crédits en cours</h3>
        <table class="tbl"><thead><tr><th>Bien</th><th class="right">Mensualité</th><th class="right">Restant dû</th><th class="right">Taux</th><th class="right">Fin</th></tr></thead><tbody>
          {#each ind.debt.loans as l}
            <tr><td>{l.name}</td><td class="right num">{money0(l.monthly_cents)}</td><td class="right num">{money0(l.remaining_cents)}</td>
              <td class="right num">{l.rate_pct.toLocaleString("fr-FR")} %</td><td class="right">{date(l.end_date)}</td></tr>
          {/each}
        </tbody></table>
        {#if ind.debt.loan_to_value !== null}<p class="muted small">Capital restant dû = {pct(ind.debt.loan_to_value)} de la valeur des biens.</p>{/if}
      </div>
    {/if}
  {:else if tab === "placements"}
    {@const r = ind.returns}
    <div class="kpis">
      <div class="card kpi"><div class="muted label">Rendement réel constaté (TRI)</div><div class="big num">{pct(r.irr, 1)}</div><div class="muted small">par an, versements compris (min. 1 an d'historique)</div></div>
      <div class="card kpi"><div class="muted label">Rendement attendu pondéré</div><div class="big num">{pct(r.expected_nominal, 1)}</div><div class="muted small">soit {pct(r.expected_real, 1)} après inflation</div></div>
      <div class="card kpi"><div class="muted label">Frais annuels</div><div class="big num">{money0(ind.fees.annual_cents)}</div><div class="muted small">{pct(ind.fees.weighted_fee, 2)} en moyenne · {moneyCompact(ind.fees.cost_20y_cents)} sur 20 ans</div></div>
      <div class="card kpi"><div class="muted label">Répartition</div><div class="mid num">{pct(ind.diversification.market_share)} marchés</div>
        <div class="muted small">{pct(ind.diversification.liquid_share)} liquide · {pct(ind.diversification.real_estate_share)} immobilier · {pct(ind.diversification.crypto_share)} crypto</div></div>
    </div>

    <div class="card">
      <h3>Placements</h3>
      <p class="muted small">Renseigne les frais réels (frais de gestion + frais des supports) et la date d'ouverture : ils servent aux calculs de frais et aux caps fiscaux.</p>
      <table class="tbl">
        <thead><tr><th>Compte</th><th class="right">Valeur</th><th class="right">Plus-value</th><th class="right">TRI</th><th class="right">Frais / an</th><th class="right">Coût 20 ans</th><th>Ouvert le</th></tr></thead>
        <tbody>
          {#each r.accounts as a}
            {@const fee = ind.fees.accounts.find((f) => f.account_id === a.account_id)}
            <tr>
              <td>{a.name}<div class="muted small">{KIND_LABELS[a.kind]}</div></td>
              <td class="right num">{money0(a.value_cents)}</td>
              <td class="right num" class:up={(a.gain_cents ?? 0) > 0} class:down={(a.gain_cents ?? 0) < 0}>{a.gain_cents !== null ? money0(a.gain_cents) : "—"}</td>
              <td class="right num">{pct(a.irr, 1)}</td>
              <td class="right">
                <div class="fee"><input class="input sm num" type="number" step="0.05" min="0" max="10"
                  placeholder={fee ? (fee.fee * 100).toFixed(2) : "0"}
                  value={profile?.accounts[a.account_id]?.annual_fee != null ? +(profile.accounts[a.account_id].annual_fee! * 100).toFixed(2) : ""}
                  onchange={(e) => (meta(a.account_id).annual_fee = e.currentTarget.value === "" ? null : parseFloat(e.currentTarget.value) / 100)} /><em>%</em></div>
                {#if fee?.estimated && fee.fee > 0}<div class="muted small">estimé</div>{/if}
              </td>
              <td class="right num">{fee ? money0(fee.cost_20y_cents) : "—"}</td>
              <td>{#if a.kind === "assurance_vie" || a.kind === "pea" || a.kind === "per"}
                <input class="input sm" type="date" value={profile?.accounts[a.account_id]?.opened_on ?? ""}
                  onchange={(e) => (meta(a.account_id).opened_on = e.currentTarget.value || null)} />{/if}</td>
            </tr>
          {/each}
          {#if r.accounts.length === 0}<tr><td class="muted">Aucun placement de marché.</td></tr>{/if}
        </tbody>
      </table>
    </div>

    <div class="cols">
      <div class="card">
        <h3>Plafonds de versement</h3>
        {#each ind.ceilings.accounts as c}
          <div class="ceil">
            <div class="row-between"><span>{c.name}{#if c.name !== KIND_LABELS[c.kind]} <span class="muted small">{KIND_LABELS[c.kind]}</span>{/if}</span>
              <span class="num small">{money0(c.used_cents)} / {money0(c.limit_cents)}</span></div>
            <div class="progress thin"><i class:full={c.fill >= 0.999} style:width="{Math.min(100, c.fill * 100)}%"></i></div>
            <div class="muted small">{c.room_cents > 0 ? `encore ${money0(c.room_cents)} de versements possibles` : "plafond atteint"}{c.from_invested ? "" : " · d'après la valeur (intérêts compris)"}</div>
          </div>
        {/each}
        {#if ind.ceilings.accounts.length === 0}<p class="muted small">Aucun livret ni PEA dans le périmètre.</p>{/if}
        {#each ind.ceilings.per as p}
          <p class="small">Plafond de déduction PER{persons.length > 1 && p.person_id !== null ? ` de ${persons.find((x) => x.id === p.person_id)?.name ?? "?"}` : ""} : <b class="num">{money0(p.ceiling_cents)}</b> <span class="muted">(10 % des revenus d'activité, hors reports des années passées)</span></p>
        {/each}
      </div>
      <div class="card">
        <h3>Caps fiscaux</h3>
        <table class="tbl"><tbody>
          {#each ind.ceilings.maturities as m}
            <tr><td>{m.name}<div class="muted small">{KIND_LABELS[m.kind]} · {m.kind === "assurance_vie" ? "8 ans" : "5 ans"}</div></td>
              <td class="right">{#if m.matures_on}{m.mature ? "✓ atteint" : date(m.matures_on)}{:else}<span class="muted small">date d'ouverture ?</span>{/if}</td></tr>
          {/each}
          {#if ind.ceilings.maturities.length === 0}<tr><td class="muted">Ni assurance vie ni PEA.</td></tr>{/if}
        </tbody></table>
        <h3 class="spaced">Par établissement</h3>
        <table class="tbl"><tbody>
          {#each ind.diversification.institutions as i}
            <tr><td>{i.institution}{#if i.over_guarantee}<div class="down small">⚠ dépôts au-delà de la garantie de 100 000 €</div>{/if}</td>
              <td class="right num">{money0(i.total_cents)}</td></tr>
          {/each}
        </tbody></table>
        {#if ind.diversification.largest_category}
          <p class="muted small">Première famille : {CATEGORY_LABELS[ind.diversification.largest_category.kind]} ({shareOf(ind.diversification.largest_category_share ?? 0)} du net).</p>
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .tabs { display: flex; gap: 6px; flex-wrap: wrap; }
  .tab { border: 1px solid var(--border); background: var(--surface-1); padding: 7px 14px; border-radius: 999px; cursor: pointer; color: var(--text-secondary); }
  .tab.active { background: var(--surface-3); color: var(--text-primary); border-color: var(--text-muted); }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(175px, 1fr)); gap: 12px; }
  .kpi { padding: 16px; display: flex; flex-direction: column; gap: 4px; }
  .label { font-size: 12px; }
  .big { font-size: 26px; font-weight: 650; letter-spacing: -0.02em; }
  .mid { font-size: 20px; font-weight: 600; }
  .small { font-size: 12px; }
  h3 { font-size: 15px; margin: 0 0 8px; }
  h3.spaced { margin-top: 16px; }
  p { margin: 0 0 8px; }
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; flex-wrap: wrap; }
  .cols { display: grid; grid-template-columns: repeat(auto-fit, minmax(340px, 1fr)); gap: 16px; align-items: start; }

  .hero { display: grid; grid-template-columns: 240px 1fr; gap: 24px; align-items: center; }
  .score { display: flex; gap: 16px; align-items: center; }
  .ring {
    --p: 0;
    width: 84px; height: 84px; border-radius: 50%; display: grid; place-items: center; flex: none;
    background: conic-gradient(var(--accent) calc(var(--p) * 1%), var(--surface-3) 0);
  }
  .ring span { width: 68px; height: 68px; border-radius: 50%; background: var(--surface-1); display: grid; place-items: center; font-size: 26px; font-weight: 650; }
  .parts { display: flex; flex-direction: column; gap: 8px; }
  .part { display: grid; grid-template-columns: 170px 1fr 220px; gap: 12px; align-items: center; font-size: 13px; }
  .bar { height: 6px; background: var(--surface-3); border-radius: 3px; overflow: hidden; }
  .bar i { display: block; height: 100%; border-radius: 3px; background: var(--accent); }
  .bar i.low { background: var(--bad); }
  .bar i.good { background: var(--good); }

  .insights { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 10px; }
  .insights li { display: flex; gap: 10px; align-items: flex-start; }
  .icon { width: 22px; height: 22px; border-radius: 50%; display: grid; place-items: center; font-size: 12px; flex: none; background: var(--surface-3); }
  .warning .icon { color: var(--bad); }
  .good .icon { color: var(--good); }

  .wealth { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 12px; margin: 8px 0; }
  .wealth div { display: flex; flex-direction: column; gap: 2px; }
  .wealth b { font-size: 17px; }

  .tbl { width: 100%; border-collapse: collapse; }
  .tbl th { text-align: left; font-weight: 500; font-size: 12px; color: var(--text-muted); padding: 6px 8px; border-bottom: 1px solid var(--border); }
  .tbl td { padding: 8px; border-bottom: 1px solid var(--border); font-size: 13px; vertical-align: middle; }
  .tbl tr:last-child td { border-bottom: none; }
  .right, .tbl th.right { text-align: right; }
  .input.sm { height: 30px; line-height: 28px; font-size: 12px; padding: 0 8px; }
  .fee { position: relative; display: inline-block; width: 86px; }
  .fee .input { width: 100%; padding-right: 22px; text-align: right; }
  .fee em { position: absolute; right: 8px; top: 50%; transform: translateY(-50%); font-style: normal; color: var(--text-muted); font-size: 11px; }
  .tiny { padding: 2px 8px; }

  .progress { height: 10px; background: var(--surface-3); border-radius: 5px; overflow: hidden; margin: 8px 0 12px; }
  .progress.thin { height: 6px; margin: 4px 0; }
  .progress i { display: block; height: 100%; background: var(--accent); border-radius: 5px; }
  .progress i.full { background: var(--good); }
  .ceil { margin-bottom: 12px; }
  .row-between { display: flex; justify-content: space-between; gap: 8px; font-size: 13px; }
  .lead { line-height: 1.6; }

  @media (max-width: 900px) {
    .hero { grid-template-columns: 1fr; }
    .part { grid-template-columns: 1fr; gap: 4px; }
  }
</style>
