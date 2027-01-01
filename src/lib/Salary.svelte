<script lang="ts">
  import { cardsPhone } from "./cardsPhone";
  import Autocomplete from "./Autocomplete.svelte";
  import DateField from "./DateField.svelte";
  import { backdrop } from "./backdrop";
  import Seg from "./Seg.svelte";
  import { tick, untrack } from "svelte";
  import { dropzone } from "./drop.svelte";
  // Revenus et impôt › Salaire: payslips (entered or imported as PDF, reviewed
  // before saving), year-by-year change versus inflation, and what
  // the salary allows you to save, with a costed action plan.
  // Payslips are the single source for salary: the budget can follow them,
  // and the PER ceiling (Objectifs) starts from their taxable net.
  import {
    api, errorMessage,
    type AutoSaved, type ExtraKind, type PayExtra, type Payslip, type PayslipDraft, type PayslipEra, type QueuedPayslip, type RulesInfo, type SalaryOverview, type Scope,
  } from "./api";
  import Chart from "./Chart.svelte";
  import Help from "./Help.svelte";
  import SourceLink from "./SourceLink.svelte";
  import ImportSummary from "./ImportSummary.svelte";
  import { pagePath } from "./pages";
  import { GLOSSARY, PAYSLIP_HELP } from "./help";
  import { amountField, money, money0, moneyCompact, parseAmount, parseDecimal, percent, shareOf, today } from "./format";
  import { go, nav, openBudgetEditor, openFreelance, openImport, openTax } from "./nav.svelte";
  import { routeTaxNotices } from "./taxNoticeFiles";
  import { loadGaps } from "./gaps.svelte";
  import { hostImport, importJob, runImport } from "./imports.svelte";
  import { cssVar } from "./theme.svelte";
  import { missingDetails, missingRequired, type PayslipField } from "./payslipFields";

  let {
    scope,
    persons = [],
    version = 0,
    onChanged = () => {},
  }: { scope: Scope; persons?: { id: number; name: string }[]; version?: number; onChanged?: () => void } = $props();

  let ov = $state<SalaryOverview | null>(null);
  let error = $state("");
  /** Dated legal caps (employer match on the PEE and the PER collectif). */
  let rules = $state<RulesInfo | null>(null);
  api.rulesInfo().then((r) => (rules = r)).catch(() => {});

  async function load() {
    try {
      ov = await api.salaryOverview(scope);
      error = "";
    } catch (e) {
      error = errorMessage(e);
    }
  }
  $effect(() => {
    void [JSON.stringify(scope), version];
    load();
  });

  const nameOf = (id: number) => persons.find((p) => p.id === id)?.name ?? "?";
  const several = $derived((ov?.persons.length ?? 0) > 1);
  const monthLabel = (m: string, long = false) =>
    new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: long ? "long" : "short", year: long ? "numeric" : "2-digit" });
  const pct1 = (x: number | null) => (x === null ? "—" : percent(x));

  // ------------------------------------------------ key figures

  const r = $derived(ov?.report ?? null);
  const lastFull = $derived(r ? [...r.years].reverse().find((y) => y.complete) ?? r.years[r.years.length - 1] ?? null : null);
  const netMonthly = $derived(r ? r.persons.reduce((a, p) => a + p.net_paid_monthly_cents, 0) : 0);
  // Payroll-specific steps; the full plan is in Objectifs.
  const payrollSteps = $derived(ov ? ov.advice.steps.filter((s) => s.key === "interessement" || s.key === "abondement") : []);
  const months12 = $derived(r ? Math.max(0, ...r.persons.map((p) => p.months_12m)) : 0);

  // ------------------------------------------------ charts

  let chartMode = $state<"annees" | "mois">("annees");
  let allCols = $state(false);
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
  const legend = () => ({ top: 0, left: 0, textStyle: { color: cssVar("var(--text-secondary)") }, itemWidth: 10, itemHeight: 10 });

  const yearsOption = $derived.by(() => {
    if (!r) return {};
    const ys = r.years.filter((y) => y.months > 0);
    // The first year's salary, indexed each year to inflation.
    let ref = ys[0]?.monthly_net_cents ?? 0;
    const inflated = ys.map((y, i) => {
      if (i > 0) ref = ref * (1 + y.inflation);
      return Math.round(ref) / 100;
    });
    return {
      animation: false,
      legend: legend(),
      grid: { left: 8, right: 8, top: 32, bottom: 4, containLabel: true },
      tooltip: { trigger: "axis", axisPointer: { type: "shadow" }, ...tooltip(), valueFormatter: (v: number) => money0(v * 100) },
      xAxis: { type: "category", data: ys.map((y) => (y.months < 12 ? `${y.year} (${y.months} m.)` : String(y.year))), ...axis(), axisTick: { show: false } },
      yAxis: yAxis(),
      series: [
        { name: "Net mensuel moyen avant impôt", type: "bar", barMaxWidth: 36, itemStyle: { color: cssVar("var(--series-1)"), borderRadius: [3, 3, 0, 0] },
          data: ys.map((y) => y.monthly_net_cents / 100) },
        { name: `Salaire de ${ys[0]?.year ?? ""} suivi de l'inflation`, type: "line", symbol: "circle", symbolSize: 5,
          lineStyle: { width: 2, type: "dashed", color: cssVar("var(--series-2)") }, itemStyle: { color: cssVar("var(--series-2)") }, data: inflated },
      ],
    };
  });
  const monthsOption = $derived.by(() => {
    if (!r) return {};
    const ms = r.months.slice(-36);
    return {
      animation: false,
      legend: legend(),
      grid: { left: 8, right: 8, top: 32, bottom: 4, containLabel: true },
      tooltip: { trigger: "axis", axisPointer: { type: "shadow" }, ...tooltip(), valueFormatter: (v: number) => money0(v * 100) },
      xAxis: { type: "category", data: ms.map((m) => monthLabel(m.month)), ...axis(), axisTick: { show: false } },
      yAxis: yAxis(),
      series: [
        { name: "Net versé", type: "bar", stack: "net", barMaxWidth: 18, itemStyle: { color: cssVar("var(--series-1)") }, data: ms.map((m) => m.net_paid_cents / 100) },
        { name: "Impôt prélevé", type: "bar", stack: "net", barMaxWidth: 18, itemStyle: { color: cssVar("var(--series-4)"), borderRadius: [3, 3, 0, 0] }, data: ms.map((m) => m.tax_cents / 100) },
        { name: "Brut", type: "line", symbol: "none", lineStyle: { width: 2, color: cssVar("var(--series-3)") }, itemStyle: { color: cssVar("var(--series-3)") },
          data: ms.map((m) => (m.gross_cents ? m.gross_cents / 100 : null)) },
      ],
    };
  });

  // ------------------------------------------------ payslip entry and import

  // `draft`: imported payslip under review (otherwise manual entry or correction).
  type Editing = { p: Payslip; evidence: Record<string, string>; notes: string[]; file: string | null; draft?: PayslipDraft };
  let editing = $state<Editing | null>(null);
  // Imported payslips still to review after the one displayed. The queue is
  // kept in the vault: closing the app loses nothing.
  let queue = $state<QueuedPayslip[]>([]);
  let importNote = $state("");
  let savedSkipped = $state<QueuedPayslip[]>([]);
  let queueTotal = $state(0);
  // End-of-import summary: complete payslips are already saved,
  // only the incomplete ones await review.
  type Summary = { saved: AutoSaved[]; duplicates: number; unreadable: string[] };
  let summary = $state<Summary | null>(null);
  // Completing optional details (mutuelle / health insurance, employer cost), one payslip after another.
  let completing = $state(false);
  let visited = new Set<number>();
  let reading = $state(false);
  let checks = $state<string[]>([]);
  let saving = $state(false);
  let formError = $state("");

  const AMOUNTS: { key: keyof Payslip; label: string; optional?: boolean }[] = [
    { key: "gross_cents", label: "Salaire brut" },
    { key: "net_before_tax_cents", label: "Net à payer avant impôt" },
    { key: "net_taxable_cents", label: "Net imposable" },
    { key: "tax_cents", label: "Impôt prélevé à la source" },
    { key: "net_paid_cents", label: "Net payé (versé sur ton compte)" },
  ];
  const DETAILS: { key: keyof Payslip; label: string }[] = [
    { key: "bonus_cents", label: "Primes du mois (brut)" },
    { key: "health_cents", label: "Mutuelle (ta part)" },
    { key: "provident_cents", label: "Prévoyance (ta part)" },
    { key: "meal_employee_cents", label: "Titres-restaurant (ta part)" },
    { key: "meal_employer_cents", label: "Titres-restaurant (part employeur)" },
    { key: "employer_cost_cents", label: "Coût total employeur" },
  ];
  const EVIDENCE_KEY: Partial<Record<keyof Payslip, string>> = {
    gross_cents: "gross", net_before_tax_cents: "net_before_tax", net_taxable_cents: "net_taxable", tax_cents: "tax",
    net_paid_cents: "net_paid", bonus_cents: "bonus", health_cents: "health", provident_cents: "provident",
    meal_employee_cents: "meal_employee", meal_employer_cents: "meal_employer", employer_cost_cents: "employer_cost",
  };

  function previousMonth(): string {
    const d = new Date();
    d.setDate(1);
    d.setMonth(d.getMonth() - 1);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
  }
  function blank(): Payslip {
    // Start from the last payslip: same person, same employer, next month.
    const last = ov?.payslips[0];
    let month = previousMonth();
    if (last) {
      const [y, m] = last.month.split("-").map(Number);
      const next = m === 12 ? `${y + 1}-01` : `${y}-${String(m + 1).padStart(2, "0")}`;
      // The current month's payslip only exists at the end of the month.
      const t = today();
      if (next < t.slice(0, 7) || (next === t.slice(0, 7) && Number(t.slice(8, 10)) >= 25)) month = next;
    }
    return {
      id: 0, person_id: last?.person_id ?? persons[0]?.id ?? 0, month, employer: last?.employer ?? "",
      gross_cents: null, net_before_tax_cents: null, net_taxable_cents: null, tax_cents: null, tax_rate: last?.tax_rate ?? null,
      net_paid_cents: 0, bonus_cents: null, health_cents: last?.health_cents ?? null, provident_cents: last?.provident_cents ?? null,
      meal_employee_cents: null, meal_employer_cents: null, employer_cost_cents: null, note: "", source: "saisie",
    };
  }
  function openNew() {
    formError = "";
    editing = { p: blank(), evidence: {}, notes: [], file: null };
  }
  // Arriving via "+ Ajouter › J'ai reçu ma paie" or "Ce qu'il manque": form open.
  $effect(() => {
    if (nav.intent === "payslip" && ov) {
      nav.intent = null;
      untrack(openNew);
    }
  });
  function openEdit(p: Payslip) {
    formError = "";
    editing = { p: { ...p }, evidence: {}, notes: [], file: null };
  }
  function next() {
    const item = queue.shift();
    formError = "";
    editing = item ? { p: item.draft.payslip, evidence: item.draft.evidence, notes: item.draft.notes, file: item.file, draft: item.draft } : null;
  }

  // ------------------------------------------------ "à vérifier" (to review) queue, kept in the vault

  function current(): QueuedPayslip | null {
    return editing?.draft ? { file: editing.file ?? "", draft: { ...editing.draft, payslip: editing.p } } : null;
  }
  let persistTimer: ReturnType<typeof setTimeout> | undefined;
  async function persist() {
    clearTimeout(persistTimer);
    const c = current();
    try {
      await api.setPayslipQueue($state.snapshot(c ? [c, ...queue] : queue) as QueuedPayslip[]);
    } catch (e) {
      error = errorMessage(e);
    }
  }
  async function loadQueue() {
    try {
      const q = await api.payslipQueue();
      if (!editing?.draft) queue = q ?? [];
    } catch (e) {
      error = errorMessage(e);
    }
  }
  loadQueue();
  function resume() {
    if (!queue.length) return;
    queueTotal = queue.length;
    next();
  }
  // Close: the displayed payslip goes back to the head of the queue, corrections included.
  async function closeEditor() {
    completing = false;
    const c = current();
    editing = null;
    if (!c) return;
    queue.unshift(c);
    await persist();
    loadGaps();
  }
  async function skip() {
    next();
    await persist();
    loadGaps();
  }
  $effect(() => {
    if (nav.intent === "payslip_queue" && ov) {
      nav.intent = null;
      untrack(async () => {
        if (!editing?.draft) await loadQueue();
        if (!editing) resume();
      });
    }
  });
  // Adds the read payslips to the queue, without duplicates (vault side).
  async function enqueue(found: QueuedPayslip[], includeSaved: boolean) {
    if (editing?.draft) await persist();
    enqueued(await api.enqueuePayslips(found, includeSaved), includeSaved);
  }
  type Enqueued = Awaited<ReturnType<typeof api.enqueuePayslips>>;
  function enqueued(res: Enqueued, includeSaved: boolean, unreadable: string[] = []) {
    queue = editing?.draft ? res.queue.slice(1) : res.queue;
    if (editing) queueTotal += res.added;
    if (includeSaved) {
      // "Les vérifier quand même" (review them anyway): go straight into review.
      importNote = res.already_queued ? `${res.already_queued > 1 ? `${res.already_queued} étaient` : "1 était"} déjà en attente : tes corrections sont gardées.` : "";
      if (!editing && queue.length) resume();
    } else {
      // End of an import: summary first, review only concerns the incomplete ones.
      savedSkipped = res.already_saved;
      importNote = "";
      summary = { saved: res.saved ?? [], duplicates: res.already_saved.length, unreadable };
      if (res.saved?.length) {
        load();
        onChanged();
      }
    }
    loadGaps();
  }
  function closeSummary() {
    summary = null;
  }
  function checkNow() {
    summary = null;
    if (!editing) resume();
  }
  async function verifySaved() {
    summary = null;
    await includeSaved();
  }
  // Payslip saved directly, it is missing an optional detail.
  async function completeSaved(s: AutoSaved) {
    if (!ov?.payslips.some((x) => x.id === s.id)) await load();
    const p = ov?.payslips.find((x) => x.id === s.id);
    if (!p) return;
    summary = null;
    completing = true;
    visited = new Set([p.id]);
    openEdit(p);
  }
  const toComplete = $derived(new Map((ov?.to_complete ?? []).map((t) => [t.id, t.missing])));
  function nextToComplete(after: number | null): boolean {
    if (after === null) visited = new Set();
    else visited.add(after);
    const id = (ov?.to_complete ?? []).map((t) => t.id).find((i) => !visited.has(i));
    const p = id !== undefined ? ov?.payslips.find((x) => x.id === id) : undefined;
    if (!p) return false;
    visited.add(p.id);
    openEdit(p);
    return true;
  }
  function skipToComplete() {
    const id = editing?.p.id ?? null;
    editing = null;
    if (!nextToComplete(id)) completing = false;
  }
  const leftToComplete = $derived((ov?.to_complete ?? []).filter((t) => !visited.has(t.id) && t.id !== editing?.p.id).length);
  $effect(() => {
    if (nav.intent === "payslip_details" && ov) {
      nav.intent = null;
      untrack(() => {
        if (editing) return;
        completing = true;
        if (!nextToComplete(null)) completing = false;
      });
    }
  });
  async function includeSaved() {
    const items = savedSkipped;
    savedSkipped = [];
    try {
      await enqueue(items, true);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  let fileInput: HTMLInputElement | undefined = $state();
  const PAYSLIP_FILES = [".pdf", ".jpg", ".jpeg", ".png", ".tif", ".tiff", ".webp"];
  // Reading (OCR of scans included) happens off-screen: you can change
  // pages, it continues and the read payslips go into the review queue.
  const job = $derived(importJob("payslips"));
  const progress = $derived({ done: job?.done ?? 0, total: job?.total ?? 0 });
  $effect(() => {
    reading = job?.phase === "lecture";
  });
  hostImport("payslips", {
    flush: async () => {
      if (editing?.draft) await persist();
    },
    ready: (j) => {
      const res = j.result as Enqueued | undefined;
      if (res) enqueued(res, false, j.errors);
      else {
        loadQueue();
        // No payslip read: the summary lists the unreadable files.
        if (j.errors.length) summary = { saved: [], duplicates: 0, unreadable: j.errors };
      }
    },
  });
  async function pickFiles(files: FileList | File[] | null) {
    if (!files?.length || reading) return;
    importNote = "";
    savedSkipped = [];
    if (fileInput) fileInput.value = "";
    // An avis d'impôt dropped with the payslips goes to « Mon impôt ».
    const list = (await routeTaxNotices(Array.from(files))).rest;
    if (!list.length) return;
    const usualBefore = ov?.payslips[0]?.employer ?? "";
    runImport<File, QueuedPayslip>({
      kind: "payslips",
      label: "Bulletins de paie",
      items: list,
      concurrency: 2,
      read: async (f) => {
        const bytes = Array.from(new Uint8Array(await f.arrayBuffer()));
        const drafts = await api.payslipRead(bytes);
        return drafts.map((draft, i) => ({ file: drafts.length > 1 ? `${f.name} (bulletin ${i + 1} sur ${drafts.length})` : f.name, draft }));
      },
      finish: async (found) => {
        // Employer unreadable on a scan: use the one from the batch's other payslips (the most frequent).
        const counts = new Map<string, number>();
        for (const f of found) if (f.draft.payslip.employer) counts.set(f.draft.payslip.employer, (counts.get(f.draft.payslip.employer) ?? 0) + 1);
        const usual = [...counts.entries()].sort((a, b) => b[1] - a[1])[0]?.[0] ?? usualBefore;
        for (const f of found) if (!f.draft.payslip.employer && usual) f.draft.payslip.employer = usual;
        if (!found.length) return { note: "aucun bulletin lu" };
        // Complete and consistent payslips: saved right away. The others await review.
        const res = await api.enqueuePayslips(found, false, true);
        const n = res.added + res.already_queued;
        loadGaps();
        const parts = [];
        const nSaved = res.saved?.length ?? 0;
        if (nSaved) parts.push(`${nSaved} enregistré${nSaved > 1 ? "s" : ""}`);
        if (n) parts.push(`${n} à vérifier`);
        return { note: parts.join(" · ") || "déjà tous enregistrés", result: res };
      },
    });
  }

  function setAmount(key: keyof Payslip, raw: string, input: HTMLInputElement) {
    if (!editing) return;
    const c = raw.trim() === "" ? null : parseAmount(raw);
    if (c === null && raw.trim() !== "") {
      input.setAttribute("aria-invalid", "true");
      return;
    }
    input.removeAttribute("aria-invalid");
    (editing.p as unknown as Record<string, number | null>)[key] = key === "net_paid_cents" ? (c ?? 0) : c;
    if (c !== null) input.value = amountField(c);
    // Small calculations: tax = taxable net × rate; net paid = net before tax − tax − vouchers.
    const p = editing.p;
    if ((key === "net_taxable_cents" || key === "tax_cents") && p.tax_rate === null && p.tax_cents && p.net_taxable_cents)
      p.tax_rate = Math.round((p.tax_cents / p.net_taxable_cents) * 1000) / 1000;
  }
  function setRate(raw: string) {
    if (!editing) return;
    const v = parseDecimal(raw);
    editing.p.tax_rate = v !== null ? Math.round(v * 10) / 1000 : null;
    const p = editing.p;
    if (p.tax_rate !== null && p.tax_cents === null && p.net_taxable_cents) p.tax_cents = Math.round(p.net_taxable_cents * p.tax_rate);
  }
  // Payslip rules as of its date (single source on the Rust side): no withholding
  // tax before 2019, optional mutuelle before 2016…
  let era = $state<PayslipEra | null>(null);
  $effect(() => {
    const month = editing?.p.month ?? "";
    if (!month) return void (era = null);
    let stale = false;
    api.payslipEra(month).then((e) => {
      if (stale || !e) return;
      era = e;
      // Before 2019: the rate carried over from the last payslip makes no sense.
      const p = editing?.p;
      if (p && !e.withholding && p.tax_cents === null) p.tax_rate = null;
    }).catch(() => (era = null));
    return () => { stale = true; };
  });
  /** Field not applicable at the payslip's date: hidden, unless it already has a value to correct. */
  function hidden(key: keyof Payslip, p: Payslip): boolean {
    if (!era || era.withholding) return false;
    return (key === "net_before_tax_cents" || key === "tax_cents") && !p[key];
  }
  function fieldLabel(f: { key: keyof Payslip; label: string }): string {
    if (f.key === "net_paid_cents" && era) return era.net_paid_label;
    if (f.key === "health_cents" && era && !era.health_mandatory) return "Mutuelle (ta part, si tu en avais une)";
    return f.label;
  }
  const suggestedNet = $derived.by(() => {
    const p = editing?.p;
    if (!p || p.net_paid_cents || p.net_before_tax_cents === null || p.tax_cents === null) return null;
    return p.net_before_tax_cents - p.tax_cents - (p.meal_employee_cents ?? 0);
  });

  // Fields to highlight: what is still missing on an imported payslip
  // (required ones in orange, optional details dotted), or the details
  // to complete. Recomputed on every keystroke: the highlight goes away once filled.
  const missingReq = $derived.by((): Set<PayslipField> => {
    const ed = editing;
    return new Set(ed && (ed.file || completing) ? missingRequired(ed.p, era) : []);
  });
  const missingOpt = $derived.by((): Set<PayslipField> => {
    const ed = editing;
    if (!ed || !(ed.file || completing)) return new Set();
    return new Set([...missingDetails(ed.p, era), ...(focusFields ?? [])].filter((k) => ed.p[k] === null));
  });
  // Completing details: only the missing fields are shown first,
  // the rest of the payslip (already saved) is collapsed below. Frozen on
  // opening so that the field doesn't disappear while typing.
  const focusFields = $derived.by((): PayslipField[] | null => {
    const ed = editing;
    if (!ed || ed.file || !completing) return null;
    const f = (ov?.to_complete ?? []).find((t) => t.id === ed.p.id)?.fields;
    return f?.length ? f : null;
  });
  const FIELD_LABELS: Partial<Record<PayslipField, string>> = { month: "Mois", employer: "Employeur" };
  function labelOf(k: PayslipField): string {
    const f = [...AMOUNTS, ...DETAILS].find((x) => x.key === k);
    return f ? fieldLabel(f) : (FIELD_LABELS[k] ?? String(k));
  }
  let drawerEl = $state<HTMLElement | undefined>();
  function focusField(k: PayslipField) {
    const el = drawerEl?.querySelector<HTMLElement>(`[data-key="${k}"] input, [data-key="${k}"] select`);
    if (!el) return;
    el.closest("details")?.setAttribute("open", "");
    el.focus();
    el.scrollIntoView({ block: "center", behavior: "smooth" });
  }
  // Opening a payslip to review or complete: cursor on the first missing field.
  let focusedFor: Editing | null = null;
  $effect(() => {
    const ed = editing;
    if (!ed || !drawerEl || ed === focusedFor) return;
    focusedFor = ed;
    if (!(ed.file || completing)) return;
    tick().then(() => {
      if (editing !== ed) return;
      const first = drawerEl?.querySelector<HTMLElement>(".focus [data-key] input, .missing input, .missing select, .missing-opt input");
      first?.focus();
    });
  });

  // Live consistency checks (never blocking), computed on the Rust side.
  let checkTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    if (!editing) return;
    const snap = $state.snapshot(editing.p) as Payslip;
    // Ongoing correction of an imported payslip: kept as you type.
    if (untrack(() => editing?.draft)) {
      clearTimeout(persistTimer);
      persistTimer = setTimeout(persist, 800);
    }
    clearTimeout(checkTimer);
    checkTimer = setTimeout(async () => {
      try {
        checks = snap.month && snap.net_paid_cents > 0 ? await api.payslipChecks(snap) : [];
      } catch {
        checks = [];
      }
    }, 250);
  });

  async function save() {
    if (!editing) return;
    const p = editing.p;
    if (!p.month) return void (formError = "Indique le mois du bulletin.");
    if (p.month > today().slice(0, 7)) return void (formError = "Le mois ne peut pas être dans le futur.");
    if (!p.net_paid_cents) return void (formError = "Le net payé est obligatoire : c'est la dernière ligne du bulletin.");
    saving = true;
    try {
      await api.savePayslip($state.snapshot(p) as Payslip);
      formError = "";
      const fromQueue = !!editing.draft;
      const savedId = p.id;
      if (queue.length && fromQueue) next();
      else editing = null;
      if (fromQueue) await persist();
      await load();
      onChanged();
      // Optional details: move on to the next payslip missing some.
      if (completing && !fromQueue) {
        if (!nextToComplete(savedId)) completing = false;
        loadGaps();
      }
    } catch (e) {
      formError = errorMessage(e);
    } finally {
      saving = false;
    }
  }
  async function remove(p: Payslip) {
    if (!confirmDelete(`le bulletin de ${monthLabel(p.month, true)}`)) return;
    try {
      await api.deletePayslip(p.id);
      editing = null;
      await load();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }
  // No browser dialog: a second click confirms.
  let armed = $state<string | null>(null);
  function confirmDelete(what: string): boolean {
    if (armed === what) {
      armed = null;
      return true;
    }
    armed = what;
    setTimeout(() => armed === what && (armed = null), 4000);
    return false;
  }

  // ------------------------------------------------ employee savings

  const EXTRA_LABELS: Record<ExtraKind, string> = {
    interessement: "Intéressement",
    participation: "Participation",
    abondement: "Abondement de l'employeur",
    prime: "Prime hors bulletin",
    avantage: "Avantage (chèques, voiture…)",
  };
  let extra = $state<PayExtra | null>(null);
  let extraError = $state("");
  let extraAmount = $state("");
  function openExtra(e: PayExtra | null = null) {
    extraError = "";
    extra = e
      ? { ...e }
      : { id: 0, person_id: ov?.payslips[0]?.person_id ?? persons[0]?.id ?? 0, date: today(), kind: "interessement", amount_cents: 0, placed: true, to_per: false, label: "" };
    extraAmount = extra.amount_cents ? amountField(extra.amount_cents) : "";
  }
  async function saveExtra() {
    if (!extra) return;
    const c = parseAmount(extraAmount);
    if (!c) return void (extraError = "Montant non reconnu : écris par exemple 1 500 ou 1 500,50.");
    if (extra.date > today()) return void (extraError = "La date ne peut pas être dans le futur.");
    extra.amount_cents = c;
    try {
      await api.savePayExtra($state.snapshot(extra) as PayExtra);
      extra = null;
      await load();
      onChanged();
    } catch (e) {
      extraError = errorMessage(e);
    }
  }
  async function removeExtra(e: PayExtra) {
    if (!confirmDelete(`extra-${e.id}`)) return;
    try {
      await api.deletePayExtra(e.id);
      extra = null;
      await load();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  // ------------------------------------------------ linked budget

  async function link(personId: number, linked: boolean) {
    try {
      await api.linkSalaryBudget(personId, linked);
      await load();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  let showAll = $state(false);
</script>

<div class="wrap" use:dropzone={{ accept: PAYSLIP_FILES, multiple: true, label: "des bulletins de paie (PDF ou photos)", disabled: reading, onFiles: pickFiles }}>
  <div class="toolbar">
    <div class="actions">
      <input bind:this={fileInput} type="file" accept={PAYSLIP_FILES.join(",")} multiple hidden onchange={(e) => pickFiles(e.currentTarget.files)} />
      <button class="btn primary" onclick={() => fileInput?.click()} disabled={reading}
        title="PDF du logiciel de paie, PDF scanné ou photo : tout est lu par Thunes, rien ne part sur Internet">
        {reading ? `Lecture ${progress.done} sur ${progress.total}…` : "Importer des bulletins (PDF, scan, photo)"}</button>
      <span class="muted small drop-tip">ou glisse-les ici</span>
      <button class="btn" onclick={openNew}>Saisir un bulletin</button>
      <button class="btn ghost" onclick={() => openExtra()}>+ Intéressement, participation…</button>
    </div>
  </div>
  {#if error}<p class="error">{error}</p>{/if}
  {#if importNote || savedSkipped.length}
    <p class="muted small">{importNote}
      {#if savedSkipped.length}{savedSkipped.length > 1 ? `${savedSkipped.length} bulletins sont déjà enregistrés pour leur mois` : "1 bulletin est déjà enregistré pour son mois"} : laissés de côté pour ne pas écraser tes corrections.
        <button class="bridge" onclick={includeSaved}>Les vérifier quand même</button>{/if}</p>
  {/if}
  {#if queue.length && !editing}
    <div class="card queue-banner">
      <span><b>{queue.length > 1 ? `${queue.length} bulletins importés à vérifier` : "1 bulletin importé à vérifier"}</b>
        <span class="muted small">Gardés là où tu t'es arrêté, corrections comprises. Ils ne comptent qu'une fois validés.</span></span>
      <button class="btn primary" onclick={resume}>Reprendre la vérification</button>
    </div>
  {/if}

  {#if ov && r && r.payslips === 0}
    <div class="card empty">
      <h3>Suis ton salaire sur le long terme</h3>
      <p class="muted">Importe tes bulletins de paie (PDF, scans ou photos, plusieurs à la fois) : Thunes lit le brut, le net, l'impôt prélevé, la mutuelle et les
        titres-restaurant, puis te les montre pour vérification avant de les enregistrer. Tu verras l'évolution de ton salaire face à l'inflation,
        ce qu'il te permet d'épargner et les leviers pour payer moins d'impôt.</p>
      <p class="muted small">Où les trouver : dans ton coffre-fort numérique (Digiposte, espace salarié, PayFit, Lucca…) ou dans ton espace RH. Une seule année suffit pour commencer.</p>
      <div class="empty-actions">
        <button class="btn primary" onclick={() => fileInput?.click()}>Importer mes bulletins</button>
        <button class="btn" onclick={openNew}>Saisir mon dernier bulletin</button>
      </div>
      <p class="muted small">Pas de bulletin de paie ? Retraité, ta pension se saisit dans <button class="bridge" onclick={openBudgetEditor}>Revenus prévus, ligne Pension</button>.
        Indépendant ou micro-entrepreneur, suis tes factures : <button class="bridge" onclick={() => openFreelance()}>{pagePath("revenus", "factures")}</button>.
        Ton impôt se suit dans <button class="bridge" onclick={openTax}>{pagePath("revenus", "impot")}</button>, avec ou sans bulletin.</p>
    </div>
  {:else if ov && r}
    <section class="kpis">
      <div class="card kpi">
        <span class="muted">Net versé <Help entry={PAYSLIP_HELP.net_verse_moyen} /></span><b>{money0(netMonthly)}</b>
        <span class="muted small">par mois en moyenne sur {months12} mois{several ? " · foyer" : ""}</span>
      </div>
      {#if lastFull}
        <div class="card kpi">
          <span class="muted">Brut {lastFull.year}</span><b>{money0(lastFull.gross_cents)}</b>
          <span class="muted small">{lastFull.complete ? "sur l'année" : `sur ${lastFull.months} mois`}{lastFull.net_to_gross ? ` · ${shareOf(lastFull.net_to_gross)} arrive en net` : ""}</span>
        </div>
      {/if}
      {#if r.trend}
        <div class="card kpi">
          <span class="muted">Pouvoir d'achat depuis {r.trend.from_year} <Help entry={GLOSSARY.pouvoir_achat} /></span>
          <b class:pos={r.trend.real > 0.0005} class:neg={r.trend.real < -0.0005}>{percent(r.trend.real)}</b>
          <span class="muted small">salaire {percent(r.trend.nominal)} · inflation {percent(r.trend.inflation)}{r.trend.estimated_years?.length ? ` (dont ${r.trend.estimated_years.join(" et ")} estimée)` : ""}</span>
        </div>
      {/if}
      {#if lastFull && lastFull.tax_cents}
        <div class="card kpi">
          <span class="muted">Impôt prélevé {lastFull.year}</span><b>{money0(lastFull.tax_cents)}</b>
          <span class="muted small">taux moyen {lastFull.tax_rate !== null ? shareOf(lastFull.tax_rate) : "—"} du net imposable</span>
        </div>
      {/if}
    </section>

    <section class="card">
      <div class="card-head">
        <h3>Évolution de ton salaire <Help entry={{ title: "Lire le graphique", text: "Barres : net mensuel moyen avant impôt, primes comprises (il ne dépend pas de ton taux d'impôt). Pointillés : ce que vaudrait ton salaire de départ s'il avait juste suivi l'inflation. Au-dessus, tu gagnes du pouvoir d'achat." }} /></h3>
        <Seg small label="Affichage" options={[{ value: "annees", label: "Par année" }, { value: "mois", label: "Par mois" }]} bind:value={chartMode} />
      </div>
      {#if chartMode === "annees"}
        <Chart option={yearsOption} height="260px" />
      {:else}
        <Chart option={monthsOption} height="260px" />
      {/if}
    </section>

    <section class="card">
      <div class="card-head">
        <h3>Année par année</h3>
        <!-- 6 columns tell the story; the 5 others on demand (audit v19, R10). -->
        <button class="link small" aria-pressed={allCols} onclick={() => (allCols = !allCols)}>{allCols ? "Moins de colonnes" : "Toutes les colonnes"}</button>
      </div>
      <div class="scroll">
        <table use:cardsPhone>
          <thead>
            <tr>
              <th>Année</th><th class="num">Brut</th>{#if allCols}<th class="num">Net imposable</th><th class="num">Impôt prélevé</th>{/if}<th class="num">Net versé</th>
              {#if allCols}<th class="num">Primes</th><th class="num" title="Intéressement, participation, abondement">Épargne salariale</th>
              <th class="num" title="Mutuelle et prévoyance, ta part">Mutuelle, prévoyance</th>{/if}<th class="num" title="Net mensuel moyen avant impôt">Net / mois</th>
              <th class="num">Évolution</th><th class="num" title="Évolution corrigée de l'inflation Insee">Pouvoir d'achat</th>
            </tr>
          </thead>
          <tbody>
            {#each [...r.years].reverse() as y (y.year)}
              <tr>
                <td>{y.year}{#if y.months < 12}<div class="muted small">{y.months} mois</div>{/if}</td>
                <td class="num">{y.gross_cents ? money0(y.gross_cents) : "—"}</td>
                {#if allCols}<td class="num">{money0(y.net_taxable_cents)}</td>
                <td class="num">{#if !y.withholding && !y.tax_cents}<span class="muted" title="Avant 2019, l'impôt se payait à part : il n'apparaît pas sur les bulletins.">payé à part</span>{:else}{money0(y.tax_cents)}{/if}{#if y.tax_rate !== null}<div class="muted small">{shareOf(y.tax_rate)}</div>{/if}</td>{/if}
                <td class="num">{money0(y.net_paid_cents)}</td>
                {#if allCols}<td class="num">{y.bonus_cents ? money0(y.bonus_cents) : "—"}</td>
                <td class="num">{y.interessement_cents + y.participation_cents + y.abondement_cents ? money0(y.interessement_cents + y.participation_cents + y.abondement_cents) : "—"}
                  {#if y.placed_cents}<div class="muted small">{money0(y.placed_cents)} placés</div>{/if}</td>
                <td class="num">{y.health_cents + y.provident_cents ? money0(y.health_cents + y.provident_cents) : "—"}</td>{/if}
                <td class="num"><b>{money0(y.monthly_net_cents)}</b></td>
                <td class="num">{pct1(y.change)}</td>
                <td class="num" class:pos={(y.real_change ?? 0) > 0.0005} class:neg={(y.real_change ?? 0) < -0.0005}
                  title="Inflation {y.year} : {shareOf(y.inflation)}{y.inflation_estimated ? ' (hypothèse, pas encore publiée par l\'Insee)' : ' (Insee)'}">{pct1(y.real_change)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <p class="muted small">Cumul : {money0(r.total_net_paid_cents)} nets versés et {money0(r.total_tax_cents)} d'impôt prélevé sur {r.payslips} bulletins.</p>
      {#if r.persons.some((p) => p.median_ratio)}<details class="more"><summary>Comparé au salaire médian</summary><p class="muted small">
        {#each r.persons as p}{#if p.median_ratio}{several ? ` ${nameOf(p.person_id)} :` : ""} ton net mensuel est à {shareOf(p.median_ratio)} du salaire médian du privé ({money0(r.median_net_monthly_cents)} net par mois en équivalent temps plein, Insee 2025) <SourceLink id="insee_salary" />.{/if}{/each}</p></details>{/if}
    </section>

    <section class="grid2">
      {#if ov.advice.tax}
        {@const t = ov.advice.tax}
        <button class="card kpi linkcard taxlink" onclick={openTax}>
          <span class="muted">Mon impôt</span>
          <b class="num">{money0(t.tax_cents)} <small>par an</small></b>
          <span class="muted small">tranche à {shareOf(t.marginal_rate)}, {t.from_notice ? "d'après ton avis d'impôt" : "estimée"} · avis d'impôt et plafond PER →</span>
        </button>
      {/if}

      <div class="card">
        <h3>Ton salaire, ton budget et ton épargne</h3>
        <p class="muted small">{money0(ov.advice.salary_monthly_cents)} net par mois{several ? " (foyer)" : ""},
          {#if ov.advice.other_income_monthly_cents}{shareOf(ov.advice.salary_monthly_cents / (ov.advice.salary_monthly_cents + ov.advice.other_income_monthly_cents))} des revenus du foyer.{:else}ton seul revenu connu.{/if}
          <button class="bridge" onclick={() => go("budget", "flux")}>Ton épargne réelle</button></p>
        {#each ov.links as l}
          {@const ps = r.persons.find((p) => p.person_id === l.person_id)}
          {#if ps}
            <div class="link-box">
              {#if l.linked_line}
                <span>✓ Ton budget{several ? ` (${nameOf(l.person_id)})` : ""} suit tes bulletins : {money0(ps.net_paid_monthly_cents)} par mois.</span>
                <button class="btn ghost tiny" onclick={() => link(l.person_id, false)}>Saisir mon salaire à la main</button>
              {:else}
                <span>Budget{several ? ` de ${nameOf(l.person_id)}` : ""} : {l.manual_monthly_cents ? `${money0(l.manual_monthly_cents)} saisis à la main` : "pas de salaire saisi"} ; tes bulletins donnent {money0(ps.net_paid_monthly_cents)} par mois.</span>
                <button class="btn tiny" onclick={() => link(l.person_id, true)}>Utiliser mes bulletins dans le budget</button>
              {/if}
            </div>
          {/if}
        {/each}
        {#if payrollSteps.length}
          <h4>Côté paie</h4>
          <ol class="steps">
            {#each payrollSteps as s (s.key)}
              <li class:done={s.done}>
                <div class="step-head"><span class="dot" aria-hidden="true">{s.done ? "✓" : ""}</span><b>{s.title}</b></div>
                <!-- The why lives in the savings plan (same steps): one click there (audit v19). -->
                {#if s.gain_cents}<p class="small gain">Gain estimé : {money0(s.gain_cents)} par an</p>{/if}
                <button class="bridge" onclick={() => openExtra()}>Noter un versement</button>
              </li>
            {/each}
          </ol>
        {/if}
        <button class="bridge" onclick={() => go("objectifs", "plan")}>Tout ton plan d'épargne, dans l'ordre (Objectifs)</button>
        {#if ov.advice.notes.length}
          <details class="more"><summary>{ov.advice.notes.length} remarque{ov.advice.notes.length > 1 ? "s" : ""} sur ta paie</summary>
            {#each ov.advice.notes as n}<p class="small note">{n}</p>{/each}
          </details>
        {/if}
      </div>
    </section>

    <section class="grid2">
      <div class="card">
        <div class="card-head"><h3>Bulletins</h3><span class="muted small">{ov.payslips.length} enregistrés · clique pour corriger
          {#if ov.to_complete?.length}· <button class="bridge small" onclick={() => { completing = true; if (!nextToComplete(null)) completing = false; }}>{ov.to_complete.length > 1 ? `${ov.to_complete.length} à compléter` : "1 à compléter"}</button>{/if}</span></div>
        <table class="compact">
          <tbody>
            {#each showAll ? ov.payslips : ov.payslips.slice(0, 12) as p (p.id)}
              <tr class="clickable" onclick={() => openEdit(p)}>
                <td>{monthLabel(p.month, true)}<div class="muted small">{several ? `${nameOf(p.person_id)} · ` : ""}{p.employer || "Employeur non précisé"}{p.source === "pdf" ? " · PDF" : ""}{toComplete.has(p.id) ? " · à compléter" : ""}</div></td>
                <td class="num">{p.gross_cents ? money0(p.gross_cents) : "—"}<div class="muted small">brut</div></td>
                <td class="num">{money(p.net_paid_cents)}<div class="muted small">net payé</div></td>
              </tr>
            {/each}
          </tbody>
        </table>
        {#if ov.payslips.length > 12}<button class="link" onclick={() => (showAll = !showAll)}>{showAll ? "Voir moins" : `Voir les ${ov.payslips.length} bulletins`}</button>{/if}
      </div>
      <div class="card">
        <div class="card-head"><h3>Épargne salariale et primes hors bulletin</h3><Help entry={PAYSLIP_HELP.extra} /></div>
        {#if ov.extras.length}
          <table class="compact">
            <tbody>
              {#each ov.extras as e (e.id)}
                <tr class="clickable" onclick={() => openExtra(e)}>
                  <td>{EXTRA_LABELS[e.kind]}<div class="muted small">{new Date(e.date + "T00:00:00").toLocaleDateString("fr-FR")}{several ? ` · ${nameOf(e.person_id)}` : ""}{e.label ? ` · ${e.label}` : ""}</div></td>
                  <td class="num">{money0(e.amount_cents)}<div class="muted small">{e.kind === "abondement" ? "offert" : e.placed ? "placé, exonéré" : "perçu, imposable"}</div></td>
                </tr>
              {/each}
            </tbody>
          </table>
        {:else}
          <p class="muted small">Intéressement, participation et abondement ne figurent pas toujours sur le bulletin. Note-les ici : Thunes te dit s'il vaut mieux les placer ou les percevoir.</p>
        {/if}
        <button class="btn ghost" onclick={() => openExtra()}>+ Ajouter</button>
      </div>
    </section>
  {:else if !error}
    <p class="muted">Calcul…</p>
  {/if}
</div>

{#if summary && !editing}
  <ImportSummary noun={{ one: "bulletin", many: "bulletins" }} saved={summary.saved} toCheck={queue.length}
    duplicates={summary.duplicates} unreadable={summary.unreadable} keyLabel={(s) => monthLabel(s.key, true)}
    onCheck={checkNow} onIncludeSaved={verifySaved} onComplete={completeSaved} onClose={closeSummary} />
{/if}

{#if editing}
  {@const ed = editing}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" use:backdrop={() => closeEditor()}>
    <aside class="drawer" aria-label="Bulletin de paie" bind:this={drawerEl}>
      <header>
        <h2>{ed.file ? `Vérifier le bulletin ${queueTotal - queue.length} sur ${queueTotal}` : completing ? `Compléter le bulletin de ${monthLabel(ed.p.month, true)}` : ed.p.id ? "Corriger le bulletin" : "Nouveau bulletin"}</h2>
        <button class="btn ghost" onclick={closeEditor} aria-label="Fermer" title={ed.draft ? "Fermer : ce bulletin et les suivants restent à vérifier, même après avoir quitté Thunes" : "Fermer"}>✕</button>
      </header>
      {#if !ed.file && toComplete.get(ed.p.id)}
        <p class="note small">Il manque {toComplete.get(ed.p.id)?.join(" et ")} (facultatif). Recopie {toComplete.get(ed.p.id)?.length === 1 ? "la ligne" : "les lignes"} de ton bulletin ; sans ligne de mutuelle (dispense), laisse vide.
          {leftToComplete ? `Encore ${leftToComplete} bulletin${leftToComplete > 1 ? "s" : ""} après celui-ci.` : ""}</p>
      {/if}
      {#if ed.file}
        <p class="muted small">Lu dans <b>{ed.file}</b>{queue.length ? ` (encore ${queue.length} après celui-ci)` : ""}. Compare chaque montant avec ton bulletin : la ligne d'où il vient est indiquée dessous. Rien ne compte avant ta validation. Tu peux fermer à tout moment, même l'application : la vérification reprendra ici, corrections comprises.</p>
        {#each ed.notes as n}<p class="field-warn">{n}</p>{/each}
        {#if missingReq.size || missingOpt.size}
          <div class="todo-fields" role="group" aria-label="Champs à remplir">
            {#if missingReq.size}<span class="small"><b>À remplir :</b></span>
              {#each [...missingReq] as k (k)}<button type="button" class="chip req" onclick={() => focusField(k)}>{labelOf(k)}</button>{/each}{/if}
            {#if missingOpt.size}<span class="small muted">{missingReq.size ? "puis, si tu veux" : "Facultatif, si tu veux"} :</span>
              {#each [...missingOpt] as k (k)}<button type="button" class="chip opt" onclick={() => focusField(k)}>{labelOf(k)}</button>{/each}{/if}
          </div>
        {/if}
      {/if}
      {#if era && era.facts.length && ed.p.month.length === 7 && !focusFields}
        <details class="era" open={!era.withholding}>
          <summary>Bulletin de {ed.p.month.slice(0, 4)} : {era.withholding ? "à savoir pour le lire" : "pas de prélèvement à la source, à savoir pour le lire"}</summary>
          <ul>{#each era.facts as f}<li><b>{f.title}.</b> {f.text}</li>{/each}</ul>
        </details>
      {/if}
      {#snippet amountRow(f: { key: keyof Payslip; label: string }, optional: boolean)}
        {@const v = ed.p[f.key] as number | null}
        <label class="field" class:missing={missingReq.has(f.key)} class:missing-opt={missingOpt.has(f.key)} data-key={f.key}>
          <span>{fieldLabel(f)} <Help entry={PAYSLIP_HELP[f.key]} />
            {#if missingReq.has(f.key)}<em class="flag">à remplir</em>{:else if missingOpt.has(f.key)}<em class="flag opt">manquant</em>{/if}</span>
          <div class="amount"><input class="input num" inputmode="decimal" placeholder={f.key === "net_paid_cents" ? "obligatoire" : "facultatif"}
            value={v ? amountField(v) : v === 0 && f.key === "tax_cents" ? "0" : ""} onchange={(e) => setAmount(f.key, e.currentTarget.value, e.currentTarget)} /><em>€</em></div>
          {#if ed.evidence[EVIDENCE_KEY[f.key] ?? ""]}<small class="evidence">Lu : « {ed.evidence[EVIDENCE_KEY[f.key] ?? ""]} »</small>{/if}
          {#if !optional && f.key === "net_paid_cents" && suggestedNet !== null}
            <button class="bridge small" type="button" onclick={() => ed.p.net_paid_cents = suggestedNet ?? 0}>Calculer : {money(suggestedNet)}</button>
          {/if}
        </label>
        {#if f.key === "tax_cents" && (era?.withholding ?? true)}
          <label class="field" data-key="tax_rate"><span>Taux du prélèvement <Help entry={PAYSLIP_HELP.tax_rate} /></span>
            <div class="amount"><input class="input num" inputmode="decimal" placeholder="ex. 5,4"
              value={ed.p.tax_rate !== null ? String(Math.round(ed.p.tax_rate * 1000) / 10).replace(".", ",") : ""} onchange={(e) => setRate(e.currentTarget.value)} /><em>%</em></div></label>
        {/if}
      {/snippet}
      {#snippet mainForm()}
        <div class="form">
          {#if persons.length > 1}
            <label class="field"><span>Personne</span>
              <select class="input" bind:value={ed.p.person_id}>{#each persons as p}<option value={p.id}>{p.name}</option>{/each}</select></label>
          {/if}
          <label class="field" class:missing={missingReq.has("month")} data-key="month"><span>Mois <Help entry={PAYSLIP_HELP.month} />
            {#if missingReq.has("month")}<em class="flag">à remplir</em>{/if}</span>
            <input class="input" type="month" max={today().slice(0, 7)} bind:value={ed.p.month} /></label>
          <label class="field" class:missing={missingReq.has("employer")} data-key="employer"><span>Employeur <Help entry={PAYSLIP_HELP.employer} />
            {#if missingReq.has("employer")}<em class="flag">à remplir</em>{/if}</span>
            <Autocomplete placeholder="Ex. : ACME SAS" bind:value={ed.p.employer}
              options={(ov?.employers ?? []).map((e) => ({ label: e, hint: "déjà saisi" }))} /></label>
          {#each AMOUNTS.filter((f) => !hidden(f.key, ed.p)) as f (f.key)}
            {@render amountRow(f, false)}
          {/each}
        </div>
      {/snippet}
      {#if focusFields}
        <!-- Completion: first only the missing fields. -->
        <div class="form focus">
          {#each DETAILS.filter((d) => focusFields?.includes(d.key)) as f (f.key)}
            {@render amountRow(f, true)}
          {/each}
        </div>
        <details>
          <summary>Voir tout le bulletin de {monthLabel(ed.p.month, true)}</summary>
          {@render mainForm()}
          <div class="form">
            {#each DETAILS.filter((d) => !focusFields?.includes(d.key)) as f (f.key)}
              {@render amountRow(f, true)}
            {/each}
            <label class="field wide"><span>Note</span><input class="input" placeholder="Ex. : augmentation, changement de poste, arrêt maladie…" bind:value={ed.p.note} /></label>
          </div>
        </details>
      {:else}
        {@render mainForm()}
        <details open={!!ed.file || completing || DETAILS.some((d) => ed.p[d.key] !== null)}>
          <summary>Primes, mutuelle, titres-restaurant… (facultatif)</summary>
          <div class="form">
            {#each DETAILS as f (f.key)}
              {@render amountRow(f, true)}
            {/each}
            <label class="field wide"><span>Note</span><input class="input" placeholder="Ex. : augmentation, changement de poste, arrêt maladie…" bind:value={ed.p.note} /></label>
          </div>
        </details>
      {/if}
      {#each checks as c}<p class="field-warn">{c}</p>{/each}
      {#if formError}<p class="field-error">{formError}</p>{/if}
      <div class="drawer-actions">
        <button class="btn primary" onclick={save} disabled={saving}>{(ed.file && queue.length) || (completing && leftToComplete) ? "Enregistrer et passer au suivant" : "Enregistrer"}</button>
        {#if completing && leftToComplete}<button class="btn" onclick={skipToComplete}>Passer</button>{/if}
        {#if ed.draft}<button class="btn" onclick={skip} title="Retire ce bulletin de la file sans l'enregistrer">{queue.length ? "Ignorer ce bulletin" : "Ignorer"}</button>
          <button class="btn ghost" onclick={closeEditor}>Finir plus tard</button>{/if}
        {#if ed.p.id}<button class="btn ghost danger" onclick={() => remove(ed.p)}>{armed === `le bulletin de ${monthLabel(ed.p.month, true)}` ? "Confirmer la suppression" : "Supprimer"}</button>{/if}
      </div>
    </aside>
  </div>
{/if}

{#if extra}
  {@const ex = extra}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" use:backdrop={() => (extra = null)}>
    <aside class="drawer narrow" aria-label="Épargne salariale">
      <header>
        <h2>{ex.id ? "Modifier" : "Ajouter"} : épargne salariale ou prime</h2>
        <button class="btn ghost" onclick={() => (extra = null)} aria-label="Fermer">✕</button>
      </header>
      <p class="muted small">{PAYSLIP_HELP.extra.text}</p>
      <div class="form">
        {#if persons.length > 1}
          <label class="field"><span>Personne</span>
            <select class="input" bind:value={ex.person_id}>{#each persons as p}<option value={p.id}>{p.name}</option>{/each}</select></label>
        {/if}
        <label class="field"><span>Type</span>
          <select class="input" bind:value={ex.kind}>{#each Object.entries(EXTRA_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}</select></label>
        <label class="field"><span>Date de versement</span><DateField max={today()} bind:value={ex.date} /></label>
        <label class="field"><span>Montant</span>
          <div class="amount"><input class="input num" inputmode="decimal" placeholder="ex. 1 500" bind:value={extraAmount} /><em>€</em></div></label>
        {#if ex.kind === "interessement" || ex.kind === "participation"}
          <label class="check wide"><input type="checkbox" bind:checked={ex.placed} /> Placé sur le PEE ou le PER collectif (exonéré d'impôt sur le revenu)</label>
        {/if}
        {#if ex.kind === "abondement" || ((ex.kind === "interessement" || ex.kind === "participation") && ex.placed)}
          <div class="wide">
            <Seg label="Plan" small value={ex.to_per ? "per" : "pee"} onchange={(v) => ex && (ex.to_per = v === "per")}
              options={[{ value: "pee", label: "Sur le PEE" }, { value: "per", label: "Sur le PER collectif" }]} />
          </div>
        {/if}
        <label class="field wide"><span>Libellé</span><input class="input" placeholder="Ex. : intéressement 2025" bind:value={ex.label} /></label>
      </div>
      {#if ex.kind === "abondement" && rules}
        <p class="muted small">
          {#if ex.to_per}
            Plafond légal de l'abondement sur le PER collectif : {money0(rules.per_collectif_match_cap_cents)} par an en {rules.pass_year} (16 % du plafond de la Sécurité sociale).
            Il réduit d'autant ton plafond de déduction des versements sur un PER. <Help topic="per.match" />
          {:else}
            Plafond légal de l'abondement sur le PEE : {money0(rules.pee_match_cap_cents)} par an en {rules.pass_year} (8 % du plafond de la Sécurité sociale).
          {/if}
        </p>
      {/if}
      {#if extraError}<p class="field-error">{extraError}</p>{/if}
      <div class="drawer-actions">
        <button class="btn primary" onclick={saveExtra}>Enregistrer</button>
        {#if ex.id}<button class="btn ghost danger" onclick={() => removeExtra(ex)}>{armed === `extra-${ex.id}` ? "Confirmer la suppression" : "Supprimer"}</button>{/if}
      </div>
    </aside>
  </div>
{/if}

<svelte:window onkeydown={(e) => {
  if (e.defaultPrevented || e.key !== "Escape") return;
  if (extra) extra = null;
  else if (editing) editing = null;
}} />

<style>
  .era { margin: 0 0 12px; padding: 8px 12px; border-radius: 8px; background: var(--surface-2, rgba(127, 127, 127, 0.08)); font-size: 0.9em; }
  .era summary { cursor: pointer; font-weight: 600; }
  .era ul { margin: 8px 0 0; padding-left: 18px; display: grid; gap: 6px; }
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .toolbar { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; }
  .actions { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; }
  .drop-tip { margin-right: 4px; }
  .card { background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius); padding: 18px; display: flex; flex-direction: column; gap: 10px; min-width: 0; }
  .empty { align-items: flex-start; }
  .queue-banner { flex-direction: row; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; border-color: var(--accent); }
  .queue-banner > span { display: flex; flex-direction: column; gap: 2px; }
  .empty-actions { display: flex; gap: 8px; flex-wrap: wrap; margin-top: 6px; }
  h3 { font-size: 14px; font-weight: 600; margin: 0; }
  p { margin: 0; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  .error { color: var(--bad); margin: 0; }
  .pos { color: var(--good); }
  .neg { color: var(--bad); }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(190px, 100%), 1fr)); gap: 12px; }
  .kpi { gap: 2px; }
  .kpi b { font-size: 22px; font-variant-numeric: tabular-nums; }
  .card-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-wrap: wrap; }
  .grid2 { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 16px; align-items: start; }
  @media (max-width: 1000px) { .grid2 { grid-template-columns: minmax(0, 1fr); } }
  .scroll { overflow-x: auto; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { text-align: left; font-weight: 500; color: var(--text-secondary); font-size: 12px; padding: 4px; border-bottom: 1px solid var(--border); white-space: nowrap; }
  td { padding: 6px 4px; border-bottom: 1px solid var(--border); vertical-align: top; }
  tr:last-child td { border-bottom: none; }
  .num { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .clickable { cursor: pointer; }
  .clickable:hover td { background: var(--surface-2); }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; font-size: 13px; align-self: flex-start; }
  .link-box { display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 13px; padding: 8px 10px; background: var(--surface-2); border-radius: 8px; }
  .tiny { padding: 3px 10px; font-size: 12px; }
  .steps { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 12px; }
  .steps li { display: flex; flex-direction: column; gap: 4px; align-items: flex-start; }
  .steps li.done { opacity: 0.75; }
  .step-head { display: flex; gap: 8px; align-items: baseline; font-size: 13px; width: 100%; }
  .dot { flex: 0 0 16px; height: 16px; border-radius: 50%; border: 1.5px solid var(--accent); display: inline-flex; align-items: center; justify-content: center; font-size: 12px; color: var(--good); }
  h4 { font-size: 13px; margin: 8px 0 0; }
  .done .dot { border-color: var(--good); }
  .steps p { padding-left: 24px; }
  .steps .bridge { margin-left: 24px; }
  .gain { color: var(--good); }
  .note { padding: 8px 10px; background: var(--surface-2); border-radius: 8px; }
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); z-index: 20; display: flex; justify-content: flex-end; }
  .drawer { width: min(720px, 96vw); height: 100%; overflow-y: auto; background: var(--bg); padding: 24px; display: flex; flex-direction: column; gap: 14px; box-shadow: var(--shadow); animation: slide 160ms ease-out; }
  .drawer.narrow { width: min(520px, 96vw); }
  .drawer header { display: flex; justify-content: space-between; align-items: center; }
  .drawer h2 { font-size: 18px; margin: 0; }
  @keyframes slide { from { transform: translateX(24px); opacity: 0; } }
  .form { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(260px, 100%), 1fr)); gap: 12px 16px; }
  .field { display: flex; flex-direction: column; gap: 4px; font-size: 13px; }
  .field > span { color: var(--text-secondary); display: inline-flex; align-items: center; gap: 4px; }
  .wide { grid-column: 1 / -1; }
  .amount { position: relative; }
  .amount .input { width: 100%; padding-right: 40px; text-align: right; }
  .amount em { position: absolute; right: 12px; top: 50%; transform: translateY(-50%); font-style: normal; color: var(--text-muted); pointer-events: none; font-size: 12px; }
  /* Highlighted missing fields: required in orange, optional dotted. */
  .field.missing .input, .field.missing :global(input) { border-color: var(--warn); box-shadow: 0 0 0 2px color-mix(in srgb, var(--warn) 25%, transparent); }
  .field.missing-opt .input { border-style: dashed; border-color: var(--accent); }
  .flag { font-style: normal; font-size: 12px; font-weight: 600; color: var(--warn); margin-left: 4px; }
  .flag.opt { color: var(--accent); font-weight: 500; }
  .focus { padding: 12px; border-radius: 8px; background: color-mix(in srgb, var(--accent) 8%, transparent); }
  .todo-fields { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .chip { font: inherit; font-size: 12px; padding: 3px 10px; border-radius: 999px; cursor: pointer; background: var(--surface-1); border: 1px solid var(--border); color: var(--text-primary, inherit); }
  .chip.req { border-color: var(--warn); }
  .chip.opt { border-style: dashed; border-color: var(--accent); }
  .evidence { color: var(--text-muted); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  details summary { cursor: pointer; font-size: 13px; color: var(--text-secondary); margin-bottom: 10px; }
  .check { display: inline-flex; align-items: center; gap: 6px; font-size: 13px; }
  .drawer-actions { display: flex; gap: 8px; flex-wrap: wrap; }
  .danger { color: var(--bad); }
  .taxlink { text-align: left; font: inherit; color: inherit; cursor: pointer; display: flex; flex-direction: column; gap: 4px; align-self: start; }
  .taxlink b { font-size: 20px; }
</style>
