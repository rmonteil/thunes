<script lang="ts">
  import { flushSync } from "svelte";
  import DateField from "./DateField.svelte";
  // Budget › Opérations: the list of the whole history, filterable, with
  // editable categories and notes. The charts are in "Vue d'ensemble".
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
    type ForecastEvent,
  } from "./api";
  import Seg from "./Seg.svelte";
  import ReviewBox from "./ReviewBox.svelte";
  import RuleEditor from "./RuleEditor.svelte";
  import RulesPanel from "./RulesPanel.svelte";
  import SplitEditor from "./SplitEditor.svelte";
  import CustomCategoryForm from "./CustomCategoryForm.svelte";
  import Autocomplete from "./Autocomplete.svelte";
  import Help from "./Help.svelte";
  import JointSplitNote from "./JointSplitNote.svelte";
  import { EXCEPTIONAL_HELP, OPS_HELP, RULE_HELP } from "./help";
  import { MATCH_KINDS, customKey, describeRule, groupsFor, keyLabel, keyToCategory, keyToCustom, ruleGroups, ruleValue, suggestPattern } from "./financeLabels";
  import { date, money, moneyIn, parseEuros } from "./format";
  import { go, nav, openAccount, openImport, openOperations } from "./nav.svelte";
  import { gaps as gaps_state, gapsChanged } from "./gaps.svelte";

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
  /** Filtered tag (empty = all). */
  let tag = $state("");
  let offset = $state(0);

  let data = $state<OperationsOverview | null>(null);
  let error = $state("");
  let loading = $state(false);
  let selected = $state<Set<number>>(new Set());
  /**
   * Category list built only for the menu being opened: 100
   * rows × 40 choices made 4,000 elements to draw on each page (see
   * the performance audit). When closed, a menu only contains its value.
   */
  let armed = $state<number | null>(null);
  function arm(id: number) {
    if (armed !== id) flushSync(() => (armed = id));
  }
  const choiceLabels = $derived(new Map(ruleGroups().flatMap((g) => g.choices.map((c) => [c.value, c.label] as [string, string]))));
  let bulkCategory = $state("");
  /** Rule suggested after the 2nd identical recategorisation, shown below the list. */
  let rulePrompt = $state<RuleSuggestion | null>(null);
  /**
   * Rule open in the editor (index null = new). A single editor for
   * the whole page: rules panel, rows, selection and suggestions.
   */
  let ruleEdit = $state<{ index: number | null; rule: Partial<CategoryRule> } | null>(null);
  /** The user's rules (a single list, the profile's). */
  let rules = $state<CategoryRule[]>([]);
  /** "Règles de classement" (categorisation rules) panel open. */
  let rulesOpen = $state(false);
  let rulesEl = $state<HTMLElement | null>(null);
  async function loadRules() {
    try {
      rules = (await api.financeProfile()).category_rules;
    } catch (e) {
      error = errorMessage(e);
    }
  }
  $effect(() => {
    void version;
    loadRules();
  });
  function editRule(index: number | null, rule: Partial<CategoryRule>) {
    ruleMsg = "";
    ruleEdit = { index, rule };
  }
  function showRules() {
    rulesOpen = true;
    setTimeout(() => rulesEl?.scrollIntoView?.({ block: "start", behavior: "smooth" }), 50);
  }
  // Arriving via "Ouvrir mes règles" (Settings, help, palette): panel open.
  $effect(() => {
    if (nav.anchor !== "regles") return;
    nav.anchor = null;
    showRules();
  });
  // Rule kept as a draft ("À faire › À reprendre"): reopened in the editor.
  async function resumeRule(kind: string) {
    const id = kind.split(":")[1];
    if (id === "new") {
      const d = await api.getDraft<{ init: Partial<CategoryRule> }>(kind);
      return editRule(null, d?.data.init ?? {});
    }
    if (!rules.length) await loadRules();
    const i = Number(id);
    const r = rules[i];
    if (r) editRule(i, r);
    else await api.deleteDraft(kind); // the rule no longer exists
  }
  $effect(() => {
    const r = nav.resume;
    if (!r?.startsWith("rule:")) return;
    nav.resume = null;
    resumeRule(r);
  });
  async function deleteEdited() {
    if (!ruleEdit || ruleEdit.index === null) return;
    const { index, rule } = ruleEdit;
    try {
      await api.deleteCategoryRule(index, rule.pattern ?? "");
      await api.deleteDraft(`rule:${index}`);
      ruleEdit = null;
      rulesChanged(`✓ Règle supprimée. Ses opérations reprennent leur catégorie automatique.`);
    } catch (e) {
      error = errorMessage(e);
    }
  }
  function rulesChanged(msg: string) {
    ruleMsg = msg;
    loadRules();
    load();
    onChanged();
  }
  let ruleMsg = $state("");
  let reviewMsg = $state("");
  let filtersEl = $state<HTMLElement | null>(null);

  // Filter set from another screen (category, month, payee…).
  let appliedKey = -1;
  $effect(() => {
    const k = nav.opsPresetKey;
    if (k === appliedKey) return;
    appliedKey = k;
    const p = nav.opsPreset;
    if (!p) return;
    category = p.uncategorized ? "_aucune" : p.exceptional ? "_exceptionnelle" : (p.category ?? "");
    text = p.text ?? "";
    accountIds = p.accountIds ?? [];
    if (p.from || p.to) {
      period = "perso";
      from = p.from ?? "";
      to = p.to ?? "";
    }
    includeInternal = p.category === "interne";
    tag = "";
    direction = p.credits ? "credits" : "tout";
    minEuros = maxEuros = "";
    offset = 0;
    // Arrived with a search or a filter: show the results, not the "À revoir" box above.
    setTimeout(() => filtersEl?.scrollIntoView?.({ block: "start", behavior: "smooth" }), 50);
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
      categories: category && !category.startsWith("_") ? [category] : [],
      uncategorized: category === "_aucune",
      exceptional: category === "_exceptionnelle",
      tags: tag ? [tag] : [],
      direction,
      min_cents: euros(minEuros),
      max_cents: euros(maxEuros),
      include_internal: includeInternal,
      sort,
      offset: page ? offset : 0,
      limit: page ? PAGE : 5000,
    };
  }

  // Imports misread by an old version (BoursoBank CSV export in
  // French): wrong amounts, to remove then re-import.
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

  // Upcoming transactions (single engine for the forecast balance: standing orders and
  // detected series), greyed out at the top of the list when it starts from today.
  let events = $state<ForecastEvent[]>([]);
  /** Frequent labels without a category, for the rules panel. */
  let unknownLabels = $state<{ label: string; count: number; total_cents: number }[]>([]);
  $effect(() => {
    void version;
    const sc = scope ? ($state.snapshot(scope) as Scope) : null;
    api
      .financeIndicators(sc)
      .then((i) => {
        events = i.forecast.available ? i.forecast.events : [];
        unknownLabels = i.spending.top_unknown;
      })
      .catch(() => (events = []));
  });
  const upcoming = $derived.by(() => {
    if (offset !== 0 || sort !== "date_desc" || category || tag || range().to !== null) return [];
    const t = text.trim().toLowerCase();
    return events
      .filter((e) => !accountIds.length || accountIds.includes(e.account_id))
      .filter((e) => direction === "tout" || (direction === "credits") === e.amount_cents > 0)
      .filter((e) => !t || e.label.toLowerCase().includes(t));
  });
  /** Nearest first: 6 by default, all on request; the furthest at the top. */
  let allUpcoming = $state(false);
  const shownUpcoming = $derived((allUpcoming ? upcoming : upcoming.slice(0, 6)).slice().reverse());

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

  // A single load per change: the text search waits until typing ends.
  let timer: ReturnType<typeof setTimeout> | undefined;
  let lastText = "";
  $effect(() => {
    void [period, from, to, accountIds.join(","), category, tag, direction, minEuros, maxEuros, includeInternal, sort, offset, JSON.stringify(scope), version];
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

  // Clear: the search alone (✕ or Escape), or all filters at once.
  let searchEl = $state<HTMLInputElement | null>(null);
  function clearSearch() {
    text = "";
    resetPage();
    searchEl?.focus();
  }
  /** A filter departs from the page's defaults on arrival (12 months, everything, newest first). */
  const filtered = $derived(
    period !== "12m" || !!text || accountIds.length > 0 || !!category || direction !== "tout" || !!minEuros.trim() ||
      !!maxEuros.trim() || includeInternal || !!tag || sort !== "date_desc",
  );
  function resetFilters() {
    period = "12m";
    from = to = "";
    text = "";
    accountIds = [];
    category = "";
    direction = "tout";
    minEuros = maxEuros = "";
    includeInternal = false;
    tag = "";
    renaming = false;
    sort = "date_desc";
    resetPage();
  }

  /** Pattern suggested for a rule: start of the payee, otherwise of the label. */
  const suggestFor = (o: OperationRow) => suggestPattern((o.counterparty && o.counterparty.trim()) || o.label);
  const kindText = (k: MatchKind) => MATCH_KINDS.find((m) => m.value === k)?.label ?? k;

  /** Opens the rule editor prefilled from a transaction. */
  function newRuleFrom(o: OperationRow | undefined, categoryKey: string) {
    const s = o ? suggestFor(o) : { pattern: "", kind: "contient" as MatchKind };
    editRule(null, {
      ...s,
      sens: o ? (o.amount_cents < 0 ? "debit" : "credit") : null,
      category: categoryKey && categoryKey !== "_auto" ? keyToCategory(categoryKey) : undefined,
      custom: categoryKey ? keyToCustom(categoryKey) : null,
    });
  }
  /** "+ règle" on a row: the label, the direction and the current category (if known). */
  function ruleFromRow(o: OperationRow) {
    const known = o.category_key !== "inconnu" && o.category_key !== "ventilee" && !o.parts?.length;
    newRuleFrom(o, known ? o.category_key : "");
  }

  async function setCategory(ids: number[], key: string) {
    try {
      await api.setOperationsCategory(ids, key || null);
      ruleMsg = "";
      rulePrompt = null;
      // Categorisation learns: from the 2nd identical recategorisation, a rule is suggested.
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
      rulesChanged(`✓ Règle créée, ${s.matching} opération${s.matching > 1 ? "s" : ""} concernée${s.matching > 1 ? "s" : ""}. Retrouve-la dans « Règles de classement », en haut de la page.`);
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
    const isNew = ruleEdit?.index === null;
    ruleEdit = null;
    rulePrompt = null;
    const n = reclassified ? `, ${reclassified} opération${reclassified > 1 ? "s" : ""} reclassée${reclassified > 1 ? "s" : ""}` : "";
    rulesChanged(isNew && !rulesOpen
      ? `✓ Règle créée${n}. Retrouve-la dans « Règles de classement », en haut de la page.`
      : `✓ Règle ${isNew ? "créée" : "enregistrée"}${n}.`);
  }

  async function markExceptional(ids: number[], exceptional: boolean) {
    try {
      await api.setOperationsExceptional(ids, exceptional);
      selected = new Set();
      await load();
      onChanged();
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

  // Split: an editor open below the transaction's row.
  let splitting = $state<number | null>(null);
  /** Transaction for which a custom category is being created ("+ Nouvelle catégorie…"). */
  let creatingFor = $state<number | null>(null);
  /** Suggested placement: the current category if it is an expense or income, otherwise based on the direction. */
  function parentFor(o: OperationRow) {
    const k = o.category_key.startsWith("perso:") ? ruleValue(keyToCategory(o.category_key)) : o.category_key;
    if (k.startsWith("depense:") || k.startsWith("revenu:")) return k;
    return o.amount_cents < 0 ? "depense:autre" : "revenu:autre";
  }
  function categoryChange(o: OperationRow, value: string, el: HTMLSelectElement) {
    if (value === "_new") {
      el.value = o.parts?.length ? "_split" : o.category_key === "inconnu" ? "" : o.category_key;
      splitting = null;
      creatingFor = o.id;
      return;
    }
    creatingFor = null;
    if (value === "_split") {
      el.value = o.parts?.length ? "_split" : o.category_key === "inconnu" ? "" : o.category_key;
      ruleMsg = "";
      splitting = o.id;
      return;
    }
    splitting = null;
    setCategory([o.id], value);
  }
  async function splitSaved(msg: string) {
    splitting = null;
    rulePrompt = null;
    ruleMsg = msg;
    await load();
    onChanged();
  }

  // Tags: add on a transaction or on the selection.
  let tagging = $state<number | "bulk" | null>(null);
  let tagDraft = $state("");
  const tagOptions = $derived((data?.all_tags ?? []).map((t) => ({ label: t })));
  function startTag(target: number | "bulk") {
    tagging = target;
    tagDraft = "";
  }
  async function addTag(value = tagDraft) {
    const t = value.trim();
    if (!t || tagging === null) return;
    const ids = tagging === "bulk" ? [...selected] : [tagging];
    try {
      await api.editOperationsTags(ids, [t]);
      if (tagging === "bulk") ruleMsg = `✓ Étiquette « ${t} » ajoutée à ${ids.length} opération${ids.length > 1 ? "s" : ""}.`;
      tagging = null;
      tagDraft = "";
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }
  async function removeTag(id: number, t: string) {
    try {
      await api.editOperationsTags([id], [], [t]);
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }
  function filterTag(t: string) {
    tag = tag.toLowerCase() === t.toLowerCase() ? "" : t;
    renaming = false;
    resetPage();
  }
  // Rename or delete the filtered tag, across all transactions.
  let renaming = $state(false);
  let renameDraft = $state("");
  async function renameTag(to: string) {
    const from = tag;
    try {
      const n = await api.renameTag(from, to);
      ruleMsg = to.trim()
        ? `✓ « ${from} » renommée en « ${to.trim()} » sur ${n} opération${n > 1 ? "s" : ""}.`
        : `✓ Étiquette « ${from} » retirée de ${n} opération${n > 1 ? "s" : ""}.`;
      renaming = false;
      tag = to.trim();
      resetPage();
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }
  const activeTag = $derived(tag ? data?.tag_stats.find((t) => t.tag.toLowerCase() === tag.toLowerCase()) : undefined);

  function toggle(id: number) {
    const s = new Set(selected);
    if (s.has(id)) s.delete(id);
    else s.add(id);
    selected = s;
  }

  /** Exports all transactions matching the filter (not just the displayed page). */
  async function exportCsv() {
    try {
      const all = await api.operationsOverview(scope ? ($state.snapshot(scope) as Scope) : null, filter(false));
      const esc = (s: string) => `"${s.replace(/"/g, '""')}"`;
      const amount = (c: number) => (c / 100).toFixed(2).replace(".", ",");
      const cat = (o: OperationRow) =>
        o.parts?.length ? o.parts.map((p) => `${amount(p.amount_cents)} ${keyLabel(p.category_key)}`).join(" + ") : keyLabel(o.category_key);
      const lines = ["date;compte;libellé;contrepartie;catégorie;montant en euros;note;étiquettes;montant en devise;devise"].concat(
        all.operations.map((o) =>
          [o.date, esc(accountName(o.account_id)), esc(o.label), esc(o.counterparty ?? ""), esc(cat(o)),
            amount(o.amount_cents), esc(o.note), esc((o.tags ?? []).join(", ")),
            o.native ? amount(o.native.cents) : "", o.native?.currency ?? ""].join(";"),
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
  /** Accounts with months without any transaction: statements are probably missing. */
  const gaps = $derived((data?.coverage ?? []).filter((c) => c.gaps.length));
  /** Show only uncategorised money received (probable refunds). */
  function showUnknownCredits() {
    category = "_aucune";
    direction = "credits";
    resetPage();
  }
  // Months without a statement: an account with no movement at all has no statement; once
  // noted, the month is no longer flagged (same engine as "À faire").
  let quietOpen = $state(false);
  let quietBusy = $state(false);
  let quietMsg = $state<{ text: string; account: number; months: string[]; quiet: boolean } | null>(null);
  const quietAccounts = $derived((data?.coverage ?? []).filter((c) => c.quiet?.length));
  const quietCount = $derived(quietAccounts.reduce((n, c) => n + c.quiet.length, 0));
  const monthLong = (m: string) => new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "long", year: "numeric" });
  async function setQuiet(account: number, months: string[] | null, quiet: boolean) {
    quietBusy = true;
    try {
      const changed = await api.setMonthsWithoutStatement(account, months, quiet);
      if (changed.length) {
        const list = changed.length > 3 ? `${changed.length} mois` : changed.map(monthLong).join(", ");
        quietMsg = {
          text: quiet
            ? `✓ ${list} noté${changed.length > 1 ? "s" : ""} sans relevé pour « ${accountName(account)} » : plus de rappel.`
            : `✓ ${list} de nouveau signalé${changed.length > 1 ? "s" : ""} pour « ${accountName(account)} ».`,
          account,
          months: changed,
          quiet,
        };
      }
      await load();
      gapsChanged();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      quietBusy = false;
    }
  }
  async function undoQuiet() {
    const m = quietMsg;
    if (!m) return;
    await setQuiet(m.account, m.months, !m.quiet);
    quietMsg = null;
  }
  // Noted from "À faire": the list updates.
  let quietSeen = gaps_state.quietVersion;
  $effect(() => {
    const v = gaps_state.quietVersion;
    if (v !== quietSeen) {
      quietSeen = v;
      load();
    }
  });

  const credits = $derived(data ? data.income_cents : 0);
  const debits = $derived(data ? data.expense_cents : 0);
</script>

<div class="wrap">
  {#if error}<p class="error">{error}</p>{/if}

  <ReviewBox {scope} {accounts} {version} hideKey={rulePrompt?.key ?? null} {onChanged}
    onCustomize={(rule) => editRule(null, { ...rule })}
    onRuleCreated={(m) => { ruleMsg = ""; rulePrompt = null; reviewMsg = m; loadRules(); load(); }} />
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
        {#each gaps.slice(0, 3) as c, i}{i ? " · " : ""}<b>{accountName(c.account_id)}</b> ({c.gaps.slice(0, 3).map(monthLabel).join(", ")}{c.gaps.length > 3 ? ` +${c.gaps.length - 3}` : ""}){/each}{gaps.length > 3 ? ` et ${gaps.length - 3} autre${gaps.length > 4 ? "s" : ""} compte${gaps.length > 4 ? "s" : ""}` : ""}.
        <Help entry={OPS_HELP.statementGaps} />
      </span>
      <span class="row">
        <button class="btn small-btn" onclick={openImport}>Importer des relevés</button>
        <button class="btn ghost small-btn" aria-expanded={quietOpen} onclick={() => (quietOpen = !quietOpen)}>Aucun mouvement ce mois-là ?</button>
      </span>
    </div>
  {/if}
  {#if quietMsg}
    <p class="ok">{quietMsg.text} <button class="link inline" onclick={undoQuiet}>Annuler</button></p>
  {/if}
  {#if quietOpen && (gaps.length || quietCount)}
    <section class="card quiet-box" aria-label="Mois sans relevé">
      {#if gaps.length}
        <p class="muted small">
          Un compte sans aucun versement, retrait ni frais un mois donné n'a pas de relevé ce mois-là (un livret qui dort, par exemple).
          Clique sur les mois concernés : Thunes ne les signalera plus, ni ici ni dans « À faire ».
        </p>
        {#each gaps as c (c.account_id)}
          <div class="quiet-row">
            <b>{accountName(c.account_id)}</b>
            {#each c.gaps as m (m)}
              <button class="chip" title="Noter « pas de relevé » pour {monthLong(m)}" disabled={quietBusy} onclick={() => setQuiet(c.account_id, [m], true)}>{monthLong(m)}</button>
            {/each}
            {#if c.gaps.length > 1}
              <button class="btn ghost small-btn" disabled={quietBusy} onclick={() => setQuiet(c.account_id, null, true)}>Les {c.gaps.length} mois</button>
            {/if}
          </div>
        {/each}
      {/if}
      {#if quietCount}
        <p class="muted small">Mois notés sans relevé (clique pour les signaler à nouveau) :</p>
        {#each quietAccounts as c (c.account_id)}
          <div class="quiet-row">
            <span>{accountName(c.account_id)}</span>
            {#each c.quiet as m (m)}
              <button class="chip quiet" title="Remettre {monthLong(m)} dans les relevés manquants" disabled={quietBusy} onclick={() => setQuiet(c.account_id, [m], false)}>{monthLong(m)} ↺</button>
            {/each}
          </div>
        {/each}
      {/if}
    </section>
  {:else if quietCount && !gaps.length}
    <p class="muted small quiet-link">
      <button class="link inline" onclick={() => (quietOpen = true)}>{quietCount} mois noté{quietCount > 1 ? "s" : ""} sans relevé</button>
    </p>
  {/if}

  <div class="rules-bar">
    <button class="btn" aria-expanded={rulesOpen} aria-controls="regles" title="Les règles qui classent tes opérations toutes seules"
      onclick={() => (rulesOpen ? (rulesOpen = false) : showRules())}>
      Règles de classement{rules.length ? ` (${rules.length})` : ""} {rulesOpen ? "▴" : "▾"}
    </button>
    <button class="btn ghost" onclick={() => editRule(null, {})}>+ Nouvelle règle</button>
    <Help entry={RULE_HELP.what} />
  </div>
  {#if rulesOpen}
    <div bind:this={rulesEl}>
      <RulesPanel {rules} unknown={unknownLabels} {accounts}
        editing={ruleEdit ? `rule:${ruleEdit.index ?? "new"}` : null}
        onEdit={editRule}
        onView={(p) => openOperations({ text: p, from: null, to: null })}
        onDeleted={rulesChanged}
        onResume={resumeRule}
        onClose={() => (rulesOpen = false)} />
    </div>
  {/if}

  <section class="card filters" bind:this={filtersEl}>
    <div class="period-row">
      <Seg label="Période" options={PERIODS.map(([value, label]) => ({ value, label }))} bind:value={period} onchange={resetPage} />
      {#if period === "perso"}
        <DateField class="date" bind:value={from} onchange={resetPage} aria-label="Du" />
        <DateField class="date" bind:value={to} onchange={resetPage} aria-label="Au" />
      {/if}
    </div>
    <div class="row">
      <span class="search grow">
        <input class="input" type="text" placeholder="Rechercher un libellé, une note…" title="Cherche dans le libellé, le bénéficiaire et la note" bind:value={text} bind:this={searchEl}
          aria-label="Rechercher" onkeydown={(e) => { if (e.key === "Escape" && text) { e.preventDefault(); clearSearch(); } }} />
        {#if text}<button type="button" class="clear" onclick={clearSearch} aria-label="Effacer la recherche" title="Effacer la recherche (Échap)">✕</button>{/if}
      </span>
      <select class="input" bind:value={category} onchange={resetPage} aria-label="Catégorie">
        <option value="">Toutes les catégories</option>
        <option value="_aucune">À classer</option>
        <option value="_exceptionnelle">Dépenses exceptionnelles</option>
        <option value="apport">Apports du foyer</option>
        {#each ruleGroups() as g}<optgroup label={g.label}>{#each g.choices as c}<option value={c.value}>{c.label}</option>{/each}</optgroup>{/each}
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
      {#if filtered}
        <button type="button" class="btn ghost small-btn" onclick={resetFilters} title="Revenir aux 12 derniers mois, tous comptes, sans aucun filtre">↺ Réinitialiser les filtres</button>
        <Help entry={OPS_HELP.searchReset} />
      {/if}
    </div>
    {#if data?.tag_stats.length || tag}
      <div class="row wrap-row tags-row">
        <span class="muted small">Étiquettes <Help entry={OPS_HELP.tagTotals} /></span>
        {#each data?.tag_stats ?? [] as t (t.tag)}
          <button class="chip tag-chip" class:active={tag.toLowerCase() === t.tag.toLowerCase()} onclick={() => filterTag(t.tag)}
            title="{t.count} opération{t.count > 1 ? 's' : ''}, du {date(t.first)} au {date(t.last)}">
            # {t.tag} <span class="tag-total" class:pos={t.total_cents > 0}>{money(t.total_cents)}</span>
          </button>
        {/each}
      </div>
      {#if tag}
        <div class="tag-focus">
          {#if activeTag}
            <span>
              <b># {activeTag.tag}</b> : {activeTag.expense_cents ? `${money(activeTag.expense_cents)} dépensés` : ""}{activeTag.expense_cents && activeTag.income_cents ? ", " : ""}{activeTag.income_cents ? `${money(activeTag.income_cents)} reçus` : ""}
              sur {activeTag.count} opération{activeTag.count > 1 ? "s" : ""}, du {date(activeTag.first)} au {date(activeTag.last)}.
            </span>
          {:else}
            <span>Aucune opération « {tag} » avec ces filtres.</span>
          {/if}
          <span class="spacer"></span>
          {#if renaming}
            <form class="row" onsubmit={(e) => { e.preventDefault(); renameTag(renameDraft); }}>
              <!-- svelte-ignore a11y_autofocus -->
              <input class="input small-input" bind:value={renameDraft} aria-label="Nouveau nom de l'étiquette" autofocus maxlength="40" />
              <button class="btn small-btn" disabled={!renameDraft.trim()}>Renommer</button>
              <button type="button" class="btn ghost small-btn" onclick={() => (renaming = false)}>Annuler</button>
            </form>
          {:else}
            <button class="btn ghost small-btn" onclick={() => { renaming = true; renameDraft = tag; }}>Renommer</button>
            <button class="btn ghost small-btn" title="Retire cette étiquette de toutes les opérations (les opérations restent)" onclick={() => renameTag("")}>Retirer partout</button>
            <button class="btn ghost small-btn" onclick={() => filterTag(tag)}>Toutes les opérations</button>
          {/if}
        </div>
      {/if}
    {/if}
  </section>

  <JointSplitNote splits={data?.joint_splits} />
  {#if data?.unknown_income_count && !(category === "_aucune" && direction === "credits")}
    <div class="banner" role="note">
      <span>
        <b>{money(data.unknown_income_cents)} reçus non classés</b> ({data.unknown_income_count} opération{data.unknown_income_count > 1 ? "s" : ""}) sont comptés à part, comme « entrées à classer », et non dans tes revenus.
        Si ce sont des remboursements (Sécu, achat retourné, part d'un ami), classe-les dans la dépense d'origine. <Help entry={OPS_HELP.unknownIncome} />
      </span>
      <button class="btn small-btn" onclick={showUnknownCredits}>Les voir</button>
    </div>
  {/if}

  {#if data}
    <section class="card">
      <div class="list-head">
        <h3>{data.total.toLocaleString("fr-FR")} opération{data.total > 1 ? "s" : ""}{loading ? "…" : ""}</h3>
        {#if data.total}
          <span class="muted small">
            {#if credits}<span class="pos">+{money(credits)}</span>{/if}{#if credits && debits}{" · "}{/if}{#if debits}−{money(debits)}{/if}
            {#if data.savings_cents} · {money(data.savings_cents)} vers tes placements{/if}
            {#if data.refunds_cents} · dont {money(data.refunds_cents)} de remboursements déduits des dépenses <Help entry={OPS_HELP.refund} />{/if}
            {#if data.exceptional_cents && category !== "_exceptionnelle"} · dont <button class="link" onclick={() => { category = "_exceptionnelle"; resetPage(); }}>{money(data.exceptional_cents)} de dépenses exceptionnelles</button> <Help entry={EXCEPTIONAL_HELP.what} />{/if}
          </span>
        {/if}
        <span class="spacer"></span>
        {#if selected.size}
          <span class="muted">{selected.size} sélectionnée(s)</span>
          <select class="input" bind:value={bulkCategory} aria-label="Catégorie à appliquer">
            <option value="">Classer en…</option>
            <option value="_auto">Catégorie automatique</option>
            {#each ruleGroups() as g}<optgroup label={g.label}>{#each g.choices as c}<option value={c.value}>{c.label}</option>{/each}</optgroup>{/each}
          </select>
          <button class="btn" disabled={!bulkCategory} onclick={applyBulk}>Appliquer</button>
          <button class="btn ghost" title="Classer automatiquement ce type d'opérations, maintenant et à l'avenir"
            onclick={() => newRuleFrom(data?.operations.find((o) => selected.has(o.id)), bulkCategory)}>Créer une règle…</button>
          {#if tagging === "bulk"}
            <form class="tag-form" onsubmit={(e) => { e.preventDefault(); addTag(); }}>
              <Autocomplete bind:value={tagDraft} options={tagOptions} placeholder="Étiquette" label="Étiquette à ajouter" autofocus onpick={(t) => addTag(t)} />
              <button class="btn small-btn" disabled={!tagDraft.trim()}>Ajouter</button>
              <button type="button" class="btn ghost small-btn" onclick={() => (tagging = null)}>✕</button>
            </form>
          {:else}
            <button class="btn ghost" title="Regroupe ces opérations sous un même mot (un voyage, des travaux…)" onclick={() => startTag("bulk")}># Étiqueter…</button>
          {/if}
          {@const picked = (data?.operations ?? []).filter((o) => selected.has(o.id) && o.amount_cents < 0)}
          {#if picked.length && picked.every((o) => o.exceptional)}
            <button class="btn ghost" title="Ces dépenses comptent de nouveau dans tes dépenses habituelles" onclick={() => markExceptional(picked.map((o) => o.id), false)}>Plus exceptionnelle{picked.length > 1 ? "s" : ""}</button>
          {:else if picked.length}
            <button class="btn ghost" title={EXCEPTIONAL_HELP.what.text} onclick={() => markExceptional(picked.map((o) => o.id), true)}>Exceptionnelle{picked.length > 1 ? "s" : ""}</button>
          {/if}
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
          <button class="btn ghost small-btn" onclick={() => editRule(null, { ...rulePrompt!.rule })}>Personnaliser…</button>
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
      <table class="ops" data-no-scroll>
        <thead>
          <tr>
            <th><input type="checkbox" aria-label="Tout sélectionner"
              checked={data.operations.length > 0 && data.operations.every((o) => selected.has(o.id))}
              onchange={(e) => (selected = (e.target as HTMLInputElement).checked ? new Set(data!.operations.map((o) => o.id)) : new Set())} /></th>
            <th>Date</th><th>Compte</th><th>Libellé</th><th>Catégorie</th><th class="num">Montant</th>
          </tr>
        </thead>
        <tbody>
          {#if upcoming.length > 6}
            <tr class="upcoming"><td></td><td colspan="5"><button class="note-btn has" onclick={() => (allUpcoming = !allUpcoming)}>{allUpcoming ? "N'afficher que les 6 prochaines opérations à venir" : `Voir les ${upcoming.length - 6} autres opérations à venir, jusqu'au ${date(upcoming[upcoming.length - 1].date)}`}</button></td></tr>
          {/if}
          {#each shownUpcoming as e, i (i)}
            <tr class="upcoming" title="Opération attendue, pas encore passée sur le compte">
              <td></td>
              <td class="nowrap">{date(e.due)}</td>
              <td class="acc"><button class="acc-link" onclick={() => openAccount(e.account_id)}>{accountName(e.account_id)}</button></td>
              <td class="label"><span>{e.label}</span> <span class="tag-soon" title={e.late ? "Attendue depuis plus de 3 jours ouvrés et toujours pas vue sur le compte : vérifie auprès de ta banque, ou synchronise." : e.due < e.date ? "Attendue ces derniers jours : un prélèvement met souvent un ou deux jours ouvrés à apparaître." : undefined}>{e.late ? "en retard" : e.due < e.date ? "pas encore passée" : "à venir"}</span>
                {#if e.joint}<button class="note-btn" title="Montant et jour prévus dans Compte commun" onclick={() => go("budget", "commun")}>compte commun</button>{:else if e.standing_id !== null}<button class="note-btn" title="Modifier dans les opérations permanentes" onclick={() => go("budget", "permanentes")}>opération permanente</button>{:else}<button class="note-btn" title="Repérée dans ton historique : garde-la comme opération permanente pour la modifier" onclick={() => go("budget", "permanentes")}>repérée chaque mois</button>{/if}</td>
              <td class="muted small">{keyLabel(ruleValue(e.category))}</td>
              <td class="num" class:pos={e.amount_cents > 0}>{money(e.amount_cents)}</td>
            </tr>
          {/each}
          {#each data.operations as o (o.id)}
            <tr class:internal={o.category_key === "interne"} class:open={splitting === o.id}>
              <td><input type="checkbox" checked={selected.has(o.id)} onchange={() => toggle(o.id)} aria-label="Sélectionner" /></td>
              <td class="nowrap">{date(o.date)}</td>
              <td class="acc"><button class="acc-link" title="Ouvrir la fiche de {accountName(o.account_id)}" onclick={() => openAccount(o.account_id)}>{accountName(o.account_id)}</button></td>
              <td class="label" class:editing={tagging === o.id}>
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
                {#each o.tags ?? [] as t}
                  <span class="tag">
                    <button class="tag-name" title="Voir les opérations « {t} »" onclick={() => filterTag(t)}># {t}</button><button class="tag-x" aria-label="Retirer l'étiquette {t}" title="Retirer l'étiquette" onclick={() => removeTag(o.id, t)}>✕</button>
                  </span>
                {/each}
                {#if tagging === o.id}
                  <form class="tag-form" onsubmit={(e) => { e.preventDefault(); addTag(); }}>
                    <Autocomplete bind:value={tagDraft} options={tagOptions} placeholder="Étiquette" label="Étiquette à ajouter" autofocus onpick={(t) => addTag(t)} />
                    <button class="btn small-btn" disabled={!tagDraft.trim()}>OK</button>
                    <button type="button" class="btn ghost small-btn" onclick={() => (tagging = null)}>✕</button>
                  </form>
                {:else}
                  <button class="note-btn" title="Ajouter une étiquette (voyage, travaux…)" onclick={() => startTag(o.id)}>#</button>
                {/if}
                {#if o.rule_index != null && rules[o.rule_index]}
                  <button class="note-btn has rule-btn" title="Classée par ta règle : {describeRule(rules[o.rule_index], accountName)}. Clique pour la modifier."
                    onclick={() => editRule(o.rule_index!, rules[o.rule_index!])}>règle</button>
                {:else if o.category_key !== "interne"}
                  <button class="note-btn" title="Créer une règle à partir de cette opération : les opérations au même libellé seront classées toutes seules"
                    onclick={() => ruleFromRow(o)}>+ règle</button>
                {/if}
                {#if o.parts?.length && splitting !== o.id}
                  <div class="parts">
                    {#each o.parts as p}<span>{keyLabel(p.category_key)} {money(Math.abs(p.amount_cents))}{p.note ? ` (${p.note})` : ""}</span>{/each}
                    {#if o.split_by_rule}<span class="muted">· par une règle</span>{/if}
                  </div>
                {/if}
              </td>
              <td>
                <select class="input cat" class:unknown={o.category_key === "inconnu"} class:manual={o.manual}
                  onpointerdown={() => arm(o.id)} onfocus={() => arm(o.id)} onkeydown={() => arm(o.id)}
                  value={o.parts?.length ? "_split" : o.category_key === "inconnu" ? "" : o.category_key}
                  onchange={(e) => categoryChange(o, (e.target as HTMLSelectElement).value, e.target as HTMLSelectElement)}
                  title={o.parts?.length ? "Répartie sur plusieurs catégories : choisis « Ventilée » pour modifier, ou une seule catégorie pour annuler" : o.manual ? "Catégorie choisie à la main" : "Catégorie automatique"}>
                  <option value="">{o.category_key === "inconnu" ? "À classer…" : "Automatique"}</option>
                  <option value="_split">{o.parts?.length ? `Ventilée (${o.parts.length} parts)…` : "Ventiler sur plusieurs catégories…"}</option>
                  <option value="_new">+ Nouvelle catégorie…</option>
                  {#if armed === o.id}
                    {#each groupsFor(o.amount_cents) as g}<optgroup label={g.label}>{#each g.choices as c}<option value={c.value}>{c.label}</option>{/each}</optgroup>{/each}
                  {:else if !o.parts?.length && o.category_key !== "inconnu"}
                    <option value={o.category_key}>{choiceLabels.get(o.category_key) ?? keyLabel(o.category_key)}</option>
                  {/if}
                </select>
                {#if o.refund}<span class="refund" title="Argent reçu classé dans une dépense : il réduit cette dépense au lieu de compter comme un revenu">remboursement</span>{/if}
                {#if o.exceptional}<button class="refund exc-badge" title="Dépense exceptionnelle : comptée dans tes dépenses réelles, pas dans tes dépenses habituelles (budget conseillé, épargne de précaution, taux d'épargne). Clique pour la remettre en dépense normale." onclick={() => markExceptional([o.id], false)}>exceptionnelle ✕</button>{/if}
                {#if o.contribution_from && o.category_key === "inconnu"}<span class="refund" title="Virement d'un membre du foyer (reconnu à son prénom dans le libellé ou au montant prévu dans Compte commun) : compté comme un apport du foyer, ni revenu ni dépense. Classe-le autrement si ce n'est pas le cas.">apport du foyer</span>{/if}
              </td>
              <td class="num strong" class:pos={o.amount_cents > 0}>
                {#if o.native}
                  <!-- Foreign-currency account: original amount, then its equivalent at the ECB rate on the transaction date. -->
                  {moneyIn(o.native.cents, o.native.currency)}
                  <small class="muted native" title="Converti au taux de référence BCE du {date(o.date)}">≈ {money(o.amount_cents)}</small>
                {:else}{money(o.amount_cents)}{/if}
              </td>
            </tr>
            {#if creatingFor === o.id}
              <tr class="split-row">
                <td colspan="6">
                  <CustomCategoryForm parentKey={parentFor(o)} onClose={() => (creatingFor = null)}
                    onSaved={(c) => { creatingFor = null; setCategory([o.id], customKey(c.id)); }} />
                </td>
              </tr>
            {/if}
            {#if splitting === o.id}
              <tr class="split-row">
                <td colspan="6">
                  <SplitEditor op={o} onClose={() => (splitting = null)} onSaved={splitSaved} />
                </td>
              </tr>
            {/if}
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

{#if ruleEdit}
  <RuleEditor {accounts} initial={ruleEdit.rule} index={ruleEdit.index} onClose={() => (ruleEdit = null)} onSaved={ruleSaved}
    onDelete={ruleEdit.index !== null ? deleteEdited : null} />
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
  .refund { display: block; margin-top: 2px; font-size: 11px; color: var(--text-secondary); }
  .exc-badge { background: none; border: none; padding: 0; cursor: pointer; font: inherit; font-size: 11px; color: var(--accent); }
  .banner { display: flex; gap: 12px; align-items: center; justify-content: space-between; flex-wrap: wrap; font-size: 13px;
    background: color-mix(in srgb, var(--warn) 12%, transparent); border-radius: var(--radius-sm); padding: 8px 12px; }
  .banner.bad { background: color-mix(in srgb, var(--bad) 12%, transparent); }
  .filters { gap: 10px; }
  .period-row, .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .wrap-row { flex-wrap: wrap; }
  .grow { flex: 1; min-width: 240px; width: auto; }
  .quiet-box { display: flex; flex-direction: column; gap: 8px; }
  .quiet-box p { margin: 0; }
  .quiet-row { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .quiet-row > b, .quiet-row > span { margin-right: 4px; }
  .chip.quiet { opacity: 0.75; }
  .quiet-link { margin: -4px 0 0; }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; text-decoration: underline; }
  .search { position: relative; display: flex; }
  .search .input { width: 100%; padding-right: 30px; }
  .clear { position: absolute; right: 4px; top: 50%; transform: translateY(-50%); border: none; background: transparent; color: var(--text-secondary); cursor: pointer; font: inherit; padding: 2px 6px; border-radius: 6px; }
  .clear:hover { background: var(--surface-3); color: var(--text); }
  .row select.input { width: auto; flex: 0 0 auto; max-width: 240px; }
  .amount { width: 90px; }
  :global(.date-field.date) { width: 150px; display: inline-block; }
  .chip { border: 1px solid var(--border); background: var(--surface-1); padding: 5px 12px; border-radius: 999px; cursor: pointer; color: var(--text-secondary); font-size: 13px; }
  .chip.active { background: var(--surface-3); color: var(--text-primary); border-color: var(--text-muted); }
  .check { display: flex; gap: 6px; align-items: center; color: var(--text-secondary); font-size: 13px; }
  .spacer { flex: 1; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  /* Narrow window: each operation becomes a two-line card (label and amount,
     then date, account and category) instead of a table cut off on the right. */
  @media (max-width: 900px) {
    .ops thead { display: none; }
    .ops, .ops tbody { display: block; }
    .ops tbody tr:not(.split-row) {
      display: grid; grid-template-columns: 28px minmax(0, 1fr) auto; column-gap: 8px; row-gap: 4px;
      padding: 10px 0; border-bottom: 1px solid var(--border);
    }
    .ops tbody tr:not(.split-row) > td { display: block; padding: 0; border: none; }
    .ops tbody tr:not(.split-row) > td:nth-child(1) { grid-row: 1 / span 3; }
    .ops tbody tr:not(.split-row) > td:nth-child(2) { grid-column: 2; grid-row: 2; font-size: 12px; color: var(--text-secondary); }
    .ops tbody tr:not(.split-row) > td:nth-child(3) { grid-column: 3; grid-row: 2; text-align: right; font-size: 12px; }
    .ops tbody tr:not(.split-row) > td:nth-child(4) { grid-column: 2; grid-row: 1; }
    .ops tbody tr:not(.split-row) > td:nth-child(5) { grid-column: 2 / 4; grid-row: 3; }
    .ops tbody tr:not(.split-row) > td:nth-child(6) { grid-column: 3; grid-row: 1; }
    .ops tbody tr:not(.split-row) > td[colspan] { grid-column: 2 / 4; grid-row: 1; }
    .ops .split-row, .ops .split-row > td { display: block; }
    .ops .cat { width: 100%; max-width: none; }
  }
  th { text-align: left; font-weight: 500; color: var(--text-secondary); font-size: 12px; padding: 6px 8px; border-bottom: 1px solid var(--border); }
  td { padding: 5px 8px; border-bottom: 1px solid var(--border); vertical-align: middle; }
  .num { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .nowrap { white-space: nowrap; }
  .strong { font-weight: 600; }
  .label { max-width: 460px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .acc { max-width: 140px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-secondary); }
  tr.internal td { opacity: 0.55; }
  tr.upcoming td { color: var(--text-muted); font-style: italic; }
  tr.upcoming .acc-link { color: inherit; }
  .tag-soon { font-style: normal; font-size: 11px; border: 1px dashed var(--border); border-radius: 10px; padding: 0 6px; margin-left: 4px; }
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
  .rules-bar { display: flex; gap: 8px; align-items: center; justify-content: flex-end; flex-wrap: wrap; margin-bottom: -6px; }
  .rule-btn { border: 1px solid var(--border); border-radius: 999px; padding: 0 6px; }
  .rule { background: color-mix(in srgb, var(--accent) 10%, transparent); border-radius: var(--radius-sm); padding: 8px 12px; display: flex; gap: 10px; align-items: center; flex-wrap: wrap; font-size: 13px; }
  .ok { color: var(--good); font-size: 13px; }
  .small-btn { padding: 4px 10px; font-size: 12px; }
  .pager { display: flex; justify-content: center; align-items: center; gap: 12px; }
  .acc-link { border: 0; background: none; padding: 0; font: inherit; color: inherit; cursor: pointer; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .acc-link:hover { color: var(--accent); text-decoration: underline; }
  .native { display: block; font-weight: 400; font-size: 12px; }
  .label.editing { overflow: visible; }
  .tags-row { gap: 6px; }
  .tag-chip { display: inline-flex; gap: 6px; align-items: center; }
  .tag-total { font-variant-numeric: tabular-nums; color: var(--text-primary); }
  .tag-focus { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; font-size: 13px; padding: 8px 12px;
    background: color-mix(in srgb, var(--accent) 8%, transparent); border-radius: var(--radius-sm); }
  .small-input { width: 200px; padding: 3px 8px; font-size: 13px; }
  .tag { display: inline-flex; align-items: center; margin-left: 6px; border-radius: 999px; background: var(--surface-3); font-size: 12px; }
  .tag-name { border: 0; background: none; padding: 1px 4px 1px 8px; color: var(--text-secondary); cursor: pointer; font: inherit; }
  .tag-name:hover { color: var(--link); }
  .tag-x { border: 0; background: none; padding: 1px 6px 1px 2px; color: var(--text-muted); cursor: pointer; font-size: 12px; opacity: 0; }
  .tag:hover .tag-x, .tag-x:focus { opacity: 1; }
  .tag-form { display: inline-flex; gap: 4px; margin-left: 6px; align-items: center; vertical-align: middle; }
  .tag-form :global(input) { padding: 2px 6px; font-size: 12px; width: 180px; }
  .parts { display: flex; flex-wrap: wrap; gap: 4px 12px; font-size: 12px; color: var(--text-secondary); padding-top: 2px; white-space: normal; }
  .parts span + span:not(.muted)::before { content: "· "; color: var(--text-muted); }
  tr.open td { border-bottom: 0; }
  .split-row td { padding: 0 8px 8px; }
  .note-btn:focus { opacity: 1; }
</style>
