<script lang="ts">
  import DateField from "./DateField.svelte";
  // Budget › Opérations : la liste de tout l'historique, filtrable, avec
  // catégories et notes modifiables. Les graphiques sont dans « Vue d'ensemble ».
  import {
    api,
    errorMessage,
    type Account,
    type CategoryRule,
    type MatchKind,
    type MisreadImport,
    type OperationFilter,
    type OperationRow,
    type OperationsOverview,
    type RuleSuggestion,
    type Scope,
  } from "./api";
  import Seg from "./Seg.svelte";
  import ReviewBox from "./ReviewBox.svelte";
  import RuleEditor from "./RuleEditor.svelte";
  import { MATCH_KINDS, RULE_GROUPS, keyLabel, keyToCategory, suggestPattern } from "./financeLabels";
  import { date, money, moneyIn, parseEuros } from "./format";
  import { nav, openAccount, openImport } from "./nav.svelte";

  let {
    scope = null,
    accounts,
    version = 0,
    onChanged,
  }: { scope?: Scope | null; accounts: Account[]; version?: number; onChanged: () => void } = $props();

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
  let selected = $state<Set<number>>(new Set());
  let bulkCategory = $state("");
  /** Règle proposée après le 2e reclassement identique, montrée sous la liste. */
  let rulePrompt = $state<RuleSuggestion | null>(null);
  /** Règle en cours de création dans le tiroir. */
  let ruleDraft = $state<Partial<CategoryRule> | null>(null);
  let ruleMsg = $state("");
  let reviewMsg = $state("");

  // Filtre posé depuis un autre écran (catégorie, mois, tiers…).
  let appliedKey = -1;
  $effect(() => {
    const k = nav.opsPresetKey;
    if (k === appliedKey) return;
    appliedKey = k;
    const p = nav.opsPreset;
    if (!p) return;
    category = p.uncategorized ? "_aucune" : (p.category ?? "");
    text = p.text ?? "";
    accountIds = p.accountIds ?? [];
    if (p.from || p.to) {
      period = "perso";
      from = p.from ?? "";
      to = p.to ?? "";
    }
    includeInternal = p.category === "interne";
    direction = "tout";
    minEuros = maxEuros = "";
    offset = 0;
  });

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
    const c = s.trim() ? parseEuros(s) : null;
    return c === null ? null : Math.abs(c);
  };

  function filter(page = true): OperationFilter {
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
      offset: page ? offset : 0,
      limit: page ? PAGE : 5000,
    };
  }

  // Imports mal lus par une ancienne version (export CSV BoursoBank en
  // français) : montants faux, à retirer puis réimporter.
  let misread = $state<MisreadImport[]>([]);
  let misreadBusy = $state(false);
  let misreadDone = $state<string[]>([]);
  async function loadMisread() {
    try {
      misread = await api.misreadImports();
    } catch {
      misread = [];
    }
  }
  $effect(() => {
    void version;
    loadMisread();
  });
  async function removeMisread() {
    misreadBusy = true;
    try {
      const files = misread.map((m) => m.file_name);
      for (const m of misread) await api.undoImport(m.id);
      misreadDone = [...new Set(files)];
      await loadMisread();
      onChanged();
      load();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      misreadBusy = false;
    }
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

  // Un seul chargement par changement : la recherche texte attend la fin de la frappe.
  let timer: ReturnType<typeof setTimeout> | undefined;
  let lastText = "";
  $effect(() => {
    void [period, from, to, accountIds.join(","), category, direction, minEuros, maxEuros, includeInternal, sort, offset, JSON.stringify(scope), version];
    const t = text;
    clearTimeout(timer);
    if (t !== lastText) {
      lastText = t;
      timer = setTimeout(() => {
        if (offset !== 0) offset = 0;
        else load();
      }, 250);
    } else {
      load();
    }
  });
  function resetPage() {
    offset = 0;
    selected = new Set();
  }

  /** Motif proposé pour une règle : début du bénéficiaire, sinon du libellé. */
  const suggestFor = (o: OperationRow) => suggestPattern((o.counterparty && o.counterparty.trim()) || o.label);
  const kindText = (k: MatchKind) => MATCH_KINDS.find((m) => m.value === k)?.label ?? k;

  /** Ouvre l'éditeur de règle pré-rempli d'après une opération. */
  function newRuleFrom(o: OperationRow | undefined, categoryKey: string) {
    ruleMsg = "";
    const s = o ? suggestFor(o) : { pattern: "", kind: "contient" as MatchKind };
    ruleDraft = {
      ...s,
      sens: o ? (o.amount_cents < 0 ? "debit" : "credit") : null,
      category: categoryKey && categoryKey !== "_auto" ? keyToCategory(categoryKey) : undefined,
    };
  }

  async function setCategory(ids: number[], key: string) {
    try {
      await api.setOperationsCategory(ids, key || null);
      ruleMsg = "";
      rulePrompt = null;
      // Le classement apprend : dès le 2e reclassement identique, une règle est proposée.
      if (key && ids.length === 1) {
        const review = await api.operationsReview(scope ? ($state.snapshot(scope) as Scope) : null);
        rulePrompt = review.suggestions.find((s) => s.ids.includes(ids[0])) ?? null;
        if (!rulePrompt) ruleMsg = "✓ Classée. Si tu reclasses une autre opération pareille de la même façon, Thunes te proposera une règle.";
      }
      await load();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function makeRule() {
    if (!rulePrompt) return;
    const s = rulePrompt;
    try {
      await api.saveCategoryRule(s.rule, null, true);
      rulePrompt = null;
      ruleMsg = `✓ Règle créée, ${s.matching} opération${s.matching > 1 ? "s" : ""} concernée${s.matching > 1 ? "s" : ""}. Retrouve et modifie tes règles dans Réglages › Règles de classement.`;
      await load();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }
  async function dismissRule() {
    if (!rulePrompt) return;
    try {
      await api.dismissRuleSuggestion(rulePrompt.key);
      rulePrompt = null;
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }
  async function ruleSaved(reclassified: number) {
    ruleDraft = null;
    rulePrompt = null;
    ruleMsg = `✓ Règle créée${reclassified ? `, ${reclassified} opération${reclassified > 1 ? "s" : ""} reclassée${reclassified > 1 ? "s" : ""}` : ""}. Retrouve et modifie tes règles dans Réglages › Règles de classement.`;
    await load();
    onChanged();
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

  /** Exporte toutes les opérations du filtre (pas seulement la page affichée). */
  async function exportCsv() {
    try {
      const all = await api.operationsOverview(scope ? ($state.snapshot(scope) as Scope) : null, filter(false));
      const esc = (s: string) => `"${s.replace(/"/g, '""')}"`;
      const lines = ["date;compte;libellé;contrepartie;catégorie;montant en euros;note;montant en devise;devise"].concat(
        all.operations.map((o) =>
          [o.date, esc(accountName(o.account_id)), esc(o.label), esc(o.counterparty ?? ""), esc(keyLabel(o.category_key)),
            (o.amount_cents / 100).toFixed(2).replace(".", ","), esc(o.note),
            o.native ? (o.native.cents / 100).toFixed(2).replace(".", ",") : "", o.native?.currency ?? ""].join(";"),
        ),
      );
      const blob = new Blob(["\ufeff" + lines.join("\n")], { type: "text/csv" });
      const a = document.createElement("a");
      a.href = URL.createObjectURL(blob);
      a.download = "operations.csv";
      a.click();
      URL.revokeObjectURL(a.href);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const monthLabel = (m: string) => new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "short", year: "2-digit" });
  const pages = $derived(data ? Math.ceil(data.total / PAGE) : 0);
  /** Comptes avec des mois sans aucune opération : des relevés manquent sans doute. */
  const gaps = $derived((data?.coverage ?? []).filter((c) => c.gaps.length));
  const credits = $derived(data ? data.income_cents : 0);
  const debits = $derived(data ? data.expense_cents : 0);
</script>

<div class="wrap">
  {#if error}<p class="error">{error}</p>{/if}

  <ReviewBox {scope} {accounts} {version} hideKey={rulePrompt?.key ?? null} {onChanged}
    onCustomize={(rule) => (ruleDraft = { ...rule })}
    onRuleCreated={(m) => { ruleMsg = ""; rulePrompt = null; reviewMsg = m; load(); }} />
  {#if reviewMsg}<p class="ok">{reviewMsg}</p>{/if}

  {#if misread.length}
    {@const n = misread.reduce((t, m) => t + m.operations, 0)}
    <div class="banner bad" role="alert">
      <span>
        <b>{n} opération{n > 1 ? "s" : ""} aux montants faux.</b>
        {misread.length > 1 ? "Les fichiers" : "Le fichier"}
        {#each misread as m, i}{i ? ", " : ""}« {m.file_name} » ({m.account_name}, importé le {date(m.imported_at.slice(0, 10))}){/each}
        {misread.length > 1 ? "ont été mal lus" : "a été mal lu"} par une ancienne version de Thunes : les montants ont été déduits
        d'une ligne à l'autre et le nom du compte ajouté aux libellés. Retire ces opérations, puis réimporte le fichier : il sera lu correctement.
      </span>
      <button class="btn danger small-btn" disabled={misreadBusy} onclick={removeMisread}>{misreadBusy ? "Retrait…" : "Retirer ces opérations"}</button>
    </div>
  {:else if misreadDone.length}
    <div class="banner" role="status">
      <span>C'est fait. Réimporte maintenant {misreadDone.length > 1 ? "les fichiers" : "le fichier"} {misreadDone.map((f) => `« ${f} »`).join(", ")} : chaque compte du fichier sera proposé à part.</span>
      <span class="row">
        <button class="btn small-btn" onclick={openImport}>Réimporter</button>
        <button class="btn ghost small-btn" onclick={() => (misreadDone = [])}>Fermer</button>
      </span>
    </div>
  {/if}

  {#if gaps.length}
    <div class="banner" role="note">
      <span>
        Il manque sans doute des relevés :
        {#each gaps.slice(0, 3) as c, i}{i ? " · " : ""}<b>{accountName(c.account_id)}</b> ({c.gaps.slice(0, 3).map(monthLabel).join(", ")}{c.gaps.length > 3 ? ` +${c.gaps.length - 3}` : ""}){/each}.
      </span>
      <button class="btn small-btn" onclick={openImport}>Importer des relevés</button>
    </div>
  {/if}

  <section class="card filters">
    <div class="period-row">
      <Seg label="Période" options={PERIODS.map(([value, label]) => ({ value, label }))} bind:value={period} onchange={resetPage} />
      {#if period === "perso"}
        <DateField class="date" bind:value={from} onchange={resetPage} aria-label="Du" />
        <DateField class="date" bind:value={to} onchange={resetPage} aria-label="Au" />
      {/if}
    </div>
    <div class="row">
      <input class="input grow" placeholder="Rechercher un libellé, un bénéficiaire, une note…" bind:value={text} />
      <select class="input" bind:value={category} onchange={resetPage} aria-label="Catégorie">
        <option value="">Toutes les catégories</option>
        <option value="_aucune">À classer</option>
        {#each RULE_GROUPS as g}<optgroup label={g.label}>{#each g.choices as c}<option value={c.value}>{c.label}</option>{/each}</optgroup>{/each}
      </select>
      <select class="input" bind:value={direction} onchange={resetPage} aria-label="Sens">
        <option value="tout">Entrées et sorties</option>
        <option value="debits">Sorties</option>
        <option value="credits">Entrées</option>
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
    <section class="card">
      <div class="list-head">
        <h3>{data.total.toLocaleString("fr-FR")} opération{data.total > 1 ? "s" : ""}{loading ? "…" : ""}</h3>
        {#if data.total}
          <span class="muted small">
            <span class="pos">+{money(credits)}</span> · −{money(debits)}
            {#if data.savings_cents} · {money(data.savings_cents)} vers tes placements{/if}
          </span>
        {/if}
        <span class="spacer"></span>
        {#if selected.size}
          <span class="muted">{selected.size} sélectionnée(s)</span>
          <select class="input" bind:value={bulkCategory} aria-label="Catégorie à appliquer">
            <option value="">Classer en…</option>
            <option value="_auto">Catégorie automatique</option>
            {#each RULE_GROUPS as g}<optgroup label={g.label}>{#each g.choices as c}<option value={c.value}>{c.label}</option>{/each}</optgroup>{/each}
          </select>
          <button class="btn" disabled={!bulkCategory} onclick={applyBulk}>Appliquer</button>
          <button class="btn ghost" title="Classer automatiquement ce type d'opérations, maintenant et à l'avenir"
            onclick={() => newRuleFrom(data?.operations.find((o) => selected.has(o.id)), bulkCategory)}>Créer une règle…</button>
        {/if}
        <select class="input" bind:value={sort} onchange={resetPage} aria-label="Tri">
          <option value="date_desc">Plus récentes</option>
          <option value="date_asc">Plus anciennes</option>
          <option value="montant_asc">Plus grosses dépenses</option>
          <option value="montant_desc">Plus gros crédits</option>
        </select>
        <button class="btn ghost" onclick={exportCsv} title="Exporte toutes les opérations du filtre, pour un tableur">Exporter (CSV)</button>
      </div>

      {#if rulePrompt}
        <div class="rule">
          Tu as classé {rulePrompt.count} fois « <b>{rulePrompt.rule.pattern}</b> » en « {keyLabel(rulePrompt.category_key)} ». Toujours classer ainsi les opérations dont le libellé {kindText(rulePrompt.rule.kind ?? "contient")} « {rulePrompt.rule.pattern} » ({rulePrompt.matching} aujourd'hui, et les prochaines) ?
          <button class="btn small-btn" onclick={makeRule}>Créer la règle</button>
          <button class="btn ghost small-btn" onclick={() => { ruleDraft = { ...rulePrompt!.rule }; }}>Personnaliser…</button>
          <button class="btn ghost small-btn" onclick={dismissRule}>Non merci</button>
        </div>
      {/if}
      {#if ruleMsg}<p class="ok">{ruleMsg}</p>{/if}

      {#if data.total === 0}
        <p class="muted">
          {#if data.coverage.length}Aucune opération ne correspond à ces filtres.
          {:else}Aucune opération pour l'instant : connecte une banque (Réglages › Sources et connexions) ou importe tes relevés.{/if}
        </p>
      {:else}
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
              <td class="acc"><button class="acc-link" title="Ouvrir la fiche de {accountName(o.account_id)}" onclick={() => openAccount(o.account_id)}>{accountName(o.account_id)}</button></td>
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
                  {#each RULE_GROUPS as g}<optgroup label={g.label}>{#each g.choices as c}<option value={c.value}>{c.label}</option>{/each}</optgroup>{/each}
                </select>
              </td>
              <td class="num strong" class:pos={o.amount_cents > 0}>
                {#if o.native}
                  <!-- Compte en devise : montant d'origine, puis son équivalent au taux BCE du jour de l'opération. -->
                  {moneyIn(o.native.cents, o.native.currency)}
                  <small class="muted native" title="Converti au taux de référence BCE du {date(o.date)}">≈ {money(o.amount_cents)}</small>
                {:else}{money(o.amount_cents)}{/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
      {/if}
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

{#if ruleDraft}
  <RuleEditor {accounts} initial={ruleDraft} onClose={() => (ruleDraft = null)} onSaved={ruleSaved} />
{/if}

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .card { background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius); padding: 18px; display: flex; flex-direction: column; gap: 10px; min-width: 0; }
  h3 { font-size: 14px; font-weight: 600; }
  p { margin: 0; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  .error { color: var(--bad); margin: 0; }
  .pos { color: var(--good); }
  .banner { display: flex; gap: 12px; align-items: center; justify-content: space-between; flex-wrap: wrap; font-size: 13px;
    background: color-mix(in srgb, var(--warn) 12%, transparent); border-radius: var(--radius-sm); padding: 8px 12px; }
  .banner.bad { background: color-mix(in srgb, var(--bad) 12%, transparent); }
  .filters { gap: 10px; }
  .period-row, .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .wrap-row { flex-wrap: wrap; }
  .grow { flex: 1; min-width: 240px; width: auto; }
  .row select.input { width: auto; flex: 0 0 auto; max-width: 240px; }
  .amount { width: 90px; }
  :global(.date-field.date) { width: 150px; display: inline-block; }
  .chip { border: 1px solid var(--border); background: var(--surface-1); padding: 5px 12px; border-radius: 999px; cursor: pointer; color: var(--text-secondary); font-size: 13px; }
  .chip.active { background: var(--surface-3); color: var(--text-primary); border-color: var(--text-muted); }
  .check { display: flex; gap: 6px; align-items: center; color: var(--text-secondary); font-size: 13px; }
  .spacer { flex: 1; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { text-align: left; font-weight: 500; color: var(--text-secondary); font-size: 12px; padding: 6px 8px; border-bottom: 1px solid var(--border); }
  td { padding: 5px 8px; border-bottom: 1px solid var(--border); vertical-align: middle; }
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
  .list-head .input { width: auto; height: 34px; }
  .list-head .spacer { flex: 1; }
  .rule { background: color-mix(in srgb, var(--accent) 10%, transparent); border-radius: var(--radius-sm); padding: 8px 12px; display: flex; gap: 10px; align-items: center; flex-wrap: wrap; font-size: 13px; }
  .ok { color: var(--good); font-size: 13px; }
  .small-btn { padding: 4px 10px; font-size: 12px; }
  .pager { display: flex; justify-content: center; align-items: center; gap: 12px; }
  .acc-link { border: 0; background: none; padding: 0; font: inherit; color: inherit; cursor: pointer; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .acc-link:hover { color: var(--accent); text-decoration: underline; }
  .native { display: block; font-weight: 400; font-size: 12px; }
</style>
