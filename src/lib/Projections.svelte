<script lang="ts">
  import Help from "./Help.svelte";
  import { onMount, untrack } from "svelte";
  import { api, errorMessage, type AccountKind, type Assumption, type Position, type Projection, type RetirementMarker, type Scenario } from "./api";
  import Chart from "./Chart.svelte";
  import { INVESTMENT_KINDS, KIND_CATEGORY, KIND_LABELS, amountField, categoryColorVar, date, decimalField, money0, moneyCompact, parseAmount, parseDecimal, percent, shareOf } from "./format";
  import { cssVar } from "./theme.svelte";
  import { scopeValue } from "./scope.svelte";
  import { go, openTax } from "./nav.svelte";

  /** `fireTarget` : objectif d'indépendance financière, proposé comme objectif de scénario. */
  let {
    fireTarget = null,
    spendingCents = null,
    withdrawalRate = 0.04,
    version = 0,
  }: { fireTarget?: number | null; spendingCents?: number | null; withdrawalRate?: number; version?: number } = $props();
  /** Départs à la retraite prévus (Objectifs › Ma retraite). */
  let retirement = $state<RetirementMarker[]>([]);
  let referenceInflation = $state(0.02);
  let currentTmi = $state<number | null>(null);
  let currentTmiNotice = $state(false);

  let positions = $state<Position[]>([]);
  let defaults = $state<Record<string, Assumption>>({});
  let ceilings = $state<Partial<Record<AccountKind, number>>>({});
  let ratesAsOf = $state("");
  let scenarios = $state<Scenario[]>([]);
  let results = $state<Projection[]>([]);
  let current = $state(0);
  let real = $state(true);
  let error = $state("");
  let loading = $state(true);

  const ALL_KINDS = Object.keys(KIND_LABELS) as AccountKind[];
  const SCENARIO_COLORS = [1, 2, 3, 5, 7, 6].map((i) => `var(--series-${i})`);

  /** `reloading` : données changées ailleurs (synchro…), on garde les scénarios en cours d'édition. */
  async function loadContext(reloading: boolean) {
    try {
      const ctx = await api.projectionContext(scopeValue());
      positions = ctx.positions;
      defaults = ctx.defaults;
      ceilings = ctx.ceilings;
      ratesAsOf = ctx.rates_as_of;
      referenceInflation = ctx.reference_inflation;
      currentTmi = ctx.current_tmi;
      currentTmiNotice = ctx.current_tmi_from_notice;
      retirement = ctx.retirement;
      if (reloading) return;
      // Scénarios enregistrés avant l'ajout de ces réglages.
      scenarios = ctx.scenarios.map((x) => ({
        ...x,
        per_tmi: x.per_tmi ?? 0.11,
        per_deducted: x.per_deducted ?? true,
        overflow_kind: x.overflow_kind ?? "assurance_vie",
        usufruct_end_age: x.usufruct_end_age ?? 87,
        inflation_custom: x.inflation_custom ?? false,
      }));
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

  // Recalcul (rapide, en Rust) et sauvegarde différés à chaque modification.
  let runTimer: ReturnType<typeof setTimeout> | undefined;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    void version; // patrimoine changé : on recalcule
    const snapshot = JSON.parse(JSON.stringify(scenarios)) as Scenario[];
    if (snapshot.length === 0) return;
    clearTimeout(runTimer);
    runTimer = setTimeout(async () => {
      try {
        results = await api.runProjections(snapshot, scopeValue());
        error = "";
      } catch (e) {
        error = errorMessage(e);
      }
    }, 200);
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => api.saveScenarios(snapshot).catch(() => {}), 800);
  });

  const s = $derived(scenarios[current]);
  const r = $derived(results[current]);
  const pick = (p: { nominal: number[]; real: number[] }) => (real ? p.real : p.nominal);

  // Enveloppes affichées dans l'éditeur : détenues + celles qui reçoivent des versements.
  const editorKinds = $derived.by(() => {
    if (!s) return [] as AccountKind[];
    const set = new Set<AccountKind>(positions.map((p) => p.kind));
    for (const [k, v] of Object.entries(s.monthly)) if (v) set.add(k as AccountKind);
    for (const k of extraKinds) set.add(k);
    return ALL_KINDS.filter((k) => set.has(k));
  });
  let extraKinds = $state<AccountKind[]>([]);
  let addKind = $state<AccountKind | "">("");

  /** Valeur nette d'aujourd'hui (bien immobilier : moins le crédit restant). */
  const startValue = (k: AccountKind) =>
    positions.filter((p) => p.kind === k).reduce((a, p) => a + p.value_cents - (p.debt_by_year[0] ?? 0), 0);

  // Points d'attention sur la situation de départ.
  const unknownBasis = $derived(
    positions.filter((p) => p.invested_cents === null && INVESTMENT_KINDS.includes(p.kind) && p.kind !== "immobilier"),
  );
  const unknownAge = $derived(
    positions.filter((p) => p.age_years === null && ["pea", "pea_pme", "assurance_vie"].includes(p.kind)),
  );
  const capped = $derived(r ? r.by_kind.filter((k) => k.ceiling_year !== null) : []);
  const kindList = (ps: Position[]) => [...new Set(ps.map((p) => KIND_LABELS[p.kind]))].join(", ");

  /** Livrets indexés sur l'inflation (miroir de projection.rs). */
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
  function duplicate() {
    const copy: Scenario = JSON.parse(JSON.stringify(s));
    copy.id = newId();
    copy.name = `${s.name} (variante)`;
    scenarios.push(copy);
    current = scenarios.length - 1;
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
  /** Biens démembrés du périmètre (nue-propriété qui évolue avec l'âge de l'usufruitier). */
  const dismembered = $derived(positions.filter((p) => p.share_outlook));
  const dismemberedReunion = $derived.by(() => {
    const ages = dismembered.map((p) => p.share_outlook?.usufructuary_age).filter((a): a is number => a != null);
    if (!ages.length || !s) return null;
    return Math.ceil(Math.max(s.usufruct_end_age - Math.min(...ages), 5));
  });

  // Retraite de chaque personne : repère sur la courbe et revenu à cette date.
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
  /** Revenu à la retraite (euros d'aujourd'hui) : pensions déjà commencées + retrait du patrimoine médian. */
  const atRetirement = $derived.by(() => {
    if (!r || retirementMarks.length === 0) return null;
    const year = Math.max(...retirementMarks.map((m) => m.year));
    const k = year - thisYear;
    const wealth = r.years[Math.min(k, r.years.length - 1)].real[2];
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
    const contributed = r.years.map((p, i) =>
      real ? p.contributed / 100 / Math.pow(1 + s.inflation, i) : p.contributed / 100,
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
          return `<div style="min-width:220px"><div style="opacity:.7;margin-bottom:6px">${years[i]} · dans ${i} an${i > 1 ? "s" : ""}</div>${row("Optimiste (9 cas sur 10 en dessous)", p[4])}${row("Médiane", p[2], true)}${row("Prudent (9 cas sur 10 au-dessus)", p[0])}${row("Apports cumulés", contributed[i] * 100)}</div>`;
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
</script>

{#if loading}
  <div class="muted">Chargement…</div>
{:else if s}
  <div class="tabs">
    {#each scenarios as sc, i (sc.id)}
      <button class="tab" class:active={i === current} onclick={() => (current = i)}>
        <span class="dot" style:background={SCENARIO_COLORS[i % SCENARIO_COLORS.length]}></span>{sc.name}
      </button>
    {/each}
    <button class="btn ghost" onclick={duplicate} title="Créer une variante de ce scénario">+ Variante</button>
  </div>

  <div class="layout">
    <aside class="card editor">
      <label class="field">
        <span>Nom du scénario</span>
        <input class="input" bind:value={s.name} />
      </label>

      <div class="field">
        <span>Horizon : <strong>{s.horizon_years} ans</strong> ({thisYear + s.horizon_years})</span>
        <input type="range" min="1" max="40" bind:value={s.horizon_years} />
      </div>

      <div class="grid2">
        <div class="field">
          <span>Inflation annuelle</span>
          {#if s.inflation_custom}
            <div class="suffix"><input class="input num" inputmode="decimal" value={decimalField(s.inflation * 100)}
              oninput={(e) => { const v = parseDecimal(e.currentTarget.value); if (v !== null) s.inflation = v / 100; }} /><em>%</em></div>
            <button class="linkbtn small" onclick={() => { s.inflation_custom = false; s.inflation = referenceInflation; }}>
              revenir à l'hypothèse générale ({percent(referenceInflation).replace("+", "")})</button>
          {:else}
            <div class="ref num">{percent(s.inflation).replace("+", "")}
              <button class="linkbtn small" title="Hypothèse générale, modifiable dans Réglages › Préférences"
                onclick={() => (s.inflation_custom = true)}>changer pour ce scénario</button></div>
          {/if}
        </div>
        <label class="field">
          <span>Hausse annuelle versements</span>
          <div class="suffix"><input class="input num" inputmode="decimal" value={decimalField(s.contribution_growth * 100)}
            oninput={(e) => { const v = parseDecimal(e.currentTarget.value); if (v !== null) s.contribution_growth = v / 100; }} /><em>%</em></div>
        </label>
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

      <div class="section">
        <div class="section-head">
          <h4>Versements mensuels</h4>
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
            {#each ALL_KINDS.filter((k) => !editorKinds.includes(k)) as k}<option value={k}>{KIND_LABELS[k]}</option>{/each}
          </select>
        </div>
      </div>

      <details class="section">
        <summary><h4>Hypothèses de rendement</h4></summary>
        <p class="muted small">
          Rendement annuel moyen attendu, avant frais, et volatilité (amplitude des variations). Valeurs par défaut
          prudentes, modifiables. Plus la volatilité est forte, plus la médiane s'éloigne de la moyenne vers le bas :
          c'est l'effet des fortes baisses.
        </p>
        <p class="muted small">
          Livret A, LDDS, LEP et CEL suivent l'inflation du scénario{ratesAsOf ? ` (Livret A à 1,7 % depuis le ${date(ratesAsOf)})` : ""}.
          Un PEL garde le taux de son année d'ouverture. Les frais saisis dans la fiche de chaque compte sont déduits du rendement.
        </p>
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
          <span>Tranche d'imposition à la sortie du PER <Help topic="glossary.tmi" /></span>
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
            <span>Décès supposé de l'usufruitier à</span>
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

      {#if scenarios.length > 1}
        <button class="btn ghost danger" onclick={removeScenario}>
          {confirmDelete ? "Confirmer la suppression" : "Supprimer ce scénario"}
        </button>
      {/if}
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
                (plafond {money0(ceilings[k.kind] ?? 0)}) : {money0(k.redirected_cents)} versés à la place sur
                {KIND_LABELS[s.overflow_kind]}.
              </p>
            {/each}
          </div>
        </div>
      {/if}
      {#if r && last}
        <div class="kpis">
          <div class="card kpi">
            <div class="muted label">Patrimoine médian en {thisYear + s.horizon_years}</div>
            <div class="big num">{money0(pick(last)[2])}</div>
            <div class="muted small">{real ? "en euros d'aujourd'hui" : "en euros courants"}</div>
          </div>
          <div class="card kpi">
            <div class="muted label">Fourchette probable (8 cas sur 10)</div>
            <div class="mid num">{moneyCompact(pick(last)[0])} – {moneyCompact(pick(last)[4])}</div>
            <div class="muted small">dont {moneyCompact(real ? last.contributed / Math.pow(1 + s.inflation, s.horizon_years) : last.contributed)} d'apports</div>
          </div>
          <div class="card kpi">
            <div class="muted label">Médiane nette d'impôts <Help topic="glossary.mediane" /></div>
            <div class="mid num">{money0(real ? r.median_after_tax_real : r.median_after_tax_nominal)}</div>
            <div class="muted small">si tout était retiré (fiscalité 2026)</div>
          </div>
          {#if s.goal_cents}
            <div class="card kpi">
              <div class="muted label">Objectif {money0(s.goal_cents)}</div>
              <div class="mid num">{shareOf(r.goal_probability ?? 0)} de chances</div>
              <div class="gauge" role="img" aria-label="Probabilité d'atteindre l'objectif">
                <span style:width={`${Math.round((r.goal_probability ?? 0) * 100)}%`}></span>
              </div>
              <div class="muted small">
                {r.goal_year !== null ? `atteint vers ${thisYear + r.goal_year} (médiane)` : "non atteint dans le scénario médian"}
              </div>
            </div>
          {/if}
        </div>

        <div class="card">
          <div class="card-head">
            <h3>Évolution projetée</h3>
            <div class="seg">
              <button class:active={real} onclick={() => (real = true)}>Euros d'aujourd'hui</button>
              <button class:active={!real} onclick={() => (real = false)}>Euros courants</button>
            </div>
          </div>
          <Chart option={fanOption} height="320px" />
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
                <span class="muted small">{shareOf(withdrawalRate)} par an de {moneyCompact(a.wealth)}, sans l'épuiser</span></div>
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
            <table class="cmp clickable">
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

        <div class="card">
          <h3>Détail par enveloppe en {thisYear + s.horizon_years} <span class="muted small">(médiane, euros courants)</span></h3>
          <table class="cmp">
            <thead><tr><th>Enveloppe</th><th class="right">Aujourd'hui</th><th class="right">Versements</th><th class="right" title="Rendement moyen retenu, frais déduits">Rendement net</th><th class="right">Médiane</th><th class="right">Impôt estimé</th></tr></thead>
            <tbody>
              {#each r.by_kind as k}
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
            Simulation de {r.paths.toLocaleString("fr-FR")} trajectoires de marché ; l'impôt est calculé dans chacune.
            Fiscalité 2026 si tout est retiré : PEA 18,6 % après 5 ans (31,4 % avant) ; compte-titres, crypto et livrets
            bancaires 31,4 % ; PEL et CEL 30 % ; assurance vie 17,2 % + 7,5 % au-delà de 4 600 € de gains après 8 ans
            (30 % avant) ; PER : versements déduits imposés à ta tranche + 31,4 % sur les gains. Livrets réglementés
            exonérés, résidence principale supposée. L'immobilier est projeté valeur brute moins le crédit restant.
            * frais déduits. Ce sont des ordres de grandeur, pas un conseil en investissement.
          </p>
        </div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .linkbtn { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; text-align: left; }
  .linkbtn.small { font-size: 12px; }
  .ref { display: flex; gap: 10px; align-items: baseline; height: 36px; }
  .tabs { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; }
  .tab {
    display: inline-flex; align-items: center; gap: 8px;
    border: 1px solid var(--border); background: var(--surface-1);
    padding: 7px 14px; border-radius: 999px; cursor: pointer; color: var(--text-secondary);
  }
  .tab.active { background: var(--surface-3); color: var(--text-primary); border-color: var(--text-muted); }
  .layout { display: grid; grid-template-columns: 340px minmax(0, 1fr); gap: 16px; align-items: start; }
  .editor { display: flex; flex-direction: column; gap: 16px; position: sticky; top: 16px; max-height: calc(100vh - 140px); overflow-y: auto; }
  .grid2 { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
  .suffix { position: relative; }
  .suffix em { position: absolute; right: 12px; top: 50%; transform: translateY(-50%); font-style: normal; color: var(--text-muted); pointer-events: none; }
  .suffix .input { padding-right: 28px; }
  .suffix.small .input { height: 32px; line-height: 30px; }
  input[type="range"] { width: 100%; accent-color: var(--accent); }
  .section { display: flex; flex-direction: column; gap: 8px; border-top: 1px solid var(--border); padding-top: 14px; }
  .section-head { display: flex; justify-content: space-between; align-items: baseline; }
  h4 { margin: 0; font-size: 13px; font-weight: 600; display: inline; }
  summary { cursor: pointer; }
  .contrib { display: grid; grid-template-columns: auto 1fr 110px; gap: 10px; align-items: center; }
  .contrib.add { grid-template-columns: 1fr; }
  .contrib.add .input { height: 32px; line-height: 30px; font-size: 13px; }
  .kname { font-size: 13px; }
  .kname small { font-size: 12px; }
  .assump { display: grid; grid-template-columns: 1fr 86px 86px 28px; gap: 6px; align-items: center; }
  .tiny { padding: 2px 6px; }
  .results { display: flex; flex-direction: column; gap: 16px; min-width: 0; }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(210px, 1fr)); gap: 12px; }
  .kpi { padding: 16px; display: flex; flex-direction: column; gap: 4px; }
  .label { font-size: 12px; }
  .big { font-size: 26px; font-weight: 650; letter-spacing: -0.02em; }
  .mid { font-size: 18px; font-weight: 600; white-space: nowrap; }
  .small { font-size: 12px; }
  .card-head { display: flex; justify-content: space-between; align-items: center; margin-bottom: 8px; }
  h3 { font-size: 15px; margin-bottom: 8px; }
  .seg { display: flex; background: var(--surface-2); border-radius: var(--radius-sm); padding: 3px; gap: 2px; }
  .seg button { border: none; background: transparent; padding: 4px 10px; border-radius: 6px; cursor: pointer; color: var(--text-secondary); font-size: 12px; }
  .seg button.active { background: var(--surface-3); color: var(--text-primary); }
  .retire { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 12px; margin-top: 12px; padding-top: 12px; border-top: 1px solid var(--border); }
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
  .gauge { height: 4px; background: var(--surface-3); border-radius: 2px; overflow: hidden; margin: 2px 0 2px; }
  .gauge span { display: block; height: 100%; background: var(--accent); }
  .right, .cmp th.right { text-align: right; }
  .note { margin: 12px 0 0; line-height: 1.5; }
  p { margin: 0; }
</style>
