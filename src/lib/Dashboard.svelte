<script lang="ts">
  import { viewport } from "./viewport.svelte";
  import { openAccount, openBilan, openCrypto } from "./nav.svelte";
  import { api, type Account, type Category, type Dashboard, type FxSummary, type HistoryPoint, type Indicators } from "./api";
  import Chart from "./Chart.svelte";
  import {
    CATEGORIES, CATEGORY_LABELS, KIND_CATEGORY, KIND_LABELS, categoryColorVar,
    date, isForeign, money, money0, moneyCompact, moneyIn, percent, shareOf, signedMoney,
  } from "./format";
  import { cssVar } from "./theme.svelte";
  import Avatar from "./Avatar.svelte";
  import Help from "./Help.svelte";
  import Seg from "./Seg.svelte";
  import { CATEGORY_LABELS as CAT } from "./format";
  import { RIGHT_LABELS, people, personById, personColor, scope } from "./scope.svelte";

  let {
    data,
    ind = null,
    onOpen,
    health = undefined,
    part = "vue",
  }: {
    data: Dashboard;
    ind?: Indicators | null;
    onOpen: (a: Account) => void;
    health?: import("svelte").Snippet;
    /** Vue d'ensemble (total, trend, allocation) or Mes comptes (the table). */
    part?: "vue" | "comptes";
  } = $props();

  type Range = "1M" | "6M" | "1A" | "5A" | "Tout";
  const RANGES: Range[] = ["1M", "6M", "1A", "5A", "Tout"];
  const RANGE_TITLES: Record<Range, string> = { "1M": "1 mois", "6M": "6 mois", "1A": "1 an", "5A": "5 ans", Tout: "Depuis le début" };
  const RANGE_DAYS: Record<Range, number> = { "1M": 30, "6M": 182, "1A": 365, "5A": 1826, Tout: Infinity };
  let range = $state<Range>("1A");
  /** Chart stacking: by asset type, by person, or what is owned against what is owed. */
  let split = $state<"type" | "personne" | "actifs">("type");
  /** Types picked in the breakdown (click on the donut or the list): the chart shows only them. */
  let focus = $state<Category[]>([]);
  function toggleFocus(c: Category) {
    focus = focus.includes(c) ? focus.filter((x) => x !== c) : [...focus, c];
    split = "type";
  }
  /** In the breakdown, real estate is net of its loans: the other debts are named as such
   * (the « Actifs et dettes » view counts every loan). */
  const ALLOC_LABEL: Partial<Record<Category, string>> = { immobilier: "Immobilier, net des crédits", dettes: "Autres dettes" };
  /** People picked in the « par personne » breakdown: their own curves, compared side by side. */
  let focusPeople = $state<number[]>([]);
  function togglePerson(id: number) {
    focusPeople = focusPeople.includes(id) ? focusPeople.filter((x) => x !== id) : [...focusPeople, id];
  }

  /** People present in the history, in list order. */
  const presentPersons = $derived(
    people.list.filter((p) => data.history.some((h) => (h.by_person?.[p.id] ?? 0) !== 0)),
  );
  const canSplitByPerson = $derived(presentPersons.length > 1);
  /** Debts appear in the history (loan or account in the red): the assets/debts view makes sense. */
  const hasDebts = $derived(data.history.some((h) => (h.debts_cents ?? 0) > 0));
  const bySplit = $derived(
    split === "personne" && canSplitByPerson ? "personne" : split === "actifs" && hasDebts ? "actifs" : "type",
  );
  const splitOptions = $derived([
    { value: "type", label: "Par type" },
    ...(canSplitByPerson ? [{ value: "personne", label: "Par personne" }] : []),
    ...(hasDebts ? [{ value: "actifs", label: "Actifs et dettes", title: "Ce que tu possèdes, ce que tu dois, et la différence" }] : []),
  ]);

  const openCount = $derived(data.accounts.filter((a) => !a.account.archived).length);

  /** Scope title: « du foyer », « de Robin », « de Robin et Léa »… */
  const scopeTitle = $derived.by(() => {
    const names = scope.persons.map((id) => personById(id)?.name).filter(Boolean) as string[];
    const who =
      names.length === 0 ? "du foyer" : names.length === 1 ? `de ${names[0]}` : `de ${names.slice(0, -1).join(", ")} et ${names.at(-1)}`;
    const what =
      scope.categories.length === 0 ? "Patrimoine" : scope.categories.map((c) => CAT[c]).join(" + ");
    // Only relatives outside the household: this is not their net worth, only their share in the tracked assets.
    const outsidersOnly =
      scope.persons.length > 0 &&
      scope.persons.every((id) => {
        const p = personById(id);
        return !!p && p.relation !== "moi" && !p.in_household;
      });
    if (outsidersOnly) {
      const part = `Part ${who} dans tes biens`;
      return scope.categories.length === 0 ? part : `${what} · ${part.charAt(0).toLowerCase()}${part.slice(1)}`;
    }
    return `${what} ${who}`;
  });

  function ownersLabel(s: Dashboard["accounts"][number]) {
    return s.owners
      .map((o) => {
        const p = personById(o.person_id);
        const right = o.right === "pleine_propriete" ? "" : ` · ${RIGHT_LABELS[o.right].toLowerCase()}`;
        return `${p?.name ?? "?"} ${o.share_bp / 100} %${right}`;
      })
      .join("\n");
  }

  const STALE_DAYS = 45;

  // Foreign-currency accounts: original amount next to euros, exposure and FX effect
  // (single `thunes_core::fx` engine, ECB reference rates).
  let fx = $state<FxSummary | null>(null);
  $effect(() => {
    if (!data.accounts.some((a) => isForeign(a.account.currency))) return void (fx = null);
    api.fxSummary().then((f) => (fx = f)).catch(() => (fx = null));
  });
  const nativeOf = (id: number) => fx?.exposures.flatMap((e) => e.accounts).find((a) => a.account_id === id) ?? null;
  const fxEur = $derived(fx?.exposures.reduce((t, e) => t + (e.eur_cents ?? 0), 0) ?? 0);
  const fxEffect = $derived(fx?.exposures.reduce((t, e) => t + (e.effect_12m_cents ?? 0), 0) ?? 0);
  const fxHelp = $derived({
    title: "Patrimoine en devises",
    text: "Tes comptes tenus en dollars, francs suisses… sont comptés en euros au dernier taux de référence publié par la Banque centrale européenne (chaque jour ouvré vers 16 h). L'effet de change est ce que la variation de ces devises face à l'euro t'a fait gagner ou perdre sur 12 mois, à montant en devise égal.",
    example: "10 000 $ quand 1 € = 1,10 $ valent 9 091 €. Si l'euro monte à 1,20 $, ils ne valent plus que 8 333 € : −758 € d'effet de change.",
    source: "ecb_rates" as const,
  });

  // Mes comptes in a single table: return, fees (the engine's single estimate)
  // and remaining deposit room come from the indicators, account by account.
  const irrOf = (id: number) => ind?.returns.accounts.find((a) => a.account_id === id)?.irr ?? null;
  const irrSince = (id: number) => ind?.returns.accounts.find((a) => a.account_id === id)?.irr_since ?? null;
  const livretOf = (id: number) => ind?.returns.livret_rates?.find((l) => l.account_id === id) ?? null;
  const RATE_SOURCE = { reglemente: "Taux réglementé du jour", ouverture: "Taux du PEL, fixé à son ouverture", saisi: "Taux saisi sur la fiche du compte", suppose: "Taux supposé : précise-le sur la fiche du compte" } as const;
  const feeOf = (id: number) => ind?.fees.accounts.find((f) => f.account_id === id) ?? null;
  const roomOf = (id: number) => ind?.ceilings.accounts.find((c) => c.account_id === id) ?? null;
  /** Upcoming and end-of-month balance of a current account (same engine as the Budget's projected balance). */
  const fcOf = (id: number) => (ind?.forecast.available ? ind.forecast.accounts.find((a) => a.account_id === id) ?? null : null);
  /** Cap breakdown, in the « Reste à verser » tooltip (the only place for this info). */
  function roomTitle(c: NonNullable<ReturnType<typeof roomOf>>) {
    // An adult child under 25 is presumed attached to the parents' tax household (PEA capped at €20,000).
    const used = `${money0(c.used_cents)} sur un plafond de ${money0(c.limit_cents)}${c.attached_child ? " (titulaire de moins de 25 ans, supposé rattaché au foyer fiscal de ses parents ; 150 000 € sinon)" : ""}`;
    if (c.room_cents > 0) return `${used}${c.from_invested ? " (versements)" : " (d'après la valeur, intérêts compris)"} : encore ${money0(c.room_cents)} de versements possibles.`;
    return c.from_invested ? `Plafond de versements atteint (${used}).` : `Plafond atteint grâce aux intérêts (${used}) : plus de versement possible, mais rien à retirer, les intérêts continuent de courir.`;
  }
  const rate = (x: number | null | undefined, digits = 1) =>
    x === null || x === undefined ? "—" : `${(x * 100).toLocaleString("fr-FR", { maximumFractionDigits: digits, minimumFractionDigits: digits })} %`;
  let showArchived = $state(false);

  /** Accounts grouped by category, in allocation order, closed ones separately. */
  const groups = $derived.by(() => {
    const active = data.accounts.filter((a) => !a.account.archived);
    return CATEGORIES.map((c) => {
      const rows = active.filter((a) => KIND_CATEGORY[a.account.kind] === c);
      return {
        cat: c,
        rows,
        total: rows.reduce((t, a) => t + a.value_cents, 0),
        change30: rows.reduce((t, a) => t + (a.change_30d?.delta_cents ?? 0), 0),
      };
    }).filter((g) => g.rows.length);
  });
  /** Base for category shares: assets only (debts don't count toward 100 %). */
  const groupsGross = $derived(groups.reduce((t, g) => t + Math.max(0, g.total), 0));

  /** Collapsed categories, remembered across sessions. */
  const COLLAPSE_KEY = "thunes.accounts.collapsed";
  let collapsed = $state<Record<string, boolean>>({});
  try {
    collapsed = JSON.parse(localStorage.getItem(COLLAPSE_KEY) ?? "{}") ?? {};
  } catch {
    /* storage unavailable */
  }
  function toggleGroup(cat: string) {
    collapsed = { ...collapsed, [cat]: !collapsed[cat] };
    try {
      localStorage.setItem(COLLAPSE_KEY, JSON.stringify(collapsed));
    } catch {
      /* storage unavailable */
    }
  }
  const archived = $derived(data.accounts.filter((a) => a.account.archived));

  /** Debts: property loans and negative accounts (consumer credit…). Gross = net + debts. */
  const debts = $derived(
    ind ? -ind.wealth.debt_cents : data.accounts.filter((a) => !a.account.archived && a.value_cents < 0).reduce((t, a) => t + a.value_cents, 0),
  );
  const main30 = $derived(data.changes.find((c) => c.days === 30) ?? null);
  const yearChange = $derived(data.changes.find((c) => c.days !== 30) ?? null);

  /** « il y a 3 j » for the « Mis à jour » column. */
  function relDays(iso: string) {
    const d = daysSince(iso);
    if (d <= 0) return "aujourd'hui";
    if (d === 1) return "hier";
    if (d < 60) return `il y a ${d} j`;
    return date(iso);
  }
  const daysSince = (iso: string) =>
    Math.floor((Date.parse(data.as_of) - Date.parse(iso)) / 86_400_000);

  /** Trims the history to the chosen period, carrying the last known value to the start. */
  function clip(history: HistoryPoint[], r: Range): HistoryPoint[] {
    if (r === "Tout" || history.length === 0) return history;
    const start = new Date(Date.parse(data.as_of) - RANGE_DAYS[r] * 86_400_000).toISOString().slice(0, 10);
    const before = history.filter((p) => p.date <= start).at(-1);
    const inside = history.filter((p) => p.date > start);
    return before ? [{ ...before, date: start }, ...inside] : inside;
  }

  const history = $derived(clip(data.history, range));
  const presentCats = $derived(
    CATEGORIES.filter((c) => data.history.some((p) => (p.by_category[c] ?? 0) !== 0)),
  );

  /** Focused types still present (a type can disappear after a change of scope). */
  const focused = $derived(focus.filter((c) => presentCats.includes(c)));
  const shownCats = $derived(bySplit === "type" && focused.length ? presentCats.filter((c) => focused.includes(c)) : presentCats);
  /** Focused people still present. */
  const focusedPeople = $derived(focusPeople.filter((id) => presentPersons.some((p) => p.id === id)));
  const shownPersons = $derived(focusedPeople.length ? presentPersons.filter((p) => focusedPeople.includes(p.id)) : presentPersons);
  const pointTotal = (p: HistoryPoint) =>
    bySplit === "type" && focused.length
      ? focused.reduce((t, c) => t + (p.by_category[c] ?? 0), 0)
      : bySplit === "personne" && focusedPeople.length
        ? focusedPeople.reduce((t, id) => t + (p.by_person?.[id] ?? 0), 0)
        : p.total_cents;
  const rangeChange = $derived.by(() => {
    if (history.length < 2) return null;
    const from = pointTotal(history[0]);
    const to = pointTotal(history.at(-1)!);
    return { delta: to - from, pct: from ? (to - from) / Math.abs(from) : null };
  });

  const axisColor = () => cssVar("var(--text-muted)");
  const NET_LABEL = "Patrimoine net";

  const historyOption = $derived.by(() => ({
    animation: false,
    grid: { left: 8, right: 16, top: 16, bottom: 8, containLabel: true },
    tooltip: {
      trigger: "axis",
      backgroundColor: cssVar("var(--surface-2)"),
      borderColor: cssVar("var(--border)"),
      textStyle: { color: cssVar("var(--text-primary)") },
      axisPointer: { type: "line", lineStyle: { color: cssVar("var(--text-muted)") } },
      formatter: (params: { axisValue: number; seriesName: string; value: [string, number]; color: string }[]) => {
        if (!params.length) return "";
        const d = new Date(params[0].axisValue).toISOString().slice(0, 10);
        const net = params.find((p) => p.seriesName === NET_LABEL);
        const total = net ? net.value[1] : params.reduce((s, p) => s + (p.value[1] ?? 0), 0);
        const kept = params.filter((p) => p.value[1] && p.seriesName !== NET_LABEL);
        // Stacked series read top-down; owned / owed keep their natural order.
        const rows = (bySplit === "actifs" ? kept : kept.reverse())
          .map(
            (p) =>
              `<div style="display:flex;gap:12px;justify-content:space-between"><span><span style="display:inline-block;width:8px;height:8px;border-radius:2px;background:${p.color};margin-right:6px"></span>${p.seriesName}</span><b>${money0(p.value[1] * 100)}</b></div>`,
          )
          .join("");
        const head = net ? `${NET_LABEL} ` : "";
        return `<div style="min-width:200px"><div style="opacity:.7;margin-bottom:4px">${date(d)}</div><div style="font-size:15px;font-weight:600;margin-bottom:6px">${head}${money0(total * 100)}</div>${rows}</div>`;
      },
    },
    xAxis: {
      type: "time",
      axisLine: { lineStyle: { color: cssVar("var(--grid)") } },
      axisLabel: { color: axisColor(), hideOverlap: true },
      splitLine: { show: false },
    },
    yAxis: {
      type: "value",
      axisLabel: { color: axisColor(), formatter: (v: number) => moneyCompact(v * 100) },
      splitLine: { lineStyle: { color: cssVar("var(--grid)") } },
    },
    series: bySplit === "actifs"
      ? [
          {
            name: "Ce que tu possèdes",
            type: "line",
            step: "end",
            showSymbol: false,
            lineStyle: { width: 1.5, color: cssVar("var(--series-1)") },
            itemStyle: { color: cssVar("var(--series-1)") },
            areaStyle: { color: cssVar("var(--series-1)"), opacity: 0.18 },
            data: history.map((p) => [p.date, (p.assets_cents ?? p.total_cents) / 100]),
          },
          {
            name: "Ce que tu dois",
            type: "line",
            step: "end",
            showSymbol: false,
            lineStyle: { width: 1.5, color: cssVar("var(--bad)") },
            itemStyle: { color: cssVar("var(--bad)") },
            areaStyle: { color: cssVar("var(--bad)"), opacity: 0.18 },
            data: history.map((p) => [p.date, -(p.debts_cents ?? 0) / 100]),
          },
          {
            name: NET_LABEL,
            type: "line",
            step: "end",
            showSymbol: false,
            lineStyle: { width: 2.5, color: cssVar("var(--text-primary)") },
            itemStyle: { color: cssVar("var(--text-primary)") },
            data: history.map((p) => [p.date, p.total_cents / 100]),
          },
        ]
      : bySplit === "personne"
      ? shownPersons.map((p) => {
          const color = personColor(p);
          // Several people picked: compared side by side, not stacked.
          const compare = focusedPeople.length > 1;
          return {
            name: p.name,
            type: "line",
            stack: compare ? undefined : "total",
            step: "end",
            showSymbol: false,
            lineStyle: { width: 2, color },
            itemStyle: { color },
            areaStyle: compare ? undefined : { color, opacity: 0.22 },
            emphasis: { focus: "series" },
            data: history.map((h) => [h.date, (h.by_person?.[p.id] ?? 0) / 100]),
          };
        })
      : shownCats.map((c: Category) => {
      const color = cssVar(categoryColorVar(c));
      // Several types picked: compared side by side, not stacked.
      const compare = focused.length > 1;
      return {
        name: CATEGORY_LABELS[c],
        type: "line",
        stack: compare ? undefined : "total",
        step: "end",
        showSymbol: false,
        lineStyle: { width: 2, color },
        itemStyle: { color },
        areaStyle: compare ? undefined : { color, opacity: 0.22 },
        emphasis: { focus: "series" },
        data: history.map((p) => [p.date, (p.by_category[c] ?? 0) / 100]),
      };
    }),
  }));

  const donutOption = $derived.by(() => ({
    animation: false,
    tooltip: {
      trigger: "item",
      backgroundColor: cssVar("var(--surface-2)"),
      borderColor: cssVar("var(--border)"),
      textStyle: { color: cssVar("var(--text-primary)") },
      formatter: (p: { name: string; value: number; percent: number }) =>
        `${p.name}<br/><b>${money0(p.value * 100)}</b> · ${p.percent.toLocaleString("fr-FR")} %`,
    },
    series: [
      {
        type: "pie",
        radius: ["62%", "88%"],
        padAngle: 1.5,
        itemStyle: { borderRadius: 4, borderColor: cssVar("var(--surface-1)"), borderWidth: 2 },
        label: { show: false },
        data:
          bySplit === "personne"
            ? data.by_person.map((s) => ({
                name: personById(s.key)?.name ?? "?",
                value: s.value_cents / 100,
                itemStyle: { color: personColor(personById(s.key)) },
              }))
            : data.by_category.map((s) => ({
                name: ALLOC_LABEL[s.key] ?? CATEGORY_LABELS[s.key],
                value: s.value_cents / 100,
                itemStyle: {
                  color: cssVar(categoryColorVar(s.key)),
                  opacity: focused.length && !focused.includes(s.key) ? 0.3 : 1,
                },
              })),
      },
    ],
  }));
</script>

{#if part === "vue"}
<section class="hero">
  <div>
    <div class="muted label">{scopeTitle}</div>
    <div class="total num">{money0(data.total_cents)}</div>
    {#if main30}
      <div class="trend num" class:up={main30.delta_cents > 0} class:down={main30.delta_cents < 0}>
        {main30.delta_cents > 0 ? "▲" : main30.delta_cents < 0 ? "▼" : "•"}
        {signedMoney(main30.delta_cents)}{main30.pct !== null ? ` (${percent(main30.pct)})` : ""}
        <span class="muted">sur 30 jours</span>
        {#if yearChange}
          <span class="muted sep">·</span>
          <span class:up={yearChange.delta_cents > 0} class:down={yearChange.delta_cents < 0}>
            {signedMoney(yearChange.delta_cents)}</span>
          <span class="muted">sur 1 an</span>
        {/if}
        <Help entry={{ title: "Variations", text: "Avec tes versements, biens achetés et donations ou héritages reçus : ce n'est pas que de la performance. La plus-value latente, à côté, ne compte que les gains." }} />
      </div>
    {/if}
    <button class="bridge export" onclick={openBilan} title="Pour un banquier, un notaire ou un conseiller en patrimoine">Exporter le bilan patrimonial (PDF)</button>
  </div>
  <div class="side">
    {#if data.gain}
      <div class="card stat" title="Valeur actuelle moins total versé, sur les comptes où le versé est renseigné">
        <div class="muted small">Plus-value latente</div>
        <div class="num stat-value" class:up={data.gain.gain_cents > 0} class:down={data.gain.gain_cents < 0}>
          {signedMoney(data.gain.gain_cents)}{data.gain.pct !== null ? ` (${percent(data.gain.pct)})` : ""}
        </div>
        <div class="muted small num">sur {money0(data.gain.invested_cents)} versés</div>
      </div>
    {/if}
    {#if debts < 0}
      <div class="card stat">
        <div class="muted small">Patrimoine brut (avant dettes)</div>
        <div class="num stat-value">{money0(data.total_cents - debts)}</div>
        <div class="muted small num">dont {money0(-debts)} de dettes{ind?.wealth.liquid_cents ? ` · ${money0(ind.wealth.liquid_cents)} disponibles` : ""}</div>
      </div>
    {/if}
  </div>
</section>

{@render health?.()}

<section class="grid">
  <div class="card history">
    <div class="card-head">
      <div>
        <h3>Évolution{#if bySplit === "type" && focused.length} · {focused.map((c) => CATEGORY_LABELS[c]).join(", ")}{/if}</h3>
        {#if rangeChange}
          <span class="num small" class:up={rangeChange.delta > 0} class:down={rangeChange.delta < 0}>
            {signedMoney(rangeChange.delta)}{rangeChange.pct !== null ? ` (${percent(rangeChange.pct)})` : ""}
          </span>
        {/if}
      </div>
      <div class="tools">
      {#if splitOptions.length > 1}
        <Seg small label="Afficher" options={splitOptions}
          value={bySplit} onchange={(v) => (split = v as "type" | "personne" | "actifs")} />
      {/if}
      <Seg small label="Période" options={RANGES.map((r) => ({ value: r, label: r, title: RANGE_TITLES[r] }))} bind:value={range} />
      </div>
    </div>
    {#if history.length > 1}
      <Chart option={historyOption} height="300px" />
      <div class="legend">
        {#if bySplit === "personne"}
          {#each [...presentPersons].reverse() as p}
            <button class="legend-item" class:off={focusedPeople.length > 0 && !focusedPeople.includes(p.id)} aria-pressed={focusedPeople.includes(p.id)}
              title={focusedPeople.includes(p.id) ? "Retirer de la courbe" : "Voir la courbe de cette personne seule (clique une autre personne pour comparer)"}
              onclick={() => togglePerson(p.id)}><span class="dot" style:background={personColor(p)}></span>{p.name}</button>
          {/each}
          {#if focusedPeople.length}<button class="bridge" onclick={() => (focusPeople = [])}>Tout afficher</button>{/if}
        {:else if bySplit === "actifs"}
          <span><span class="dot" style:background="var(--series-1)"></span>Ce que tu possèdes</span>
          <span><span class="dot" style:background="var(--bad)"></span>Ce que tu dois (crédits, découverts)</span>
          <span><span class="dot" style:background="var(--text-primary)"></span>Patrimoine net</span>
        {:else}
          {#each [...presentCats].reverse() as c}
            <button class="legend-item" class:off={focused.length > 0 && !focused.includes(c)} aria-pressed={focused.includes(c)}
              title={focused.includes(c) ? "Retirer de la courbe" : "Voir l'évolution de ce type seul (clique d'autres types pour les comparer)"}
              onclick={() => toggleFocus(c)}><span class="dot" style:background={categoryColorVar(c)}></span>{CATEGORY_LABELS[c]}</button>
          {/each}
          {#if focused.length}<button class="bridge" onclick={() => (focus = [])}>Tout afficher</button>{/if}
        {/if}
      </div>
    {:else}
      <div class="placeholder muted">Ajoute des valeurs à différentes dates pour voir l'évolution.</div>
    {/if}
  </div>

  <div class="card alloc">
    <div class="card-head">
      <h3>Répartition</h3>
      {#if canSplitByPerson}<span class="muted small">{bySplit === "personne" ? "par personne" : "par type"}</span>{/if}
    </div>
    {#if data.by_category.length}
      <div class="donut">
        <Chart option={donutOption} height="200px"
          onClick={bySplit === "personne"
            ? (p: { dataIndex: number }) => { const id = data.by_person[p.dataIndex]?.key; if (id !== undefined) togglePerson(id); }
            : (p: { dataIndex: number }) => { const c = data.by_category[p.dataIndex]?.key; if (c) toggleFocus(c); }} />
        <div class="donut-center">
          <div>
            <div class="num center-total">{moneyCompact(data.total_cents)}</div>
            <div class="muted small">{openCount} compte{openCount > 1 ? "s" : ""}</div>
          </div>
        </div>
      </div>
      <ul class="alloc-list">
        {#if bySplit === "personne"}
          {#each data.by_person as s}
            <li class:off={focusedPeople.length > 0 && !focusedPeople.includes(s.key)}>
              <Avatar person={personById(s.key)} size={18} />
              <button class="name linklike" title="Voir l'évolution de cette personne sur la courbe" aria-pressed={focusedPeople.includes(s.key)}
                onclick={() => togglePerson(s.key)}>{personById(s.key)?.name ?? "?"}</button>
              <span class="num muted">{shareOf(s.share)}</span>
              <span class="num">{money0(s.value_cents)}</span>
            </li>
          {/each}
        {:else}
        {#each data.by_category as s}
          <li class:off={focused.length > 0 && !focused.includes(s.key)}>
            <span class="dot" style:background={categoryColorVar(s.key)}></span>
            <button class="name linklike" title="Voir l'évolution de ce type sur la courbe" aria-pressed={focused.includes(s.key)}
              onclick={() => toggleFocus(s.key)}>{ALLOC_LABEL[s.key] ?? CATEGORY_LABELS[s.key]}</button>
            <span class="num muted">{shareOf(s.share)}</span>
            <span class="num">{money0(s.value_cents)}</span>
          </li>
        {/each}
        {/if}
      </ul>
      {#if fx?.exposures.length}
        <div class="fx-box small">
          <div>
            <b>En devises</b> <Help entry={fxHelp} label="Patrimoine en devises" />
            <span class="num">{money0(fxEur)}</span>{#if data.total_cents > 0}<span class="muted"> · {shareOf(fxEur / data.total_cents)}</span>{/if}
          </div>
          {#each fx.exposures as e}
            <div class="muted">
              {moneyIn(e.native_cents, e.currency, 0)}
              {#if e.rate && e.rate_date} · 1 € = {e.rate.toLocaleString("fr-FR", { maximumFractionDigits: 4 })} {e.currency} au {date(e.rate_date)}{/if}
              {#if e.change_12m !== null} · {e.currency} {percent(e.change_12m)} en 1 an{/if}
            </div>
          {/each}
          {#if fxEffect}<div class="num" class:up={fxEffect > 0} class:down={fxEffect < 0}>Effet de change sur 12 mois : {signedMoney(fxEffect)}</div>{/if}
          {#if fx.missing_rates.length}<div class="warn-text">Taux BCE manquant pour {fx.missing_rates.join(", ")} : ces comptes comptent pour 0 € (connexion internet nécessaire).</div>{/if}
        </div>
      {/if}
    {:else}
      <div class="placeholder muted">Aucun solde pour l'instant.</div>
    {/if}
  </div>
</section>
{/if}

{#snippet accountRow(s: Dashboard["accounts"][number])}
  {@const irr = irrOf(s.account.id)}
  {@const fee = feeOf(s.account.id)}
  {@const room = roomOf(s.account.id)}
  {@const livret = livretOf(s.account.id)}
  <tr class:archived={s.account.archived} onclick={() => onOpen(s.account)}>
    <td>
      <div class="acc">
        {#if s.account.archived}<span class="dot" style:background={categoryColorVar(KIND_CATEGORY[s.account.kind])}></span>{/if}
        <div>
          <button class="row-link" onclick={(e) => { e.stopPropagation(); onOpen(s.account); }}>
            {s.account.name}{#if s.account.link_id}<span class="auto" title="Mis à jour automatiquement">⟳</span>{/if}
          </button>
          <div class="muted small">{KIND_LABELS[s.account.kind]}{s.account.institution ? ` · ${s.account.institution}` : ""}{s.account.archived ? " · clôturé" : ""}</div>
        </div>
      </div>
    </td>
    <td>
      <span class="owners" title={ownersLabel(s)}>
        {#each s.owners as o (o.person_id + o.right)}
          <span class="owner" class:dim={o.right === "nue_propriete"} class:us={o.right === "usufruit"}>
            <Avatar person={personById(o.person_id)} size={22} title="" />
          </span>
        {/each}
        {#if s.owners.some((o) => o.right !== "pleine_propriete")}
          <span class="tag">démembré</span>
        {:else if s.owners.length > 1}
          <span class="tag">joint</span>
        {/if}
      </span>
    </td>
    <td class="right num">
      {money0(s.value_cents)}
      {#if isForeign(s.account.currency) && nativeOf(s.account.id)?.native_cents != null}
        <div class="small muted nowrap" title="Valeur dans la devise du compte, convertie au taux BCE du jour">{moneyIn(nativeOf(s.account.id)!.native_cents!, s.account.currency, 0)}</div>
      {/if}
      {#if s.loan_cents}
        <div class="small muted nowrap" title="Valeur du bien moins le capital restant dû : c'est ce qui t'appartient vraiment.">{money0(s.value_cents + s.loan_cents)} brut</div>
        <div class="small muted nowrap">− {money0(s.loan_cents)} de crédit</div>
      {/if}
      {#if s.weight < 0.9999}
        <div class="small muted" title="Part comptée dans le périmètre affiché">{shareOf(s.weight)} de {money0(s.full_value_cents)}</div>
      {/if}
      {#if !s.last_date}
        <div><span class="pill-warn">jamais mis à jour</span></div>
      {:else if !s.account.archived && !s.account.link_id && daysSince(s.last_date) > STALE_DAYS}
        <div><span class="pill-warn" title="Dernière valeur : {date(s.last_date)}. Ouvre la fiche pour l'actualiser.">à actualiser</span></div>
      {:else}
        <div class="small muted" title={date(s.last_date)}>{relDays(s.last_date)}</div>
      {/if}
      {#if fcOf(s.account.id) && !s.account.archived}
        {@const f = fcOf(s.account.id)!}
        <div class="small muted nowrap" title="Solde prévu à la fin du mois, avec les opérations attendues et tes dépenses courantes (détail dans Budget › Vue d'ensemble).">
          fin du mois <span class:neg-amount={f.end_of_month_cents < 0}>{money0(f.end_of_month_cents)}</span>
        </div>
      {/if}
    </td>
    <td class="right num" class:up={(s.change_30d?.delta_cents ?? 0) > 0} class:down={(s.change_30d?.delta_cents ?? 0) < 0} class:no-change={!s.change_30d || s.change_30d.delta_cents === 0}>
      {s.change_30d && s.change_30d.delta_cents !== 0 ? signedMoney(s.change_30d.delta_cents) : "—"}
    </td>
    <td class="right num" class:up={(s.gain?.gain_cents ?? 0) > 0} class:down={(s.gain?.gain_cents ?? 0) < 0}>
      {#if s.gain}
        {signedMoney(s.gain.gain_cents)}{#if s.gain.stale}<button class="stale" title="Total versé du {s.invested_on ? date(s.invested_on) : '?'} : les versements faits depuis comptent à tort comme plus-value. Clique pour le mettre à jour."
          aria-label="Mettre à jour le total versé de {s.account.name}"
          onclick={(e) => { e.stopPropagation(); openAccount(s.account.id, "invested"); }}> ⚠</button>{/if}
        {#if s.gain.pct !== null}<div class="small muted">{percent(s.gain.pct)}</div>{/if}
      {:else}
        <span class="muted">—</span>
      {/if}
    </td>
    {#if irr === null && livret}
      <td class="right num"><span class:est={livret.source === "suppose"} title="{RATE_SOURCE[livret.source]}. Les livrets n'ont pas de plus-value : leur rendement est leur taux.">{(livret.rate * 100).toLocaleString("fr-FR", { maximumFractionDigits: 2 })} %</span><div class="small muted">taux</div></td>
    {:else}
      <td class="right num" class:up={(irr ?? 0) > 0} class:down={(irr ?? 0) < 0} title={irr !== null && irrSince(s.account.id) ? `Par an depuis le ${date(irrSince(s.account.id)!)}` : undefined}>{irr === null ? "—" : rate(irr)}</td>
    {/if}
    <td class="right num">
      {#if fee && fee.fee > 0}
        <span class="nowrap" class:est={fee.estimated} title={fee.estimated ? `Estimés : ${fee.fee_label}` : "Frais saisis"}>{rate(fee.fee, 2)}</span>
        <div class="small muted">{money0(fee.annual_cents)}</div>
      {:else}<span class="muted">—</span>{/if}
    </td>
    <td class="right num">
      {#if room}<span title={roomTitle(room)}>{room.room_cents > 0 ? money0(room.room_cents) : "plein"}{room.attached_child ? " *" : ""}</span>{:else}<span class="muted">—</span>{/if}
    </td>
  </tr>
{/snippet}

{#if part === "comptes"}
<section class="card">
  <div class="card-head comptes-head">
    <h3>Comptes</h3>
    {#if ind && (ind.returns.irr !== null || ind.fees.annual_cents > 0)}
      <span class="muted small">
        {#if ind.returns.irr !== null}Rendement global {rate(ind.returns.irr)}/an{/if}
        {#if ind.returns.irr !== null && ind.fees.annual_cents > 0} · {/if}
        {#if ind.fees.annual_cents > 0}{money0(ind.fees.annual_cents)} de frais par an ({rate(ind.fees.weighted_fee, 2)}), {moneyCompact(ind.fees.cost_20y_cents)} sur 20 ans <Help topic="glossary.cout_20_ans" />{/if}
      </span>
    {/if}
  </div>
  <div class="table-scroll">
  <table>
    <thead>
      <tr>
        <th>Compte</th>
        <th>Titulaires</th>
        <th class="right">Valeur</th>
        <th class="right">30 jours <Help topic="glossary.variation_30j" /></th>
        <th class="right">Plus-value <Help topic="glossary.plus_value" /></th>
        <th class="right">Rendement / an <Help topic="glossary.tri" /></th>
        <th class="right">Frais / an <Help topic="account.fee" /></th>
        <th class="right">Reste à verser <Help topic="glossary.reste_a_verser" /></th>
      </tr>
    </thead>
    {#each groups as g (g.cat)}
      {@const open = !collapsed[g.cat]}
      <tbody class="grp" style:--cat={categoryColorVar(g.cat)}>
        <tr class="group" class:closed={!open} onclick={() => toggleGroup(g.cat)}>
          <th colspan={viewport.phone ? 1 : 2} scope="rowgroup">
            <span class="group-title">
              <button class="chevron" class:open aria-expanded={open}
                aria-label="{open ? 'Replier' : 'Déplier'} {CATEGORY_LABELS[g.cat]}"
                onclick={(e) => { e.stopPropagation(); toggleGroup(g.cat); }}>
                <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true"><path d="M6 4l4 4-4 4" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>
              </button>
              <span class="cat-name">{CATEGORY_LABELS[g.cat]}</span>
              <span class="count">{g.rows.length} {g.rows.length > 1 ? "comptes" : "compte"}</span>
              {#if g.total > 0 && groupsGross > 0}<span class="cat-share">{shareOf(g.total / groupsGross)}</span>{/if}
              {#if g.cat === "crypto"}<button class="bridge group-link" onclick={(e) => { e.stopPropagation(); openCrypto("positions"); }}>Plus-values et impôts</button>{/if}
            </span>
          </th>
          <th class="right num cat-total">{money0(g.total)}</th>
          <th class="right num cat-delta" class:up={g.change30 > 0} class:down={g.change30 < 0}>
            {g.change30 !== 0 ? signedMoney(g.change30) : ""}
          </th>
          <th colspan="4" class="extra"></th>
        </tr>
        {#if open}
          {#each g.rows as s (s.account.id)}{@render accountRow(s)}{/each}
        {/if}
      </tbody>
    {/each}
    {#if archived.length}
      <tbody>
        <tr class="group">
          <th colspan="8" scope="rowgroup" class="archived-head">
            <button class="row-link muted" aria-expanded={showArchived} onclick={() => (showArchived = !showArchived)}>
              {showArchived ? "▾" : "▸"} Comptes clôturés ({archived.length})
            </button>
          </th>
        </tr>
        {#if showArchived}
          {#each archived as s (s.account.id)}{@render accountRow(s)}{/each}
        {/if}
      </tbody>
    {/if}
  </table>
  </div>
  {#if ind && ind.fees.accounts.some((f) => f.estimated && f.fee > 0)}
    <details class="more foot"><summary>Lire le tableau</summary><p class="muted small">Frais en italique : estimés (frais de tes fonds, sinon tarif habituel de l'établissement, sinon moyenne du marché). Ouvre le compte pour saisir les frais réels.{#if data.accounts.some((a) => a.loan_cents)} Les crédits immobiliers sont déduits de leur bien (valeur brute et crédit sous la valeur), c'est pourquoi ils ne figurent pas dans les Dettes.{/if}{#if ind?.ceilings.accounts.some((c) => c.attached_child)} * PEA d'un enfant de 18 à 24 ans : 20 000 € de plafond, en le supposant rattaché au foyer fiscal de ses parents (150 000 € sinon).{/if}</p></details>
  {/if}
</section>
{/if}

<style>
  .comptes-head { align-items: baseline; flex-wrap: wrap; gap: 8px; }
  .table-scroll { overflow-x: auto; }
  .est { font-style: italic; }
  .foot { margin: 8px 0 0; }
  .stale { color: var(--warn); cursor: pointer; border: 0; background: none; padding: 0; font: inherit; }
  .hero { padding: 4px 4px 0; display: flex; justify-content: space-between; align-items: flex-end; gap: 16px; flex-wrap: wrap; }
  .label { font-size: 13px; }
  .export { margin-top: 6px; }
  .total { font-size: 40px; font-weight: 650; letter-spacing: -0.02em; margin: 4px 0 6px; }
  .trend { font-size: 15px; font-weight: 550; display: flex; gap: 6px; align-items: baseline; flex-wrap: wrap; }
  .trend .muted { font-weight: 400; }
  .sep { margin: 0 2px; }
  .side { display: flex; gap: 12px; }
  .stat { padding: 12px 16px; display: flex; flex-direction: column; gap: 2px; min-width: 200px; }
  .stat-value { font-size: 18px; font-weight: 600; white-space: nowrap; }
  .center-total { font-size: 18px; font-weight: 650; text-align: center; }
  .grid { display: grid; grid-template-columns: minmax(0, 2fr) minmax(280px, 1fr); gap: 16px; }
  .tools { display: flex; gap: 8px; }
  .owners { display: inline-flex; align-items: center; }
  .owner { margin-right: -6px; display: inline-flex; }
  .owner.dim { opacity: 0.55; }
  .owner.us { outline: 2px dashed var(--text-muted); border-radius: 50%; outline-offset: 1px; }
  .tag { margin-left: 12px; font-size: 12px; color: var(--text-muted); border: 1px solid var(--border); border-radius: 999px; padding: 1px 7px; }
  .card-head { display: flex; justify-content: space-between; align-items: flex-start; margin-bottom: 12px; }
  h3 { font-size: 15px; margin-bottom: 4px; }
  .small { font-size: 12px; }
  .legend { display: flex; gap: 16px; flex-wrap: wrap; font-size: 12px; color: var(--text-secondary); margin-top: 8px; }
  .legend span { display: inline-flex; align-items: center; gap: 6px; }
  .legend-item { display: inline-flex; align-items: center; gap: 6px; background: none; border: 0; padding: 0; font: inherit; color: inherit; cursor: pointer; }
  .legend-item:hover { color: var(--text-primary); }
  .legend-item.off, .alloc-list li.off { opacity: 0.45; }
  .alloc-list .linklike { background: none; border: 0; padding: 0; color: inherit; cursor: pointer; text-align: left; font: inherit; }
  .alloc-list .linklike:hover { text-decoration: underline; }
  .placeholder { height: 200px; display: grid; place-items: center; text-align: center; }
  .donut { position: relative; }
  .donut-center { position: absolute; inset: 0; display: grid; place-items: center; pointer-events: none; }
  .alloc-list { list-style: none; margin: 12px 0 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  .alloc-list li { display: flex; flex-wrap: wrap; gap: 2px 10px; align-items: center; }
  /* The name keeps at least 9 em; if the card is narrower, the figures go under it. */
  .alloc-list .name { flex: 1 1 9em; min-width: 0; }
  .alloc-list .num { margin-left: auto; }
  .alloc-list .num:last-child { min-width: 90px; text-align: right; margin-left: 0; }
  table { width: 100%; border-collapse: collapse; margin-top: 8px; }
  th { text-align: left; font-weight: 500; font-size: 12px; color: var(--text-muted); padding: 8px; border-bottom: 1px solid var(--border); }
  td { padding: 10px 8px; border-bottom: 1px solid var(--border); }
  tbody tr { cursor: pointer; }
  tbody tr:hover { background: var(--surface-2); }
  tbody tr:last-child td { border-bottom: none; }
  tr.archived { opacity: 0.55; }
  .right { text-align: right; }
  .acc { display: flex; align-items: center; gap: 10px; }
  .pill-warn {
    display: inline-block; margin-top: 3px; font-size: 12px; color: var(--warn);
    border: 1px solid color-mix(in srgb, var(--warn) 45%, transparent); border-radius: 999px; padding: 0 7px; white-space: nowrap;
  }
  .neg-amount { color: var(--bad); }
  .row-link { border: none; background: none; padding: 0; font: inherit; color: inherit; cursor: pointer; text-align: left; }
  .row-link:hover { text-decoration: underline; }
  /* Category header: band tinted with the category color, bar on the left,
     name and total in bold; the accounts below are indented. */
  tr.group th {
    padding: 11px 8px; font-size: 14px; font-weight: 650; color: var(--text-primary);
    background: color-mix(in srgb, var(--cat, var(--text-muted)) 9%, var(--surface-2));
    border-bottom: 1px solid var(--border);
  }
  tr.group th:first-child { box-shadow: inset 4px 0 0 var(--cat, var(--border)); padding-left: 10px; }
  tr.group { cursor: pointer; }
  tr.group:hover th { background: color-mix(in srgb, var(--cat, var(--text-muted)) 15%, var(--surface-2)); }
  tbody.grp + tbody tr.group th, tbody.grp + tbody.grp tr.group th { border-top: 14px solid var(--surface-1); }
  tbody.grp tr.group.closed th { border-bottom-color: transparent; }
  .group-title { display: inline-flex; align-items: center; gap: 8px; }
  .chevron {
    display: inline-grid; place-items: center; width: 22px; height: 22px; padding: 0;
    border: 0; border-radius: 6px; background: none; color: var(--text-secondary); cursor: pointer;
  }
  .chevron:hover { background: var(--surface-3); color: var(--text-primary); }
  .chevron svg { transition: transform 0.15s ease; }
  .chevron.open svg { transform: rotate(90deg); }
  .cat-name { letter-spacing: -0.01em; }
  .count, .cat-share { font-size: 12px; font-weight: 500; color: var(--text-muted); }
  .cat-share { padding: 1px 7px; border-radius: 999px; background: var(--surface-3); color: var(--text-secondary); }
  .cat-total { font-size: 15px; }
  .cat-delta { font-weight: 500; }
  tr.group th.up { color: var(--good); }
  tr.group th.down { color: var(--bad); }
  tbody.grp td:first-child { padding-left: 44px; }
  .nowrap { white-space: nowrap; }
  .group-link { margin-left: 4px; font-weight: 400; font-size: 12px; }
  tr.group th.archived-head { background: none; font-size: 12px; font-weight: 600; color: var(--text-secondary); box-shadow: none; padding-top: 18px; }
  .auto { color: var(--text-muted); font-size: 12px; margin-left: 6px; }
  .fx-box { margin-top: 12px; padding-top: 10px; border-top: 1px solid var(--border); display: flex; flex-direction: column; gap: 4px; }
  .fx-box b { font-weight: 600; }
  .fx-box .warn-text { color: var(--warn); }
  .fx-box .num { margin-left: 6px; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 900px) {
    .grid { grid-template-columns: minmax(0, 1fr); }
  }
  /* Phone and tablet: account, value and 30-day change only; the rest is in the
     account sheet (9 columns do not fit next to the rail, ≤ 1100 px). */
  @media (max-width: 1100px) {
    table, tbody { display: block; }
    thead, tbody tr:not(.group) > td:nth-child(2), tbody tr:not(.group) > td:nth-child(n + 5), tr.group .extra { display: none; }
    tbody tr { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; border-bottom: 1px solid var(--border); }
    tbody tr > * { display: block; border-bottom: none !important; }
    tbody tr > :first-child { grid-column: 1; grid-row: 1 / span 2; }
    tbody tr > :nth-child(3), tr.group > :nth-child(2) { grid-column: 2; grid-row: 1; padding-bottom: 0; }
    tbody tr > :nth-child(4), tr.group > :nth-child(3) { grid-column: 2; grid-row: 2; padding-top: 0; }
    tbody.grp td:first-child { padding-left: 16px; }
    tbody tr:not(.group) > td:nth-child(4):empty, td.no-change { display: none; }
    /* Category header: one tinted band (not one per cell, which left gaps). */
    tr.group { background: color-mix(in srgb, var(--cat, var(--text-muted)) 9%, var(--surface-2)); box-shadow: inset 4px 0 0 var(--cat, var(--border)); }
    tr.group:hover { background: color-mix(in srgb, var(--cat, var(--text-muted)) 15%, var(--surface-2)); }
    tr.group th, tr.group:hover th, tr.group th:first-child { background: none; box-shadow: none; border: none !important; padding: 6px 8px; }
    tr.group th:first-child { padding-left: 10px; }
    tbody.grp + tbody tr.group, tbody.grp + tbody.grp tr.group { margin-top: 14px; }
    tbody.grp tr.group th, tbody.grp + tbody.grp tr.group th { border-top: none; }
    .group-title { flex-wrap: wrap; row-gap: 2px; column-gap: 6px; }
    .count, .cat-share { white-space: nowrap; }
    .hero .side { flex-wrap: wrap; width: 100%; }
    .hero .stat { min-width: 0; flex: 1 1 140px; }
    .hero .stat { padding: 10px 12px; }
    .stat-value { white-space: normal; font-size: 17px; }
    .total { font-size: 32px; }
    td { padding: 10px 4px; }
    .card-head { flex-wrap: wrap; gap: 8px; }
    .tools { flex-wrap: wrap; }
  }
</style>
