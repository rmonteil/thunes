<script lang="ts">
  import { cardsPhone } from "./cardsPhone";
  import Help from "./Help.svelte";
  import { GLOSSARY, HYPOTHESIS_HELP } from "./help";
  import { patchProfile } from "./profile";
  import { uses } from "./usages.svelte";
  import Seg from "./Seg.svelte";
  import Tabs from "./Tabs.svelte";
  import { onMount, untrack } from "svelte";
  import { api, errorMessage, type AccountKind, type Assumption, type Position, type Projection, type RetirementMarker, type Scenario } from "./api";
  import Chart from "./Chart.svelte";
  import { INVESTMENT_KINDS, KIND_CATEGORY, KIND_LABELS, amountField, categoryColorVar, date, decimalField, money0, moneyCompact, parseAmount, parseDecimal, percent, shareOf } from "./format";
  import { cssVar } from "./theme.svelte";
  import { scopeValue } from "./scope.svelte";
  import { go, openTax } from "./nav.svelte";

  /** `fireTarget`: financial independence target, suggested as a scenario target. */
  let {
    fireTarget = null,
    spendingCents = null,
    withdrawalRate = 0.04,
    version = 0,
  }: { fireTarget?: number | null; spendingCents?: number | null; withdrawalRate?: number; version?: number } = $props();
  /** Planned retirements (Objectifs › Ma retraite). */
  let retirement = $state<RetirementMarker[]>([]);
  let referenceInflation = $state(0.02);
  let currentTmi = $state<number | null>(null);
  let currentTmiNotice = $state(false);

  let positions = $state<Position[]>([]);
  let defaults = $state<Record<string, Assumption>>({});
  let ceilings = $state<Partial<Record<AccountKind, number>>>({});
  let ratesAsOf = $state("");
  let livretARate = $state(0);
  let scenarios = $state<Scenario[]>([]);
  let results = $state<Projection[]>([]);
  let current = $state(0);
  let real = $state(true);
  let error = $state("");
  let loading = $state(true);

  const ALL_KINDS = Object.keys(KIND_LABELS) as AccountKind[];
  /** Envelopes offered when adding: only those relevant to you ("Ce qui te concerne"). */
  const usefulKind = (k: AccountKind) => {
    if (k === "credit") return false;
    if (k === "crypto") return uses("crypto");
    if (k === "immobilier" || k === "scpi") return uses("immobilier") || uses("location");
    if (k === "epargne_salariale") return uses("salarie");
    if (["pea", "pea_pme", "cto", "assurance_vie", "per", "metaux"].includes(k)) return uses("placements") || uses("salarie");
    return true;
  };
  const SCENARIO_COLORS = [1, 2, 3, 5, 7, 6].map((i) => `var(--series-${i})`);

  /** `reloading`: data changed elsewhere (sync…), keep the scenarios being edited. */
  async function loadContext(reloading: boolean) {
    try {
      const ctx = await api.projectionContext(scopeValue());
      positions = ctx.positions;
      defaults = ctx.defaults;
      ceilings = ctx.ceilings;
      ratesAsOf = ctx.rates_as_of;
      livretARate = ctx.livret_a_rate;
      referenceInflation = ctx.reference_inflation;
      currentTmi = ctx.current_tmi;
      currentTmiNotice = ctx.current_tmi_from_notice;
      retirement = ctx.retirement;
      if (reloading) return;
      // Scenarios saved before these settings were added.
      scenarios = ctx.scenarios.map((x) => ({
        ...x,
        per_tmi: x.per_tmi ?? 0.11,
        per_deducted: x.per_deducted ?? true,
        overflow_kind: x.overflow_kind ?? "assurance_vie",
        usufruct_end_age: x.usufruct_end_age ?? 87,
        inflation_custom: false,
      }));
      savedJson = JSON.stringify(scenarios);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      loading = false;
    }
  }
  onMount(() => loadContext(false));
  let seenVersion = untrack(() => version);
  $effect(() => {
    if (version === seenVersion) return;
    seenVersion = version;
    loadContext(true);
  });

  // Recomputation (fast, in Rust) and saving deferred on each change.
  // The first computation starts right away; only changes wait for the
  // end of typing. Only what changed is saved: a pointless write
  // on every visit emptied the core's read cache (see the performance audit).
  let runTimer: ReturnType<typeof setTimeout> | undefined;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let savedJson = "";
  $effect(() => {
    void version; // net worth changed: recompute
    const json = JSON.stringify(scenarios);
    const snapshot = JSON.parse(json) as Scenario[];
    if (snapshot.length === 0) return;
    clearTimeout(runTimer);
    const run = async () => {
      try {
        results = await api.runProjections(snapshot, scopeValue());
        error = "";
      } catch (e) {
        error = errorMessage(e);
      }
    };
    if (untrack(() => results.length) === 0) run();
    else runTimer = setTimeout(run, 200);
    clearTimeout(saveTimer);
    if (json !== savedJson)
      saveTimer = setTimeout(() => {
        savedJson = json;
        api.saveScenarios(snapshot).catch(() => {});
      }, 800);
  });

  const s = $derived(scenarios[current]);
  const r = $derived(results[current]);
  const pick = (p: { nominal: number[]; real: number[] }) => (real ? p.real : p.nominal);

  // Envelopes shown in the editor: held + those receiving contributions.
  const editorKinds = $derived.by(() => {
    if (!s) return [] as AccountKind[];
    const set = new Set<AccountKind>(positions.map((p) => p.kind));
    for (const [k, v] of Object.entries(s.monthly)) if (v) set.add(k as AccountKind);
    for (const k of extraKinds) set.add(k);
    return ALL_KINDS.filter((k) => set.has(k));
  });
  let extraKinds = $state<AccountKind[]>([]);
  let addKind = $state<AccountKind | "">("");

  /** Today's net value (real estate: minus the outstanding loan). */
  const startValue = (k: AccountKind) =>
    positions.filter((p) => p.kind === k).reduce((a, p) => a + p.value_cents - (p.debt_by_year[0] ?? 0), 0);

  // Points of attention on the starting situation.
  const unknownBasis = $derived(
    positions.filter((p) => p.invested_cents === null && INVESTMENT_KINDS.includes(p.kind) && p.kind !== "immobilier"),
  );
  const unknownAge = $derived(
    positions.filter((p) => p.age_years === null && ["pea", "pea_pme", "assurance_vie"].includes(p.kind)),
  );
  const capped = $derived(r ? r.by_kind.filter((k) => k.ceiling_year !== null) : []);
  const kindList = (ps: Position[]) => [...new Set(ps.map((p) => KIND_LABELS[p.kind]))].join(", ");

  /** Inflation-indexed livrets (mirror of projection.rs). */
  function indexedRate(k: AccountKind, inflation: number): number | null {
    const la = Math.max(inflation - 0.003, 0.005);
    if (k === "livret_a" || k === "ldds" || k === "livret_jeune") return la;
    if (k === "lep") return Math.max(la + 0.005, inflation);
    if (k === "cel") return Math.round(((la * 2) / 3) * 400) / 400;
    return null;
  }
  const totalMonthly = $derived(s ? Object.values(s.monthly).reduce((a: number, b) => a + (b ?? 0), 0) : 0);

  function setMonthly(k: AccountKind, eurosValue: number) {
    s.monthly[k] = Math.max(0, Math.round((eurosValue || 0) * 100));
  }
  function assumption(k: AccountKind): Assumption {
    const custom = s.assumptions[k];
    if (custom) return custom;
    const d = defaults[k] ?? { annual_return: 0, volatility: 0 };
    const idx = indexedRate(k, s.inflation);
    return idx === null ? d : { ...d, annual_return: idx };
  }
  function setAssumption(k: AccountKind, field: keyof Assumption, pctValue: number) {
    s.assumptions[k] = { ...assumption(k), [field]: (pctValue || 0) / 100 };
  }
  function resetAssumption(k: AccountKind) {
    delete s.assumptions[k];
  }

  function newId() {
    return Math.random().toString(36).slice(2, 10);
  }
  /** Ready-made variants to compare a decision, in one click. */
  type Variant = "plus100" | "double" | "prudent" | "stop" | "copie";
  const VARIANTS: { value: Variant; label: string }[] = [
    { value: "plus100", label: "Verser 100 € de plus par mois" },
    { value: "double", label: "Verser deux fois plus" },
    { value: "prudent", label: "Marchés moins favorables (−2 points)" },
    { value: "stop", label: "Arrêter de verser" },
    { value: "copie", label: "Une copie à modifier" },
  ];
  function addVariant(v: Variant) {
    const copy: Scenario = JSON.parse(JSON.stringify(s));
    copy.id = newId();
    if (v === "plus100") {
      const [top] = Object.entries(copy.monthly).filter(([, c]) => (c ?? 0) > 0).sort((a, b) => (b[1] ?? 0) - (a[1] ?? 0));
      const k = (top?.[0] as AccountKind | undefined) ?? copy.overflow_kind;
      copy.monthly[k] = (copy.monthly[k] ?? 0) + 100_00;
      copy.name = "+100 € par mois";
    } else if (v === "double") {
      for (const k of Object.keys(copy.monthly) as AccountKind[]) copy.monthly[k] = (copy.monthly[k] ?? 0) * 2;
      copy.name = "Épargne doublée";
    } else if (v === "prudent") {
      for (const k of editorKinds) {
        const a = assumption(k);
        if (a.volatility > 0.02) copy.assumptions[k] = { ...a, annual_return: Math.max(0, a.annual_return - 0.02) };
      }
      copy.name = "Marchés moins favorables";
    } else if (v === "stop") {
      copy.monthly = {};
      copy.name = "Sans nouveaux versements";
    } else {
      copy.name = `${s.name} (copie)`;
    }
    scenarios.push(copy);
    current = scenarios.length - 1;
  }
  let variantPick = $state("");

  /** Inflation is a single assumption for the whole app: set here, applied everywhere. */
  async function setInflation(e: Event & { currentTarget: HTMLInputElement }) {
    const v = parseDecimal(e.currentTarget.value);
    if (v === null || v < -5 || v > 20) {
      e.currentTarget.value = decimalField(referenceInflation * 100);
      return;
    }
    referenceInflation = v / 100;
    for (const sc of scenarios) sc.inflation = referenceInflation;
    try {
      await patchProfile({ inflation: referenceInflation });
    } catch (err) {
      error = errorMessage(err);
    }
  }
  let confirmDelete = $state(false);
  function removeScenario() {
    if (scenarios.length <= 1) return;
    if (!confirmDelete) {
      confirmDelete = true;
      setTimeout(() => (confirmDelete = false), 4000);
      return;
    }
    confirmDelete = false;
    scenarios.splice(current, 1);
    current = Math.max(0, current - 1);
  }

  const tooltipBase = () => ({
    backgroundColor: cssVar("var(--surface-2)"),
    borderColor: cssVar("var(--border)"),
    textStyle: { color: cssVar("var(--text-primary)") },
  });
  const axis = () => ({
    axisLabel: { color: cssVar("var(--text-muted)") },
    axisLine: { lineStyle: { color: cssVar("var(--grid)") } },
  });
  const thisYear = new Date().getFullYear();
  /** Split-ownership (démembré) properties in scope (bare ownership that changes with the usufructuary's age). */
  const dismembered = $derived(positions.filter((p) => p.share_outlook));
  const dismemberedReunion = $derived.by(() => {
    const ages = dismembered.map((p) => p.share_outlook?.usufructuary_age).filter((a): a is number => a != null);
    if (!ages.length || !s) return null;
    return Math.ceil(Math.max(s.usufruct_end_age - Math.min(...ages), 5));
  });

  // Each person's retirement: marker on the curve and income at that date.
  const retirementMarks = $derived.by(() => {
    if (!r) return [];
    const last = thisYear + r.years.length - 1;
    const several = retirement.length > 1;
    return retirement
      .map((m) => ({ ...m, year: new Date(m.date + "T00:00:00").getFullYear() }))
      .filter((m) => m.year <= last)
      .map((m) => ({ ...m, label: several ? `Retraite de ${m.name}` : "Retraite" }));
  });
  const beyondHorizon = $derived(
    r ? retirement.filter((m) => new Date(m.date + "T00:00:00").getFullYear() > thisYear + r.years.length - 1) : [],
  );
  /** Retirement income (today's euros): pensions already started + withdrawal from the median net worth, main home left out. */
  const atRetirement = $derived.by(() => {
    if (!r || retirementMarks.length === 0) return null;
    const year = Math.max(...retirementMarks.map((m) => m.year));
    const k = year - thisYear;
    const wealth = r.years[Math.min(k, r.years.length - 1)].spendable_real;
    const pensions = retirement
      .filter((m) => new Date(m.date + "T00:00:00").getFullYear() <= year)
      .reduce((a, m) => a + m.monthly_net_cents, 0);
    const fromWealth = Math.max(0, (wealth * withdrawalRate) / 12);
    return { year, wealth, pensions, fromWealth, total: pensions + fromWealth };
  });

  const fanOption = $derived.by(() => {
    if (!r) return {};
    const years = r.years.map((p) => String(thisYear + p.year));
    const v = (i: number) => r.years.map((p) => pick(p)[i] / 100);
    const color = cssVar(SCENARIO_COLORS[current % SCENARIO_COLORS.length]);
    const contributed = r.years.map((p) =>
      // Each payment at its own date's prices: the starting net worth keeps its amount.
      real ? p.contributed_real / 100 : p.contributed / 100,
    );
    const band = (name: string, lo: number, hi: number, opacity: number, stack: string) => [
      { name: `${name}-bas`, type: "line", stack, data: v(lo), lineStyle: { opacity: 0 }, symbol: "none", tooltip: { show: false } },
      {
        name,
        type: "line",
        stack,
        data: v(hi).map((x, i) => x - v(lo)[i]),
        lineStyle: { opacity: 0 },
        symbol: "none",
        areaStyle: { color, opacity },
      },
    ];
    return {
      animation: false,
      grid: { left: 8, right: 16, top: 16, bottom: 8, containLabel: true },
      tooltip: {
        trigger: "axis",
        ...tooltipBase(),
        formatter: (ps: { dataIndex: number }[]) => {
          const i = ps[0]?.dataIndex ?? 0;
          const p = pick(r.years[i]);
          const row = (label: string, val: number, strong = false) =>
            `<div style="display:flex;justify-content:space-between;gap:16px"><span style="opacity:.75">${label}</span><span style="${strong ? "font-weight:600" : ""}">${money0(val)}</span></div>`;
          // What makes up the median: money put in, and what the investments earned on top.
          const paid = contributed[i] * 100;
          const fees = real ? r.years[i].fees_real : r.years[i].fees_nominal;
          const sep = `<div style="border-top:1px solid ${cssVar("var(--border)")};margin:6px 0"></div>`;
          return `<div style="min-width:240px"><div style="opacity:.7;margin-bottom:6px">${years[i]} · dans ${i} an${i > 1 ? "s" : ""}</div>${row("Optimiste (9 cas sur 10 en dessous)", p[4])}${row("Médiane", p[2], true)}${row("Prudent (9 cas sur 10 au-dessus)", p[0])}${sep}${row("dont départ et apports", paid)}${p[2] < paid ? row(real ? "Perte de pouvoir d'achat (médiane)" : "Perte (médiane)", paid - p[2]) : row(real ? "dont les gains, inflation déduite" : "dont les gains (médiane)", p[2] - paid)}${fees > 0 ? row("Frais payés d'ici là, gains perdus compris", fees) : ""}<div style="opacity:.6;margin-top:6px;font-size:11px">Clique pour le détail par enveloppe</div></div>`;
        },
      },
      xAxis: { type: "category", data: years, boundaryGap: false, ...axis() },
      yAxis: {
        type: "value",
        ...axis(),
        axisLabel: { color: cssVar("var(--text-muted)"), formatter: (x: number) => moneyCompact(x * 100) },
        splitLine: { lineStyle: { color: cssVar("var(--grid)") } },
      },
      series: [
        ...band("Fourchette 10–90 %", 0, 4, 0.14, "a"),
        ...band("Fourchette 25–75 %", 1, 3, 0.22, "b"),
        {
          name: "Médiane",
          type: "line",
          data: v(2),
          symbol: "none",
          lineStyle: { width: 2.5, color },
          markLine: retirementMarks.length
            ? {
                symbol: "none",
                silent: true,
                lineStyle: { type: "dashed", color: cssVar("var(--text-muted)") },
                label: { color: cssVar("var(--text-secondary)"), formatter: (p: { name: string }) => p.name },
                data: retirementMarks.map((m) => ({ xAxis: String(m.year), name: m.label })),
              }
            : undefined,
        },
        {
          name: "Apports",
          type: "line",
          data: contributed,
          symbol: "none",
          lineStyle: { width: 1.5, type: "dashed", color: cssVar("var(--text-muted)") },
        },
        ...(s.goal_cents && real
          ? [{
              name: "Objectif",
              type: "line",
              data: years.map(() => s.goal_cents! / 100),
              symbol: "none",
              lineStyle: { width: 1, type: "dotted", color: cssVar("var(--good)") },
            }]
          : []),
      ],
    };
  });

  const compareOption = $derived.by(() => {
    if (results.length < 2) return {};
    const maxYears = Math.max(...results.map((x) => x.years.length));
    const years = Array.from({ length: maxYears }, (_, i) => String(thisYear + i));
    return {
      animation: false,
      grid: { left: 8, right: 16, top: 16, bottom: 8, containLabel: true },
      tooltip: {
        trigger: "axis",
        ...tooltipBase(),
        valueFormatter: (x: number) => money0(x * 100),
      },
      xAxis: { type: "category", data: years, boundaryGap: false, ...axis() },
      yAxis: {
        type: "value",
        ...axis(),
        axisLabel: { color: cssVar("var(--text-muted)"), formatter: (x: number) => moneyCompact(x * 100) },
        splitLine: { lineStyle: { color: cssVar("var(--grid)") } },
      },
      series: results.map((res, i) => {
        const color = cssVar(SCENARIO_COLORS[i % SCENARIO_COLORS.length]);
        return {
          name: scenarios[i]?.name ?? `Scénario ${i + 1}`,
          type: "line",
          symbol: "none",
          lineStyle: { width: i === current ? 3 : 2, color },
          itemStyle: { color },
          data: res.years.map((p) => pick(p)[2] / 100),
        };
      }),
    };
  });

  const last = $derived(r ? r.years[r.years.length - 1] : null);

  // Clicking a year on the curve shows what makes up its amount (Kubera-style
  // detail) in the "by wrapper" card, which otherwise shows the horizon.
  let picked = $state<number | null>(null);
  let detailOpen = $state(false);
  let detailEl = $state<HTMLElement>();
  const detailIndex = $derived(r ? (picked !== null && picked < r.years.length ? picked : r.years.length - 1) : 0);
  const atHorizon = $derived(!r || detailIndex === r.years.length - 1);
  const detail = $derived.by(() => {
    if (!r) return null;
    const y = r.years[detailIndex];
    const outcome = (k: AccountKind) => r.by_kind.find((o) => o.kind === k);
    const calendarYear = thisYear + y.year;
    // Pensions already started that year (today's euros, as on Ma retraite).
    const pension = retirement
      .filter((m) => new Date(m.date + "T00:00:00").getFullYear() <= calendarYear)
      .reduce((a, m) => a + m.monthly_net_cents, 0);
    return {
      year: calendarYear,
      inYears: y.year,
      median: y.nominal[2],
      paid: y.contributed,
      fees: y.fees_nominal,
      tax: y.kinds.reduce((a, k) => a + k.tax_cents, 0),
      pension,
      rows: y.kinds.map((k) => ({ ...k, start_cents: outcome(k.kind)?.start_cents ?? 0, net_return: outcome(k.kind)?.net_return ?? 0, annual_fee: outcome(k.kind)?.annual_fee ?? 0 })),
    };
  });
  function pickYear(i: number) {
    if (!r) return;
    picked = Math.min(i, r.years.length - 1);
    detailOpen = true;
    setTimeout(() => detailEl?.scrollIntoView({ behavior: "smooth", block: "nearest" }), 0);
  }
  // Another scenario: back to its horizon.
  $effect(() => {
    void current;
    picked = null;
  });
</script>

{#if loading}
  <div class="muted">Chargement…</div>
{:else if s}
  <div class="tabs-row">
    <Tabs label="Scénarios" tabs={scenarios.map((sc, i) => ({ value: String(i), label: sc.name, dot: SCENARIO_COLORS[i % SCENARIO_COLORS.length] }))}
      value={String(current)} onchange={(v) => (current = Number(v))} />
    <select class="input variant" aria-label="Comparer avec une variante" bind:value={variantPick}
      onchange={() => { if (variantPick) addVariant(variantPick as Variant); variantPick = ""; }}>
      <option value="">+ Comparer avec…</option>
      {#each VARIANTS as v}<option value={v.value}>{v.label}</option>{/each}
    </select>
  </div>

  <div class="layout">
    <aside class="card editor">
      <div class="section">
        <div class="section-head">
          <h4><span class="step">1</span> Ce que tu verses chaque mois{#if s.id === "actuel"} <Help entry={{ text: "Au départ : ce que tu épargnes aujourd'hui (hors capital de crédit, déjà compté), sur le Livret A tant qu'il n'est pas plein, puis sur l'enveloppe choisie dans « Fiscalité et plafonds »." }} />{/if}</h4>
          <span class="muted num">{money0(totalMonthly)} / mois</span>
        </div>
        {#each editorKinds as k (k)}
          <div class="contrib">
            <span class="dot" style:background={categoryColorVar(KIND_CATEGORY[k])}></span>
            <span class="kname">{KIND_LABELS[k]}<small class="muted">{startValue(k) ? ` · ${money0(startValue(k))}` : ""}</small></span>
            <div class="suffix small"><input class="input num" inputmode="decimal" value={amountField(s.monthly[k] ?? 0)}
              onchange={(e) => { const c = parseAmount(e.currentTarget.value); e.currentTarget.setAttribute("aria-invalid", String(c === null)); if (c !== null) { setMonthly(k, c / 100); e.currentTarget.value = amountField(c); } }} /><em>€</em></div>
          </div>
        {/each}
        <div class="contrib add">
          <select class="input" bind:value={addKind} onchange={() => { if (addKind) { extraKinds.push(addKind); addKind = ""; } }}>
            <option value="">+ Ajouter une enveloppe…</option>
            {#each ALL_KINDS.filter((k) => !editorKinds.includes(k) && usefulKind(k)) as k}<option value={k}>{KIND_LABELS[k]}</option>{/each}
          </select>
        </div>
        <label class="field">
          <span>Hausse de tes versements chaque année <Help topic="proj.contribution_growth" /></span>
          <div class="suffix"><input class="input num" inputmode="decimal" value={decimalField(s.contribution_growth * 100)}
            oninput={(e) => { const v = parseDecimal(e.currentTarget.value); if (v !== null) s.contribution_growth = v / 100; }} /><em>%</em></div>
        </label>
      </div>

      <div class="section">
        <h4><span class="step">2</span> Jusqu'à quand, et pour quoi</h4>
        <div class="field">
          <span>Horizon : <strong>{s.horizon_years} ans</strong> ({thisYear + s.horizon_years})</span>
          <input type="range" min="1" max="40" bind:value={s.horizon_years} aria-label="Horizon en années" />
        </div>
        <label class="field">
          <span>Objectif de patrimoine (en euros d'aujourd'hui)</span>
          <div class="suffix"><input class="input num" inputmode="decimal" placeholder="Aucun"
            value={s.goal_cents ? amountField(s.goal_cents) : ""}
            onchange={(e) => { const c = parseAmount(e.currentTarget.value); e.currentTarget.setAttribute("aria-invalid", String(c === null)); if (c !== null) { s.goal_cents = c > 0 ? c : null; e.currentTarget.value = c > 0 ? amountField(c) : ""; } }} /><em>€</em></div>
          {#if fireTarget && s.goal_cents !== fireTarget}
            <button class="linkbtn small" onclick={() => (s.goal_cents = fireTarget)}>Viser l'indépendance financière ({moneyCompact(fireTarget)})</button>
          {/if}
        </label>
      </div>

      <details class="section">
        <summary><h4><span class="step">3</span> Hypothèses</h4><span class="muted small">inflation {percent(referenceInflation).replace("+", "")}, rendements</span></summary>
        <label class="field">
          <span>Inflation par an <Help entry={HYPOTHESIS_HELP.inflation_global} /></span>
          <div class="suffix"><input class="input num" inputmode="decimal" value={decimalField(referenceInflation * 100)} onchange={setInflation} /><em>%</em></div>
          <small class="muted">Vaut pour toute l'application : projections et indépendance financière.</small>
        </label>
        <p class="muted small">
          Rendement annuel moyen attendu, avant frais, et volatilité (amplitude des variations). Valeurs par défaut
          prudentes, modifiables. Livret A, LDDS, LEP et CEL suivent l'inflation{ratesAsOf ? ` (Livret A à ${percent(livretARate).replace("+", "")} depuis le ${date(ratesAsOf)})` : ""} ;
          un PEL garde le taux de son année d'ouverture ; les frais de chaque compte sont déduits.
        </p>
        <details class="more"><summary>Inflation et rendements</summary>
          <p>Les rendements sont donnés inflation comprise. Si tu montes l'inflation sans toucher aux rendements des actions et des fonds, leur gain réel baisse d'autant.</p>
          <p>Le Livret A est supposé à l'inflation moins 0,3 point, avec 0,5 % au minimum. La vraie formule fait la moyenne de l'inflation et des taux courts entre banques, deux fois par an.</p>
        </details>
        <p class="muted small">Actions, cryptos et SCPI peuvent faire perdre une partie de la somme, et les performances passées ne préjugent pas des performances futures.</p>
        <div class="assump head-row muted small"><span></span><span>Rendement <Help topic="glossary.rendement" /></span><span>Volatilité <Help topic="glossary.volatilite" /></span><span></span></div>
        {#each editorKinds as k (k)}
          {@const a = assumption(k)}
          <div class="assump">
            <span class="kname">{KIND_LABELS[k]}</span>
            <div class="suffix small"><input class="input num" inputmode="decimal" aria-label="Rendement {KIND_LABELS[k]}" value={decimalField(a.annual_return * 100)}
              oninput={(e) => { const v = parseDecimal(e.currentTarget.value); if (v !== null) setAssumption(k, "annual_return", v); }} /><em>%</em></div>
            <div class="suffix small"><input class="input num" inputmode="decimal" aria-label="Volatilité {KIND_LABELS[k]}" value={decimalField(a.volatility * 100, 1)}
              oninput={(e) => { const v = parseDecimal(e.currentTarget.value); if (v !== null && v >= 0) setAssumption(k, "volatility", v); }} /><em>%</em></div>
            <button class="btn ghost tiny" title="Revenir à la valeur par défaut" disabled={!s.assumptions[k]} onclick={() => resetAssumption(k)}>↺</button>
          </div>
        {/each}
      </details>

      <details class="section">
        <summary><h4>Fiscalité et plafonds</h4></summary>
        <label class="field">
          <span>Tranche d'imposition à la sortie du PER <Help entry={HYPOTHESIS_HELP.per_exit_tmi} /></span>
          <select class="input" value={String(s.per_tmi)} onchange={(e) => (s.per_tmi = +e.currentTarget.value)}>
            {#each [0, 0.11, 0.3, 0.41, 0.45] as t}<option value={String(t)}>{Math.round(t * 100)} %</option>{/each}
          </select>
          {#if currentTmi != null}
            <small class="muted">
              Ta tranche aujourd'hui : {Math.round(currentTmi * 100)} % ({currentTmiNotice ? "d'après ton avis d'impôt" : "estimée d'après tes revenus"}).
              À la retraite, les revenus baissent et la tranche aussi, le plus souvent.
              <button type="button" class="bridge" onclick={() => openTax()}>Mon impôt</button>
            </small>
          {/if}
        </label>
        <label class="check">
          <input type="checkbox" bind:checked={s.per_deducted} />
          <span>Versements PER déduits de mes revenus (ils seront imposés à la sortie)</span>
        </label>
        <label class="field">
          <span>Une fois un plafond atteint (Livret A, LDDS, LEP, PEA…), verser le surplus sur</span>
          <select class="input" bind:value={s.overflow_kind}>
            {#each ALL_KINDS.filter((k) => !ceilings[k] && k !== "credit") as k}<option value={k}>{KIND_LABELS[k]}</option>{/each}
          </select>
        </label>
        {#if dismembered.length}
          <label class="field">
            <span>Décès supposé de l'usufruitier à <Help topic="proj.usufruct_end" /></span>
            <div class="suffix"><input class="input num" inputmode="numeric" value={s.usufruct_end_age}
              onchange={(e) => { const v = parseDecimal(e.currentTarget.value); if (v !== null && v >= 60 && v <= 110) s.usufruct_end_age = Math.round(v); else e.currentTarget.value = String(s.usufruct_end_age); }} /><em>ans</em></div>
          </label>
          <p class="muted small">
            Ta nue-propriété grandit à chaque tranche d'âge de l'usufruitier (barème fiscal), puis devient pleine
            propriété à son décès, sans droits. Par défaut 87 ans, l'espérance de vie moyenne à 65 ans (Insee).
            {#if dismemberedReunion !== null}Ici : pleine propriété vers {thisYear + dismemberedReunion}.{/if}
          </p>
        {/if}
      </details>

      <details class="section">
        <summary><h4>Ce scénario</h4><span class="muted small">{s.name}</span></summary>
        <label class="field">
          <span>Nom du scénario</span>
          <input class="input" bind:value={s.name} />
        </label>
        {#if scenarios.length > 1}
          <button class="btn ghost danger" onclick={removeScenario}>
            {confirmDelete ? "Confirmer la suppression" : "Supprimer ce scénario"}
          </button>
        {/if}
      </details>
    </aside>

    <div class="results">
      {#if error}<p class="error">{error}</p>{/if}
      {#if unknownBasis.length || unknownAge.length || capped.length}
        <div class="callout warn">
          <span class="icon" aria-hidden="true">⚠</span>
          <div class="warn-list">
            {#if unknownBasis.length}
              <p>
                <strong>Montant versé inconnu</strong> pour {kindList(unknownBasis)} : la plus-value déjà acquise n'est pas
                taxée dans la simulation, l'impôt est donc sous-estimé. Renseigne le versé dans le compte.
              </p>
            {/if}
            {#if unknownAge.length}
              <p>
                <strong>Date d'ouverture inconnue</strong> pour {kindList(unknownAge)} : on suppose le compte ouvert
                aujourd'hui, donc soumis à la flat tax <Help topic="glossary.flat_tax" /> s'il a moins de 5 ans (PEA) ou 8 ans (assurance vie) à l'horizon.
                <button class="linkbtn" onclick={() => go("patrimoine", "comptes")}>Indique-la dans la fiche du compte (Patrimoine › Mes comptes)</button>.
              </p>
            {/if}
            {#each capped as k}
              <p>
                <strong>{KIND_LABELS[k.kind]} plein vers {thisYear + (k.ceiling_year ?? 0)}</strong>
                (plafond {money0(ceilings[k.kind] ?? 0)} par personne) : {money0(k.redirected_cents)} versés à la place sur
                {KIND_LABELS[s.overflow_kind]}.
              </p>
            {/each}
          </div>
        </div>
      {/if}
      {#if r && last}
        <!-- The answer first, in one sentence; the details unfold further down. -->
        <div class="card answer">
          <p class="lead">
            En <b>{thisYear + s.horizon_years}</b>, ton patrimoine vaudrait environ <b class="num">{money0(pick(last)[2])}</b>
            {real ? "d'aujourd'hui" : "(euros courants)"}, entre {moneyCompact(pick(last)[0])} et {moneyCompact(pick(last)[4])} dans 8 cas sur 10. <Help topic="glossary.mediane" />
          </p>
          <p class="muted small">Dont {moneyCompact(r.years[0].contributed)} de patrimoine de départ et {moneyCompact((real ? last.contributed_real : last.contributed) - r.years[0].contributed)} de versements{last.contributed - r.years[0].contributed - r.by_kind.reduce((a, k) => a + k.contributed_cents, 0) > 100 ? " et de crédit remboursé" : ""}.
            Après impôts, si tout était retiré : {money0(real ? r.median_after_tax_real : r.median_after_tax_nominal)} (règles fiscales d'aujourd'hui).</p>
          {#if s.goal_cents}
            <div class="goal">
              <span>Objectif {money0(s.goal_cents)} : <b>{shareOf(r.goal_probability ?? 0)} de chances</b>
                <span class="muted small">· {r.goal_year !== null ? `atteint vers ${thisYear + r.goal_year} dans le cas médian` : "pas atteint dans le cas médian"}</span></span>
              <div class="gauge" role="img" aria-label="Probabilité d'atteindre l'objectif"><span style:width={`${Math.round((r.goal_probability ?? 0) * 100)}%`}></span></div>
            </div>
          {/if}
        </div>

        <div class="card">
          <div class="card-head">
            <h3>Évolution projetée</h3>
            <Seg small label="Unité" options={[{ value: "reel", label: "Euros d'aujourd'hui" }, { value: "courant", label: "Euros courants" }]}
              value={real ? "reel" : "courant"} onchange={(v) => (real = v === "reel")} />
          </div>
          <Chart option={fanOption} height="320px" onAxisClick={pickYear} />
          <div class="legend">
            <span><i class="sw" style:background={SCENARIO_COLORS[current % SCENARIO_COLORS.length]}></i>Médiane</span>
            <span><i class="sw band" style:background={SCENARIO_COLORS[current % SCENARIO_COLORS.length]}></i>1 chance sur 2 / 8 chances sur 10 <Help topic="glossary.montecarlo" /></span>
            <span><i class="sw dash"></i>Apports cumulés</span>
            {#if s.goal_cents && real}<span><i class="sw goal"></i>Objectif</span>{/if}
            {#if retirementMarks.length}<span><i class="sw dash"></i>Départ à la retraite</span>{/if}
          </div>
          {#if atRetirement}
            {@const a = atRetirement}
            <div class="retire">
              <div><span class="muted small">À la retraite, en {a.year}</span><b class="num">{money0(a.total)} / mois</b>
                <span class="muted small">en euros d'aujourd'hui, avant impôt{spendingCents ? ` · ${shareOf(a.total / (spendingCents / 12))} de tes dépenses actuelles` : ""}</span></div>
              <div><span class="muted small">Retraite obligatoire</span><b class="num">{money0(a.pensions)}</b>
                <span class="muted small">nets par mois · <button class="bridge" onclick={() => go("objectifs", "retraite")}>détail</button></span></div>
              <div><span class="muted small">Tiré du patrimoine médian</span><b class="num">{money0(a.fromWealth)}</b>
                <span class="muted small">{shareOf(withdrawalRate)} par an de {moneyCompact(a.wealth)}, hors résidence principale et avant impôt <Help entry={HYPOTHESIS_HELP.withdrawal_rate} /></span></div>
            </div>
          {/if}
          {#if beyondHorizon.length}
            <p class="muted small">{beyondHorizon.map((m) => (retirement.length > 1 ? `${m.name} part` : "Ton départ est prévu") + ` en ${new Date(m.date + "T00:00:00").getFullYear()}`).join(", ")} :
              <button class="bridge" onclick={() => (s.horizon_years = Math.min(60, Math.max(...beyondHorizon.map((m) => new Date(m.date + "T00:00:00").getFullYear())) - thisYear + 1))}>allonger l'horizon jusque-là</button>
              pour voir ton revenu à la retraite.</p>
          {/if}
        </div>

        {#if results.length > 1}
          <div class="card">
            <h3>Comparaison des scénarios (médianes)</h3>
            <Chart option={compareOption} height="240px" />
            <table class="cmp clickable" use:cardsPhone>
              <thead><tr><th>Scénario</th><th class="right">Versements</th><th class="right">Médiane {real ? "(€ d'aujourd'hui)" : ""}</th><th class="right">Nette d'impôts</th>{#if scenarios.some((x) => x.goal_cents)}<th class="right">Objectif</th>{/if}</tr></thead>
              <tbody>
                {#each results as res, i}
                  {@const sc = scenarios[i]}
                  {@const end = res.years[res.years.length - 1]}
                  <tr class:active={i === current} onclick={() => (current = i)}>
                    <td><span class="dot" style:background={SCENARIO_COLORS[i % SCENARIO_COLORS.length]}></span> {sc?.name} <span class="muted">· {sc?.horizon_years} ans</span></td>
                    <td class="right num">{money0(Object.values(sc?.monthly ?? {}).reduce((a: number, b) => a + (b ?? 0), 0))}/mois</td>
                    <td class="right num">{money0(pick(end)[2])}</td>
                    <td class="right num">{money0(real ? res.median_after_tax_real : res.median_after_tax_nominal)}</td>
                    {#if scenarios.some((x) => x.goal_cents)}<td class="right num">{res.goal_probability !== null ? shareOf(res.goal_probability) : "—"}</td>{/if}
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}

        <details class="card fold-detail" bind:open={detailOpen} bind:this={detailEl}>
          <summary><h3>{atHorizon ? "Détail par enveloppe et fiscalité" : `Détail de ${detail?.year}`} <span class="muted small">{atHorizon ? `en ${thisYear + s.horizon_years}` : `dans ${detail?.inYears} an${(detail?.inYears ?? 0) > 1 ? "s" : ""}`}, médiane, euros courants</span></h3></summary>
          {#if detail}
            <div class="year-pick">
              <label class="small muted" for="detail-year">Année</label>
              <select id="detail-year" class="input" value={detailIndex} onchange={(e) => (picked = Number(e.currentTarget.value))}>
                {#each r.years as y, i}<option value={i}>{thisYear + y.year}{i === r.years.length - 1 ? " (horizon)" : ""}</option>{/each}
              </select>
              {#if !atHorizon}<button class="linkbtn small" onclick={() => (picked = null)}>Revenir à l'horizon</button>{/if}
              <span class="muted small hint">ou clique sur une année de la courbe</span>
            </div>
            <div class="year-sum">
              <div><span class="muted small">Médiane</span><b class="num">{money0(detail.median)}</b></div>
              <div><span class="muted small">dont départ et apports</span><b class="num">{money0(detail.paid)}</b></div>
              <div><span class="muted small">{detail.median < detail.paid ? "perte" : "dont les gains"}</span><b class="num">{money0(Math.abs(detail.median - detail.paid))}</b></div>
              {#if detail.fees > 0}<div><span class="muted small">Frais payés d'ici là</span><b class="num">{money0(detail.fees)}</b><span class="muted small">gains perdus compris</span></div>{/if}
              {#if detail.tax > 0}<div><span class="muted small">Impôt si tout est retiré</span><b class="num">{money0(detail.tax)}</b></div>{/if}
              {#if detail.pension > 0}<div><span class="muted small">Retraite obligatoire</span><b class="num">{money0(detail.pension)} / mois</b><span class="muted small">nets, euros d'aujourd'hui</span></div>{/if}
            </div>
          {/if}
          <table class="cmp" use:cardsPhone>
            <thead><tr><th>Enveloppe</th><th class="right">Aujourd'hui</th><th class="right">Versements{atHorizon ? "" : " d'ici là"}</th><th class="right" title="Rendement moyen retenu, frais déduits">Rendement net</th><th class="right">Médiane <Help entry={GLOSSARY.mediane_volatile} /></th><th class="right">Impôt estimé</th></tr></thead>
            <tbody>
              {#each detail?.rows ?? [] as k}
                <tr>
                  <td><span class="dot" style:background={categoryColorVar(KIND_CATEGORY[k.kind])}></span> {KIND_LABELS[k.kind]}</td>
                  <td class="right num">{money0(k.start_cents)}</td>
                  <td class="right num">{money0(k.contributed_cents)}</td>
                  <td class="right num muted" title={k.annual_fee ? `frais ${percent(k.annual_fee).replace("+", "")} / an déduits` : ""}>
                    {(k.net_return * 100).toLocaleString("fr-FR", { maximumFractionDigits: 2 })} %{k.annual_fee ? "*" : ""}
                  </td>
                  <td class="right num">{money0(k.median_cents)}</td>
                  <td class="right num muted">{k.tax_cents ? money0(k.tax_cents) : "—"}</td>
                </tr>
              {/each}
            </tbody>
          </table>
          <p class="muted small note">
            Simulation de {r.paths.toLocaleString("fr-FR")} trajectoires de marché. La médiane de chaque enveloppe est calculée à part :
            leur somme n'est pas exactement la médiane du total. L'impôt est estimé sur la médiane, comme si tout était retiré cette année-là.
            L'immobilier est projeté valeur brute moins le crédit restant. * frais déduits.
          </p>
          <p class="muted small note">Impôt retenu si tout est retiré, règles d'aujourd'hui :</p>
          <ul class="muted small rules">
            <li>PEA : 18,6 % après 5 ans, 31,4 % avant.</li>
            <li>Compte-titres, crypto, livrets bancaires : 31,4 %.</li>
            <li>PEL et CEL : 30 %, même ouverts avant 2018.</li>
            <li>Assurance vie : 30 % avant 8 ans. Après, 17,2 %, plus 7,5 % sur les gains au-delà de 4 600 € (9 200 € en imposition commune) ; 12,8 % pour la part des versements au-delà de 150 000 €, tous tes contrats comptés ensemble.</li>
            <li>Or et métaux précieux : 11,5 % du prix, ou 36,2 % de la plus-value (moins 5 % par an après 2 ans) si c'est moins. Taux de 36,2 % à confirmer.</li>
            <li>PER retiré en une fois : versements déduits imposés au barème, tranche après tranche, plus 31,4 % sur les gains.</li>
            <li>Livrets réglementés et résidence principale : exonérés. Autre bien immobilier : plus-value comme sur sa fiche, selon les années de détention.</li>
          </ul>
          <p class="muted small note">Ce sont des ordres de grandeur, pas un conseil en investissement.</p>
        </details>
      {/if}
    </div>
  </div>
{/if}

<style>
  .linkbtn { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; text-align: left; }
  .answer { display: flex; flex-direction: column; gap: 6px; }
  .answer .lead { font-size: 17px; line-height: 1.5; margin: 0; }
  .answer p { margin: 0; }
  .answer .goal { display: flex; flex-direction: column; gap: 4px; margin-top: 6px; font-size: 14px; }
  .step { display: inline-flex; width: 20px; height: 20px; border-radius: 50%; background: var(--accent-fill); color: #fff; font-size: 12px; align-items: center; justify-content: center; margin-right: 6px; }
  .variant { width: auto; max-width: 280px; }
  .fold-detail summary { cursor: pointer; list-style: none; }
  .year-pick { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin-bottom: 10px; }
  .year-pick select { width: auto; }
  .year-sum { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(150px, 100%), 1fr)); gap: 12px; margin-bottom: 12px; padding-bottom: 12px; border-bottom: 1px solid var(--border); }
  .year-sum div { display: flex; flex-direction: column; gap: 2px; }
  .year-sum b { font-size: 16px; }
  .fold-detail summary::-webkit-details-marker { display: none; }
  .fold-detail summary h3::before { content: "▸ "; color: var(--text-secondary); font-size: 12px; }
  .fold-detail[open] summary h3::before { content: "▾ "; }
  .fold-detail[open] summary { margin-bottom: 10px; }
  .linkbtn.small { font-size: 12px; }
  .layout { display: grid; grid-template-columns: 340px minmax(0, 1fr); gap: 16px; align-items: start; }
  .editor { display: flex; flex-direction: column; gap: 16px; position: sticky; top: 16px; max-height: calc(100vh - 140px); overflow-y: auto; }
  .suffix { position: relative; }
  .suffix em { position: absolute; right: 12px; top: 50%; transform: translateY(-50%); font-style: normal; color: var(--text-muted); pointer-events: none; }
  .suffix .input { padding-right: 28px; }
  .suffix.small .input { height: 32px; line-height: 30px; }
  input[type="range"] { width: 100%; accent-color: var(--accent); }
  .section { display: flex; flex-direction: column; gap: 8px; border-top: 1px solid var(--border); padding-top: 14px; }
  .section-head { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; }
  .section-head .num { white-space: nowrap; font-size: 13px; }
  .editor > .section:first-child { border-top: none; padding-top: 0; }
  h4 { margin: 0; font-size: 13px; font-weight: 600; display: inline; }
  summary { cursor: pointer; }
  details.section summary { display: flex; gap: 8px; align-items: baseline; flex-wrap: wrap; }
  .section .field { display: flex; flex-direction: column; gap: 4px; font-size: 13px; }
  .contrib { display: grid; grid-template-columns: auto minmax(0, 1fr) 110px; gap: 10px; align-items: center; }
  .contrib.add { grid-template-columns: minmax(0, 1fr); }
  .contrib.add .input { height: 32px; line-height: 30px; font-size: 13px; }
  .kname { font-size: 13px; }
  .kname small { font-size: 12px; }
  .assump { display: grid; grid-template-columns: minmax(0, 1fr) 86px 86px 28px; gap: 6px; align-items: center; }
  .tiny { padding: 2px 6px; }
  .results { display: flex; flex-direction: column; gap: 16px; min-width: 0; }
  .small { font-size: 12px; }
  .card-head { display: flex; justify-content: space-between; align-items: center; margin-bottom: 8px; }
  h3 { font-size: 15px; margin-bottom: 8px; }
  .retire { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(180px, 100%), 1fr)); gap: 12px; margin-top: 12px; padding-top: 12px; border-top: 1px solid var(--border); }
  .retire div { display: flex; flex-direction: column; gap: 2px; }
  .retire b { font-size: 17px; }
  .legend { display: flex; gap: 16px; flex-wrap: wrap; font-size: 12px; color: var(--text-secondary); margin-top: 8px; }
  .legend span { display: inline-flex; align-items: center; gap: 6px; }
  .sw { display: inline-block; width: 14px; height: 3px; border-radius: 2px; }
  .sw.band { height: 10px; opacity: 0.35; }
  .sw.dash { border-top: 2px dashed var(--text-muted); height: 0; }
  .sw.goal { border-top: 2px dotted var(--good); height: 0; }
  .cmp { width: 100%; border-collapse: collapse; margin-top: 8px; }
  .cmp th { text-align: left; font-weight: 500; font-size: 12px; color: var(--text-muted); padding: 8px; border-bottom: 1px solid var(--border); }
  .cmp td { padding: 9px 8px; border-bottom: 1px solid var(--border); }
  .cmp tbody tr:last-child td { border-bottom: none; }
  .cmp tr.active td { background: var(--surface-2); }
  .cmp tbody tr { cursor: default; }
  .cmp tbody tr[onclick], .cmp.clickable tbody tr { cursor: pointer; }
  .check { display: flex; gap: 8px; align-items: flex-start; font-size: 13px; color: var(--text-secondary); }
  .check input { margin-top: 3px; accent-color: var(--accent); }
  .warn-list { display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
  .gauge { height: 6px; background: var(--surface-3); border-radius: 2px; overflow: hidden; margin: 2px 0 2px; }
  .gauge span { display: block; height: 100%; background: var(--accent); }
  .right, .cmp th.right { text-align: right; }
  .note { margin: 12px 0 0; line-height: 1.5; }
  .rules { margin: 4px 0 0; padding-left: 18px; line-height: 1.5; }
  p { margin: 0; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 1000px) {
    .layout { grid-template-columns: minmax(0, 1fr); }
    .editor { position: static; max-height: none; overflow: visible; }
  }
</style>
