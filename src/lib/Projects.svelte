<script lang="ts">
  // Objectifs › Mon plan d'épargne › "Mes projets": trip, car, down payment…
  // and, at the bottom of the same card, recurring expenses (Provisions.svelte).
  // A single engine (thunes_core::projects): the savings plan takes the total monthly
  // effort, the emergency fund ignores the money reserved here.
  import Disclaimer from "./Disclaimer.svelte";
  import { api, errorMessage, type Account, type Project, type ProjectKind, type ProjectStatus, type ProjectsSummary, type Scope } from "./api";
  import { amountField, money0, moneyCompact, parseAmount } from "./format";
  import { nav, openAccount } from "./nav.svelte";
  import { takeResume } from "./drafts.svelte";
  import ProjectForm from "./ProjectForm.svelte";
  import Provisions from "./Provisions.svelte";
  import Chart from "./Chart.svelte";
  import { cssVar } from "./theme.svelte";

  let { scope, version = 0, onChange = () => {} }: { scope: Scope; version?: number; onChange?: () => void } = $props();

  let sum = $state<ProjectsSummary | null>(null);
  let accounts = $state<Account[]>([]);
  let error = $state("");
  let editing = $state<{ project: Project | null; preset: ProjectKind | null } | null>(null);
  let adding = $state<number | null>(null);
  let addValue = $state("");
  let addInput = $state<HTMLInputElement>();
  let showDone = $state(false);
  let tick = $state(0);

  $effect(() => {
    void version;
    void tick;
    const s = JSON.parse(JSON.stringify(scope)) as Scope;
    api.projectsOverview(s).then((x) => { sum = x; error = ""; }).catch((e) => (error = errorMessage(e)));
    api.listAccounts().then((a) => (accounts = a)).catch(() => {});
  });

  // Arriving from the "+" menu or resuming a draft.
  $effect(() => {
    if (nav.intent === "new_project") {
      nav.intent = null;
      editing = { project: null, preset: null };
    }
  });
  $effect(() => {
    if (!sum) return;
    const r = takeResume("project");
    if (!r) return;
    const id = Number(r.split(":")[1]);
    const p = [...sum.projects, ...sum.done].find((x) => x.project.id === id)?.project ?? null;
    editing = { project: p, preset: null };
  });

  function refresh() {
    tick++;
    onChange();
  }

  const MONTHS = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
  const monthLabel = (iso: string) => {
    const [y, m] = iso.split("-").map(Number);
    return `${MONTHS[m - 1]} ${y}`;
  };
  const inMonths = (m: number) => (m >= 24 && m % 12 === 0 ? `${m / 12} ans` : m >= 12 ? `${Math.floor(m / 12)} an${m >= 24 ? "s" : ""}${m % 12 ? ` et ${m % 12} mois` : ""}` : `${m} mois`);

  /** Trajectory: where the monthly effort leads by the target date (projects with a date, not reached yet). */
  function trajectory(s: ProjectStatus): { share: number; title: string; legend: string } | null {
    const target = s.project.target_cents;
    if (!s.project.target_date || target <= 0 || s.remaining_cents <= 0 || s.months_left === null || s.months_left <= 0) return null;
    const reached = s.saved_cents + s.planned_monthly_cents * s.months_left;
    const share = Math.min(1, reached / target);
    const when = monthLabel(s.project.target_date);
    return {
      share,
      title: `À ${money0(s.planned_monthly_cents)} par mois : ${money0(Math.min(reached, target))} en ${when}`,
      legend: share >= 0.999 ? `à ce rythme, tout est là en ${when}` : `à ce rythme en ${when} : ${money0(reached)}`,
    };
  }

  /** Projects whose trajectory chart is open. */
  let shown = $state<Set<number>>(new Set());
  function toggleChart(id: number) {
    const next = new Set(shown);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    shown = next;
  }

  const SHORT_MONTHS = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
  const shortMonth = (iso: string) => {
    const [y, m] = iso.split("-").map(Number);
    return `${SHORT_MONTHS[m - 1]} ${String(y).slice(2)}`;
  };

  /** "Where I am" against "where I should be": the steady path from the start to the target. */
  function gapText(s: ProjectStatus): { text: string; cls: string } | null {
    const t = s.trajectory;
    if (!t || t.gap_cents === null) return null;
    const since = monthLabel(t.start);
    // Within 2 % of the target (or 10 €): on the path.
    if (Math.abs(t.gap_cents) <= Math.max(1000, s.project.target_cents * 0.02))
      return { text: `Depuis ${since}, pile sur une trajectoire régulière`, cls: "good" };
    return t.gap_cents > 0
      ? { text: `Depuis ${since}, ${money0(t.gap_cents)} d'avance sur une trajectoire régulière`, cls: "good" }
      : { text: `Depuis ${since}, ${money0(-t.gap_cents)} de retard sur une trajectoire régulière`, cls: "warn" };
  }

  function chartOption(s: ProjectStatus) {
    const t = s.trajectory!;
    const late = s.state === "en_retard" || s.state === "depasse";
    // Same colours as the progress bar above: the warning colour when the project is late.
    const accent = cssVar(late ? "var(--warn)" : "var(--accent)");
    const planColor = accent;
    const muted = cssVar("var(--text-muted)");
    const val = (x: number | null) => (x === null ? null : x / 100);
    return {
      animation: false,
      legend: { top: 0, left: 0, textStyle: { color: cssVar("var(--text-secondary)") }, itemWidth: 14, itemHeight: 8 },
      grid: { left: 8, right: 16, top: 32, bottom: 4, containLabel: true },
      tooltip: {
        trigger: "axis",
        backgroundColor: cssVar("var(--surface-2)"),
        borderColor: cssVar("var(--border)"),
        textStyle: { color: cssVar("var(--text-primary)") },
        valueFormatter: (v: number | null) => (v === null || v === undefined ? "—" : money0(v * 100)),
      },
      xAxis: {
        type: "category",
        boundaryGap: false,
        data: t.points.map((p) => shortMonth(p.month)),
        axisLabel: { color: muted },
        axisLine: { lineStyle: { color: cssVar("var(--grid)") } },
        axisTick: { show: false },
      },
      yAxis: {
        type: "value",
        max: Math.ceil(s.project.target_cents / 100),
        axisLabel: { color: muted, formatter: (x: number) => moneyCompact(x * 100) },
        splitLine: { lineStyle: { color: cssVar("var(--grid)") } },
      },
      series: [
        {
          name: "Mis de côté",
          type: "line",
          symbol: "none",
          connectNulls: true,
          lineStyle: { width: 2.5, color: accent },
          itemStyle: { color: accent },
          areaStyle: { color: accent, opacity: 0.08 },
          data: t.points.map((p) => val(p.saved_cents)),
        },
        {
          name: "Trajectoire régulière",
          type: "line",
          symbol: "none",
          lineStyle: { width: 1.5, type: "dashed", color: muted },
          itemStyle: { color: muted },
          data: t.points.map((p) => val(p.steady_cents)),
        },
        {
          name: `À ${money0(s.planned_monthly_cents)} par mois`,
          type: "line",
          symbol: "none",
          lineStyle: { width: 2, type: "dotted", color: planColor },
          itemStyle: { color: planColor },
          data: t.points.map((p) => val(p.planned_cents)),
        },
      ],
    };
  }

  const BADGE: Record<ProjectStatus["state"], { label: string; cls: string }> = {
    atteint: { label: "Montant réuni", cls: "good" },
    a_l_heure: { label: "Dans les temps", cls: "good" },
    en_retard: { label: "En retard", cls: "warn" },
    depasse: { label: "Date passée", cls: "warn" },
    sans_date: { label: "Sans date", cls: "neutral" },
    realise: { label: "Réalisé", cls: "neutral" },
    provision: { label: "Enveloppe", cls: "neutral" },
    suspendue: { label: "Suspendue", cls: "neutral" },
  };

  function startAdd(id: number) {
    adding = id;
    addValue = "";
    setTimeout(() => addInput?.focus(), 0);
  }
  async function confirmAdd(id: number) {
    const c = parseAmount(addValue);
    if (!c) {
      adding = null;
      return;
    }
    try {
      await api.addToProject(id, c);
      adding = null;
      refresh();
    } catch (e) {
      error = errorMessage(e);
    }
  }
  async function setDone(id: number, done: boolean) {
    try {
      await api.setProjectDone(id, done);
      refresh();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const EXAMPLES: { kind: ProjectKind; label: string }[] = [
    { kind: "voyage", label: "Un voyage" },
    { kind: "voiture", label: "Une voiture" },
    { kind: "apport", label: "L'apport d'un achat immobilier" },
    { kind: "travaux", label: "Des travaux" },
  ];
</script>

<section class="card projects">
  <div class="card-head">
    <h3>Mes projets</h3>
    {#if sum && sum.projects.length}
      <span class="muted small">{money0(sum.saved_cents)} réunis sur {money0(sum.target_cents)}{sum.monthly_cents ? ` · ${money0(sum.monthly_cents)} à mettre de côté par mois` : ""}</span>
    {/if}
    <button class="btn" onclick={() => (editing = { project: null, preset: null })}>+ Nouveau projet</button>
  </div>
  {#if error}<p class="error small">{error}</p>{/if}

  {#if sum && !sum.projects.length}
    <p class="muted">Un voyage, une voiture, l'apport d'un achat, des travaux : donne un nom, un montant et une date à ce que tu prépares. Thunes calcule l'effort par mois, te dit si tu es dans les temps, et l'intègre à ton plan d'épargne.</p>
    <div class="examples">
      {#each EXAMPLES as e}<button class="chip" onclick={() => (editing = { project: null, preset: e.kind })}>{e.label}</button>{/each}
    </div>
  {/if}

  {#if sum}
    {#each sum.notes as n}<p class="small {n.level === 'warning' ? 'field-warn' : 'muted'}">{n.text}</p>{/each}
    <ul class="list">
      {#each sum.projects as s (s.project.id)}
        {@const b = BADGE[s.state]}
        {@const ahead = trajectory(s)}
        <li>
          <div class="top">
            <button class="name" onclick={() => (editing = { project: s.project, preset: null })} title="Modifier le projet">{s.project.name}</button>
            <span class="badge {b.cls}">{b.label}</span>
            <span class="grow"></span>
            <span class="num"><b>{money0(s.saved_cents)}</b> <span class="muted">/ {money0(s.project.target_cents)}</span></span>
          </div>
          <div class="progress" title={ahead ? ahead.title : undefined}>
            {#if ahead}<i class="ahead" class:short={ahead.share < 0.999} style:width="{Math.round(ahead.share * 100)}%"></i>{/if}
            <i class="now" class:full={s.progress >= 0.999} class:late={s.state === "en_retard" || s.state === "depasse"} style:width="{Math.round(s.progress * 100)}%"></i>
          </div>
          {#if ahead}<div class="trajectory small muted"><span class="key now" class:late={s.state === "en_retard" || s.state === "depasse"}></span>mis de côté <span class="key ahead" class:short={ahead.share < 0.999}></span>{ahead.legend}</div>{/if}
          {#if s.trajectory && shown.has(s.project.id)}
            <div class="chart">
              <Chart option={chartOption(s)} height="200px" />
              <p class="small muted">Trajectoire régulière : la même somme chaque mois, de {money0(s.trajectory.start_cents)} en {monthLabel(s.trajectory.start)} jusqu'à {money0(s.project.target_cents)} en {monthLabel(s.project.target_date!)}.{s.project.whole_account ? " Le montant mis de côté suit la valeur du compte." : " Le montant mis de côté suit ce que tu as noté au fil des mois."}</p>
            </div>
          {/if}
          <div class="facts small">
            {#if s.project.target_date}
              <span>Pour {monthLabel(s.project.target_date)}{s.months_left ? `, dans ${inMonths(s.months_left)}` : ""}</span>
            {/if}
            {#if s.state === "atteint"}
              <span>Tout est là.</span>
            {:else if s.planned_monthly_cents > 0}
              <span><b>{money0(s.planned_monthly_cents)}</b> par mois{s.project.monthly_cents && s.needed_monthly_cents && s.needed_monthly_cents !== s.planned_monthly_cents ? ` (il en faudrait ${money0(s.needed_monthly_cents)})` : ""}</span>
              <!-- Late: the warning below already gives the date reached and the amount needed. -->
              {#if s.eta && (s.state === "sans_date" || (s.state === "en_retard" && !s.notes.some((x) => x.level === "warning")))}<span>montant réuni vers {monthLabel(s.eta)}</span>{/if}
            {:else if s.state === "sans_date"}
              <span class="muted">Indique un effort par mois ou une date pour savoir quand tu y seras.</span>
            {/if}
            {#if gapText(s)}
              {@const g = gapText(s)!}
              <span class="gap {g.cls}">{g.text}</span>
            {/if}
            {#if s.account_name && s.project.account_id}
              <button class="bridge" onclick={() => openAccount(s.project.account_id!)}>{s.project.whole_account ? "" : "part de "}{s.account_name}</button>
            {/if}
          </div>
          <!-- Warnings stay visible; the rest (measured pace, where to put the money)
               is one click away (audit v19, R7). -->
          {#each s.notes.filter((n) => n.level === "warning") as n}<p class="small field-warn">{n.text}</p>{/each}
          {#if s.state !== "atteint" || s.notes.some((n) => n.level !== "warning")}
            <details class="more"><summary>{s.state !== "atteint" ? "Où placer cet argent ?" : "Détail"}</summary>
              {#each s.notes.filter((n) => n.level !== "warning") as n}<p class="small muted">{n.text}</p>{/each}
              {#if s.state !== "atteint"}<p class="small muted">{s.placement}</p><Disclaimer />{/if}
            </details>
          {/if}
          <div class="actions">
            {#if adding === s.project.id}
              <span class="money add"><input class="input" bind:this={addInput} bind:value={addValue} inputmode="decimal" placeholder="200" aria-label="Montant mis de côté"
                onkeydown={(e) => { if (e.key === "Enter") confirmAdd(s.project.id); if (e.key === "Escape") adding = null; }}
                onblur={() => { const c = parseAmount(addValue); if (c) addValue = amountField(c); }} /></span>
              <button class="btn primary sm" onclick={() => confirmAdd(s.project.id)}>Ajouter</button>
              <button class="btn ghost sm" onclick={() => (adding = null)}>Fermer</button>
            {:else}
              {#if !s.project.whole_account && s.state !== "atteint"}
                <button class="bridge" onclick={() => startAdd(s.project.id)}>J'ai mis de côté</button>
              {:else if s.project.whole_account && s.state !== "atteint"}
                <button class="bridge" onclick={() => openAccount(s.project.account_id!, "value")}>Mettre à jour la valeur du compte</button>
              {/if}
              {#if s.state === "atteint" || s.state === "depasse"}
                <button class="bridge" onclick={() => setDone(s.project.id, true)}>C'est fait, je l'ai réalisé</button>
              {/if}
              {#if s.trajectory}
                <button class="bridge" aria-expanded={shown.has(s.project.id)} onclick={() => toggleChart(s.project.id)}>{shown.has(s.project.id) ? "Masquer la trajectoire" : "Voir la trajectoire"}</button>
              {/if}
            {/if}
          </div>
        </li>
      {/each}
    </ul>
    {#if sum.done.length}
      <button class="link small" onclick={() => (showDone = !showDone)}>{showDone ? "Masquer" : "Voir"} les projets réalisés ({sum.done.length})</button>
      {#if showDone}
        <ul class="list done">
          {#each sum.done as s (s.project.id)}
            <li class="row small"><span>✓ {s.project.name} · {money0(s.project.target_cents)}{s.project.done_on ? ` · ${monthLabel(s.project.done_on)}` : ""}</span>
              <button class="link small" onclick={() => setDone(s.project.id, false)}>Remettre en cours</button></li>
          {/each}
        </ul>
      {/if}
    {/if}
    <Provisions {sum} {accounts} onChange={refresh} />
  {/if}
</section>

{#if editing}
  <ProjectForm project={editing.project} preset={editing.preset} {accounts} reserved={sum?.reserved_by_account ?? {}}
    onSaved={() => { editing = null; refresh(); }} onClose={() => (editing = null)} />
{/if}

<style>
  .card { display: flex; flex-direction: column; gap: 10px; }
  .card-head { display: flex; align-items: baseline; gap: 12px; flex-wrap: wrap; }
  .card-head h3 { margin-right: auto; }
  h3 { font-size: 15px; margin: 0; }
  p { margin: 0; }
  .examples { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip { border: 1px solid var(--border); background: var(--surface-2); color: var(--text-primary); border-radius: 999px; padding: 4px 12px; font: inherit; font-size: 13px; cursor: pointer; }
  .chip:hover { border-color: var(--accent); }
  .list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 16px; }
  .list > li { display: flex; flex-direction: column; gap: 6px; }
  .top { display: flex; align-items: baseline; gap: 8px; }
  .name { border: 0; background: none; padding: 0; font: inherit; font-weight: 600; color: var(--text-primary); cursor: pointer; text-align: left; }
  .name:hover { text-decoration: underline; }
  .grow { flex: 1; }
  .badge { font-size: 12px; padding: 1px 8px; border-radius: 999px; }
  .badge.good { color: var(--good); background: color-mix(in srgb, var(--good) 14%, transparent); }
  .badge.warn { color: var(--warn); background: color-mix(in srgb, var(--warn) 14%, transparent); }
  .badge.neutral { color: var(--text-secondary); background: var(--surface-3); }
  .progress { height: 8px; background: var(--surface-3); border-radius: 4px; overflow: hidden; position: relative; }
  .progress i { display: block; height: 100%; background: var(--accent); border-radius: 4px; }
  .progress i.now { position: relative; }
  /* Where the chosen monthly effort leads by the date: hatched behind what is already saved. */
  .progress i.ahead { position: absolute; inset: 0 auto 0 0; background: repeating-linear-gradient(135deg, color-mix(in srgb, var(--accent) 45%, transparent) 0 4px, transparent 4px 7px); }
  .progress i.ahead.short { background: repeating-linear-gradient(135deg, color-mix(in srgb, var(--warn) 60%, transparent) 0 4px, transparent 4px 7px); }
  .trajectory { display: flex; align-items: center; gap: 6px; margin-top: 2px; }
  .trajectory .key { display: inline-block; width: 14px; height: 6px; border-radius: 2px; background: var(--accent); }
  .trajectory .key.now.late { background: var(--warn); }
  .trajectory .key.ahead { margin-left: 8px; background: repeating-linear-gradient(135deg, color-mix(in srgb, var(--accent) 45%, transparent) 0 3px, transparent 3px 5px); }
  .trajectory .key.ahead.short { background: repeating-linear-gradient(135deg, color-mix(in srgb, var(--warn) 60%, transparent) 0 3px, transparent 3px 5px); }
  .progress i.full { background: var(--good); }
  .progress i.late { background: var(--warn); }
  .facts { display: flex; flex-wrap: wrap; gap: 4px 16px; color: var(--text-secondary); }
  .facts b { color: var(--text-primary); }
  .gap.good { color: var(--good); }
  .gap.warn { color: var(--warn); }
  .chart { display: flex; flex-direction: column; gap: 4px; }
  .actions { display: flex; gap: 12px; align-items: center; flex-wrap: wrap; }
  .add { width: 140px; }
  .btn.sm { padding: 2px 10px; height: 30px; font-size: 13px; }
  details summary { cursor: pointer; color: var(--link); }
  details { line-height: 1.5; }
  .row { display: flex; justify-content: space-between; gap: 8px; }
  .done li { color: var(--text-secondary); }
  .num { font-variant-numeric: tabular-nums; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .error { color: var(--bad); }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; align-self: flex-start; }
</style>
