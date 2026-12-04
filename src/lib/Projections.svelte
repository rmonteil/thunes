<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorMessage, type AccountKind, type Assumption, type Position, type Projection, type Scenario } from "./api";
  import Chart from "./Chart.svelte";
  import { KIND_CATEGORY, KIND_LABELS, categoryColorVar, money0, moneyCompact, shareOf } from "./format";
  import { cssVar } from "./theme";
  import { scopeValue } from "./scope.svelte";

  let positions = $state<Position[]>([]);
  let defaults = $state<Record<string, Assumption>>({});
  let scenarios = $state<Scenario[]>([]);
  let results = $state<Projection[]>([]);
  let current = $state(0);
  let real = $state(true);
  let error = $state("");
  let loading = $state(true);

  const ALL_KINDS = Object.keys(KIND_LABELS) as AccountKind[];
  const SCENARIO_COLORS = [1, 2, 3, 5, 7, 6].map((i) => `var(--series-${i})`);

  onMount(async () => {
    try {
      const ctx = await api.projectionContext(scopeValue());
      positions = ctx.positions;
      defaults = ctx.defaults;
      scenarios = ctx.scenarios;
    } catch (e) {
      error = errorMessage(e);
    } finally {
      loading = false;
    }
  });

  // Recalcul (rapide, en Rust) et sauvegarde différés à chaque modification.
  let runTimer: ReturnType<typeof setTimeout> | undefined;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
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

  const startValue = (k: AccountKind) => positions.find((p) => p.kind === k)?.value_cents ?? 0;
  const totalMonthly = $derived(s ? Object.values(s.monthly).reduce((a: number, b) => a + (b ?? 0), 0) : 0);

  function euros(cents: number | null | undefined) {
    return cents ? Math.round(cents / 100) : 0;
  }
  function setMonthly(k: AccountKind, eurosValue: number) {
    s.monthly[k] = Math.max(0, Math.round((eurosValue || 0) * 100));
  }
  function assumption(k: AccountKind): Assumption {
    return s.assumptions[k] ?? defaults[k] ?? { annual_return: 0, volatility: 0 };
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
  function removeScenario() {
    if (scenarios.length <= 1) return;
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
        { name: "Médiane", type: "line", data: v(2), symbol: "none", lineStyle: { width: 2.5, color } },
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
        <label class="field">
          <span>Inflation annuelle</span>
          <div class="suffix"><input class="input num" type="number" step="0.1" value={+(s.inflation * 100).toFixed(2)}
            oninput={(e) => (s.inflation = (+e.currentTarget.value || 0) / 100)} /><em>%</em></div>
        </label>
        <label class="field">
          <span>Hausse annuelle versements</span>
          <div class="suffix"><input class="input num" type="number" step="0.5" value={+(s.contribution_growth * 100).toFixed(2)}
            oninput={(e) => (s.contribution_growth = (+e.currentTarget.value || 0) / 100)} /><em>%</em></div>
        </label>
      </div>

      <label class="field">
        <span>Objectif de patrimoine (en euros d'aujourd'hui)</span>
        <div class="suffix"><input class="input num" type="number" step="1000" min="0" placeholder="Aucun"
          value={s.goal_cents ? s.goal_cents / 100 : ""}
          oninput={(e) => { const v = +e.currentTarget.value; s.goal_cents = v > 0 ? Math.round(v * 100) : null; }} /><em>€</em></div>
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
            <div class="suffix small"><input class="input num" type="number" min="0" step="50" value={euros(s.monthly[k])}
              oninput={(e) => setMonthly(k, +e.currentTarget.value)} /><em>€</em></div>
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
        <p class="muted small">Rendement annuel moyen attendu et volatilité (amplitude des variations). Valeurs par défaut prudentes, modifiables. Plus la volatilité est forte, plus la médiane s'éloigne de la moyenne vers le bas : c'est l'effet des fortes baisses.</p>
        <div class="assump head-row muted small"><span></span><span>Rendement</span><span>Volatilité</span><span></span></div>
        {#each editorKinds as k (k)}
          {@const a = assumption(k)}
          <div class="assump">
            <span class="kname">{KIND_LABELS[k]}</span>
            <div class="suffix small"><input class="input num" type="number" step="0.5" value={+(a.annual_return * 100).toFixed(2)}
              oninput={(e) => setAssumption(k, "annual_return", +e.currentTarget.value)} /><em>%</em></div>
            <div class="suffix small"><input class="input num" type="number" step="1" min="0" value={+(a.volatility * 100).toFixed(1)}
              oninput={(e) => setAssumption(k, "volatility", +e.currentTarget.value)} /><em>%</em></div>
            <button class="btn ghost tiny" title="Revenir à la valeur par défaut" disabled={!s.assumptions[k]} onclick={() => resetAssumption(k)}>↺</button>
          </div>
        {/each}
      </details>

      {#if scenarios.length > 1}
        <button class="btn ghost danger" onclick={removeScenario}>Supprimer ce scénario</button>
      {/if}
    </aside>

    <div class="results">
      {#if error}<p class="error">{error}</p>{/if}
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
            <div class="muted small">dont {money0(real ? last.contributed / Math.pow(1 + s.inflation, s.horizon_years) : last.contributed)} d'apports</div>
          </div>
          <div class="card kpi">
            <div class="muted label">Médiane nette d'impôts</div>
            <div class="mid num">{money0(real ? r.median_after_tax_real : r.median_after_tax_nominal)}</div>
            <div class="muted small">si tout était retiré (fiscalité 2026)</div>
          </div>
          {#if s.goal_cents}
            <div class="card kpi">
              <div class="muted label">Objectif {money0(s.goal_cents)}</div>
              <div class="mid num" class:up={(r.goal_probability ?? 0) >= 0.7} class:down={(r.goal_probability ?? 0) < 0.4}>
                {shareOf(r.goal_probability ?? 0)} de chances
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
            <span><i class="sw band" style:background={SCENARIO_COLORS[current % SCENARIO_COLORS.length]}></i>1 chance sur 2 / 8 chances sur 10</span>
            <span><i class="sw dash"></i>Apports cumulés</span>
            {#if s.goal_cents && real}<span><i class="sw goal"></i>Objectif</span>{/if}
          </div>
        </div>

        {#if results.length > 1}
          <div class="card">
            <h3>Comparaison des scénarios (médianes)</h3>
            <Chart option={compareOption} height="240px" />
            <table class="cmp">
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
            <thead><tr><th>Enveloppe</th><th class="right">Aujourd'hui</th><th class="right">Versements</th><th class="right">Médiane</th><th class="right">Impôt estimé</th></tr></thead>
            <tbody>
              {#each r.by_kind as k}
                <tr>
                  <td><span class="dot" style:background={categoryColorVar(KIND_CATEGORY[k.kind])}></span> {KIND_LABELS[k.kind]}</td>
                  <td class="right num">{money0(k.start_cents)}</td>
                  <td class="right num">{money0(k.contributed_cents)}</td>
                  <td class="right num">{money0(k.median_cents)}</td>
                  <td class="right num muted">{k.tax_cents ? money0(k.tax_cents) : "—"}</td>
                </tr>
              {/each}
            </tbody>
          </table>
          <p class="muted small note">
            Simulation de {r.paths.toLocaleString("fr-FR")} trajectoires de marché. Fiscalité à la sortie : PEA 18,6 % (après 5 ans),
            compte-titres, crypto et PER 31,4 %, assurance vie 17,2 % + 7,5 % au-delà de 4 600 € de gains (après 8 ans), livrets
            exonérés. Ce sont des ordres de grandeur, pas un conseil en investissement.
          </p>
        </div>
      {/if}
    </div>
  </div>
{/if}

<style>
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
  .kname small { font-size: 11px; }
  .assump { display: grid; grid-template-columns: 1fr 86px 86px 28px; gap: 6px; align-items: center; }
  .tiny { padding: 2px 6px; }
  .results { display: flex; flex-direction: column; gap: 16px; min-width: 0; }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(190px, 1fr)); gap: 12px; }
  .kpi { padding: 16px; display: flex; flex-direction: column; gap: 4px; }
  .label { font-size: 12px; }
  .big { font-size: 26px; font-weight: 650; letter-spacing: -0.02em; }
  .mid { font-size: 20px; font-weight: 600; }
  .small { font-size: 12px; }
  .card-head { display: flex; justify-content: space-between; align-items: center; margin-bottom: 8px; }
  h3 { font-size: 15px; margin-bottom: 8px; }
  .seg { display: flex; background: var(--surface-2); border-radius: var(--radius-sm); padding: 3px; gap: 2px; }
  .seg button { border: none; background: transparent; padding: 4px 10px; border-radius: 6px; cursor: pointer; color: var(--text-secondary); font-size: 12px; }
  .seg button.active { background: var(--surface-3); color: var(--text-primary); }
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
  .right, .cmp th.right { text-align: right; }
  .note { margin: 12px 0 0; line-height: 1.5; }
  p { margin: 0; }
</style>
