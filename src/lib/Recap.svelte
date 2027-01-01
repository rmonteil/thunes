<script lang="ts">
  // Budget › Bilan du mois: what moved during a month (net worth, expenses,
  // income, savings) and what is out of the ordinary. No computation here: everything comes
  // from the `thunes_core::recap` engine, which reuses the Budget and Patrimoine figures.
  import { api, errorMessage, type Account, type IncomeSource, type MonthlyRecap, type RecapLine, type Scope } from "./api";
  import CashFlowSankey from "./CashFlowSankey.svelte";
  import Help from "./Help.svelte";
  import JointSplitNote from "./JointSplitNote.svelte";
  import { EXCEPTIONAL_HELP, RECAP_HELP } from "./help";
  import { keyLabel } from "./financeLabels";
  import { CATEGORY_LABELS, date, money0, percent, shareOf, signedMoney } from "./format";
  import { dismissGap, gaps } from "./gaps.svelte";
  import { go, monthRange, nav, openAccount, openBudgetEditor, openImport, openOperations } from "./nav.svelte";

  import { people } from "./scope.svelte";

  let { scope, version = 0 }: { scope: Scope; version?: number } = $props();

  let month = $state<string | null>(nav.recapMonth);
  let r = $state<MonthlyRecap | null>(null);
  let error = $state("");
  let loading = $state(false);

  $effect(() => {
    if (nav.recapMonth) {
      month = nav.recapMonth;
      nav.recapMonth = null;
    }
  });

  let busyExc = $state(false);
  async function toggleExceptional(id: number, on: boolean) {
    busyExc = true;
    try {
      await api.setOperationsExceptional([id], on);
      await load();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busyExc = false;
    }
  }

  // Who earns what: shown when several people share the household.
  let accounts = $state<Account[]>([]);
  let busyEarner = $state(false);
  /** Redraws the flows after a correction made here. */
  let corrections = $state(0);
  const members = $derived(people.list.filter((p) => p.in_household && !p.archived));
  const personName = (id: number | null) => people.list.find((p) => p.id === id)?.name ?? "?";
  const accountName = (id: number) => accounts.find((a) => a.id === id)?.name ?? "";
  const sources = $derived(members.length > 1 ? (r?.income_sources ?? []) : []);
  const unknownEarner = $derived(sources.filter((s) => s.how === "unknown"));
  $effect(() => {
    if ((sources.length || r?.maybe_joint?.length) && !accounts.length) api.listAccounts().then((a) => (accounts = a ?? [])).catch(() => {});
  });
  async function setEarner(s: IncomeSource, value: string) {
    busyEarner = true;
    try {
      await api.setIncomeEarner(s.account_id, s.label, value ? Number(value) : null);
      await load();
      corrections++;
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busyEarner = false;
    }
  }

  async function load() {
    loading = true;
    try {
      r = await api.monthlyRecap(scope, month);
      error = "";
    } catch (e) {
      error = errorMessage(e);
    } finally {
      loading = false;
    }
  }
  $effect(() => {
    void [month, JSON.stringify(scope), version];
    load();
  });

  // The recap has been read: it leaves "À faire" (and will not be reminded again).
  $effect(() => {
    if (!r?.complete) return;
    const g = gaps.report?.gaps.find((x) => x.id === `recap:${r!.month}`);
    if (g) dismissGap(g);
  });

  function shift(m: string, n: number): string {
    const [y, mo] = m.split("-").map(Number);
    const d = new Date(y, mo - 1 + n, 1);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
  }
  const prevMonth = $derived(r ? shift(r.month, -1) : null);
  const nextMonth = $derived(r ? shift(r.month, 1) : null);
  const canPrev = $derived(!!r && !!r.first_month && prevMonth! >= r.first_month);
  const canNext = $derived(!!r && nextMonth! <= r.current_month);
  const monthName = (m: string) => new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "long" });
  const monthLong = (m: string) => new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "long", year: "numeric" });

  const f = $derived(r?.flows ?? null);
  const prevName = $derived(prevMonth ? monthName(prevMonth) : "");
  const maxExpense = $derived(Math.max(1, ...(r?.expenses ?? []).map((l) => Math.max(l.amount_cents, l.average_cents ?? 0, l.planned_cents ?? 0))));
  const hasPlan = $derived((r?.expenses ?? []).some((l) => l.planned_cents !== null));

  /** Difference to show below a figure: "120 € de plus qu'en octobre". */
  function diff(cur: number, ref: number | null | undefined, what: string, upIsGood: boolean): { text: string; good: boolean | null } | null {
    if (ref === null || ref === undefined) return null;
    const d = cur - ref;
    if (Math.abs(d) < 1000) return { text: `comme ${what}`, good: null };
    return { text: `${money0(Math.abs(d))} de ${d > 0 ? "plus" : "moins"} ${what}`, good: (d > 0) === upIsGood };
  }

  function openCat(key: string) {
    if (r) openOperations({ category: key, from: r.from, to: r.to });
  }
  function lineTitle(l: RecapLine): string {
    const parts = [];
    if (l.previous_cents !== null) parts.push(`${prevName} : ${money0(l.previous_cents)}`);
    if (l.average_cents !== null) parts.push(`moyenne des mois d'avant : ${money0(l.average_cents)}`);
    if (l.planned_cents !== null) parts.push(`prévu : ${money0(l.planned_cents)}`);
    return parts.join(" · ");
  }
</script>

{#if error}<p class="error">{error}</p>{/if}

{#if r}
  <div class="monthbar">
    <button class="nav" disabled={!canPrev} onclick={() => (month = prevMonth)} aria-label="Mois précédent">‹ {canPrev ? monthLong(prevMonth!) : ""}</button>
    <h2>Bilan {r.month === r.current_month ? "du mois en cours" : `de ${r.label}`} <Help entry={RECAP_HELP.recap} /></h2>
    <button class="nav" disabled={!canNext} onclick={() => (month = nextMonth)} aria-label="Mois suivant">{canNext ? monthLong(nextMonth!) : ""} ›</button>
  </div>
  {#if !r.complete}
    <p class="muted small center">Mois en cours : chiffres arrêtés au {date(r.to)}. Le bilan complet sera prêt le 1er du mois prochain.</p>
  {/if}

  {#if !r.flows && !r.worth}
    <div class="card empty">
      <h3>Rien à résumer pour {r.label}</h3>
      <p class="muted">Aucune opération ni valeur de compte connue ce mois-là. Importe tes relevés ou connecte ta banque pour avoir ton bilan chaque mois.</p>
      <p><button class="bridge" onclick={openImport}>Importer des relevés</button> <button class="bridge" onclick={() => go("reglages", "sources")}>Connecter ma banque</button></p>
    </div>
  {:else}
    {#if r.highlights.length}
      <section class="card essentials" class:faded={loading}>
        <h3>L'essentiel</h3>
        <ul>
          {#each r.highlights as h}<li>{h}</li>{/each}
        </ul>
      </section>
    {/if}

    <section class="kpis">
      <button class="card kpi linkcard" onclick={() => go("patrimoine", "vue")} disabled={!r.worth}>
        <span class="cap">Patrimoine net</span>
        {#if r.worth}
          <b class="big num" class:up={r.worth.delta_cents > 0} class:down={r.worth.delta_cents < 0}>{signedMoney(r.worth.delta_cents)}</b>
          <span class="small muted">{r.worth.pct !== null ? `${percent(r.worth.pct)} · ` : ""}{money0(r.worth.end_cents)} {r.complete ? "fin" : "au"} {r.complete ? monthName(r.month) : date(r.to)}</span>
        {:else}
          <span class="small muted">Aucune valeur connue au début du mois.</span>
        {/if}
      </button>
      {#if f}
        {@const dPrev = diff(f.current.expense_cents, f.previous?.expense_cents, `qu'en ${prevName}`, false)}
        <button class="card kpi linkcard" onclick={() => r && openOperations({ from: r.from, to: r.to, })}>
          <span class="cap">Dépensé</span>
          <b class="big num">{money0(f.current.expense_cents)}</b>
          {#if dPrev && r.complete}<span class="small" class:up={dPrev.good === true} class:down={dPrev.good === false}>{dPrev.text}</span>{/if}
          {#if f.average && r.complete}<span class="small muted">moyenne des {f.average_months} mois d'avant : {money0(f.average.expense_cents)}</span>{/if}
        </button>
        {@const iPrev = diff(f.current.income_cents, f.previous?.income_cents, `qu'en ${prevName}`, true)}
        <div class="card kpi">
          <span class="cap">Revenus</span>
          <b class="big num">{money0(f.current.income_cents)}</b>
          {#if iPrev && r.complete}<span class="small" class:up={iPrev.good === true} class:down={iPrev.good === false}>{iPrev.text}</span>{/if}
          {#if (f.current.co_holders_cents ?? 0) > 0}<button class="bridge small" onclick={() => r && openOperations({ from: r.from, to: r.to, category: "apport" })}>+ {money0(f.current.co_holders_cents)} {scope.persons.length && (f.current.from_untracked_cents ?? 0) < f.current.co_holders_cents ? "d'apports du foyer" : "venus de comptes non suivis"}</button>{/if}
        </div>
        <div class="card kpi">
          <span class="cap">Il te reste</span>
          <b class="big num" class:down={f.current.left_cents < 0}>{money0(f.current.left_cents)}</b>
          <span class="small muted">{f.current.rate !== null ? `${shareOf(f.current.rate)} mis de côté${(f.current.principal_cents ?? 0) > 0 ? `, avec ${money0(f.current.principal_cents ?? 0)} de crédit remboursé` : ""}` : r.complete ? "revenus − dépenses" : "mois en cours"}{(f.current.co_holders_cents ?? 0) < 0 ? ` · après ${money0(-f.current.co_holders_cents)} revenant aux autres titulaires` : ""}{f.current.placed_cents > 0 ? ` · dont ${money0(f.current.placed_cents)} placés` : ""}</span>
          {#if f.previous?.rate != null && f.current.rate !== null && r.complete}<span class="small muted">{shareOf(f.previous.rate)} en {prevName}</span>{/if}
        </div>
      {/if}
    </section>
    <JointSplitNote splits={r.joint_splits} />
    {#each r.maybe_joint ?? [] as m (m.account_id)}
      <p class="field-warn small">« {accountName(m.account_id)} » est au nom de {personName(m.holder_id)} seulement, mais il reçoit aussi les revenus de {m.others.map(personName).join(", ")}. Si c'est un compte commun, indique ses titulaires : ses dépenses seront partagées.
        <button class="link" onclick={() => openAccount(m.account_id)}>Ouvrir le compte</button></p>
    {/each}

    {#if f}
      <CashFlowSankey {scope} month={r.month} version={version + corrections} />
    {/if}

    {#if f}
      <section class="grid2">
        <div class="card">
          <div class="card-head">
            <h3>Dépenses par poste <Help entry={RECAP_HELP.unusual} /></h3>
            <span class="muted small">barre grise : d'habitude{hasPlan ? " · trait : prévu" : ""}</span>
          </div>
          <ul class="lines">
            {#each r.expenses.filter((l) => l.amount_cents > 0 || l.planned_cents) as l (l.key)}
              {@const over = !l.unusual && l.planned_cents !== null && l.amount_cents > l.planned_cents * 1.1 && l.amount_cents - l.planned_cents >= 2000 && r.complete}
              <li title={lineTitle(l)}>
                <button class="linklike" onclick={() => openCat(l.key)}>{keyLabel(l.key)}</button>
                {#if l.unusual}<span class="tag warn">en hausse</span>{:else if over}<span class="tag bad">au-dessus du prévu</span>{:else}<span></span>{/if}
                <span class="num">{money0(l.amount_cents)}</span>
                <div class="bar">
                  {#if l.average_cents}<i class="avg" style:width="{(l.average_cents / maxExpense) * 100}%"></i>{/if}
                  <i class="cur" class:hot={l.unusual} class:over style:width="{(l.amount_cents / maxExpense) * 100}%"></i>
                  {#if l.planned_cents}<i class="plan" style:left="{Math.min(100, (l.planned_cents / maxExpense) * 100)}%"></i>{/if}
                </div>
                <span class="small muted ref">
                  {#if l.average_cents !== null}d'habitude {money0(l.average_cents)}{/if}{#if l.planned_cents !== null}{l.average_cents !== null ? " · " : ""}prévu {money0(l.planned_cents)}{/if}
                </span>
              </li>
            {/each}
          </ul>
          {#if !hasPlan}
            <p class="muted small">Fixe un budget par poste pour savoir chaque mois s'il est tenu. <button class="link" onclick={() => { go("budget", "flux"); openBudgetEditor(); }}>Fixer mon budget</button></p>
          {/if}
        </div>

        <div class="side">
          <div class="card">
            <h3>Dépenses inhabituelles <Help entry={RECAP_HELP.unusual} /></h3>
            {#if !r.complete}
              <p class="muted small">Elles seront repérées une fois le mois terminé.</p>
            {:else if !r.has_history}
              <p class="muted small">Il faut au moins 2 mois d'opérations avant {r.label} pour savoir ce qui est habituel.</p>
            {:else if r.unusual_ops.length === 0}
              <p class="muted small">Aucune : pas de dépense nettement plus chère que d'habitude, ni de grosse dépense nouvelle.</p>
            {:else}
              <ul class="ops">
                {#each r.unusual_ops as o (o.id)}
                  <li>
                    <button class="linklike" onclick={() => openOperations({ text: o.label, from: r!.from, to: r!.to })}>{o.label}</button>
                    <span class="num">{money0(o.amount_cents)}</span>
                    <span class="small muted">{date(o.date)} · {keyLabel(o.category_key)}</span>
                    <span class="small muted">{o.usual_cents !== null ? `d'habitude ${money0(o.usual_cents)}` : "nouvelle dépense"}
                      · <button class="linklike exc" class:on={o.exceptional} disabled={busyExc}
                        title={o.exceptional ? "Comptée dans tes dépenses réelles mais pas dans tes dépenses habituelles. Clique pour la remettre en dépense normale." : EXCEPTIONAL_HELP.what.text}
                        onclick={() => toggleExceptional(o.id, !o.exceptional)}>{o.exceptional ? "exceptionnelle ✓" : "marquer exceptionnelle"}</button></span>
                  </li>
                {/each}
              </ul>
            {/if}
          </div>

          {#if r.incomes.length || sources.length}
            <div class="card">
              <h3>Revenus</h3>
              <ul class="ops">
                {#each r.incomes as l (l.key)}
                  <li>
                    <button class="linklike" onclick={() => openCat(l.key)}>{keyLabel(l.key)}</button>
                    <span class="num">{money0(l.amount_cents)}</span>
                    {#if l.previous_cents !== null}<span class="small muted">{prevName} : {money0(l.previous_cents)}</span>{/if}
                  </li>
                {/each}
              </ul>
              {#if unknownEarner.length}
                <p class="field-warn small">Thunes ne sait pas qui gagne {unknownEarner.length > 1 ? `${unknownEarner.length} de ces revenus` : `« ${unknownEarner[0].label} »`} : {scope.persons.length ? "une part en est comptée ici" : "le filtre par personne sera faux"}. Indique-le ci-dessous.</p>
              {/if}
              {#if sources.length}
                <details class="more" open={unknownEarner.length > 0}>
                  <summary>Qui gagne quoi dans le foyer</summary>
                  <ul class="ops earners">
                    {#each sources as s (s.account_id + s.label + s.category_key)}
                      <li>
                        <span class="src" title={s.label}>{s.label}</span>
                        <span class="num">{money0(s.amount_cents)}</span>
                        <span class="small muted">{accountName(s.account_id)}</span>
                        <select aria-label="Qui gagne « {s.label} »" disabled={busyEarner} value={s.how === "chosen" ? String(s.person_id) : ""} onchange={(e) => setEarner(s, e.currentTarget.value)}>
                          <option value="">{s.how === "chosen" ? "Automatique" : s.person_id === null ? "À indiquer" : `${personName(s.person_id)} (automatique)`}</option>
                          {#each members as p (p.id)}<option value={String(p.id)}>{p.name}</option>{/each}
                        </select>
                      </li>
                    {/each}
                  </ul>
                  <p>Ton choix vaut pour tous les mois, pour ce libellé sur ce compte.</p>
                </details>
              {/if}
            </div>
          {/if}
        </div>
      </section>
    {/if}

    {#if r.worth && r.worth.by_category.length}
      <section class="card">
        <div class="card-head">
          <h3>Ton patrimoine {r.complete ? `en ${monthName(r.month)}` : "depuis le début du mois"} <Help entry={RECAP_HELP.worth} /></h3>
          <button class="bridge" onclick={() => go("patrimoine", "vue")}>Voir l'évolution</button>
        </div>
        {#if r.worth.savings_cents !== null && r.worth.market_cents !== null}
          <p class="small split">
            <span>Placé et crédits remboursés : <b class="num">{signedMoney(r.worth.savings_cents)}</b></span>
            {#if (r.worth.received_cents ?? 0) > 0}<span>Reçu par donation ou succession : <b class="num">{signedMoney(r.worth.received_cents ?? 0)}</b></span>{/if}
            <span>Marchés, cryptos et biens : <b class="num" class:up={r.worth.market_cents > 0} class:down={r.worth.market_cents < 0}>{signedMoney(r.worth.market_cents)}</b></span>
          </p>
          {#if r.worth.savings_by_operations_cents != null}
            <p class="small muted">Tes relevés montrent {money0(r.worth.savings_by_operations_cents)} mis de côté. L'écart vient souvent d'un autre crédit remboursé, d'un versement depuis un compte non suivi ou d'un décalage de fin de mois.</p>
          {/if}
        {/if}
        <table class="compact worth">
          <tbody>
            {#each r.worth.by_category as c (c.category)}
              <tr>
                <td>{CATEGORY_LABELS[c.category]}</td>
                <td class="num muted">{money0(c.start_cents)} → {money0(c.end_cents)}</td>
                <td class="num" class:up={c.delta_cents > 0} class:down={c.delta_cents < 0}>{signedMoney(c.delta_cents)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </section>
    {/if}
  {/if}
{:else if !error}
  <p class="muted">Chargement du bilan…</p>
{/if}

<style>
  .monthbar { display: grid; grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr); align-items: center; gap: 12px; }
  .monthbar h2 { margin: 0; font-size: 20px; text-align: center; }
  .monthbar .nav { border: 0; background: none; color: var(--link); font: inherit; font-size: 13px; cursor: pointer; justify-self: start; text-transform: capitalize; }
  .monthbar .nav:last-child { justify-self: end; }
  .monthbar .nav:disabled { color: var(--text-muted); cursor: default; }
  /* Phone: the month on its own line, previous and next under it. */
  @media (max-width: 640px) {
    .monthbar { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); row-gap: 4px; }
    .monthbar h2 { grid-column: 1 / -1; grid-row: 1; font-size: 18px; }
    .monthbar .nav { min-height: 36px; }
  }
  .center { text-align: center; margin: -8px 0 0; }
  .essentials ul { margin: 6px 0 0; padding-left: 20px; display: flex; flex-direction: column; gap: 6px; }
  .faded { opacity: 0.6; }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(200px, 100%), 1fr)); gap: 16px; }
  .kpi { display: flex; flex-direction: column; gap: 4px; text-align: left; font: inherit; color: inherit; border: 1px solid var(--border); }
  .linkcard { cursor: pointer; }
  .linkcard:hover:not(:disabled) { border-color: var(--text-muted); }
  .cap { font-size: 12px; font-weight: 600; letter-spacing: 0.04em; text-transform: uppercase; color: var(--text-secondary); }
  .big { font-size: 24px; font-weight: 650; }
  .grid2 { display: grid; grid-template-columns: minmax(0, 3fr) minmax(0, 2fr); gap: 16px; }
  @media (max-width: 900px) { .grid2 { grid-template-columns: minmax(0, 1fr); } }
  .side { display: flex; flex-direction: column; gap: 16px; }
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; flex-wrap: wrap; }
  .lines { list-style: none; margin: 8px 0 0; padding: 0; display: flex; flex-direction: column; gap: 10px; }
  .lines li { display: grid; grid-template-columns: minmax(0, 1fr) auto auto; grid-template-rows: auto auto auto; column-gap: 8px; row-gap: 3px; align-items: center; }
  .lines .bar { grid-column: 1 / -1; position: relative; height: 8px; background: var(--bg-subtle, rgba(127, 127, 127, 0.08)); border-radius: 4px; overflow: visible; }
  .bar i { position: absolute; top: 0; bottom: 0; left: 0; border-radius: 4px; }
  .bar .avg { background: var(--text-muted); opacity: 0.35; }
  .bar .cur { background: var(--accent, var(--link)); opacity: 0.85; height: 4px; top: 2px; }
  .bar .cur.hot { background: var(--warn, #d97706); }
  .bar .cur.over { background: var(--bad, #dc2626); }
  .bar .plan { width: 2px; top: -3px; bottom: -3px; background: var(--text-primary, currentColor); border-radius: 0; }
  .ref { grid-column: 1 / -1; }
  .tag { font-size: 11px; padding: 1px 6px; border-radius: 8px; }
  .tag.warn { background: color-mix(in srgb, var(--warn, #d97706) 15%, transparent); color: var(--warn, #b45309); }
  .tag.bad { background: color-mix(in srgb, var(--bad) 12%, transparent); color: var(--bad); }
  .ops { list-style: none; margin: 8px 0 0; padding: 0; display: flex; flex-direction: column; gap: 10px; }
  .ops li { display: grid; grid-template-columns: minmax(0, 1fr) fit-content(45%); row-gap: 2px; column-gap: 8px; }
  .ops li > :nth-child(even) { text-align: right; }
  @media (max-width: 640px) { .ops li > :last-child { grid-column: 1 / -1; } }
  .src { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .earners select { max-width: 100%; justify-self: end; }
  .linklike { border: 0; background: none; padding: 0; font: inherit; color: inherit; text-align: left; cursor: pointer; }
  .linklike:hover { color: var(--link); text-decoration: underline; }
  .linklike.exc { color: var(--link); font-size: 12px; }
  .linklike.exc.on { color: var(--accent); }
  .link { border: 0; background: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; }
  .split { display: flex; gap: 24px; flex-wrap: wrap; margin: 4px 0 8px; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 13px; }
  .num { font-variant-numeric: tabular-nums; }
  .up { color: var(--good); }
  .down { color: var(--bad); }
  .empty { text-align: left; }
  .worth { width: 100%; max-width: 640px; border-collapse: collapse; }
  .worth td { padding: 4px 0; }
  .worth td:nth-child(2) { text-align: right; padding-right: 24px; }
  .worth td:nth-child(3) { text-align: right; width: 110px; }
</style>
