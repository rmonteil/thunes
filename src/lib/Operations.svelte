<script lang="ts">
  // Page « Opérations » : tout l'historique des comptes, avec statistiques,
  // graphiques, filtres et catégories modifiables.
  import { onMount } from "svelte";
  import {
    api,
    errorMessage,
    type Account,
    type Link,
    type OperationFilter,
    type OperationRow,
    type OperationsOverview,
    type OpCategory,
    type Scope,
  } from "./api";
  import Chart from "./Chart.svelte";
  import { RULE_CHOICES, categoryLabel } from "./financeLabels";
  import { date, money, money0, moneyCompact, shareOf } from "./format";
  import { cssVar } from "./theme";

  let {
    scope = null,
    accounts,
    onImport,
    onChanged,
  }: { scope?: Scope | null; accounts: Account[]; onImport: () => void; onChanged: () => void } = $props();

  const PAGE = 100;
  type Period = "3m" | "12m" | "annee" | "annee_prec" | "tout" | "perso";
  const PERIODS: [Period, string][] = [
    ["3m", "3 mois"],
    ["12m", "12 mois"],
    ["annee", "Cette année"],
    ["annee_prec", "Année dernière"],
    ["tout", "Tout"],
    ["perso", "Dates…"],
  ];

  let period = $state<Period>("12m");
  let from = $state("");
  let to = $state("");
  let text = $state("");
  let accountIds = $state<number[]>([]);
  let category = $state("");
  let direction = $state<"tout" | "credits" | "debits">("tout");
  let minEuros = $state("");
  let maxEuros = $state("");
  let includeInternal = $state(false);
  let sort = $state<NonNullable<OperationFilter["sort"]>>("date_desc");
  let offset = $state(0);

  let data = $state<OperationsOverview | null>(null);
  let error = $state("");
  let loading = $state(false);
  let links = $state<Link[]>([]);
  let fetching = $state(false);
  let fetchNote = $state("");
  let selected = $state<Set<number>>(new Set());
  let bulkCategory = $state("");
  /** Proposition de règle après un changement de catégorie. */
  let rulePrompt = $state<{ ids: number[]; pattern: string; category: string } | null>(null);

  const accountName = (id: number) => accounts.find((a) => a.id === id)?.name ?? "Compte supprimé";

  function iso(d: Date) {
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }

  function range(): { from: string | null; to: string | null } {
    const now = new Date();
    switch (period) {
      case "3m":
        return { from: iso(new Date(now.getFullYear(), now.getMonth() - 2, 1)), to: null };
      case "12m":
        return { from: iso(new Date(now.getFullYear(), now.getMonth() - 11, 1)), to: null };
      case "annee":
        return { from: `${now.getFullYear()}-01-01`, to: null };
      case "annee_prec":
        return { from: `${now.getFullYear() - 1}-01-01`, to: `${now.getFullYear() - 1}-12-31` };
      case "perso":
        return { from: from || null, to: to || null };
      default:
        return { from: null, to: null };
    }
  }

  const euros = (s: string) => {
    const v = parseFloat(s.replace(/\s/g, "").replace(",", "."));
    return Number.isFinite(v) ? Math.round(Math.abs(v) * 100) : null;
  };

  function filter(): OperationFilter {
    const r = range();
    return {
      ...r,
      text,
      accounts: accountIds,
      categories: category && category !== "_aucune" ? [category] : [],
      uncategorized: category === "_aucune",
      direction,
      min_cents: euros(minEuros),
      max_cents: euros(maxEuros),
      include_internal: includeInternal,
      sort,
      offset,
      limit: PAGE,
    };
  }

  let seq = 0;
  async function load() {
    const n = ++seq;
    loading = true;
    try {
      const d = await api.operationsOverview(scope ? ($state.snapshot(scope) as Scope) : null, filter());
      if (n !== seq) return;
      data = d;
      error = "";
    } catch (e) {
      error = errorMessage(e);
    } finally {
      if (n === seq) loading = false;
    }
  }

  // Recharge à chaque changement de filtre (la recherche texte attend la fin de la frappe).
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    void [period, from, to, accountIds.length, category, direction, minEuros, maxEuros, includeInternal, sort, offset, JSON.stringify(scope)];
    load();
  });
  $effect(() => {
    void text;
    clearTimeout(timer);
    timer = setTimeout(() => {
      offset = 0;
      load();
    }, 250);
  });
  function resetPage() {
    offset = 0;
    selected = new Set();
  }

  onMount(async () => {
    try {
      links = (await api.listLinks()).filter((l) => l.provider === "enable_banking");
    } catch {
      /* rien : pas de connexion */
    }
  });

  async function fetchHistory() {
    fetching = true;
    fetchNote = "";
    const notes: string[] = [];
    for (const l of links) {
      try {
        const r = await api.bankFetchHistory(l.id);
        notes.push(`${r.label} : ${r.message}`);
      } catch (e) {
        notes.push(`${l.label} : ${errorMessage(e)}`);
      }
    }
    fetchNote = notes.join(" · ");
    fetching = false;
    await load();
    onChanged();
  }

  // ---------------------------------------------------------- catégories

  function keyToCategory(key: string): OpCategory {
    if (key.includes(":")) {
      const [type, kind] = key.split(":");
      return { type, kind } as OpCategory;
    }
    return { type: key } as OpCategory;
  }
  const catLabel = (key: string) => categoryLabel(keyToCategory(key));

  /** Libellé réduit à ses mots (sans numéros), pour proposer une règle. */
  function stem(o: OperationRow) {
    const base = (o.counterparty && o.counterparty.trim()) || o.label;
    return base
      .toUpperCase()
      .split(/\s+/)
      .filter((w) => w && !/\d/.test(w))
      .slice(0, 3)
      .join(" ");
  }

  async function setCategory(ids: number[], key: string) {
    try {
      await api.setOperationsCategory(ids, key || null);
      const one = ids.length === 1 ? data?.operations.find((o) => o.id === ids[0]) : null;
      rulePrompt = key && one && stem(one).length >= 3 ? { ids, pattern: stem(one), category: key } : null;
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function makeRule() {
    if (!rulePrompt) return;
    try {
      await api.setOperationsCategory(rulePrompt.ids, rulePrompt.category, rulePrompt.pattern);
      rulePrompt = null;
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function applyBulk() {
    if (!bulkCategory || selected.size === 0) return;
    await setCategory([...selected], bulkCategory === "_auto" ? "" : bulkCategory);
    rulePrompt = null;
    selected = new Set();
    bulkCategory = "";
  }

  let editing = $state<number | null>(null);
  let noteDraft = $state("");
  function editNote(o: OperationRow) {
    editing = o.id;
    noteDraft = o.note;
  }
  async function saveNote(id: number) {
    try {
      await api.setOperationNote(id, noteDraft);
      editing = null;
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function toggle(id: number) {
    const s = new Set(selected);
    if (s.has(id)) s.delete(id);
    else s.add(id);
    selected = s;
  }

  function exportCsv() {
    if (!data) return;
    const esc = (s: string) => `"${s.replace(/"/g, '""')}"`;
    const lines = ["date;compte;libellé;contrepartie;catégorie;montant;note"].concat(
      data.operations.map((o) =>
        [o.date, esc(accountName(o.account_id)), esc(o.label), esc(o.counterparty ?? ""), esc(catLabel(o.category_key)),
          (o.amount_cents / 100).toFixed(2).replace(".", ","), esc(o.note)].join(";"),
      ),
    );
    const blob = new Blob(["﻿" + lines.join("\n")], { type: "text/csv" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = "operations.csv";
    a.click();
    URL.revokeObjectURL(a.href);
  }

  // ---------------------------------------------------------- graphiques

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

  const expenseCats = $derived(
    (data?.categories ?? []).filter((c) => c.total_cents < 0 && c.key !== "interne" && c.key !== "epargne" && !c.key.startsWith("revenu")),
  );

  const flowsOption = $derived.by(() => {
    if (!data) return {};
    const ms = data.months;
    return {
      animation: false,
      legend: { top: 0, right: 0, textStyle: { color: cssVar("var(--text-secondary)") }, itemWidth: 10, itemHeight: 10 },
      grid: { left: 8, right: 8, top: 32, bottom: 4, containLabel: true },
      tooltip: { trigger: "axis", axisPointer: { type: "shadow" }, ...tooltip(), valueFormatter: (v: number) => money0(v * 100) },
      xAxis: { type: "category", data: ms.map((m) => monthLabel(m.month)), ...axis(), axisTick: { show: false } },
      yAxis: yAxis(),
      series: [
        { name: "Revenus", type: "bar", barGap: "8%", barMaxWidth: 16, itemStyle: { color: cssVar("var(--series-3)"), borderRadius: [3, 3, 0, 0] }, data: ms.map((m) => m.income_cents / 100) },
        { name: "Dépenses", type: "bar", barMaxWidth: 16, itemStyle: { color: cssVar("var(--series-2)"), borderRadius: [3, 3, 0, 0] }, data: ms.map((m) => m.expense_cents / 100) },
        { name: "Reste", type: "line", smooth: true, symbol: "none", lineStyle: { width: 2, color: cssVar("var(--series-1)") }, itemStyle: { color: cssVar("var(--series-1)") },
          data: ms.map((m) => (m.income_cents - m.expense_cents) / 100) },
      ],
    };
  });

  const donutOption = $derived.by(() => {
    if (!data) return {};
    const top = expenseCats.slice(0, 7);
    const rest = expenseCats.slice(7).reduce((s, c) => s - c.total_cents, 0);
    const items = top.map((c) => ({ name: catLabel(c.key), value: -c.total_cents / 100 }));
    if (rest > 0) items.push({ name: "Autres", value: rest / 100 });
    return {
      animation: false,
      color: palette(),
      tooltip: { trigger: "item", ...tooltip(), valueFormatter: (v: number) => money0(v * 100) },
      series: [{ type: "pie", radius: ["52%", "78%"], itemStyle: { borderColor: cssVar("var(--surface-1)"), borderWidth: 2 }, label: { show: false }, data: items }],
    };
  });

  // Tendances : dépenses mensuelles des 6 premiers postes, empilées.
  const trendOption = $derived.by(() => {
    if (!data) return {};
    const keys = expenseCats.slice(0, 6).map((c) => c.key);
    const ms = data.months;
    return {
      animation: false,
      color: palette(),
      legend: { top: 0, left: 0, textStyle: { color: cssVar("var(--text-secondary)") }, itemWidth: 10, itemHeight: 10, type: "scroll" },
      grid: { left: 8, right: 8, top: 36, bottom: 4, containLabel: true },
      tooltip: { trigger: "axis", axisPointer: { type: "shadow" }, ...tooltip(), valueFormatter: (v: number) => money0(v * 100) },
      xAxis: { type: "category", data: ms.map((m) => monthLabel(m.month)), ...axis(), axisTick: { show: false } },
      yAxis: yAxis(),
      series: keys.map((k) => ({
        name: catLabel(k),
        type: "bar",
        stack: "dep",
        barMaxWidth: 22,
        data: ms.map((m) => (m.by_category[k] ?? 0) / 100),
      })),
    };
  });

  const net = $derived(data ? data.income_cents - data.expense_cents : 0);
  const pages = $derived(data ? Math.ceil(data.total / PAGE) : 0);
  const coverageAll = $derived.by(() => {
    if (!data?.coverage.length) return null;
    const first = data.coverage.map((c) => c.first).sort()[0];
    const last = data.coverage.map((c) => c.last).sort().at(-1)!;
    const count = data.coverage.reduce((s, c) => s + c.count, 0);
    return { first, last, count };
  });
  const gapMonths = (g: string[]) => g.map((m) => monthLabel(m)).join(", ");
</script>

<div class="wrap">
  <section class="card head">
    <div>
      <h2>Tout l'historique</h2>
      {#if coverageAll}
        <p class="muted">
          {coverageAll.count.toLocaleString("fr-FR")} opérations du {date(coverageAll.first)} au {date(coverageAll.last)}
          sur {data!.coverage.length} compte{data!.coverage.length > 1 ? "s" : ""}.
        </p>
      {:else if data}
        <p class="muted">Aucune opération pour l'instant : connecte une banque ou importe tes relevés.</p>
      {/if}
    </div>
    <div class="head-actions">
      {#if links.length}
        <button class="btn" onclick={fetchHistory} disabled={fetching} title="Redemande à chaque banque toutes les opérations qu'elle accepte de fournir">
          {fetching ? "Récupération…" : "Récupérer tout l'historique"}
        </button>
      {/if}
      <button class="btn ghost" onclick={onImport} title="Importer des dizaines de relevés PDF d'un coup pour remonter plus loin">Importer des relevés</button>
    </div>
  </section>
  {#if fetchNote}<p class="note">{fetchNote}</p>{/if}
  {#if error}<p class="error">{error}</p>{/if}

  {#if data?.coverage.length}
    <section class="coverage">
      {#each data.coverage as c}
        <div class="cov">
          <b>{accountName(c.account_id)}</b>
          <span class="muted small">{date(c.first)} → {date(c.last)} · {c.count} op.
            {#if c.from_bank && c.from_import}({c.from_bank} banque, {c.from_import} relevés){:else if c.from_bank}(banque){:else}(relevés){/if}</span>
          {#if c.gaps.length}
            <span class="gap small" title="Mois sans aucune opération : il manque peut-être des relevés">Trous : {gapMonths(c.gaps.slice(0, 4))}{c.gaps.length > 4 ? ` +${c.gaps.length - 4}` : ""}</span>
          {/if}
        </div>
      {/each}
    </section>
  {/if}

  <section class="card filters">
    <div class="periods">
      {#each PERIODS as [p, label]}
        <button class="tab" class:active={period === p} onclick={() => { period = p; resetPage(); }}>{label}</button>
      {/each}
      {#if period === "perso"}
        <input class="input date" type="date" bind:value={from} onchange={resetPage} aria-label="Du" />
        <input class="input date" type="date" bind:value={to} onchange={resetPage} aria-label="Au" />
      {/if}
    </div>
    <div class="row">
      <input class="input grow" placeholder="Rechercher un libellé, un bénéficiaire, une note…" bind:value={text} />
      <select class="input" bind:value={category} onchange={resetPage} aria-label="Catégorie">
        <option value="">Toutes les catégories</option>
        <option value="_aucune">Non catégorisées</option>
        {#each RULE_CHOICES as c}<option value={c.value}>{c.label}</option>{/each}
      </select>
      <select class="input" bind:value={direction} onchange={resetPage} aria-label="Sens">
        <option value="tout">Débits et crédits</option>
        <option value="debits">Débits</option>
        <option value="credits">Crédits</option>
      </select>
      <input class="input amount" placeholder="Min €" bind:value={minEuros} onchange={resetPage} aria-label="Montant minimum" />
      <input class="input amount" placeholder="Max €" bind:value={maxEuros} onchange={resetPage} aria-label="Montant maximum" />
    </div>
    <div class="row wrap-row">
      {#each accounts.filter((a) => data?.coverage.some((c) => c.account_id === a.id)) as a}
        <button
          class="chip"
          class:active={accountIds.includes(a.id)}
          onclick={() => {
            accountIds = accountIds.includes(a.id) ? accountIds.filter((x) => x !== a.id) : [...accountIds, a.id];
            resetPage();
          }}>{a.name}</button>
      {/each}
      <span class="spacer"></span>
      <label class="check"><input type="checkbox" bind:checked={includeInternal} onchange={resetPage} /> Virements entre mes comptes</label>
    </div>
  </section>

  {#if data}
    <section class="kpis">
      <div class="card kpi"><span class="muted">Revenus</span><b class="pos">{money0(data.income_cents)}</b><span class="muted small">{money0(data.avg_income_cents)} / mois</span></div>
      <div class="card kpi"><span class="muted">Dépenses</span><b>{money0(data.expense_cents)}</b><span class="muted small">{money0(data.avg_expense_cents)} / mois</span></div>
      <div class="card kpi"><span class="muted">Épargne placée</span><b>{money0(data.savings_cents)}</b><span class="muted small">versements vers des placements</span></div>
      <div class="card kpi"><span class="muted">Reste</span><b class:pos={net > 0} class:neg={net < 0}>{money0(net)}</b>
        <span class="muted small">{data.income_cents > 0 ? `${shareOf(net / data.income_cents)} des revenus` : "revenus − dépenses"}</span></div>
      <div class="card kpi"><span class="muted">Opérations</span><b>{data.total.toLocaleString("fr-FR")}</b>
        <span class="muted small">{data.unknown_share > 0 ? `${shareOf(data.unknown_share)} des dépenses non catégorisées` : "toutes catégorisées"}</span></div>
    </section>

    {#if data.months.length}
      <section class="grid2">
        <div class="card"><h3>Revenus et dépenses par mois</h3><Chart option={flowsOption} height="260px" /></div>
        <div class="card"><h3>Dépenses par catégorie</h3>
          <div class="donut">
            <Chart option={donutOption} height="220px" />
            <ul class="legend">
              {#each expenseCats.slice(0, 8) as c, i}
                <li>
                  <button class="linklike" onclick={() => { category = c.key; resetPage(); }}>
                    <span class="dot" style:background={`var(--series-${(i % 8) + 1})`}></span>{catLabel(c.key)}
                  </button>
                  <span class="num">{money0(-c.total_cents)}<span class="muted small"> · {money0(c.monthly_cents)}/mois</span></span>
                </li>
              {/each}
            </ul>
          </div>
        </div>
      </section>
      {#if data.months.length > 1 && expenseCats.length}
        <section class="card"><h3>Tendances des principaux postes</h3><Chart option={trendOption} height="260px" /></section>
      {/if}
      <section class="grid2">
        <div class="card">
          <h3>Où va l'argent</h3>
          <table class="compact">
            <tbody>
              {#each data.top_counterparties as c}
                <tr>
                  <td class="label"><button class="linklike" onclick={() => { text = c.label; }}>{c.label}</button></td>
                  <td class="num muted small">{c.count}×</td>
                  <td class="num">{money0(-c.total_cents)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        <div class="card">
          <h3>Plus grosses dépenses</h3>
          <table class="compact">
            <tbody>
              {#each data.largest_expenses as o}
                <tr><td class="nowrap muted">{date(o.date)}</td><td class="label" title={o.label}>{o.label}</td><td class="num">{money(o.amount_cents)}</td></tr>
              {/each}
            </tbody>
          </table>
        </div>
      </section>
    {/if}

    <section class="card">
      <div class="list-head">
        <h3>{data.total.toLocaleString("fr-FR")} opération{data.total > 1 ? "s" : ""}{loading ? "…" : ""}</h3>
        <span class="spacer"></span>
        {#if selected.size}
          <span class="muted">{selected.size} sélectionnée(s)</span>
          <select class="input" bind:value={bulkCategory} aria-label="Catégorie à appliquer">
            <option value="">Classer en…</option>
            <option value="_auto">Catégorie automatique</option>
            {#each RULE_CHOICES as c}<option value={c.value}>{c.label}</option>{/each}
          </select>
          <button class="btn" disabled={!bulkCategory} onclick={applyBulk}>Appliquer</button>
        {/if}
        <select class="input" bind:value={sort} onchange={resetPage} aria-label="Tri">
          <option value="date_desc">Plus récentes</option>
          <option value="date_asc">Plus anciennes</option>
          <option value="montant_asc">Plus grosses dépenses</option>
          <option value="montant_desc">Plus gros crédits</option>
        </select>
        <button class="btn ghost" onclick={exportCsv} title="Exporte la page affichée">CSV</button>
      </div>

      {#if rulePrompt}
        <div class="rule">
          Classer automatiquement toutes les opérations contenant « <b>{rulePrompt.pattern}</b> » en « {catLabel(rulePrompt.category)} » ?
          <button class="btn small-btn" onclick={makeRule}>Créer la règle</button>
          <button class="btn ghost small-btn" onclick={() => (rulePrompt = null)}>Non merci</button>
        </div>
      {/if}

      <table>
        <thead>
          <tr>
            <th><input type="checkbox" aria-label="Tout sélectionner"
              checked={data.operations.length > 0 && data.operations.every((o) => selected.has(o.id))}
              onchange={(e) => (selected = (e.target as HTMLInputElement).checked ? new Set(data!.operations.map((o) => o.id)) : new Set())} /></th>
            <th>Date</th><th>Compte</th><th>Libellé</th><th>Catégorie</th><th class="num">Montant</th>
          </tr>
        </thead>
        <tbody>
          {#each data.operations as o (o.id)}
            <tr class:internal={o.category_key === "interne"}>
              <td><input type="checkbox" checked={selected.has(o.id)} onchange={() => toggle(o.id)} aria-label="Sélectionner" /></td>
              <td class="nowrap">{date(o.date)}</td>
              <td class="acc" title={accountName(o.account_id)}>{accountName(o.account_id)}</td>
              <td class="label">
                <span title={o.label}>{o.label}</span>
                {#if o.counterparty && !o.label.toUpperCase().includes(o.counterparty.toUpperCase())}<span class="muted small"> · {o.counterparty}</span>{/if}
                {#if editing === o.id}
                  <form class="note-form" onsubmit={(e) => { e.preventDefault(); saveNote(o.id); }}>
                    <!-- svelte-ignore a11y_autofocus -->
                    <input class="input" bind:value={noteDraft} placeholder="Note" autofocus onkeydown={(e) => e.key === "Escape" && (editing = null)} />
                    <button class="btn small-btn">OK</button>
                  </form>
                {:else}
                  <button class="note-btn" class:has={!!o.note} title={o.note || "Ajouter une note"} onclick={() => editNote(o)}>{o.note ? `✎ ${o.note}` : "✎"}</button>
                {/if}
              </td>
              <td>
                <select class="input cat" class:unknown={o.category_key === "inconnu"} class:manual={o.manual}
                  value={o.category_key === "inconnu" ? "" : o.category_key}
                  onchange={(e) => setCategory([o.id], (e.target as HTMLSelectElement).value)}
                  title={o.manual ? "Catégorie choisie à la main" : "Catégorie automatique"}>
                  <option value="">{o.category_key === "inconnu" ? "À classer…" : "Automatique"}</option>
                  {#each RULE_CHOICES as c}<option value={c.value}>{c.label}</option>{/each}
                </select>
              </td>
              <td class="num strong" class:pos={o.amount_cents > 0}>{money(o.amount_cents)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      {#if pages > 1}
        <div class="pager">
          <button class="btn ghost" disabled={offset === 0} onclick={() => (offset = Math.max(0, offset - PAGE))}>← Précédentes</button>
          <span class="muted">Page {Math.floor(offset / PAGE) + 1} / {pages}</span>
          <button class="btn ghost" disabled={offset + PAGE >= data.total} onclick={() => (offset += PAGE)}>Suivantes →</button>
        </div>
      {/if}
    </section>
  {/if}
</div>

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .card { background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius); padding: 18px; display: flex; flex-direction: column; gap: 10px; min-width: 0; }
  .head { flex-direction: row; justify-content: space-between; align-items: flex-start; gap: 16px; }
  .head-actions { display: flex; gap: 8px; flex-wrap: wrap; }
  h2 { font-size: 18px; }
  h3 { font-size: 14px; font-weight: 600; }
  p { margin: 0; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  .error { color: var(--bad); margin: 0; }
  .note { margin: 0; color: var(--text-secondary); font-size: 13px; }
  .pos { color: var(--good); }
  .neg { color: var(--bad); }
  .coverage { display: flex; gap: 10px; flex-wrap: wrap; }
  .cov { background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 8px 12px; display: flex; flex-direction: column; gap: 2px; }
  .gap { color: var(--series-4); }
  .filters { gap: 10px; }
  .periods, .row { display: flex; gap: 8px; align-items: center; }
  .wrap-row { flex-wrap: wrap; }
  .grow { flex: 1; min-width: 240px; width: auto; }
  .row select.input { width: auto; flex: 0 0 auto; max-width: 240px; }
  .amount { width: 90px; }
  .date { width: 150px; }
  .tab, .chip { border: 1px solid var(--border); background: var(--surface-1); padding: 5px 12px; border-radius: 999px; cursor: pointer; color: var(--text-secondary); font-size: 13px; }
  .tab.active, .chip.active { background: var(--surface-3); color: var(--text-primary); border-color: var(--text-muted); }
  .check { display: flex; gap: 6px; align-items: center; color: var(--text-secondary); font-size: 13px; }
  .spacer { flex: 1; }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(170px, 1fr)); gap: 12px; }
  .kpi { gap: 2px; }
  .kpi b { font-size: 22px; font-variant-numeric: tabular-nums; }
  .grid2 { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; }
  @media (max-width: 1000px) { .grid2 { grid-template-columns: 1fr; } }
  .donut { display: grid; grid-template-columns: 200px 1fr; gap: 12px; align-items: center; }
  .legend { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
  .legend li { display: flex; justify-content: space-between; gap: 8px; }
  .dot { display: inline-block; width: 9px; height: 9px; border-radius: 50%; margin-right: 6px; }
  .linklike { background: none; border: none; padding: 0; color: inherit; cursor: pointer; text-align: left; font: inherit; }
  .linklike:hover { color: var(--accent); }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { text-align: left; font-weight: 500; color: var(--text-secondary); font-size: 12px; padding: 6px 8px; border-bottom: 1px solid var(--border); }
  td { padding: 5px 8px; border-bottom: 1px solid var(--border); vertical-align: middle; }
  .compact td { padding: 5px 4px; }
  .num { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .nowrap { white-space: nowrap; }
  .strong { font-weight: 600; }
  .label { max-width: 460px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .acc { max-width: 140px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-secondary); }
  tr.internal td { opacity: 0.55; }
  .cat { padding: 3px 6px; font-size: 12px; max-width: 190px; }
  .cat.unknown { border-color: var(--series-4); }
  .cat.manual { border-color: var(--accent); }
  .note-btn { background: none; border: none; color: var(--text-muted); cursor: pointer; font-size: 12px; margin-left: 4px; opacity: 0; }
  tr:hover .note-btn, .note-btn.has { opacity: 1; }
  .note-form { display: inline-flex; gap: 4px; margin-left: 6px; }
  .note-form .input { padding: 2px 6px; font-size: 12px; width: 180px; }
  .list-head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .rule { background: color-mix(in srgb, var(--accent) 10%, transparent); border-radius: var(--radius-sm); padding: 8px 12px; display: flex; gap: 10px; align-items: center; flex-wrap: wrap; font-size: 13px; }
  .small-btn { padding: 4px 10px; font-size: 12px; }
  .pager { display: flex; justify-content: center; align-items: center; gap: 12px; }
</style>
