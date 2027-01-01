<script lang="ts">
  import Seg from "./Seg.svelte";
  // Budget › Vue d'ensemble: income, spending and savings from the transactions,
  // planned vs actual budget per category (entered in place, in the category list), summary of standing orders. A single computation engine
  // (the one behind the transaction list): the figures are the same everywhere.
  import { onMount } from "svelte";
  import {
    api, errorMessage,
    type ExceptionalSuggestion, type ExpenseKind, type FinanceProfile, type Indicators, type OperationsOverview, type Person, type Scope, type SpendingPace, type StandingOverview,
  } from "./api";
  import Chart from "./Chart.svelte";
  import Help from "./Help.svelte";
  import JointSplitNote from "./JointSplitNote.svelte";
  import { BUDGET_HELP, EXCEPTIONAL_HELP, FORECAST_HELP, GLOSSARY, PROVISION_HELP } from "./help";
  import BudgetLines from "./BudgetLines.svelte";
  import ExceptionalBox from "./ExceptionalBox.svelte";
  import { EXPENSE_LABELS, INCOME_LABELS, categoryLabel, keyLabel, keyToCategory, monthlyOf, ruleValue } from "./financeLabels";
  import { date, money0, moneyCompact, shareOf } from "./format";
  import { go, isoDate, monthRange, nav, openImport, openOperations, openAccount, openRecap } from "./nav.svelte";
  import { cssVar } from "./theme.svelte";

  let {
    scope,
    persons = [],
    version = 0,
    onChanged = () => {},
  }: { scope: Scope; persons?: Person[]; version?: number; onChanged?: () => void } = $props();

  type Period = "mois" | "3m" | "12m" | "annee" | "annee_prec";
  const PERIODS: [Period, string][] = [
    ["mois", "Ce mois-ci"],
    ["3m", "3 derniers mois"],
    ["12m", "12 derniers mois"],
    ["annee", "Cette année"],
    ["annee_prec", "Année dernière"],
  ];
  let period = $state<Period>("12m");
  let ov = $state<OperationsOverview | null>(null);
  let ind = $state<Indicators | null>(null);
  /** Standing orders (summary; they are managed in their own tab). */
  let standing = $state<StandingOverview | null>(null);
  /** Spending of the current month, day by day (always the current month, whatever the period). */
  let pace = $state<SpendingPace | null>(null);
  /** Recent expenses that look exceptional (to mark). */
  let exceptional = $state<ExceptionalSuggestion[]>([]);
  let profile = $state<FinanceProfile | null>(null);
  /** Planned budget being edited, in the « Dépenses par poste » card (no more side panel). */
  let editing = $state(false);
  function startEdit() {
    editing = true;
    setTimeout(() => document.getElementById("budget-postes")?.scrollIntoView?.({ behavior: "smooth", block: "start" }), 60);
  }
  $effect(() => {
    if (nav.budgetEditor) {
      nav.budgetEditor = false;
      startEdit();
    }
  });
  let error = $state("");

  /** Complete months for averages; the current month only if requested. */
  function range(): { from: string; to: string | null } {
    const now = new Date();
    const y = now.getFullYear();
    const m = now.getMonth();
    const lastDayPrev = isoDate(new Date(y, m, 0));
    switch (period) {
      case "mois":
        return { from: isoDate(new Date(y, m, 1)), to: null };
      case "3m":
        return { from: isoDate(new Date(y, m - 3, 1)), to: lastDayPrev };
      case "annee":
        // The month under way is not a full month: shown apart (« Dépenses du mois »).
        return { from: `${y}-01-01`, to: m > 0 ? lastDayPrev : null };
      case "annee_prec":
        return { from: `${y - 1}-01-01`, to: `${y - 1}-12-31` };
      default:
        return { from: isoDate(new Date(y, m - 12, 1)), to: lastDayPrev };
    }
  }

  async function load() {
    try {
      const r = range();
      let found: ExceptionalSuggestion[] | null;
      [ov, ind, standing, found] = await Promise.all([
        api.operationsOverview(scope, { ...r, full_months: true, limit: 0 }),
        api.financeIndicators(scope),
        api.standingOverview().catch(() => null),
        api.exceptionalSuggestions(scope).catch(() => []),
      ]);
      exceptional = found ?? [];
      error = "";
    } catch (e) {
      error = errorMessage(e);
    }
  }
  // `version` changes when the data changes (sync, import, budget saved):
  // reload the figures without recreating the screen; the budget being edited stays open.
  $effect(() => {
    void [period, JSON.stringify(scope), version];
    load();
  });
  onMount(async () => {
    try {
      profile = await api.financeProfile();
    } catch (e) {
      error = errorMessage(e);
    }
  });

  // Debounced budget save, then recompute.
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
        onChanged(); // reloads everything, including this screen via `version`
      } catch (e) {
        error = errorMessage(e);
      }
    }, 500);
  });

  const months = $derived(Math.max(1, ov?.months_counted ?? ov?.months.length ?? 1));
  /** Only the month under way: totals to date, nothing to conclude from them. */
  const inProgress = $derived(ov?.in_progress ?? false);
  const periodNote = $derived(inProgress ? "depuis le 1er, mois en cours" : months > 1 ? "par mois en moyenne" : "sur un mois");
  /** Principal part of the mortgage instalments debited: savings, not spending. */
  const loanPrincipal = $derived(ov?.saved?.loan_principal_cents ?? 0);
  /** Same rule for one month of the chart: principal repaid, capped at the debited instalment. */
  const monthPrincipal = (paid: number | undefined) =>
    paid ? Math.min(Math.max(0, ind?.budget.loan_principal_monthly_cents ?? 0), Math.abs(paid)) : 0;
  /** What household members put in (or, filtered on one person, the balance of what moved through the joint accounts). */
  const coHolders = $derived(ov?.avg_co_holders_cents ?? 0);
  /** Unclassified money received, per month: shown apart, not as income. */
  const toSortIn = $derived(ov ? Math.round(ov.unknown_income_cents / months) : 0);
  /** Income actually earned: classified income only. */
  const earned = $derived(ov ? ov.avg_income_cents - toSortIn : 0);
  /** Savings and their rate: computed once, by the engine (`finance::saved`). */
  const net = $derived(ov?.saved?.net_cents ?? 0);
  const exceptionalMonthly = $derived(ov ? Math.round((ov.exceptional_cents ?? 0) / months) : 0);
  const personName = (id: number | null) => (id === null ? "commun" : persons.find((p) => p.id === id)?.name ?? "?");
  /** « dont Robin 3 300 € · Léa 2 600 € », when income comes from several people. */
  const byPerson = $derived.by(() => {
    const m = new Map<number | null, number>();
    for (const x of ov?.income_by_person ?? []) m.set(x.person_id, (m.get(x.person_id) ?? 0) + x.income_cents);
    return [...m].map(([id, c]) => ({ id, name: personName(id), cents: Math.round(c / months) })).filter((x) => x.cents > 0).sort((a, b) => b.cents - a.cents);
  });
  const onePerson = $derived(scope.persons.length === 1 ? persons.find((p) => p.id === scope.persons[0])?.name ?? null : null);
  /** Own money arriving from an account Thunes does not follow (« VIREMENT DE LEA » seen from Léa), per month. */
  const fromUntracked = $derived(ov ? Math.round((ov.from_untracked_cents ?? 0) / months) : 0);
  /** What the other members brought in, per month (their transfers, their share of the salaries on a joint account). */
  const fromOthers = $derived(Math.max(0, coHolders) - Math.min(Math.max(0, coHolders), fromUntracked));
  const rate = $derived(ov?.saved?.rate ?? null);
  /** People of the selection with planned income but none seen in the statements: paid on an account Thunes does not follow. */
  const unseenEarners = $derived.by(() => {
    if (!ov || !profile || months < 3) return [] as { id: number; name: string; cents: number }[];
    const seen = new Set((ov.income_by_person ?? []).filter((x) => x.income_cents > 0).map((x) => x.person_id));
    const inScope = (id: number) => !scope.persons.length || scope.persons.includes(id);
    const byId = new Map<number, number>();
    for (const l of profile.incomes) {
      if (l.person_id === null || !inScope(l.person_id) || seen.has(l.person_id) || l.from_invoices) continue;
      const inSlips = (l.kind === "prime" || l.kind === "treizieme_mois") && profile.incomes.some((x) => x.from_payslips && x.person_id === l.person_id);
      if (!inSlips) byId.set(l.person_id, (byId.get(l.person_id) ?? 0) + monthlyOf(l));
    }
    return [...byId].filter(([, c]) => c > 0).map(([id, cents]) => ({ id, name: persons.find((p) => p.id === id)?.name ?? "?", cents }));
  });
  /** All uncategorized transactions, inflows included: same count as the Opérations page. */
  const toClassifyCount = $derived((ov?.categories ?? []).filter((c) => c.key === "inconnu").reduce((n, c) => n + c.count, 0));
  const toClassify = $derived(ov?.categories.find((c) => c.key === "inconnu" && c.total_cents < 0) ?? null);

  // ------------------------------------------------ planned vs actual

  const planned = $derived.by(() => {
    const exp: Partial<Record<ExpenseKind, number>> = {};
    let income = 0;
    // Same share as the actual spending when filtered on one person (the engine's figures).
    if (ind?.budget.expenses_by_kind) for (const k of ind.budget.expenses_by_kind) exp[k.kind] = (exp[k.kind] ?? 0) + k.amount_cents;
    else for (const l of profile?.expenses ?? []) exp[l.kind] = (exp[l.kind] ?? 0) + monthlyOf(l);
    // Planned income of the selected people only (the engine's figure, which
    // follows the person filter: a partner's salary is not « mine »).
    income = ind ? ind.budget.income_monthly_cents : (profile?.incomes ?? []).reduce((a, l) => a + monthlyOf(l), 0);
    // Mortgage taken from the properties.
    if (ind?.budget.auto_loan_monthly_cents && !exp.credit_immo) exp.credit_immo = ind.budget.auto_loan_monthly_cents;
    return { exp, income };
  });

  type Row = { key: string; label: string; real: number; plan: number | null };
  const rows = $derived.by((): Row[] => {
    if (!ov) return [];
    const real: Record<string, number> = {};
    for (const c of ov.categories) if (c.key.startsWith("depense:") && c.total_cents < 0) real[c.key] = Math.round(-c.total_cents / months);
    const kinds = new Set<string>([...Object.keys(real), ...Object.keys(planned.exp).map((k) => `depense:${k}`)]);
    return [...kinds]
      .map((key) => {
        const kind = key.split(":")[1] as ExpenseKind;
        return { key, label: EXPENSE_LABELS[kind] ?? keyLabel(key), real: real[key] ?? 0, plan: planned.exp[kind] ?? null };
      })
      .sort((a, b) => Math.max(b.real, b.plan ?? 0) - Math.max(a.real, a.plan ?? 0));
  });
  /** Breakdown of a category by custom category (« dont Cantine 80 € »), per month. */
  const subsOf = (key: string) =>
    (ov?.subcategories ?? [])
      .filter((s) => s.total_cents < 0 && ruleValue(keyToCategory(s.key)) === key)
      .map((s) => ({ key: s.key, label: keyLabel(s.key), real: Math.round(-s.total_cents / months) }));
  const plannedTotal = $derived(Object.values(planned.exp).reduce((a, b) => a + (b ?? 0), 0));
  const hasPlan = $derived(plannedTotal > 0 || planned.income > 0);
  /** Some spending falls on items without a planned amount: the « prévu » total does not cover them. */
  const unplannedSpent = $derived(plannedTotal > 0 && rows.some((r) => r.plan === null && r.real > 0));
  // Spending pace: always the current month; the budgeted items are measured apart.
  const budgetedKinds = $derived(
    (Object.keys(planned.exp) as ExpenseKind[]).filter((k) => (planned.exp[k] ?? 0) > 0).sort(),
  );
  $effect(() => {
    const kinds = budgetedKinds;
    void [JSON.stringify(scope), version, kinds.join()];
    let stale = false;
    api.spendingPace(scope, kinds).then((p) => { if (!stale) pace = p; }).catch(() => { if (!stale) pace = null; });
    return () => { stale = true; };
  });

  /** Average actual spending per month and per category, shown next to the target while editing. */
  const realByKind = $derived.by(() => {
    const out: Partial<Record<ExpenseKind, number>> = {};
    for (const c of ov?.categories ?? []) {
      const [type, kind] = c.key.split(":");
      // Usual spending: the expenses marked exceptional are left out.
      if (type === "depense" && c.total_cents < 0) out[kind as ExpenseKind] = Math.round((-c.total_cents - (c.exceptional_cents ?? 0)) / months);
    }
    return out;
  });
  /** Gap of more than 20 % between planned and actual income: the budget is used as a fallback elsewhere, so flag it. */
  /** Planned income of the people whose income the statements show (a salary paid on an untracked account can't be compared). */
  const plannedSeen = $derived(planned.income - unseenEarners.reduce((a, x) => a + x.cents, 0));
  const incomeGap = $derived(ov && plannedSeen > 0 && earned > 0 && months >= 3 ? (plannedSeen - earned) / earned : null);
  /** A category's bar: blue up to 90 % of plan, orange up to 100 %, red beyond. */
  const barLevel = (ratio: number) => (ratio > 1.0001 ? "over" : ratio >= 0.9 ? "near" : "");

  const r = $derived(range());
  const openCat = (key: string) => openOperations({ category: key, from: r.from, to: r.to });

  // ------------------------------------------------ charts

  const monthLabel = (m: string) => new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "short", year: "2-digit" });
  const tooltip = () => ({
    backgroundColor: cssVar("var(--surface-2)"),
    borderColor: cssVar("var(--border)"),
    textStyle: { color: cssVar("var(--text-primary)") },
  });
  const axis = () => ({ axisLine: { lineStyle: { color: cssVar("var(--grid)") } }, axisLabel: { color: cssVar("var(--text-muted)") } });
  const yAxis = () => ({
    type: "value",
    axisLabel: { color: cssVar("var(--text-muted)"), formatter: (v: number) => moneyCompact(v * 100) },
    splitLine: { lineStyle: { color: cssVar("var(--grid)") } },
  });
  const palette = () => [1, 2, 3, 4, 5, 6, 7, 8].map((i) => cssVar(`var(--series-${i})`));

  /** The current month is still running: its bars are lighter, so it is not read as a full month. */
  const currentMonth = isoDate(new Date()).slice(0, 7);
  const partial = (m: string, v: number) => (m === currentMonth ? { value: v, itemStyle: { opacity: 0.45 } } : v);
  const flowsOption = $derived.by(() => {
    if (!ov) return {};
    const ms = ov.months;
    const withContrib = ms.some((m) => (m.co_holders_cents ?? 0) > 0);
    return {
      animation: false,
      legend: { top: 0, right: 0, textStyle: { color: cssVar("var(--text-secondary)") }, itemWidth: 10, itemHeight: 10 },
      grid: { left: 8, right: 8, top: 32, bottom: 4, containLabel: true },
      tooltip: { trigger: "axis", axisPointer: { type: "shadow" }, ...tooltip(), valueFormatter: (v: number) => money0(v * 100) },
      xAxis: { type: "category", data: ms.map((m) => monthLabel(m.month) + (m.month === currentMonth ? " (en cours)" : "")), ...axis(), axisTick: { show: false } },
      yAxis: yAxis(),
      series: [
        { name: "Revenus", type: "bar", stack: "in", barGap: "8%", barMaxWidth: 16, itemStyle: { color: cssVar("var(--series-3)"), borderRadius: withContrib ? 0 : [3, 3, 0, 0] }, data: ms.map((m) => partial(m.month, m.income_cents / 100)) },
        // What the other members (or one's untracked accounts) brought in: on top of the income, so the savings line reads right.
        ...(withContrib ? [{ name: "Apports", type: "bar", stack: "in", barMaxWidth: 16, itemStyle: { color: cssVar("var(--series-6)"), borderRadius: [3, 3, 0, 0] }, data: ms.map((m) => partial(m.month, Math.max(0, m.co_holders_cents ?? 0) / 100)) }] : []),
        { name: "Dépenses", type: "bar", barMaxWidth: 16, itemStyle: { color: cssVar("var(--series-2)"), borderRadius: [3, 3, 0, 0] }, data: ms.map((m) => partial(m.month, m.expense_cents / 100)) },
        { name: "Épargne", type: "line", smooth: true, symbol: "none", lineStyle: { width: 2, color: cssVar("var(--series-1)") }, itemStyle: { color: cssVar("var(--series-1)") },
          data: ms.map((m) => (m.income_cents + (m.co_holders_cents ?? 0) - m.expense_cents + monthPrincipal(m.by_category["depense:credit_immo"])) / 100) },
      ],
    };
  });
  /** Click on a month: its transactions. */
  function onFlowsClick(p: { dataIndex: number }) {
    const m = ov?.months[p.dataIndex];
    if (m) openOperations(monthRange(m.month));
  }

  const expenseCats = $derived(
    (ov?.categories ?? []).filter((c) => c.total_cents < 0 && c.key !== "interne" && c.key !== "epargne" && !c.key.startsWith("revenu")),
  );
  const trendOption = $derived.by(() => {
    if (!ov) return {};
    const keys = expenseCats.slice(0, 6).map((c) => c.key);
    const ms = ov.months;
    return {
      animation: false,
      color: palette(),
      legend: { top: 0, left: 0, textStyle: { color: cssVar("var(--text-secondary)") }, itemWidth: 10, itemHeight: 10, type: "scroll" },
      grid: { left: 8, right: 8, top: 36, bottom: 4, containLabel: true },
      tooltip: { trigger: "axis", axisPointer: { type: "shadow" }, ...tooltip(), valueFormatter: (v: number) => money0(v * 100) },
      xAxis: { type: "category", data: ms.map((m) => monthLabel(m.month)), ...axis(), axisTick: { show: false } },
      yAxis: yAxis(),
      series: keys.map((k) => ({ name: keyLabel(k), type: "bar", stack: "dep", barMaxWidth: 22, data: ms.map((m) => (m.by_category[k] ?? 0) / 100) })),
    };
  });

  // ------------------------------------------------ spending pace of the month

  const monthName = (m: string) => new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "long" });
  const paceDiff = $derived(pace && !pace.previous_empty ? pace.spent_cents - pace.previous_same_day_cents : null);
  /** The budget covers only some items: compare it with the spending on those items only. */
  const paceBudgeted = $derived(!!pace && plannedTotal > 0 && pace.budgeted.length > 0 && pace.budgeted_spent_cents !== pace.spent_cents);
  /** Budget left for the month (planned spending minus what is already spent on the budgeted items). */
  const paceLeft = $derived(pace && plannedTotal > 0 ? plannedTotal - (pace.budgeted.length ? pace.budgeted_spent_cents : pace.spent_cents) : null);
  const paceOption = $derived.by(() => {
    if (!pace) return {};
    const p = pace;
    const n = Math.max(p.days_in_month, p.previous.length);
    const days = Array.from({ length: n }, (_, i) => String(i + 1));
    const series: unknown[] = [
      {
        name: `Ce mois-ci (${monthName(p.month)})`,
        type: "line",
        symbol: "none",
        lineStyle: { width: 2.5, color: cssVar("var(--series-2)") },
        itemStyle: { color: cssVar("var(--series-2)") },
        areaStyle: { color: cssVar("var(--series-2)"), opacity: 0.08 },
        data: p.current.map((v) => v / 100),
        endLabel: { show: true, color: cssVar("var(--text-secondary)"), formatter: (x: { value: number }) => moneyCompact(x.value * 100) },
      },
    ];
    if (!p.previous_empty)
      series.push({
        name: `Mois dernier (${monthName(p.previous_month)})`,
        type: "line",
        symbol: "none",
        lineStyle: { width: 1.5, type: "dotted", color: cssVar("var(--text-muted)") },
        itemStyle: { color: cssVar("var(--text-muted)") },
        data: p.previous.map((v) => v / 100),
      });
    if (paceBudgeted)
      series.push({
        name: "dont postes budgétés",
        type: "line",
        symbol: "none",
        lineStyle: { width: 2, color: cssVar("var(--good)") },
        itemStyle: { color: cssVar("var(--good)") },
        data: p.budgeted.map((v) => v / 100),
      });
    if (plannedTotal > 0)
      series.push({
        name: "Rythme du budget",
        type: "line",
        symbol: "none",
        lineStyle: { width: 1.5, type: "dashed", color: cssVar("var(--good)") },
        itemStyle: { color: cssVar("var(--good)") },
        data: days.slice(0, p.days_in_month).map((_, i) => Math.round((plannedTotal * (i + 1)) / p.days_in_month) / 100),
      });
    return {
      animation: false,
      legend: { top: 0, left: 0, textStyle: { color: cssVar("var(--text-secondary)") }, itemWidth: 14, itemHeight: 8 },
      // Four series: the legend takes two lines.
      grid: { left: 8, right: 48, top: series.length > 3 ? 56 : 32, bottom: 4, containLabel: true },
      tooltip: {
        trigger: "axis",
        ...tooltip(),
        valueFormatter: (v: number) => money0(v * 100),
        axisPointer: { type: "line", lineStyle: { color: cssVar("var(--text-muted)") } },
      },
      xAxis: { type: "category", boundaryGap: false, data: days, ...axis(), axisTick: { show: false },
        axisLabel: { color: cssVar("var(--text-muted)"), formatter: (d: string) => `le ${d}`, interval: 6 } },
      yAxis: yAxis(),
      series,
    };
  });
  const openThisMonth = () => pace && openOperations(monthRange(pace.month));

  // ------------------------------------------------ projected balance

  const fc = $derived(ind?.forecast.available ? ind.forecast : null);
  /** Truly available: same balance as the forecast, minus what is already committed before month end. */
  const av = $derived(ind?.available ?? null);
  /** What is already committed, in the order it leaves the account. */
  const promised = $derived(
    av
      ? [
          av.upcoming_out_cents ? `${money0(av.upcoming_out_cents)} de sorties prévues` : "",
          av.provisions_cents ? `${money0(av.provisions_cents)} d'enveloppes` : "",
          av.projects_cents ? `${money0(av.projects_cents)} réservés aux projets` : "",
          av.urssaf_cents ? `${money0(av.urssaf_cents)} de cotisations URSSAF` : "",
        ].filter(Boolean)
      : [],
  );
  const dayLabel = (iso: string) => new Date(iso + "T00:00:00").toLocaleDateString("fr-FR", { day: "numeric", month: "short" });
  const accountLabel = (id: number) => fc?.accounts.find((a) => a.account_id === id)?.name ?? "";
  const forecastOption = $derived.by(() => {
    if (!fc) return {};
    const bad = cssVar("var(--bad)");
    const line = cssVar("var(--series-1)");
    return {
      animation: false,
      grid: { left: 8, right: 12, top: 12, bottom: 4, containLabel: true },
      tooltip: { trigger: "axis", ...tooltip(), valueFormatter: (v: number) => money0(v * 100) },
      xAxis: { type: "category", boundaryGap: false, data: fc.daily.map((p) => dayLabel(p.date)), ...axis(), axisTick: { show: false } },
      yAxis: yAxis(),
      visualMap: { show: false, dimension: 1, pieces: [{ lt: 0, color: bad }, { gte: 0, color: line }] },
      series: [
        {
          name: "Solde prévu",
          type: "line",
          symbol: "none",
          lineStyle: { width: 2 },
          areaStyle: { opacity: 0.08 },
          data: fc.daily.map((p) => p.balance_cents / 100),
          markLine: { silent: true, symbol: "none", label: { show: false }, lineStyle: { color: bad, type: "dashed", width: 1 }, data: [{ yAxis: 0 }] },
          markPoint: {
            symbol: "circle",
            symbolSize: 7,
            label: { show: false },
            itemStyle: { color: cssVar("var(--text-secondary)") },
            data: fc.events
              .filter((e) => Math.abs(e.amount_cents) >= 10000)
              .map((e) => {
                const i = fc.daily.findIndex((p) => p.date === e.date);
                return i < 0 ? null : { coord: [i, fc.daily[i].balance_cents / 100], name: e.label };
              })
              .filter(Boolean),
          },
        },
      ],
    };
  });

  const SOURCE_LABEL = { operations: "d'après tes opérations", patrimoine: "d'après l'évolution de ton patrimoine", budget: "d'après ton budget prévu", aucune: "" } as const;
</script>

<div class="wrap">
  <div class="toolbar">
    <Seg label="Période" options={PERIODS.map(([value, label]) => ({ value, label }))} bind:value={period} />
    {#if !editing}<button class="btn" onclick={startEdit}>{hasPlan ? "Modifier mon budget" : "Définir mon budget"}</button>{/if}
  </div>
  {#if error}<p class="error">{error}</p>{/if}

  {#if ov && ov.total === 0 && ov.coverage.length === 0}
    <div class="card empty">
      <h3>Pas encore d'opérations</h3>
      <p class="muted">Importe tes relevés ou connecte ta banque : revenus et dépenses seront calculés et classés automatiquement.
        Sans opérations, ton budget prévu suffit pour calculer ton taux d'épargne.</p>
      <div class="empty-actions">
        <button class="btn primary" onclick={openImport}>Importer mes relevés</button>
        <button class="btn" onclick={startEdit}>Saisir mon budget prévu</button>
        <button class="btn ghost" onclick={() => go("reglages", "sources")}>Connecter ma banque</button>
      </div>
    </div>
    {#if editing}{@render editor()}{/if}
  {:else if ov}
    {#if fc}
      <section class="card forecast">
        <div class="card-head">
          <h3>Solde prévu <Help entry={FORECAST_HELP.forecast} /></h3>
        </div>
        {#each fc.overdrafts as o (o.account_id)}
          <div class="alert" role="alert">
            <span><b>Découvert probable le {dayLabel(o.date)}</b> sur {o.account_name} : jusqu'à {money0(o.lowest_cents)} le {dayLabel(o.lowest_date)}{o.cause ? `, après « ${o.cause} »` : ""}.
              Un virement de <b>{money0(o.top_up_cents)}</b> avant le {dayLabel(o.date)} l'éviterait.{o.note ? ` ${o.note}` : ""} <Help entry={FORECAST_HELP.overdraft} /></span>
            {#if o.note}<button class="btn small-btn" onclick={() => go("budget", "commun")}>Compléter</button>{/if}
            <button class="btn small-btn" onclick={() => openAccount(o.account_id, "forecast")}>Voir et régler</button>
          </div>
        {/each}
        <div class="fc-grid">
          <div class="fc-kpis">
            <div><span class="muted small">Aujourd'hui <Help entry={FORECAST_HELP.balances} /></span><b>{money0(fc.balance_cents)}</b></div>
            {#if av}
              <div><span class="muted small">Vrai disponible d'ici le {dayLabel(fc.month_end ?? "")} <Help entry={promised.length ? { ...PROVISION_HELP.available, text: `Ce mois-ci : après ${promised.join(", ")}. ${PROVISION_HELP.available.text}` } : PROVISION_HELP.available} /></span><b class:neg={av.available_cents < 0}>{money0(av.available_cents)}</b>
                {#if av.provisions_cents + av.projects_cents > 0}<button class="bridge small" onclick={() => go("objectifs", "plan")}>Mes enveloppes et projets</button>{/if}</div>
            {/if}
            <div><span class="muted small">Fin du mois ({dayLabel(fc.month_end ?? "")})</span><b class:neg={fc.end_of_month_cents < 0}>{money0(fc.end_of_month_cents)}</b></div>
            <div><span class="muted small">Dans 30 jours</span><b class:neg={fc.in_30_days_cents < 0}>{money0(fc.in_30_days_cents)}</b></div>
            <div><span class="muted small">Dépenses courantes <Help entry={FORECAST_HELP.everyday} /></span><span class="small">{money0(fc.everyday_monthly_cents)} par mois, étalées chaque jour</span></div>
          </div>
          <Chart option={forecastOption} height="200px" />
        </div>
        {#if fc.accounts.length > 1}
          <table class="compact stack-phone">
            <tbody>
              {#each fc.accounts as a (a.account_id)}
                <tr>
                  <td class="label"><button class="linklike" onclick={() => openAccount(a.account_id)}>{a.name}</button></td>
                  <td class="num muted small">aujourd'hui {money0(a.balance_cents)}</td>
                  <td class="num" class:neg={a.end_of_month_cents < 0}>fin du mois {money0(a.end_of_month_cents)}</td>
                  <td class="num" class:neg={a.lowest_cents < 0}><span class="muted small">au plus bas</span> {money0(a.lowest_cents)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
        {#each fc.accounts.filter((a) => a.stale) as a (a.account_id)}
          <p class="field-warn">Le dernier solde connu de {a.name} date du {date(a.balance_date)} : la prévision part de là.
            <button class="bridge" onclick={() => go("reglages", "sources")}>Synchroniser</button> <button class="bridge" onclick={openImport}>Importer un relevé</button></p>
        {/each}
        {#if fc.events.length}
          <details>
            <summary class="muted small">{fc.events.length} opération{fc.events.length > 1 ? "s" : ""} attendue{fc.events.length > 1 ? "s" : ""} d'ici le {dayLabel(fc.horizon_end ?? "")}</summary>
            <table class="compact">
              <tbody>
                {#each fc.events as e, i (i)}
                  <tr>
                    <td class="nowrap muted small">{dayLabel(e.due)}{e.late ? " (en retard)" : e.due < e.date ? " (pas encore passée)" : ""}</td>
                    <td class="label">{#if e.joint}<button class="linklike" onclick={() => go("budget", "commun")}>{e.label}</button>{:else if e.standing_id !== null}<button class="linklike" onclick={() => go("budget", "permanentes")}>{e.label}</button>{:else}<button class="linklike" onclick={() => openOperations({ text: e.label })}>{e.label}</button>{/if}
                      {#if fc.accounts.length > 1}<span class="muted small"> · {accountLabel(e.account_id)}</span>{/if}</td>
                    <td class="num" class:pos={e.amount_cents > 0}>{money0(e.amount_cents)}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </details>
        {:else}
          <p class="muted small">Aucune opération attendue pour l'instant. <button class="bridge" onclick={() => go("budget", "permanentes")}>Ajoute tes opérations permanentes</button> (loyer, salaire, assurances) : sans elles, la prévision ne compte que tes dépenses courantes.</p>
        {/if}
      </section>
    {/if}

    <JointSplitNote splits={ov.joint_splits} />
    <section class="kpis">
      <div class="card kpi">
        <span class="muted">{onePerson ? `Revenus de ${onePerson}` : "Revenus"} <Help entry={BUDGET_HELP.incomes} /></span><b class="pos">{money0(earned)}</b>
        <span class="muted small">{periodNote}{planned.income ? ` · prévu ${money0(planned.income)}` : ""}</span>
        {#if byPerson.length > 1}
          <span class="muted small">dont {byPerson.map((x) => `${x.name} ${money0(x.cents)}`).join(" · ")}</span>
        {/if}
        {#if fromOthers > 0}
          <span class="muted small">+ {money0(fromOthers)} d'apports du foyer <Help entry={BUDGET_HELP.contributions} /></span>
        {/if}
        {#if fromUntracked > 0}
          <button class="bridge small" onclick={() => openOperations({ category: "apport", from: r.from, to: r.to })}>+ {money0(fromUntracked)} venus de {onePerson ? "tes comptes" : "comptes"} non suivis</button>
        {/if}
        {#each unseenEarners as u (u.id)}
          <span class="muted small" title="Versés sur un compte que Thunes ne suit pas ?">{u.name} : {money0(u.cents)} prévus, absents de tes relevés.
            <button class="link" onclick={openImport}>Importer ses relevés</button></span>
        {/each}
        {#if toSortIn > 0}
          <button class="bridge small" onclick={() => openOperations({ uncategorized: true, credits: true, from: r.from, to: r.to })}>+ {money0(toSortIn)} d'entrées à classer</button>
        {/if}
        {#if incomeGap !== null && Math.abs(incomeGap) > 0.2}
          <span class="field-warn small">Tes revenus prévus sont {shareOf(Math.abs(incomeGap))} {incomeGap > 0 ? "au-dessus" : "en dessous"} de ce que tes relevés montrent.
            <button class="link" onclick={startEdit}>Les mettre à jour</button></span>
        {/if}
        <button class="bridge small" onclick={() => go("revenus", "salaire")}>Mon salaire</button>
      </div>
      <div class="card kpi">
        <span class="muted">Dépenses</span><b>{money0(ov.avg_expense_cents)}</b>
        <span class="muted small">{periodNote}{plannedTotal ? ` · prévu ${money0(plannedTotal)}${unplannedSpent ? " sur les postes budgétés" : ""}` : ""}</span>
        {#if (ov.exceptional_cents ?? 0) > 0}
          <span class="muted small">dont <button class="bridge small" onclick={() => openOperations({ exceptional: true, from: r.from, to: r.to })}>{money0(ov.exceptional_cents)} de dépenses exceptionnelles</button>{months > 1 ? ` : ${money0(ov.avg_expense_cents - Math.round(ov.exceptional_cents / months))} par mois d'habitude` : ""} <Help entry={EXCEPTIONAL_HELP.what} /></span>
        {/if}
      </div>
      <div class="card kpi">
        <span class="muted">Épargne <Help entry={GLOSSARY.epargne_periode} /></span><b class:pos={net > 0} class:neg={net < 0}>{money0(net)}</b>
        <span class="muted small">{rate !== null ? `${shareOf(rate)} des revenus${coHolders > 0 ? " et apports" : ""}` : inProgress ? "mois en cours, trop tôt pour un taux" : "sans revenu mesuré"}{exceptionalMonthly > 0 ? ` · après ${money0(exceptionalMonthly)} de dépenses exceptionnelles` : ""}{ov.savings_cents ? ` · dont ${money0(ov.savings_cents / months)} placés` : ""}{loanPrincipal ? ` · dont ${money0(loanPrincipal)} de capital de prêt remboursé` : ""}{coHolders < 0 ? ` · après ${money0(-coHolders)} revenant aux autres titulaires du compte commun` : ""}</span>
      </div>
      <button class="card kpi linkcard" onclick={() => openOperations({ uncategorized: true, from: r.from, to: r.to })} disabled={!toClassifyCount}>
        <span class="muted">Sans catégorie</span><b>{toClassifyCount}</b>
        <span class="muted small">{toClassifyCount ? `${(PERIODS.find(([p]) => p === period)?.[1] ?? "").toLowerCase()} · ${toClassify ? `${shareOf(ov.unknown_share)} des dépenses · ` : ""}les classer →` : "toutes les opérations ont une catégorie"}</span>
      </button>
    </section>
    <ExceptionalBox items={exceptional} {onChanged} />
    {#if ind && ind.savings.source !== "operations" && ind.savings.rate !== null}
      <p class="muted small">Taux d'épargne de référence : {shareOf(ind.savings.rate)}, {SOURCE_LABEL[ind.savings.source]}{months < 3 ? " (au moins 3 mois d'opérations sont nécessaires pour le mesurer ici)" : " (tes relevés ne montrent pas assez de revenus pour le mesurer ici)"}.</p>
    {/if}

    {#if pace && (pace.spent_cents !== 0 || !pace.previous_empty)}
      <section class="card pace">
        <div class="card-head">
          <h3>Dépenses du mois <Help entry={FORECAST_HELP.pace} /></h3>
          <span class="muted small">depuis le 1er {monthName(pace.month)} · <button class="bridge" onclick={openThisMonth}>Voir les opérations</button></span>
        </div>
        <div class="pace-grid">
          <div class="fc-kpis">
            <div><span class="muted small">Dépensé au {pace.today_day} {monthName(pace.month)}</span><b>{money0(pace.spent_cents)}</b></div>
            {#if paceLeft !== null}
              <div><span class="muted small">{paceLeft >= 0 ? "Reste à dépenser ce mois-ci" : "Budget du mois dépassé de"}</span>
                <b class:neg={paceLeft < 0}>{money0(Math.abs(paceLeft))}</b>
                <span class="muted small">{#if paceBudgeted}sur les postes budgétés : {money0(pace.budgeted_spent_cents)} dépensés sur {money0(plannedTotal)} prévus{:else}sur {money0(plannedTotal)} prévus{/if}</span></div>
            {/if}
            {#if paceDiff !== null}
              <div><span class="muted small">Mois dernier à la même date</span><b>{money0(pace.previous_same_day_cents)}</b>
                <span class="small" class:neg={paceDiff > 0} class:pos={paceDiff < 0}>{paceDiff === 0 ? "autant" : `${money0(Math.abs(paceDiff))} de ${paceDiff > 0 ? "plus" : "moins"}`} cette fois</span></div>
            {/if}
          </div>
          <Chart option={paceOption} height="220px" onClick={openThisMonth} />
        </div>
      </section>
    {/if}

    {#if editing}{@render editor()}{/if}
    <section class="grid2" class:single={editing}>
      <div class="card">
        <div class="card-head"><h3>Revenus et dépenses par mois</h3><span class="muted small">clique un mois pour voir ses opérations · <button class="bridge" onclick={() => openRecap()}>Bilan du mois dernier</button></span></div>
        <Chart option={flowsOption} height="260px" onClick={onFlowsClick} />
      </div>
      {#if !editing}
      <div class="card" id="budget-postes">
        <div class="card-head">
          <h3>Dépenses par poste</h3>
          <span class="muted small">{inProgress ? "ce mois-ci" : "par mois"}{hasPlan ? " · réel / prévu" : ""}{ind?.budget.shared_expense_share != null ? ` · ta part des dépenses communes : ${shareOf(ind.budget.shared_expense_share)}` : ""}
            · <button class="link" onclick={startEdit}>{hasPlan ? "Modifier mon budget" : "Fixer un budget"}</button></span>
        </div>
        <ul class="budget">
          {#each rows as row (row.key)}
            {@const ratio = row.plan ? row.real / row.plan : null}
            <li>
              <button class="linklike" onclick={() => openCat(row.key)}>{row.label}</button>
              {#if row.key === "depense:credit_immo" && ind && ind.budget.loan_interest_monthly_cents + ind.budget.loan_insurance_monthly_cents > 0}
                <span class="loan-split muted small" title="Échéance du mois d'après le tableau d'amortissement de tes biens">
                  capital {money0(ind.budget.loan_principal_monthly_cents)} · intérêts {money0(ind.budget.loan_interest_monthly_cents)}{ind.budget.loan_insurance_monthly_cents ? ` · assurance ${money0(ind.budget.loan_insurance_monthly_cents)}` : ""}
                  {#each ind.budget.loan_account_ids as id, i}<button class="bridge" onclick={() => openAccount(id)}>{ind.budget.loan_account_ids.length > 1 ? `Crédit ${i + 1}` : "Voir le crédit"}</button>{/each}
                </span>
                {@const due = ind.budget.auto_loan_monthly_cents || ind.budget.loan_principal_monthly_cents + ind.budget.loan_interest_monthly_cents + ind.budget.loan_insurance_monthly_cents}
                {#if row.real > due * 1.02 + 100 && due > 0}
                  <span class="field-warn small">{money0(row.real - due)} de plus que l'échéance du tableau ({money0(due)}) : assurance prélevée à part, ou autre crédit classé ici ?
                    <button class="bridge" onclick={() => openCat(row.key)}>Voir les opérations</button></span>
                {/if}
              {/if}
              <span class="num"><span>{money0(row.real)}</span>{#if row.plan !== null}<span class="muted">/ {money0(row.plan)}</span>{/if}</span>
              {#if ratio !== null && row.plan !== null}
                <div class="progress" title="{shareOf(ratio)} du prévu"><i class={barLevel(ratio)} style:width="{Math.min(100, ratio * 100)}%"></i></div>
                <span class="left small" class:over={ratio > 1.0001}>{ratio > 1.0001 ? `${money0(row.real - row.plan)} de trop` : `reste ${money0(row.plan - row.real)}`}</span>
              {:else}
                <div class="progress none"><i style:width="{Math.min(100, (row.real / Math.max(1, rows[0]?.real ?? 1)) * 100)}%"></i></div>
              {/if}
              {#if subsOf(row.key).length}
                <span class="subs muted small">dont {#each subsOf(row.key) as s, i}{i ? " · " : ""}<button class="bridge" title="Voir les opérations « {s.label} »" onclick={() => openCat(s.key)}>{s.label}</button> {money0(s.real)}{/each}</span>
              {/if}
            </li>
          {/each}
          {#if toClassify}
            <li>
              <button class="linklike muted" onclick={() => openOperations({ uncategorized: true, from: r.from, to: r.to })}>Non classées</button>
              <span class="num muted">{money0(-toClassify.total_cents / months)}</span>
              <div></div>
            </li>
          {/if}
        </ul>
        {#if !hasPlan}
          <p class="muted small">Fixe une cible par poste pour voir ce qu'il te reste à dépenser chaque mois.
            <button class="link" onclick={startEdit}>Fixer mon budget</button></p>
        {/if}
      </div>
      {/if}
    </section>

    {#if ov.months.length > 1 && expenseCats.length}
      <section class="card"><h3>Tendances des principaux postes</h3><Chart option={trendOption} height="240px" /></section>
    {/if}

    <section class="grid2">
      <div class="card">
        <div class="card-head"><h3>Opérations permanentes</h3><button class="bridge" onclick={() => go("budget", "permanentes")}>Les gérer</button></div>
        {#if standing && standing.rows.some((r) => r.active)}
          <table class="compact">
            <tbody>
              {#each standing.rows.filter((r) => r.active && r.order.amount_cents < 0).sort((a, b) => a.monthly_cents - b.monthly_cents).slice(0, 10) as r (r.order.id)}
                <tr>
                  <td class="label">{r.order.label}<div class="muted small">{r.order.category ? categoryLabel(r.order.category) : "Catégorie d'après tes règles"}</div></td>
                  <td class="num">{money0(-r.monthly_cents)}<span class="muted small"> / mois</span></td>
                </tr>
              {/each}
            </tbody>
          </table>
          <p class="muted small">{money0(standing.monthly_out_cents)} de sorties par mois, soit {money0(standing.monthly_out_cents * 12)} par an.</p>
        {:else}
          <p class="muted">Loyer, abonnements, assurances, impôts : déclare ce qui revient à date fixe pour prévoir ton solde.</p>
        {/if}
        {#if standing?.suggestions.length}
          <p class="small"><button class="bridge" onclick={() => go("budget", "permanentes")}>{standing.suggestions.length} repérée{standing.suggestions.length > 1 ? "s" : ""} dans tes opérations, à confirmer</button></p>
        {/if}
      </div>
      <div class="card">
        <h3>Où va l'argent</h3>
        <table class="compact stack-phone">
          <tbody>
            {#each ov.top_counterparties as c}
              <tr>
                <td class="label"><button class="linklike" onclick={() => openOperations({ text: c.label, from: r.from, to: r.to })}>{c.label}</button></td>
                <td class="num muted small">{c.count}×</td>
                <td class="num">{money0(-c.total_cents)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </section>
  {:else if !error}
    <p class="muted">Calcul…</p>
  {/if}
</div>

{#snippet editor()}
  <section class="card" id="budget-postes">
    {#if profile}
      <BudgetLines bind:profile {persons} real={realByKind} autoLoanCents={ind?.budget.auto_loan_monthly_cents ?? 0}
        measuredIncome={(ov?.income_by_person ?? []).map((x) => ({ ...x, monthly_cents: Math.round(x.income_cents / months) }))}
        selected={scope.persons}
        periodLabel={(PERIODS.find(([p]) => p === period)?.[1] ?? "").toLowerCase()} onDone={() => (editing = false)} />
    {:else}
      <p class="muted">Chargement du budget…</p>
    {/if}
  </section>
{/snippet}

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .toolbar { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; }
  .card { background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius); padding: 18px; display: flex; flex-direction: column; gap: 10px; min-width: 0; }
  .empty { align-items: flex-start; }
  h3 { font-size: 14px; font-weight: 600; margin: 0; }
  p { margin: 0; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  .error { color: var(--bad); margin: 0; }
  .pos { color: var(--good); }
  .neg { color: var(--bad); }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(190px, 100%), 1fr)); gap: 12px; }
  .kpi { gap: 2px; text-align: left; font: inherit; color: inherit; }
  .kpi b { font-size: 22px; font-variant-numeric: tabular-nums; }
  .linkcard { cursor: pointer; }
  .linkcard:hover:not(:disabled) { border-color: var(--accent); }
  .linkcard:disabled { cursor: default; }
  .grid2 { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 16px; align-items: start; }
  @media (max-width: 1000px) { .grid2 { grid-template-columns: minmax(0, 1fr); } }
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; flex-wrap: wrap; }
  .budget { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; font-size: 13px; }
  .budget li { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 2px 12px; align-items: baseline; }
  .budget li .progress { flex: 0 0 100%; }
  .budget li .num { display: inline-flex; gap: 4px; }
  .budget li .loan-split { flex: 1 1 auto; }
  .budget li .subs { flex: 0 0 100%; }
  .pace-grid { display: grid; grid-template-columns: minmax(180px, 240px) minmax(0, 1fr); gap: 16px; align-items: start; }
  @media (max-width: 900px) { .pace-grid { grid-template-columns: minmax(0, 1fr); } }
  .progress { height: 6px; background: var(--surface-3); border-radius: 3px; overflow: hidden; }
  .progress i { display: block; height: 100%; background: var(--accent); border-radius: 3px; }
  .progress i.over { background: var(--bad); }
  .progress i.near { background: var(--warn); }
  .budget li .left { flex: 0 0 100%; text-align: right; color: var(--text-secondary); margin-top: -2px; }
  .budget li .left.over { color: var(--bad); }
  .grid2.single { grid-template-columns: minmax(0, 1fr); }
  .progress.none i { background: var(--text-muted); opacity: 0.5; }
  .linklike { background: none; border: none; padding: 0; color: inherit; cursor: pointer; text-align: left; font: inherit; }
  .linklike.small { font-size: 12px; }
  .linklike:hover { color: var(--link); }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  td { padding: 5px 4px; border-bottom: 1px solid var(--border); vertical-align: middle; }
  tr:last-child td { border-bottom: none; }
  .num { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .label { max-width: 360px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  @media (max-width: 640px) { .label { max-width: none; white-space: normal; overflow-wrap: anywhere; } }
  .forecast .alert { display: flex; gap: 12px; align-items: center; justify-content: space-between; flex-wrap: wrap; font-size: 13px;
    background: color-mix(in srgb, var(--bad) 12%, transparent); border-radius: var(--radius-sm); padding: 8px 12px; }
  .fc-grid { display: grid; grid-template-columns: 220px minmax(0, 1fr); gap: 16px; align-items: center; }
  @media (max-width: 800px) { .fc-grid { grid-template-columns: minmax(0, 1fr); } }
  .fc-kpis { display: flex; flex-direction: column; gap: 10px; }
  .fc-kpis > div { display: flex; flex-direction: column; gap: 1px; }
  .fc-kpis b { font-size: 20px; font-variant-numeric: tabular-nums; }
  .nowrap { white-space: nowrap; }
  .small-btn { padding: 4px 10px; font-size: 12px; }
  summary { cursor: pointer; }
  .empty-actions { display: flex; gap: 8px; flex-wrap: wrap; margin-top: 10px; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .fc-grid { grid-template-columns: minmax(0, 1fr); }
  }
</style>
