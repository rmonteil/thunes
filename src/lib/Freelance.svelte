<script lang="ts">
  import { cardsPhone } from "./cardsPhone";
  import Autocomplete from "./Autocomplete.svelte";
  import DateField from "./DateField.svelte";
  import { backdrop } from "./backdrop";
  import Seg from "./Seg.svelte";
  // Revenus et impôt › Factures: activities (micro-entreprise or réel regime) and
  // issued invoices, entered or imported as PDF and reviewed before
  // saving. Revenue counts when cashed: URSSAF
  // contributions, versement libératoire, net, return to file, micro and VAT thresholds.
  // Invoices are the single source of self-employed income: the budget
  // follows them, and tax and the PER cap start from the income computed here.
  import { untrack } from "svelte";
  import { dropzone } from "./drop.svelte";
  import {
    api, errorMessage,
    type Activity, type AutoSaved, type FreelanceOverview, type Invoice, type InvoiceDraft, type QueuedInvoice, type Regime, type RulesInfo, type Scope,
  } from "./api";
  import Chart from "./Chart.svelte";
  import Help from "./Help.svelte";
  import { FREELANCE_HELP as H } from "./help";
  import { amountField, date as fmtDate, money, money0, moneyCompact, parseAmount, parseDecimal, shareOf, today } from "./format";
  import { nav, openBudgetEditor, openOperations } from "./nav.svelte";
  import { loadGaps } from "./gaps.svelte";
  import { hostImport, importJob, runImport } from "./imports.svelte";
  import ImportSummary from "./ImportSummary.svelte";
  import { cssVar } from "./theme.svelte";

  let {
    scope,
    persons = [],
    version = 0,
    onChanged = () => {},
  }: { scope: Scope; persons?: { id: number; name: string }[]; version?: number; onChanged?: () => void } = $props();

  let ov = $state<FreelanceOverview | null>(null);
  /** Clients already invoiced, most frequent first, with the number of invoices. */
  const clientOptions = $derived.by(() => {
    const count = new Map<string, number>();
    for (const i of ov?.invoices ?? []) if (i.client.trim()) count.set(i.client, (count.get(i.client) ?? 0) + 1);
    for (const c of ov?.clients ?? []) if (!count.has(c)) count.set(c, 0);
    return [...count].sort((x, y) => y[1] - x[1] || x[0].localeCompare(y[0], "fr"))
      .map(([label, n]) => ({ label, hint: n ? `${n} facture${n > 1 ? "s" : ""}` : "" }));
  });
  let error = $state("");
  let rules = $state<RulesInfo | null>(null);
  api.rulesInfo().then((r) => (rules = r)).catch(() => {});

  async function load() {
    try {
      ov = await api.freelanceOverview(scope);
      error = "";
    } catch (e) {
      error = errorMessage(e);
    }
  }
  $effect(() => {
    void [JSON.stringify(scope), version];
    load();
  });

  const REGIMES: { value: Regime; label: string; short: string }[] = [
    { value: "micro_bnc", label: "Micro-entreprise, profession libérale (conseil, informatique, formation…)", short: "Micro libéral" },
    { value: "micro_services", label: "Micro-entreprise, prestations commerciales ou artisanales", short: "Micro prestations" },
    { value: "micro_vente", label: "Micro-entreprise, vente de marchandises, restauration, hébergement", short: "Micro vente" },
    { value: "micro_cipav", label: "Micro-entreprise, profession libérale réglementée (Cipav)", short: "Micro Cipav" },
    { value: "reel", label: "Entreprise individuelle au réel (avec un comptable)", short: "Au réel" },
  ];
  const regimeShort = (r: Regime) => REGIMES.find((x) => x.value === r)?.short ?? r;
  const nameOf = (id: number) => persons.find((p) => p.id === id)?.name ?? "?";
  const activityOf = (id: number) => ov?.activities.find((a) => a.id === id);
  const statOf = (id: number) => ov?.report.activities.find((a) => a.activity_id === id);
  /** Stopped: archived, or past its end date (same rule as Activity::ended). */
  const isEnded = (a: Activity) => a.archived || (!!a.ended_on && a.ended_on < today());
  const active = $derived(ov?.activities.filter((a) => !isEnded(a)) ?? []);
  const monthYear = (iso: string) => new Date(iso + "T00:00:00").toLocaleDateString("fr-FR", { month: "short", year: "numeric" });
  const longDate = (iso: string) => new Date(iso + "T00:00:00").toLocaleDateString("fr-FR", { day: "numeric", month: "long", year: "numeric" });
  /** "depuis sept. 2013" / "sept. 2013 – juin 2016". */
  function periodOf(a: Activity): string {
    if (a.started_on && a.ended_on) return `${monthYear(a.started_on)} – ${monthYear(a.ended_on)}`;
    if (a.ended_on) return `arrêtée en ${monthYear(a.ended_on)}`;
    if (a.started_on) return `depuis ${monthYear(a.started_on)}`;
    return a.archived ? "arrêtée" : "";
  }
  /** Same rule as Activity::acre_until: end of the 3rd calendar quarter following the start. */
  function acreUntil(a: Activity): string | null {
    if (!a.acre || !a.started_on || a.regime === "reel" || a.rate_override !== null) return null;
    const s = new Date(a.started_on + "T00:00:00");
    const end = new Date(s.getFullYear() + 1, Math.floor(s.getMonth() / 3) * 3, 0);
    return `${end.getFullYear()}-${String(end.getMonth() + 1).padStart(2, "0")}-${String(end.getDate()).padStart(2, "0")}`;
  }
  /** Same rule as Activity::covers: running on `d` (invoices up to 3 months after the end). */
  function covers(a: Activity, d: string): boolean {
    if (a.started_on && d < a.started_on) return false;
    if (!a.ended_on) return true;
    const e = new Date(a.ended_on + "T00:00:00");
    e.setMonth(e.getMonth() + 3);
    return d <= `${e.getFullYear()}-${String(e.getMonth() + 1).padStart(2, "0")}-${String(e.getDate()).padStart(2, "0")}`;
  }
  /** A stopped activity of the same person: the new one is a resumption. */
  const resumes = (a: Activity) => (ov?.activities ?? []).some((o) => o.id !== a.id && o.person_id === a.person_id && isEnded(o));
  const monthLabel = (m: string) => new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "short", year: "2-digit" });
  const pct = (x: number) => shareOf(x);
  const short = (iso: string) => new Date(iso + "T00:00:00").toLocaleDateString("fr-FR", { day: "2-digit", month: "2-digit", year: "2-digit" });

  type Status = "payee" | "en_attente" | "en_retard";
  function statusOf(i: Invoice): Status {
    if (i.paid_on) return "payee";
    const due = i.due_on ?? (i.issued_on ? addDays(i.issued_on, 30) : null);
    return due && due < today() ? "en_retard" : "en_attente";
  }
  function addDays(iso: string, n: number): string {
    const d = new Date(iso + "T00:00:00");
    d.setDate(d.getDate() + n);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }

  // ------------------------------------------------ key figures

  const r = $derived(ov?.report ?? null);
  const ytd = $derived(r ? r.activities.reduce((a, s) => a + s.revenue_ytd_cents, 0) : 0);
  const netMonthly = $derived(r ? r.persons.reduce((a, p) => a + p.net_monthly_cents, 0) : 0);
  const unpaid = $derived(r ? r.activities.reduce((a, s) => a + s.unpaid_cents, 0) : 0);
  const unpaidCount = $derived(r ? r.activities.reduce((a, s) => a + s.unpaid_count, 0) : 0);
  const overdueCount = $derived(r ? r.activities.reduce((a, s) => a + s.overdue_count, 0) : 0);
  const toDeclare = $derived(r ? r.activities.flatMap((s) => s.declarations.filter((d) => !d.running)) : []);
  const running = $derived(r ? r.activities.flatMap((s) => s.declarations.filter((d) => d.running)) : []);
  let invoiceFilter = $state<"toutes" | "attente">("toutes");
  let showAll = $state(false);
  const shownInvoices = $derived((ov?.invoices ?? []).filter((i) => invoiceFilter === "toutes" || !i.paid_on));

  // ------------------------------------------------ chart

  const tooltip = () => ({ backgroundColor: cssVar("var(--surface-2)"), borderColor: cssVar("var(--border)"), textStyle: { color: cssVar("var(--text-primary)") } });
  const monthsOption = $derived.by(() => {
    if (!r) return {};
    const ms = r.months.slice(-24);
    return {
      animation: false,
      legend: { top: 0, left: 0, textStyle: { color: cssVar("var(--text-secondary)") }, itemWidth: 10, itemHeight: 10 },
      grid: { left: 8, right: 8, top: 32, bottom: 4, containLabel: true },
      tooltip: { trigger: "axis", axisPointer: { type: "shadow" }, ...tooltip(), valueFormatter: (v: number) => money0(v * 100) },
      xAxis: { type: "category", data: ms.map((m) => monthLabel(m.month)), axisLine: { lineStyle: { color: cssVar("var(--grid)") } }, axisLabel: { color: cssVar("var(--text-muted)") }, axisTick: { show: false } },
      yAxis: { type: "value", axisLabel: { color: cssVar("var(--text-muted)"), formatter: (v: number) => moneyCompact(v * 100) }, splitLine: { lineStyle: { color: cssVar("var(--grid)") } } },
      series: [
        { name: "Net pour toi", type: "bar", stack: "ca", barMaxWidth: 18, itemStyle: { color: cssVar("var(--series-1)") }, data: ms.map((m) => m.net_cents / 100) },
        { name: "URSSAF et formation", type: "bar", stack: "ca", barMaxWidth: 18, itemStyle: { color: cssVar("var(--series-4)") }, data: ms.map((m) => (m.social_cents + m.cfp_cents) / 100) },
        { name: "Impôt libératoire", type: "bar", stack: "ca", barMaxWidth: 18, itemStyle: { color: cssVar("var(--series-5)") }, data: ms.map((m) => m.liberatoire_cents / 100) },
        { name: "Charges (réel)", type: "bar", stack: "ca", barMaxWidth: 18, itemStyle: { color: cssVar("var(--series-6)"), borderRadius: [3, 3, 0, 0] }, data: ms.map((m) => m.expenses_cents / 100) },
        { name: "Facturé", type: "line", symbol: "none", lineStyle: { width: 2, type: "dashed", color: cssVar("var(--series-3)") }, itemStyle: { color: cssVar("var(--series-3)") }, data: ms.map((m) => m.invoiced_cents / 100) },
      ].filter((s) => s.data.some((v) => v)),
    };
  });

  // ------------------------------------------------ activity

  let act = $state<Activity | null>(null);
  let actError = $state("");
  function newActivity(): Activity {
    const me = persons[0]?.id ?? 0;
    return { id: 0, person_id: me, name: "", regime: "micro_bnc", artisan: false, liberatoire: false, vat_liable: false, quarterly: false, started_on: null, ended_on: null, siret: "", acre: false, rate_override: null, expense_rate: null, madelin_health_cents: null, madelin_job_loss_cents: null, archived: false };
  }
  function openActivity(a: Activity | null = null) {
    actError = "";
    act = a ? { ...a } : newActivity();
  }
  function ratePct(x: number | null) {
    return x === null ? "" : String(Math.round(x * 1000) / 10).replace(".", ",");
  }
  function parsePct(raw: string): number | null {
    const v = parseDecimal(raw);
    return v !== null ? Math.round(v * 10) / 1000 : null;
  }
  async function saveActivity() {
    if (!act) return;
    if (!act.name.trim()) return void (actError = "Donne un nom à ton activité (par exemple « Graphisme »).");
    // An end date in the past stops the activity; removing it resumes it.
    if (act.ended_on && act.ended_on < today()) act.archived = true;
    try {
      const id = await api.saveActivity($state.snapshot(act) as Activity);
      if (!act.id) selected = id;
      act = null;
      await load();
      onChanged();
      loadGaps();
    } catch (e) {
      actError = errorMessage(e);
    }
  }
  async function deleteActivity(a: Activity) {
    if (!confirmDelete(`l'activité ${a.name}`)) return;
    try {
      await api.deleteActivity(a.id);
      act = null;
      await load();
      onChanged();
      loadGaps();
    } catch (e) {
      actError = errorMessage(e);
    }
  }

  // ------------------------------------------------ invoices

  /** Activity chosen for new invoices and for import. */
  let selected = $state<number | null>(null);
  const target = $derived(active.find((a) => a.id === selected) ?? active[0] ?? null);

  type Editing = { i: Invoice; evidence: Record<string, string>; notes: string[]; file: string | null; draft?: InvoiceDraft };
  let editing = $state<Editing | null>(null);
  let queue = $state<QueuedInvoice[]>([]);
  let queueTotal = $state(0);
  let importNote = $state("");
  let savedSkipped = $state<QueuedInvoice[]>([]);
  // End-of-import summary: complete invoices are already saved.
  let summary = $state<{ saved: AutoSaved[]; duplicates: number; unreadable: string[] } | null>(null);
  let reading = $state(false);
  let progress = $state({ done: 0, total: 0 });
  let checks = $state<string[]>([]);
  let saving = $state(false);
  let formError = $state("");

  async function openNew() {
    formError = "";
    const a = target;
    if (!a) return openActivity();
    let number = "";
    try {
      number = await api.nextInvoiceNumber(a.id);
    } catch {
      number = "";
    }
    const last = ov?.invoices.find((i) => i.activity_id === a.id);
    editing = {
      i: { id: 0, activity_id: a.id, number, client: last?.client ?? "", issued_on: today(), due_on: null, amount_ht_cents: 0, vat_cents: 0, paid_on: null, note: "", source: "saisie" },
      evidence: {}, notes: [], file: null,
    };
  }
  function openEdit(i: Invoice) {
    formError = "";
    editing = { i: { ...i }, evidence: {}, notes: [], file: null };
  }
  function next() {
    const item = queue.shift();
    formError = "";
    editing = item ? { i: item.draft.invoice, evidence: item.draft.evidence, notes: item.draft.notes, file: item.file, draft: item.draft } : null;
  }

  // « à vérifier » (to review) queue, kept in the vault: closing the app loses nothing.
  function current(): QueuedInvoice | null {
    return editing?.draft ? { file: editing.file ?? "", draft: { ...editing.draft, invoice: editing.i } } : null;
  }
  let persistTimer: ReturnType<typeof setTimeout> | undefined;
  async function persist() {
    clearTimeout(persistTimer);
    const c = current();
    try {
      await api.setInvoiceQueue($state.snapshot(c ? [c, ...queue] : queue) as QueuedInvoice[]);
    } catch (e) {
      error = errorMessage(e);
    }
  }
  async function loadQueue() {
    try {
      const q = await api.invoiceQueue();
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
  async function closeEditor() {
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
  // Arriving via « Ce qu'il manque » or « + Ajouter »: form or queue opened.
  $effect(() => {
    const intent = nav.intent;
    if (!ov || (intent !== "invoice" && intent !== "invoice_queue" && intent !== "invoices_unpaid")) return;
    nav.intent = null;
    untrack(async () => {
      if (intent === "invoice") openNew();
      else if (intent === "invoices_unpaid") invoiceFilter = "attente";
      else {
        if (!editing?.draft) await loadQueue();
        if (!editing) resume();
      }
    });
  });
  async function enqueue(found: QueuedInvoice[], includeSaved: boolean) {
    if (editing?.draft) await persist();
    enqueued(await api.enqueueInvoices(found, includeSaved), includeSaved);
  }
  type Enqueued = Awaited<ReturnType<typeof api.enqueueInvoices>>;
  function enqueued(res: Enqueued, includeSaved: boolean, unreadable: string[] = []) {
    queue = editing?.draft ? res.queue.slice(1) : res.queue;
    if (editing) queueTotal += res.added;
    if (includeSaved) {
      importNote = res.already_queued ? `${res.already_queued > 1 ? `${res.already_queued} étaient` : "1 était"} déjà en attente : tes corrections sont gardées.` : "";
      if (!editing && queue.length) resume();
    } else {
      // End of an import: summary; only incomplete invoices need review.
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
  const INVOICE_FILES = [".pdf", ".jpg", ".jpeg", ".png", ".tif", ".tiff", ".webp"];
  // Reading happens off-screen: it continues if you switch pages; parsed
  // invoices go to the review queue.
  const job = $derived(importJob("invoices"));
  $effect(() => {
    reading = job?.phase === "lecture";
    progress = { done: job?.done ?? 0, total: job?.total ?? 0 };
  });
  hostImport("invoices", {
    flush: async () => {
      if (editing?.draft) await persist();
    },
    ready: (j) => {
      const res = j.result as Enqueued | undefined;
      if (res) enqueued(res, false, j.errors);
      else {
        loadQueue();
        if (j.errors.length) summary = { saved: [], duplicates: 0, unreadable: j.errors };
      }
    },
  });
  async function pickFiles(files: FileList | File[] | null) {
    if (!files?.length || reading) return;
    const a = target;
    if (!a) {
      error = "Crée d'abord ton activité : les factures s'y rattachent.";
      return;
    }
    importNote = "";
    savedSkipped = [];
    const list = Array.from(files);
    if (fileInput) fileInput.value = "";
    runImport<File, QueuedInvoice>({
      kind: "invoices",
      label: "Factures",
      items: list,
      concurrency: 2,
      read: async (f) => {
        const bytes = Array.from(new Uint8Array(await f.arrayBuffer()));
        return [{ file: f.name, draft: await api.invoiceRead(bytes, a.id) }];
      },
      finish: async (found) => {
        if (!found.length) return { note: "aucune facture lue" };
        // Complete, consistent invoices: saved right away. The others wait for review.
        const res = await api.enqueueInvoices(found, false, true);
        const n = res.added + res.already_queued;
        loadGaps();
        const parts = [];
        const nSaved = res.saved?.length ?? 0;
        if (nSaved) parts.push(`${nSaved} enregistrée${nSaved > 1 ? "s" : ""}`);
        if (n) parts.push(`${n} à vérifier`);
        return { note: parts.join(" · ") || "déjà toutes enregistrées", result: res };
      },
    });
  }

  function setAmount(key: "amount_ht_cents" | "vat_cents", raw: string, input: HTMLInputElement) {
    if (!editing) return;
    const c = raw.trim() === "" ? 0 : parseAmount(raw);
    if (c === null) {
      input.setAttribute("aria-invalid", "true");
      return;
    }
    input.removeAttribute("aria-invalid");
    editing.i[key] = c;
    input.value = c ? amountField(c) : "";
  }
  function applyVat(rate: number) {
    if (editing) editing.i.vat_cents = Math.round(editing.i.amount_ht_cents * rate);
  }
  const editedActivity = $derived(editing ? activityOf(editing.i.activity_id) ?? null : null);

  // Live checks (never blocking), computed on the Rust side.
  let checkTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    if (!editing) return;
    const snap = $state.snapshot(editing.i) as Invoice;
    if (untrack(() => editing?.draft)) {
      clearTimeout(persistTimer);
      persistTimer = setTimeout(persist, 800);
    }
    clearTimeout(checkTimer);
    checkTimer = setTimeout(async () => {
      try {
        checks = snap.amount_ht_cents > 0 && snap.issued_on ? await api.invoiceChecks(snap) : [];
      } catch {
        checks = [];
      }
    }, 250);
  });

  async function save() {
    if (!editing) return;
    const i = editing.i;
    if (!i.issued_on) return void (formError = "Indique la date de la facture.");
    if (!i.amount_ht_cents) return void (formError = "Le montant hors taxes est obligatoire : c'est ton chiffre d'affaires.");
    if (i.paid_on && i.paid_on > today()) return void (formError = "La date d'encaissement est dans le futur : laisse-la vide tant que tu n'as pas été payé.");
    saving = true;
    try {
      await api.saveInvoice($state.snapshot(i) as Invoice);
      formError = "";
      const fromQueue = !!editing.draft;
      if (queue.length && fromQueue) next();
      else editing = null;
      if (fromQueue) await persist();
      await load();
      onChanged();
      loadGaps();
    } catch (e) {
      formError = errorMessage(e);
    } finally {
      saving = false;
    }
  }
  async function remove(i: Invoice) {
    if (!confirmDelete(`la facture ${i.number || ""}`)) return;
    try {
      await api.deleteInvoice(i.id);
      editing = null;
      await load();
      onChanged();
      loadGaps();
    } catch (e) {
      formError = errorMessage(e);
    }
  }
  async function markPaid(id: number, on: string | null) {
    try {
      await api.setInvoicePaid(id, on);
      await load();
      onChanged();
      loadGaps();
    } catch (e) {
      error = errorMessage(e);
    }
  }
  async function linkBudget(personId: number, linked: boolean) {
    try {
      await api.linkFreelanceBudget(personId, linked);
      await load();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  let armed = $state<string | null>(null);
  function confirmDelete(what: string): boolean {
    if (armed === what) {
      armed = null;
      return true;
    }
    armed = what;
    setTimeout(() => { if (armed === what) armed = null; }, 4000);
    return false;
  }
  const invoiceById = (id: number) => ov?.invoices.find((i) => i.id === id);
</script>

<div class="wrap" use:dropzone={{ accept: INVOICE_FILES, multiple: true, label: "des factures (PDF ou photos)", disabled: reading || !target, onFiles: pickFiles }}>
  <div class="toolbar">
    {#if active.length}
      <div class="actions">
        {#if active.length > 1}
          <select class="input" aria-label="Activité" value={target?.id} onchange={(e) => (selected = Number(e.currentTarget.value))}>
            {#each active as a}<option value={a.id}>{a.name}</option>{/each}
          </select>
        {/if}
        <input bind:this={fileInput} type="file" accept={INVOICE_FILES.join(",")} multiple hidden onchange={(e) => pickFiles(e.currentTarget.files)} />
        <button class="btn primary" onclick={() => fileInput?.click()} disabled={reading}
          title="PDF de ton outil de facturation, scan ou photo : lu par Thunes, rien ne part sur Internet">
          {reading ? `Lecture ${progress.done} sur ${progress.total}…` : "Importer des factures (PDF, scan)"}</button>
        <span class="muted small drop-tip">ou glisse-les ici</span>
        <button class="btn" onclick={openNew}>Nouvelle facture</button>
        <button class="btn ghost" onclick={() => openActivity()}>+ Activité</button>
      </div>
    {/if}
  </div>
  {#if error}<p class="error">{error}</p>{/if}
  {#if importNote || savedSkipped.length}
    <p class="muted small">{importNote}
      {#if savedSkipped.length}{savedSkipped.length > 1 ? `${savedSkipped.length} factures sont déjà enregistrées avec ce numéro` : "1 facture est déjà enregistrée avec ce numéro"} : laissées de côté pour ne pas écraser tes corrections.
        <button class="bridge" onclick={includeSaved}>Les vérifier quand même</button>{/if}</p>
  {/if}
  {#if queue.length && !editing}
    <div class="card queue-banner">
      <span><b>{queue.length > 1 ? `${queue.length} factures importées à vérifier` : "1 facture importée à vérifier"}</b>
        <span class="muted small">Gardées là où tu t'es arrêté, corrections comprises. Elles ne comptent qu'une fois validées.</span></span>
      <button class="btn primary" onclick={resume}>Reprendre la vérification</button>
    </div>
  {/if}

  {#if ov && !ov.activities.length}
    <div class="card empty">
      <h3>Suis tes revenus d'indépendant</h3>
      <p class="muted">Micro-entrepreneur (auto-entrepreneur) ou entrepreneur individuel : décris ton activité, puis ajoute tes factures, à la main ou en PDF.
        Thunes calcule ce que tu as encaissé, tes cotisations URSSAF et le montant à déclarer, ce qu'il te reste vraiment chaque mois, ton impôt et ton plafond PER.
        Il te prévient avant les seuils de TVA et de la micro-entreprise, et retrouve les paiements de tes clients dans tes opérations.</p>
      <div class="empty-actions"><button class="btn primary" onclick={() => openActivity()}>Décrire mon activité</button></div>
      <p class="muted small">Ton activité passe par une société (SASU, EURL à l'IS) ? Ce que tu te verses arrive par bulletin de paie (Revenus et impôt › Salaire) ou en dividendes : saisis ces derniers dans <button class="bridge" onclick={openBudgetEditor}>mes revenus prévus</button>.</p>
    </div>
  {:else if ov && r}
    {#each r.alerts as a}
      <div class="alert {a.level}"><b>{a.title}</b><span>{a.text}</span></div>
    {/each}

    <section class="kpis">
      <div class="card kpi">
        <span class="muted small">Encaissé en {new Date().getFullYear()} (hors taxes)</span>
        <b>{money0(ytd)}</b>
        {#each r.activities.filter((s) => s.ca_cap_cents) as s}
          {@const share = Math.min(1, s.revenue_ytd_cents / (s.ca_cap_cents ?? 1))}
          <div class="progress thin" title="Plafond de la micro-entreprise : {money0(s.ca_cap_cents ?? 0)}"><i class:full={share >= 0.999} style:width="{share * 100}%"></i></div>
          <span class="muted small">{r.activities.length > 1 ? `${activityOf(s.activity_id)?.name} : ` : ""}{pct(s.revenue_ytd_cents / (s.ca_cap_cents ?? 1))} du plafond micro ({money0(s.ca_cap_cents ?? 0)})</span>
        {/each}
      </div>
      <div class="card kpi">
        <span class="muted small">Net pour toi, par mois</span>
        <b>{money0(netMonthly)}</b>
        <span class="muted small">{ov.activities.some((a) => a.regime === "reel" && a.rate_override === null) ? "Ordre de grandeur, après" : "Après"} URSSAF{r.persons.some((p) => p.liberatoire_cents) ? " et impôt libératoire" : ""}, moyenne {r.persons[0]?.months && r.persons[0].months < 12 ? `des ${r.persons[0].months} derniers mois` : "des 12 derniers mois"}</span>
      </div>
      <div class="card kpi">
        <span class="muted small">À déclarer à l'URSSAF</span>
        {#if toDeclare.length}
          <b>{money0(toDeclare.reduce((a, d) => a + d.revenue_cents, 0))}</b>
          <span class="muted small">{toDeclare.map((d) => d.label).join(", ")} : environ {money0(toDeclare.reduce((a, d) => a + d.due_cents, 0))} à payer avant le {fmtDate(toDeclare[0].deadline)}</span>
          {#if running.length}<span class="muted small">En cours ({running[0].label}) : {money0(running.reduce((a, d) => a + d.revenue_cents, 0))}</span>{/if}
        {:else if running.length}
          <b>{money0(running.reduce((a, d) => a + d.revenue_cents, 0))}</b>
          <span class="muted small">{running[0].label}, en cours : à déclarer avant le {fmtDate(running[0].deadline)} (environ {money0(running.reduce((a, d) => a + d.due_cents, 0))} à payer)</span>
        {:else}
          <b>—</b><span class="muted small">Rien à déclarer : au réel, ton comptable s'en charge.</span>
        {/if}
      </div>
      <div class="card kpi">
        <span class="muted small">En attente de paiement</span>
        <b class:neg={overdueCount > 0}>{money0(unpaid)}</b>
        <span class="muted small">{unpaidCount ? `${unpaidCount} facture${unpaidCount > 1 ? "s" : ""}${overdueCount ? `, dont ${overdueCount} en retard` : ""}` : "Tout est encaissé"}
          {#if unpaidCount}<button class="bridge" onclick={() => (invoiceFilter = "attente")}>Voir</button>{/if}</span>
      </div>
    </section>

    {#if ov.matches.length}
      <section class="card">
        <div class="card-head"><h3>Paiements retrouvés dans tes opérations</h3><span class="muted small">même montant, reçu après la facture</span></div>
        <ul class="matches">
          {#each ov.matches as m (m.invoice_id)}
            {@const inv = invoiceById(m.invoice_id)}
            <li>
              <span>Facture <b>{inv?.number || "sans numéro"}</b>{inv?.client ? ` (${inv.client})` : ""} : <span class="num">{money(m.amount_cents)}</span> reçus le {fmtDate(m.date)}, « {m.label} »</span>
              <button class="btn tiny primary" onclick={() => markPaid(m.invoice_id, m.date)}>Marquer payée le {fmtDate(m.date)}</button>
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    {#if r.months.length}
      <section class="card">
        <h3>Ce que tes factures te rapportent, mois par mois <Help entry={{ title: "Lire le graphique", text: "À la date d'encaissement : c'est elle qui compte pour l'URSSAF et l'impôt. La ligne pointillée montre ce que tu as facturé." }} /></h3>
        <div class="chart"><Chart option={monthsOption} height="240px" /></div>
      </section>
    {/if}

    <section class="card">
        <div class="card-head"><h3>Factures</h3>
          <Seg small label="Factures affichées" options={[{ value: "toutes", label: `Toutes (${ov.invoices.length})` }, { value: "attente", label: `À encaisser (${unpaidCount})` }]} bind:value={invoiceFilter} />
        </div>
        {#if shownInvoices.length}
          <div class="scroll">
            <table class="invoices" use:cardsPhone>
              <thead><tr><th>N°</th><th>Client</th><th>Date</th><th class="num">HT</th><th class="num">TTC</th><th>État</th></tr></thead>
              <tbody>
                {#each shownInvoices.slice(0, showAll ? 500 : 12) as i (i.id)}
                  {@const st = statusOf(i)}
                  <tr class="clickable" onclick={() => openEdit(i)}>
                    <td>{i.number || "—"}</td>
                    <td>{i.client || "—"}{active.length > 1 ? ` · ${activityOf(i.activity_id)?.name ?? ""}` : ""}</td>
                    <td class="nowrap">{i.issued_on ? short(i.issued_on) : "—"}</td>
                    <td class="num">{money(i.amount_ht_cents)}</td>
                    <td class="num">{money(i.amount_ht_cents + i.vat_cents)}</td>
                    <td>
                      {#if st === "payee"}<span class="pos">payée le {short(i.paid_on ?? "")}</span>
                      {:else}
                        <span class:neg={st === "en_retard"}>{st === "en_retard" ? "en retard" : "en attente"}</span>
                        <button class="link" onclick={(e) => { e.stopPropagation(); markPaid(i.id, today()); }} title="Encaissée aujourd'hui">Payée aujourd'hui</button>
                      {/if}
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
          {#if shownInvoices.length > 12}<button class="link start" onclick={() => (showAll = !showAll)}>{showAll ? "Afficher seulement les plus récentes" : `Afficher les ${shownInvoices.length} factures`}</button>{/if}
        {:else}
          <p class="muted small">{invoiceFilter === "attente" ? "Aucune facture en attente de paiement." : "Aucune facture pour l'instant : importe tes PDF ou saisis la dernière."}</p>
          {#if invoiceFilter === "toutes"}<div class="empty-actions"><button class="btn primary" onclick={() => fileInput?.click()}>Importer mes factures</button><button class="btn" onclick={openNew}>Saisir une facture</button></div>{/if}
        {/if}
    </section>

    <section class="grid2">
      <div class="card">
        <h3>Année par année</h3>
        {#if r.years.length}
          <div class="scroll">
            <table use:cardsPhone>
              <thead><tr><th>Année</th><th class="num">Encaissé</th><th class="num">URSSAF</th><th class="num">Net</th><th class="num">Imposable</th></tr></thead>
              <tbody>
                {#each [...r.years].reverse() as y (y.year)}
                  <tr>
                    <td>{y.year}<span class="muted small"> · {y.invoices} fact.</span></td>
                    <td class="num">{money0(y.revenue_cents)}</td>
                    <td class="num">{money0(y.social_cents + y.cfp_cents + y.liberatoire_cents)}</td>
                    <td class="num">{money0(y.net_cents)}</td>
                    <td class="num">{money0(y.taxable_cents)}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
          <details class="more"><summary>« Imposable », « Encaissé » : que reporter ?</summary><p class="muted small">« Imposable » : ce qui s'ajoute à tes autres revenus pour l'impôt, après l'abattement forfaitaire de la micro-entreprise (71 %, 50 % ou 34 %). Avec le versement libératoire, l'impôt de cette activité est déjà payé, mais son revenu après abattement relève le taux appliqué à tes autres revenus.
            À reporter sur ta déclaration de revenus (2042 C PRO) : le chiffre d'affaires encaissé, pas l'imposable.</p></details>
        {:else}
          <p class="muted small">Les années apparaissent dès la première facture encaissée.</p>
        {/if}
      </div>
    </section>

    <section class="grid2">
      <div class="card">
        <h3>Tes revenus, ton budget et ton impôt</h3>
        {#each r.persons as p (p.person_id)}
          {@const link = ov.links.find((l) => l.person_id === p.person_id)}
          <div class="link-box">
            <span>{persons.length > 1 ? `${nameOf(p.person_id)} : ` : ""}<b>{money0(p.net_monthly_cents)}</b> par mois dans ton budget
              {#if link && !link.linked}<span class="muted"> · ton budget utilise {money0(link.manual_monthly_cents)} saisis à la main</span>{/if}</span>
            {#if link}<button class="btn tiny" onclick={() => linkBudget(p.person_id, !link.linked)}>{link.linked ? "Ne plus suivre" : "Suivre mes factures"}</button>{/if}
          </div>
          <p class="small">Revenu imposable retenu ({p.basis}) : <b class="num">{money0(p.taxable_cents)}</b>
            {#if p.liberatoire_cents}<span class="muted"> · impôt déjà payé par le versement libératoire : {money0(p.liberatoire_cents)}</span>{/if}
            <Help entry={{ text: `Il s'ajoute à tes autres revenus dans l'estimation de ton impôt (Revenus et impôt › Mon impôt) et fixe ton plafond PER : 10 % de ${money0(p.professional_cents)}, avec un minimum de 10 % du plafond de la Sécurité sociale de l'an dernier${rules ? ` (${money0(rules.per_floor_cents)} pour les versements de ${rules.income_year})` : ""}.` }} /></p>
        {/each}
        {#each r.activities.filter((s) => s.madelin_ceiling_cents) as s}
          <p class="small">Au réel ({activityOf(s.activity_id)?.name}) : plafond Madelin estimé à <b class="num">{money0(s.madelin_ceiling_cents ?? 0)}</b> de versements PER déductibles du bénéfice.</p>
          {#if s.madelin && (s.madelin.health_cents || s.madelin.job_loss_cents)}
            {@const m = s.madelin}
            <p class="small">
              Madelin prévoyance et santé : {money0(Math.min(m.health_cents, m.health_ceiling_cents))} déduits du bénéfice
              (plafond {money0(m.health_ceiling_cents)}){#if m.job_loss_cents} ; perte d'emploi : {money0(Math.min(m.job_loss_cents, m.job_loss_ceiling_cents))}
              (plafond {money0(m.job_loss_ceiling_cents)}){/if}.
              {#if m.health_cents > m.health_ceiling_cents || m.job_loss_cents > m.job_loss_ceiling_cents}
                <span class="over">{money0(Math.max(0, m.health_cents - m.health_ceiling_cents) + Math.max(0, m.job_loss_cents - m.job_loss_ceiling_cents))} dépassent les plafonds et ne sont pas déductibles.</span>
              {/if}
              <Help entry={H.madelin_health} />
            </p>
          {/if}
        {/each}
        {#if !r.persons.length}<p class="muted small">Ton budget suivra tes factures dès le premier encaissement.</p>{/if}
      </div>

      <div class="card">
        <div class="card-head"><h3>{ov.activities.length > 1 ? "Mes activités" : "Mon activité"}</h3><button class="btn tiny" onclick={() => openActivity()}>+ Activité</button></div>
        {#each ov.activities as a (a.id)}
          {@const s = statOf(a.id)}
          <button class="activity" class:archived={isEnded(a)} onclick={() => openActivity(a)}>
            <span><b>{a.name}</b>{persons.length > 1 ? ` · ${nameOf(a.person_id)}` : ""}{periodOf(a) ? ` · ${periodOf(a)}` : ""}</span>
            {#if a.siret || s?.acre_until}
              <span class="muted small">{a.siret ? `SIRET ${a.siret.replace(/^(\d{3})(\d{3})(\d{3})(\d{5})$/, "$1 $2 $3 $4")}` : ""}{a.siret && s?.acre_until ? " · " : ""}{s?.acre_until ? (s.acre_until >= today() ? `ACRE jusqu'au ${longDate(s.acre_until)}` : `ACRE terminée le ${longDate(s.acre_until)}`) : ""}</span>
            {/if}
            {#if !isEnded(a)}<span class="muted small">{regimeShort(a.regime)}{a.regime !== "reel" && s ? ` · ${pct(s.urssaf_rate)} du chiffre d'affaires à l'URSSAF` : ""}{a.regime === "reel" && a.rate_override === null ? " · cotisations estimées à 31 % du bénéfice" : ""}{a.liberatoire ? " (impôt compris)" : ""}{a.vat_liable ? " · TVA facturée" : " · sans TVA"}{a.regime !== "reel" ? (a.quarterly ? " · déclaration trimestrielle" : " · déclaration mensuelle") : ""}</span>{/if}
            {#if s?.vat_threshold_cents && !isEnded(a)}
              {@const share = Math.min(1, s.revenue_ytd_cents / s.vat_threshold_cents)}
              <span class="muted small">Seuil de TVA : {money0(s.revenue_ytd_cents)} sur {money0(s.vat_threshold_cents)}</span>
              <span class="progress thin"><i class:full={share >= 0.999} style:width="{share * 100}%"></i></span>
            {/if}
          </button>
        {/each}
        <p class="muted small">Paiement introuvable ? <button class="bridge" onclick={() => openOperations()}>Tes opérations</button></p>
      </div>
    </section>
  {:else if !error}
    <p class="muted">Calcul…</p>
  {/if}
</div>

{#if act}
  {@const a = act}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" use:backdrop={() => (act = null)}>
    <aside class="drawer narrow" aria-label="Activité d'indépendant">
      <header><h2>{a.id ? "Modifier l'activité" : "Mon activité d'indépendant"}</h2><button class="btn ghost" onclick={() => (act = null)} aria-label="Fermer">✕</button></header>
      <div class="form one">
        {#if persons.length > 1}
          <label class="field"><span>Personne</span>
            <select class="input" bind:value={a.person_id}>{#each persons as p}<option value={p.id}>{p.name}</option>{/each}</select></label>
        {/if}
        <label class="field"><span>Nom <Help entry={H.name} /></span><input class="input" placeholder="Ex. : Graphisme" bind:value={a.name} /></label>
        <label class="field"><span>Type d'activité <Help entry={H.regime} /></span>
          <select class="input" bind:value={a.regime} onchange={() => { if (a.regime === "reel") a.liberatoire = false; }}>
            {#each REGIMES as x}<option value={x.value}>{x.label}</option>{/each}
          </select></label>
        <label class="field"><span>Début d'activité <Help entry={H.started_on} /></span>
          <DateField max={today()} value={a.started_on} onchange={(v) => (a.started_on = v || null)} /></label>
        {#if !a.id && resumes(a)}
          <p class="muted small">Tu reprends une activité après un arrêt : c'est bien une nouvelle activité, avec sa propre date de début. L'ancienne garde son historique, et Thunes n'attend rien d'elle entre les deux.</p>
        {/if}
        <label class="field"><span>SIRET <span class="muted">(facultatif)</span> <Help entry={H.siret} /></span>
          <input class="input num" inputmode="numeric" placeholder="14 chiffres" maxlength="17" bind:value={a.siret} /></label>
        {#if a.regime === "micro_services" || a.regime === "micro_vente"}
          <label class="check"><input type="checkbox" bind:checked={a.artisan} /> Activité artisanale <Help entry={H.artisan} /></label>
        {/if}
        {#if a.regime !== "reel"}
          <label class="check"><input type="checkbox" bind:checked={a.liberatoire} /> Versement libératoire de l'impôt <Help entry={H.liberatoire} /></label>
          <label class="check"><input type="checkbox" bind:checked={a.quarterly} /> Je déclare chaque trimestre (sinon chaque mois) <Help entry={H.quarterly} /></label>
          <label class="check"><input type="checkbox" bind:checked={a.acre} /> J'ai obtenu l'ACRE <Help entry={H.acre} /></label>
          {#if a.acre}
            {@const until = acreUntil(a)}
            <p class="muted small">{until ? `Cotisations réduites jusqu'au ${longDate(until)}, puis taux normal.` : a.rate_override !== null ? "Ton taux particulier remplace l'ACRE." : "Indique ta date de début d'activité : l'ACRE court à partir d'elle."}</p>
            {#if a.regime === "micro_cipav"}<p class="field-warn">À confirmer auprès de l'Urssaf : le taux de l'ACRE pour la Cipav.</p>{/if}
          {/if}
        {/if}
        <label class="check"><input type="checkbox" bind:checked={a.vat_liable} /> Je facture la TVA <Help entry={H.vat_liable} /></label>
        <details open={a.rate_override !== null || a.regime === "reel"}>
          <summary>{a.regime === "reel" ? "Charges et cotisations" : "Taux particulier"}</summary>
          <div class="form one">
            {#if a.regime === "reel"}
              <label class="field"><span>Charges, en part du chiffre d'affaires <Help entry={H.expense_rate} /></span>
                <div class="amount"><input class="input num" inputmode="decimal" placeholder="ex. 20" value={ratePct(a.expense_rate)} onchange={(e) => (a.expense_rate = parsePct(e.currentTarget.value))} /><em>%</em></div></label>
              <label class="field"><span>Cotisations, en part du bénéfice <Help entry={H.rate_override} /></span>
                <div class="amount"><input class="input num" inputmode="decimal" placeholder="31 par défaut" value={ratePct(a.rate_override)} onchange={(e) => (a.rate_override = parsePct(e.currentTarget.value))} /><em>%</em></div></label>
              <label class="field"><span>Madelin prévoyance et santé, par an <Help entry={H.madelin_health} /></span>
                <div class="amount"><input class="input num" inputmode="decimal" placeholder="0"
                  value={a.madelin_health_cents ? amountField(a.madelin_health_cents) : ""}
                  onchange={(e) => (a.madelin_health_cents = parseAmount(e.currentTarget.value) || null)} /><em>€</em></div></label>
              <label class="field"><span>Madelin perte d'emploi, par an <Help entry={H.madelin_job_loss} /></span>
                <div class="amount"><input class="input num" inputmode="decimal" placeholder="0"
                  value={a.madelin_job_loss_cents ? amountField(a.madelin_job_loss_cents) : ""}
                  onchange={(e) => (a.madelin_job_loss_cents = parseAmount(e.currentTarget.value) || null)} /><em>€</em></div></label>
            {:else}
              <label class="field"><span>Taux de cotisations <Help entry={H.rate_override} /></span>
                <div class="amount"><input class="input num" inputmode="decimal" placeholder="barème normal" value={ratePct(a.rate_override)} onchange={(e) => (a.rate_override = parsePct(e.currentTarget.value))} /><em>%</em></div></label>
            {/if}
          </div>
        </details>
        <label class="check"><input type="checkbox" bind:checked={a.archived} onchange={() => { if (!a.archived) a.ended_on = null; }} /> Activité arrêtée (ses factures restent dans l'historique)</label>
        {#if a.archived}
          <label class="field"><span>Fin d'activité <span class="muted">(facultatif)</span> <Help entry={H.ended_on} /></span>
            <DateField max={today()} value={a.ended_on} onchange={(v) => (a.ended_on = v || null)} /></label>
        {/if}
      </div>
      {#if actError}<p class="field-error">{actError}</p>{/if}
      <div class="drawer-actions">
        <button class="btn primary" onclick={saveActivity}>Enregistrer</button>
        {#if a.id}<button class="btn ghost danger" onclick={() => deleteActivity(a)}>{armed === `l'activité ${a.name}` ? "Confirmer : supprimer aussi ses factures" : "Supprimer"}</button>{/if}
      </div>
    </aside>
  </div>
{/if}

{#if summary && !editing}
  {@const sm = summary}
  <ImportSummary noun={{ one: "facture", many: "factures", feminine: true }} saved={sm.saved} toCheck={queue.length}
    duplicates={sm.duplicates} unreadable={sm.unreadable} keyLabel={(s) => `Facture ${s.key}`}
    onCheck={() => { summary = null; if (!editing) resume(); }}
    onIncludeSaved={async () => { summary = null; await includeSaved(); }}
    onClose={() => (summary = null)} />
{/if}

{#if editing}
  {@const ed = editing}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" use:backdrop={() => closeEditor()}>
    <aside class="drawer" aria-label="Facture">
      <header>
        <h2>{ed.file ? `Vérifier la facture ${queueTotal - queue.length} sur ${queueTotal}` : ed.i.id ? "Facture" : "Nouvelle facture"}</h2>
        <button class="btn ghost" onclick={closeEditor} aria-label="Fermer" title={ed.draft ? "Fermer : cette facture et les suivantes restent à vérifier, même après avoir quitté Thunes" : "Fermer"}>✕</button>
      </header>
      {#if ed.file}
        <p class="muted small">Lue dans <b>{ed.file}</b>{queue.length ? ` (encore ${queue.length} après celle-ci)` : ""}. Compare chaque valeur avec ta facture : la ligne d'où elle vient est indiquée dessous. Rien ne compte avant ta validation, et tu peux fermer à tout moment.</p>
        {#each ed.notes as n}<p class="field-warn">{n}</p>{/each}
      {/if}
      <div class="form">
        {#if active.length > 1}
          <label class="field"><span>Activité</span>
            <select class="input" bind:value={ed.i.activity_id}>{#each (ov?.activities ?? []).filter((a) => !isEnded(a) || a.id === ed.i.activity_id || (ed.i.issued_on && covers(a, ed.i.issued_on))) as a}<option value={a.id}>{a.name}{periodOf(a) ? ` (${periodOf(a)})` : ""}</option>{/each}</select></label>
        {/if}
        <label class="field"><span>Numéro <Help entry={H.number} /></span>
          <input class="input" placeholder="Ex. : 2026-014" bind:value={ed.i.number} />
          {#if ed.evidence.number}<small class="evidence">Lu : « {ed.evidence.number} »</small>{/if}</label>
        <label class="field"><span>Client <Help entry={H.client} /></span>
          <Autocomplete placeholder="Ex. : Boulangerie Dupont" bind:value={ed.i.client} options={clientOptions} />
          {#if ed.evidence.client}<small class="evidence">Lu : « {ed.evidence.client} »</small>{/if}</label>
        <label class="field"><span>Date de la facture <Help entry={H.issued_on} /></span>
          <DateField value={ed.i.issued_on} onchange={(v) => (ed.i.issued_on = v || null)} />
          {#if ed.evidence.issued_on}<small class="evidence">Lu : « {ed.evidence.issued_on} »</small>{/if}</label>
        <label class="field"><span>Échéance <Help entry={H.due_on} /></span>
          <DateField value={ed.i.due_on} placeholder="30 jours" onchange={(v) => (ed.i.due_on = v || null)} />
          {#if ed.evidence.due_on}<small class="evidence">Lu : « {ed.evidence.due_on} »</small>{:else if !ed.i.due_on && ed.i.issued_on}<small class="muted">Sans date : le {fmtDate(addDays(ed.i.issued_on, 30))}</small>{/if}</label>
        <label class="field"><span>Montant hors taxes <Help entry={H.amount_ht_cents} /></span>
          <div class="amount"><input class="input num" inputmode="decimal" placeholder="obligatoire"
            value={ed.i.amount_ht_cents ? amountField(ed.i.amount_ht_cents) : ""} onchange={(e) => setAmount("amount_ht_cents", e.currentTarget.value, e.currentTarget)} /><em>€</em></div>
          {#if ed.evidence.amount_ht_cents}<small class="evidence">Lu : « {ed.evidence.amount_ht_cents} »</small>{/if}</label>
        <label class="field"><span>TVA <Help entry={H.vat_cents} /></span>
          <div class="amount"><input class="input num" inputmode="decimal" placeholder={editedActivity?.vat_liable ? "ex. 20 % du HT" : "0 (franchise)"}
            value={ed.i.vat_cents ? amountField(ed.i.vat_cents) : ""} onchange={(e) => setAmount("vat_cents", e.currentTarget.value, e.currentTarget)} /><em>€</em></div>
          {#if editedActivity?.vat_liable && ed.i.amount_ht_cents}
            <span class="quick">{#each [0.2, 0.1, 0.055] as rate}<button class="link" type="button" onclick={() => applyVat(rate)}>{String(rate * 100).replace(".", ",")} %</button>{/each}</span>
          {/if}
          {#if ed.evidence.vat_cents}<small class="evidence">Lu : « {ed.evidence.vat_cents} »</small>{/if}</label>
        <label class="field"><span>Encaissée le <Help entry={H.paid_on} /></span>
          <DateField max={today()} value={ed.i.paid_on} onchange={(v) => (ed.i.paid_on = v || null)} />
          {#if ed.evidence.paid_on}<small class="evidence">Lu : « {ed.evidence.paid_on} »</small>{:else if !ed.i.paid_on}<button class="link" type="button" onclick={() => (ed.i.paid_on = today())}>Payée aujourd'hui</button>{/if}</label>
        <label class="field wide"><span>Note</span><input class="input" placeholder="Ex. : acompte, mission de mars…" bind:value={ed.i.note} /></label>
      </div>
      {#if ed.i.amount_ht_cents && editedActivity && editedActivity.regime !== "reel"}
        {@const rate = statOf(editedActivity.id)?.urssaf_rate ?? 0}
        <p class="muted small">Total TTC : <b>{money(ed.i.amount_ht_cents + ed.i.vat_cents)}</b> · une fois encaissée, environ {money(Math.round(ed.i.amount_ht_cents * rate))} partiront à l'URSSAF ({pct(rate)}), il te restera {money(ed.i.amount_ht_cents - Math.round(ed.i.amount_ht_cents * rate))}.</p>
      {/if}
      {#each checks as c}<p class="field-warn">{c}</p>{/each}
      {#if formError}<p class="field-error">{formError}</p>{/if}
      <div class="drawer-actions">
        <button class="btn primary" onclick={save} disabled={saving}>{ed.file && queue.length ? "Enregistrer et passer à la suivante" : "Enregistrer"}</button>
        {#if ed.draft}<button class="btn" onclick={skip} title="Retire cette facture de la file sans l'enregistrer">{queue.length ? "Ignorer cette facture" : "Ignorer"}</button>
          <button class="btn ghost" onclick={closeEditor}>Finir plus tard</button>{/if}
        {#if ed.i.id}<button class="btn ghost danger" onclick={() => remove(ed.i)}>{armed === `la facture ${ed.i.number || ""}` ? "Confirmer la suppression" : "Supprimer"}</button>{/if}
      </div>
    </aside>
  </div>
{/if}

<svelte:window onkeydown={(e) => {
  if (e.defaultPrevented || e.key !== "Escape") return;
  if (act) act = null;
  else if (editing) closeEditor();
}} />

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .toolbar { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; }
  .actions { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; }
  .card { background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius); padding: 18px; display: flex; flex-direction: column; gap: 10px; min-width: 0; }
  .empty { align-items: flex-start; }
  .empty-actions { display: flex; gap: 8px; flex-wrap: wrap; margin-top: 6px; }
  .queue-banner { flex-direction: row; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; border-color: var(--accent); }
  .queue-banner > span { display: flex; flex-direction: column; gap: 2px; }
  .alert { display: flex; flex-direction: column; gap: 2px; padding: 10px 14px; border-radius: 8px; border: 1px solid var(--border); background: var(--surface-1); font-size: 13px; }
  .alert.attention { border-color: var(--warn); }
  .alert.urgent { border-color: var(--bad); }
  .alert span { color: var(--text-secondary); }
  h3 { font-size: 14px; font-weight: 600; margin: 0; }
  p { margin: 0; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  .error { color: var(--bad); margin: 0; }
  .pos { color: var(--good); }
  .neg { color: var(--bad); }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(200px, 100%), 1fr)); gap: 12px; }
  .kpi { gap: 4px; }
  .kpi b { font-size: 22px; font-variant-numeric: tabular-nums; }
  .progress { display: block; height: 6px; border-radius: 3px; background: var(--surface-3); overflow: hidden; }
  .progress i { display: block; height: 100%; background: var(--accent); }
  .progress i.full { background: var(--bad); }
  .card-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-wrap: wrap; }
  .grid2 { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 16px; align-items: start; }
  @media (max-width: 1000px) { .grid2 { grid-template-columns: minmax(0, 1fr); } }
  /* Phone: one block per invoice (client and amount, then number, date and state). */
  @media (max-width: 640px) {
    .invoices thead, .invoices td:nth-child(4) { display: none; }
    .invoices, .invoices tbody { display: block; }
    .invoices tr { display: flex; flex-wrap: wrap; align-items: baseline; column-gap: 8px; padding: 6px 0; border-bottom: 1px solid var(--border); }
    .invoices td { display: block; border: none; padding: 1px 0; }
    .invoices td:nth-child(2) { order: 1; flex: 1 1 60%; min-width: 0; font-weight: 550; }
    .invoices td:nth-child(5) { order: 2; }
    .invoices td:nth-child(1), .invoices td:nth-child(3) { order: 3; color: var(--text-secondary); font-size: 12px; }
    .invoices td:nth-child(6) { order: 4; margin-left: auto; font-size: 12px; }
  }
  .chart { min-height: 240px; }
  .scroll { overflow-x: auto; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { text-align: left; font-weight: 500; color: var(--text-secondary); font-size: 12px; padding: 4px; border-bottom: 1px solid var(--border); white-space: nowrap; }
  td { padding: 6px 4px; border-bottom: 1px solid var(--border); vertical-align: top; }
  tr:last-child td { border-bottom: none; }
  .nowrap { white-space: nowrap; }
  .link.start { align-self: flex-start; padding: 0; }
  .num { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .clickable { cursor: pointer; }
  .clickable:hover td { background: var(--surface-2); }
  .link { background: none; border: none; padding: 0 0 0 6px; color: var(--link); cursor: pointer; font: inherit; font-size: 12px; }
  .link-box { display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 13px; padding: 8px 10px; background: var(--surface-2); border-radius: 8px; }
  .tiny { padding: 3px 10px; font-size: 12px; }
  .matches { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  .matches li { display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 13px; }
  .activity { display: flex; flex-direction: column; gap: 4px; text-align: left; background: var(--surface-2); border: 1px solid transparent; border-radius: 8px; padding: 10px 12px; cursor: pointer; color: inherit; font: inherit; font-size: 13px; }
  .activity:hover { border-color: var(--border); }
  .activity.archived { opacity: 0.6; }
  .quick { display: flex; gap: 4px; font-size: 12px; }
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); z-index: 20; display: flex; justify-content: flex-end; }
  .drawer { width: min(720px, 96vw); height: 100%; overflow-y: auto; background: var(--bg); padding: 24px; display: flex; flex-direction: column; gap: 14px; box-shadow: var(--shadow); animation: slide 160ms ease-out; }
  .drawer.narrow { width: min(560px, 96vw); }
  .drawer header { display: flex; justify-content: space-between; align-items: center; }
  .drawer h2 { font-size: 18px; margin: 0; }
  @keyframes slide { from { transform: translateX(24px); opacity: 0; } }
  .form { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(260px, 100%), 1fr)); gap: 12px 16px; }
  .form.one { grid-template-columns: minmax(0, 1fr); }
  .field { display: flex; flex-direction: column; gap: 4px; font-size: 13px; }
  .field > span { color: var(--text-secondary); display: inline-flex; align-items: center; gap: 4px; }
  .wide { grid-column: 1 / -1; }
  .amount { position: relative; }
  .amount .input { width: 100%; padding-right: 40px; text-align: right; }
  .amount em { position: absolute; right: 12px; top: 50%; transform: translateY(-50%); font-style: normal; color: var(--text-muted); pointer-events: none; font-size: 12px; }
  .evidence { color: var(--text-muted); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  details summary { cursor: pointer; font-size: 13px; color: var(--text-secondary); margin-bottom: 10px; }
  .check { display: inline-flex; align-items: center; gap: 6px; font-size: 13px; }
  .drawer-actions { display: flex; gap: 8px; flex-wrap: wrap; }
  .danger { color: var(--bad); }
  .over { color: var(--bad); }
</style>
