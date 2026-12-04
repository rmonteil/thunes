<script lang="ts">
  import type { Account, Category, Dashboard, HistoryPoint } from "./api";
  import Chart from "./Chart.svelte";
  import {
    CATEGORIES, CATEGORY_LABELS, KIND_CATEGORY, KIND_LABELS, categoryColorVar,
    date, money, money0, moneyCompact, percent, shareOf, signedMoney,
  } from "./format";
  import { cssVar } from "./theme";
  import Avatar from "./Avatar.svelte";
  import { CATEGORY_LABELS as CAT } from "./format";
  import { RIGHT_LABELS, people, personById, personColor, scope } from "./scope.svelte";

  let { data, onOpen }: { data: Dashboard; onOpen: (a: Account) => void } = $props();

  type Range = "1M" | "6M" | "1A" | "5A" | "Tout";
  const RANGES: Range[] = ["1M", "6M", "1A", "5A", "Tout"];
  const RANGE_DAYS: Record<Range, number> = { "1M": 30, "6M": 182, "1A": 365, "5A": 1826, Tout: Infinity };
  let range = $state<Range>("1A");
  /** Empilement des graphiques : par type de patrimoine ou par personne. */
  let split = $state<"type" | "personne">("type");

  /** Personnes présentes dans l'historique, dans l'ordre de la liste. */
  const presentPersons = $derived(
    people.list.filter((p) => data.history.some((h) => (h.by_person?.[p.id] ?? 0) !== 0)),
  );
  const canSplitByPerson = $derived(presentPersons.length > 1);
  const bySplit = $derived(split === "personne" && canSplitByPerson ? "personne" : "type");

  /** Titre du périmètre : « du foyer », « de Robin », « de Robin et Léa »… */
  const scopeTitle = $derived.by(() => {
    const names = scope.persons.map((id) => personById(id)?.name).filter(Boolean) as string[];
    const who =
      names.length === 0 ? "du foyer" : names.length === 1 ? `de ${names[0]}` : `de ${names.slice(0, -1).join(", ")} et ${names.at(-1)}`;
    const what =
      scope.categories.length === 0 ? "Patrimoine" : scope.categories.map((c) => CAT[c]).join(" + ");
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
  const daysSince = (iso: string) =>
    Math.floor((Date.parse(data.as_of) - Date.parse(iso)) / 86_400_000);

  /** Coupe l'historique à la période choisie, en reportant la dernière valeur connue au début. */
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

  const rangeChange = $derived.by(() => {
    if (history.length < 2) return null;
    const from = history[0].total_cents;
    const to = history.at(-1)!.total_cents;
    return { delta: to - from, pct: from ? (to - from) / Math.abs(from) : null };
  });

  const axisColor = () => cssVar("var(--text-muted)");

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
        const total = params.reduce((s, p) => s + (p.value[1] ?? 0), 0);
        const rows = params
          .filter((p) => p.value[1])
          .reverse()
          .map(
            (p) =>
              `<div style="display:flex;gap:12px;justify-content:space-between"><span><span style="display:inline-block;width:8px;height:8px;border-radius:2px;background:${p.color};margin-right:6px"></span>${p.seriesName}</span><b>${money0(p.value[1] * 100)}</b></div>`,
          )
          .join("");
        return `<div style="min-width:200px"><div style="opacity:.7;margin-bottom:4px">${date(d)}</div><div style="font-size:15px;font-weight:600;margin-bottom:6px">${money0(total * 100)}</div>${rows}</div>`;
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
    series: bySplit === "personne"
      ? presentPersons.map((p) => {
          const color = personColor(p);
          return {
            name: p.name,
            type: "line",
            stack: "total",
            step: "end",
            showSymbol: false,
            lineStyle: { width: 2, color },
            itemStyle: { color },
            areaStyle: { color, opacity: 0.22 },
            emphasis: { focus: "series" },
            data: history.map((h) => [h.date, (h.by_person?.[p.id] ?? 0) / 100]),
          };
        })
      : presentCats.map((c: Category) => {
      const color = cssVar(categoryColorVar(c));
      return {
        name: CATEGORY_LABELS[c],
        type: "line",
        stack: "total",
        step: "end",
        showSymbol: false,
        lineStyle: { width: 2, color },
        itemStyle: { color },
        areaStyle: { color, opacity: 0.22 },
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
                name: CATEGORY_LABELS[s.key],
                value: s.value_cents / 100,
                itemStyle: { color: cssVar(categoryColorVar(s.key)) },
              })),
      },
    ],
  }));
</script>

<section class="hero">
  <div>
    <div class="muted label">{scopeTitle}</div>
    <div class="total num">{money(data.total_cents)}</div>
    <div class="changes">
      {#if data.gain}
        <span class="chip num" class:up={data.gain.gain_cents > 0} class:down={data.gain.gain_cents < 0}
          title="Valeur actuelle moins total versé, sur les comptes où le versé est renseigné">
          {signedMoney(data.gain.gain_cents)}{data.gain.pct !== null ? ` (${percent(data.gain.pct)})` : ""}
          <span class="muted">· plus-value latente sur {money0(data.gain.invested_cents)} versés</span>
        </span>
      {/if}
      {#each data.changes as c}
        <span class="chip num" class:up={c.delta_cents > 0} class:down={c.delta_cents < 0}>
          {signedMoney(c.delta_cents)}{c.pct !== null ? ` (${percent(c.pct)})` : ""}
          <span class="muted">· {c.days === 30 ? "30 jours" : "1 an"}</span>
        </span>
      {/each}
    </div>
  </div>
</section>

<section class="grid">
  <div class="card history">
    <div class="card-head">
      <div>
        <h3>Évolution</h3>
        {#if rangeChange}
          <span class="num small" class:up={rangeChange.delta > 0} class:down={rangeChange.delta < 0}>
            {signedMoney(rangeChange.delta)}{rangeChange.pct !== null ? ` (${percent(rangeChange.pct)})` : ""}
          </span>
        {/if}
      </div>
      <div class="tools">
      {#if canSplitByPerson}
        <div class="seg" role="tablist" aria-label="Empiler par">
          <button role="tab" aria-selected={bySplit === "type"} class:active={bySplit === "type"} onclick={() => (split = "type")}>Par type</button>
          <button role="tab" aria-selected={bySplit === "personne"} class:active={bySplit === "personne"} onclick={() => (split = "personne")}>Par personne</button>
        </div>
      {/if}
      <div class="seg" role="tablist">
        {#each RANGES as r}
          <button role="tab" aria-selected={range === r} class:active={range === r} onclick={() => (range = r)}>{r}</button>
        {/each}
      </div>
      </div>
    </div>
    {#if history.length > 1}
      <Chart option={historyOption} height="300px" />
      <div class="legend">
        {#if bySplit === "personne"}
          {#each presentPersons as p}
            <span><span class="dot" style:background={personColor(p)}></span>{p.name}</span>
          {/each}
        {:else}
          {#each presentCats as c}
            <span><span class="dot" style:background={categoryColorVar(c)}></span>{CATEGORY_LABELS[c]}</span>
          {/each}
        {/if}
      </div>
    {:else}
      <div class="placeholder muted">Ajoute des valeurs à différentes dates pour voir l'évolution.</div>
    {/if}
  </div>

  <div class="card alloc">
    <div class="card-head">
      <h3>Répartition</h3>
      {#if data.by_person.length > 1}
        <div class="seg" role="tablist">
          <button role="tab" aria-selected={bySplit === "type"} class:active={bySplit === "type"} onclick={() => (split = "type")}>Type</button>
          <button role="tab" aria-selected={bySplit === "personne"} class:active={bySplit === "personne"} onclick={() => (split = "personne")}>Personne</button>
        </div>
      {/if}
    </div>
    {#if data.by_category.length}
      <div class="donut">
        <Chart option={donutOption} height="200px" />
        <div class="donut-center">
          <div class="muted small">{data.accounts.filter((a) => !a.account.archived).length} comptes</div>
        </div>
      </div>
      <ul class="alloc-list">
        {#if bySplit === "personne"}
          {#each data.by_person as s}
            <li>
              <Avatar person={personById(s.key)} size={18} />
              <span class="name">{personById(s.key)?.name ?? "?"}</span>
              <span class="num muted">{shareOf(s.share)}</span>
              <span class="num">{money0(s.value_cents)}</span>
            </li>
          {/each}
        {:else}
        {#each data.by_category as s}
          <li>
            <span class="dot" style:background={categoryColorVar(s.key)}></span>
            <span class="name">{CATEGORY_LABELS[s.key]}</span>
            <span class="num muted">{shareOf(s.share)}</span>
            <span class="num">{money0(s.value_cents)}</span>
          </li>
        {/each}
        {/if}
      </ul>
    {:else}
      <div class="placeholder muted">Aucun solde pour l'instant.</div>
    {/if}
  </div>
</section>

<section class="card">
  <h3>Comptes</h3>
  <table>
    <thead>
      <tr>
        <th>Compte</th>
        <th>Type</th>
        <th>Titulaires</th>
        <th class="right">Valeur</th>
        <th class="right">30 jours</th>
        <th class="right">Plus-value</th>
        <th class="right">Mis à jour</th>
      </tr>
    </thead>
    <tbody>
      {#each data.accounts as s (s.account.id)}
        <tr class:archived={s.account.archived} onclick={() => onOpen(s.account)}>
          <td>
            <div class="acc">
              <span class="dot" style:background={categoryColorVar(KIND_CATEGORY[s.account.kind])}></span>
              <div>
                <div>{s.account.name}{#if s.account.link_id}<span class="auto" title="Mis à jour automatiquement">⟳</span>{/if}</div>
                <div class="muted small">{s.account.institution}</div>
              </div>
            </div>
          </td>
          <td class="muted">{KIND_LABELS[s.account.kind]}{s.account.archived ? " · clôturé" : ""}</td>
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
            {money(s.value_cents)}
            {#if s.weight < 0.9999}
              <div class="small muted" title="Part comptée dans le périmètre affiché">{shareOf(s.weight)} de {money0(s.full_value_cents)}</div>
            {/if}
          </td>
          <td class="right num" class:up={(s.change_30d?.delta_cents ?? 0) > 0} class:down={(s.change_30d?.delta_cents ?? 0) < 0}>
            {s.change_30d && s.change_30d.delta_cents !== 0 ? signedMoney(s.change_30d.delta_cents) : "—"}
          </td>
          <td class="right num" class:up={(s.gain?.gain_cents ?? 0) > 0} class:down={(s.gain?.gain_cents ?? 0) < 0}>
            {#if s.gain}
              {signedMoney(s.gain.gain_cents)}
              {#if s.gain.pct !== null}<div class="small muted">{percent(s.gain.pct)}</div>{/if}
            {:else}
              <span class="muted">—</span>
            {/if}
          </td>
          <td class="right small">
            {#if s.last_date}
              <span class:stale={!s.account.archived && daysSince(s.last_date) > STALE_DAYS}
                title={daysSince(s.last_date) > STALE_DAYS ? "Valeur ancienne : pense à la mettre à jour" : ""}>
                {date(s.last_date)}
              </span>
            {:else}
              <span class="stale">jamais</span>
            {/if}
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
</section>

<style>
  .hero { padding: 4px 4px 0; }
  .label { font-size: 13px; }
  .total { font-size: 40px; font-weight: 650; letter-spacing: -0.02em; margin: 4px 0 10px; }
  .changes { display: flex; gap: 8px; flex-wrap: wrap; }
  .chip {
    background: var(--surface-1);
    border: 1px solid var(--border);
    border-radius: 999px;
    padding: 4px 12px;
    font-size: 13px;
  }
  .grid { display: grid; grid-template-columns: minmax(0, 2fr) minmax(280px, 1fr); gap: 16px; }
  .tools { display: flex; gap: 8px; }
  .owners { display: inline-flex; align-items: center; }
  .owner { margin-right: -6px; display: inline-flex; }
  .owner.dim { opacity: 0.55; }
  .owner.us { outline: 2px dashed var(--text-muted); border-radius: 50%; outline-offset: 1px; }
  .tag { margin-left: 12px; font-size: 11px; color: var(--text-muted); border: 1px solid var(--border); border-radius: 999px; padding: 1px 7px; }
  .card-head { display: flex; justify-content: space-between; align-items: flex-start; margin-bottom: 12px; }
  h3 { font-size: 15px; margin-bottom: 4px; }
  .small { font-size: 12px; }
  .seg { display: flex; background: var(--surface-2); border-radius: var(--radius-sm); padding: 3px; gap: 2px; }
  .seg button {
    border: none;
    background: transparent;
    padding: 4px 10px;
    border-radius: 6px;
    cursor: pointer;
    color: var(--text-secondary);
    font-size: 12px;
  }
  .seg button.active { background: var(--surface-3); color: var(--text-primary); }
  .legend { display: flex; gap: 16px; flex-wrap: wrap; font-size: 12px; color: var(--text-secondary); margin-top: 8px; }
  .legend span { display: inline-flex; align-items: center; gap: 6px; }
  .placeholder { height: 200px; display: grid; place-items: center; text-align: center; }
  .donut { position: relative; }
  .donut-center { position: absolute; inset: 0; display: grid; place-items: center; pointer-events: none; }
  .alloc-list { list-style: none; margin: 12px 0 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  .alloc-list li { display: grid; grid-template-columns: auto 1fr auto auto; gap: 10px; align-items: center; }
  .alloc-list .num:last-child { min-width: 90px; text-align: right; }
  table { width: 100%; border-collapse: collapse; margin-top: 8px; }
  th { text-align: left; font-weight: 500; font-size: 12px; color: var(--text-muted); padding: 8px; border-bottom: 1px solid var(--border); }
  td { padding: 10px 8px; border-bottom: 1px solid var(--border); }
  tbody tr { cursor: pointer; }
  tbody tr:hover { background: var(--surface-2); }
  tbody tr:last-child td { border-bottom: none; }
  tr.archived { opacity: 0.55; }
  .right { text-align: right; }
  .acc { display: flex; align-items: center; gap: 10px; }
  .stale { color: var(--series-4); }
  .auto { color: var(--text-muted); font-size: 12px; margin-left: 6px; }
</style>
