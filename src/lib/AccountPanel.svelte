<script lang="ts">
  import { sidePanel } from "./sidePanel";
  import DateField from "./DateField.svelte";
  import { untrack } from "svelte";
  import Seg from "./Seg.svelte";
  import Tabs from "./Tabs.svelte";
  import { frDate } from "./dates";
  import { api, errorMessage, type Forecast, type ForecastMode, type Account, type AccountKind, type AccountMeta, type FeeCost, type FeeEstimate, type Dismemberment as DM, type Union, type Valuation } from "./api";
  import type { AccountHistory, HistoryMovement, HistoryOrigin, ReconcileOverview, ReconcileStatus } from "./api";
  import Dismemberment from "./Dismemberment.svelte";
  import DocumentList from "./DocumentList.svelte";
  import Positions from "./Positions.svelte";
  import SheetSection from "./SheetSection.svelte";
  import Reconcile from "./Reconcile.svelte";
  import { INVESTMENT_KINDS, KIND_LABELS, KIND_CATEGORY, categoryColorVar, date, isDebt, isForeign, money as moneyEur, money0 as money0Eur, moneyIn, parseEuros, percent, signedMoney as signedEur, today } from "./format";
  import type { ForeignAccount } from "./api";
  import Chart from "./Chart.svelte";
  import { cssVar } from "./theme.svelte";
  import Help from "./Help.svelte";
  import { ESTATE_HELP, FORECAST_HELP, RECONCILE_HELP } from "./help";
  import { checkDeposit, checkFee, checkInvestedTrend, checkValuation, largestDeposit } from "./checks";
  import { cumulatePreview, firstDrop, investedAt, investedNeighbours, isEstimated } from "./valuations";
  import { go, nav as navState, openCrypto, openImport, openLifeClause, openOperations } from "./nav.svelte";
  import { tick } from "svelte";
  import { personById } from "./scope.svelte";

  let {
    account,
    forecast = null,
    onChanged,
    onEdit,
    onClose,
  }: {
    account: Account;
    /** Projected balance (single `finance::forecast` engine): upcoming balances and expected transactions of current accounts. */
    forecast?: Forecast | null;
    onChanged: () => void;
    onEdit: () => void;
    onClose: () => void;
  } = $props();
  const fc = $derived(forecast?.available ? forecast.accounts.find((a) => a.account_id === account.id) ?? null : null);
  const upcoming = $derived(forecast?.events.filter((e) => e.account_id === account.id) ?? []);
  const dayShort = (iso: string) => new Date(iso + "T00:00:00").toLocaleDateString("fr-FR", { day: "numeric", month: "short" });

  // The page speaks in the account's currency (dollars, Swiss francs…); the euro
  // equivalent at the ECB rate is shown alongside (single `thunes_core::fx` engine).
  const foreign = $derived(isForeign(account.currency));
  const curSuffix = $derived(foreign ? account.currency : undefined);
  const money = (c: number) => (foreign ? moneyIn(c, account.currency) : moneyEur(c));
  const money0 = (c: number) => (foreign ? moneyIn(c, account.currency, 0) : money0Eur(c));
  const signedMoney = (c: number) => (foreign ? (c > 0 ? "+" : "") + moneyIn(c, account.currency, 0) : signedEur(c));
  /** Foreign-currency account: value in euros, rate and FX effect over 12 months. */
  let fxInfo = $state<ForeignAccount | null>(null);
  let fxRate = $state<{ rate: number; date: string } | null>(null);

  let valuations = $state<Valuation[]>([]);
  /** Recomputed balance, monthly balances and movements (single `thunes_core::history` engine). */
  let hist = $state<AccountHistory | null>(null);
  /** Bank reconciliation: status of each month (single `thunes_core::reconcile` engine). */
  let reco = $state<ReconcileOverview | null>(null);
  /** Month opened for reconciliation (YYYY-MM). */
  let recoMonth = $state<string | null>(null);
  let dm = $state<DM | null>(null);
  let hasDonation = $state(true);
  let newDate = $state(today());
  let newValue = $state("");
  let newInvested = $state("");
  /** The total deposited was edited by hand: stop prefilling it. */
  let investedTouched = $state(false);
  /** Deposit-based accounts: « Mettre à jour la valeur » or « J'ai fait un versement ». */
  let mode = $state<"value" | "deposit">("value");
  let depositAmount = $state("");
  let depositValueKnown = $state(false);
  let error = $state("");
  let confirmDelete = $state(false);
  /** Total deposited going down: a second click confirms (withdrawal case). */
  let confirmTrend = $state(false);

  // Account characteristics: entered here only (fees, opening date).
  const POSITION_KINDS: AccountKind[] = ["pea", "pea_pme", "cto"];
  /** The account has security holdings: its value follows market prices. */
  let hasLines = $state(false);
  /** Collapsible sections of the page (opened automatically when a warning points at one of their fields). */
  let updateOpen = $state(false);
  let metaOpen = $state(false);
  let upcomingOpen = $state(false);
  let historyOpen = $state(false);
  let modeTouched = false;
  function onLines(n: number) {
    hasLines = n > 0;
    // With holdings, the value follows market prices: record a deposit first.
    if (hasLines && !modeTouched && INVESTMENT_KINDS.includes(account.kind)) mode = "deposit";
  }
  const modeOrder = $derived<("value" | "deposit")[]>(hasLines ? ["deposit", "value"] : ["value", "deposit"]);
  const updateTitle = $derived(
    hasLines ? "Noter un versement ou corriger la valeur" : isDebt(account.kind) ? "Mettre à jour le restant dû" : INVESTMENT_KINDS.includes(account.kind) ? "Mettre à jour" : "Mettre à jour le solde",
  );
  const FEE_KINDS: AccountKind[] = ["pea", "pea_pme", "cto", "assurance_vie", "per", "epargne_salariale", "crypto", "scpi", "metaux", "autre"];
  const OPENED_KINDS: AccountKind[] = ["assurance_vie", "pea", "pea_pme", "per", "pel", "cel"];
  /** Accounts that may have to be declared as held abroad (form 3916, or 3916-bis for cryptos). */
  const ABROAD_KINDS: AccountKind[] = ["compte_courant", "autre_livret", "cto", "assurance_vie", "crypto", "autre"];
  const OPENED_HELP: Partial<Record<AccountKind, string>> = {
    assurance_vie: "Après 8 ans, abattement annuel sur les gains retirés.",
    pea: "Après 5 ans, gains soumis aux seuls prélèvements sociaux.",
    pea_pme: "Après 5 ans, gains soumis aux seuls prélèvements sociaux.",
    per: "Sert au suivi de l'ancienneté du plan.",
    pel: "Le taux du PEL est fixé à l'ouverture (2,5 % en 2027, 2 % en 2026, 1 % d'août 2016 à 2022…).",
    cel: "Ouvert avant 2018, ses intérêts ne paient que les prélèvements sociaux.",
  };
  let meta = $state<AccountMeta>({ annual_fee: null, opened_on: null });
  const showFee = $derived(FEE_KINDS.includes(account.kind));
  const showOpened = $derived(OPENED_KINDS.includes(account.kind));
  /** Savings accounts (livrets) whose rate is not set by the State: it is used to compute interest (Revenus et impôt › Revenus du patrimoine). */
  const RATE_KINDS: AccountKind[] = ["autre_livret", "livret_jeune", "pel"];
  const showRate = $derived(RATE_KINDS.includes(account.kind));
  /** Married under the legal community regime: an account can be the spouse's own property (owned before the marriage, received by gift or inheritance). */
  let coupleUnion = $state<Union | null>(null);
  const showOwn = $derived((coupleUnion === "marie_communaute" || coupleUnion === "marie_participation") && !isDebt(account.kind));
  const FORECAST_MODES: [ForecastMode, string][] = [
    ["auto", "Automatique"],
    ["habitudes", "Toujours compter mes dépenses habituelles"],
    ["prevu", "Seulement les opérations prévues"],
    ["sans_alerte", "Ne pas m'alerter d'un découvert"],
  ];
  const showAbroad = $derived(ABROAD_KINDS.includes(account.kind));
  const showMeta = $derived(showFee || showOpened || showRate || showOwn || showAbroad || account.kind === "per");
  /** Fees used by the engine (the single estimate, the same as in Mes comptes). */
  let fee = $state<FeeEstimate | null>(null);
  const loadFee = () => (showFee ? api.feeEstimate(account.id).then((f) => (fee = f)).catch(() => (fee = null)) : Promise.resolve());

  /** What these fees cost over 10, 20, 30 years (single engine: finance::fee::cost_over_time). */
  let feeCost = $state<FeeCost | null>(null);
  const feeRate = $derived(meta.annual_fee ?? fee?.rate ?? null);
  const feeValue = $derived(Math.max(0, valuations[0]?.value_cents ?? 0));
  $effect(() => {
    const rate = feeRate;
    const value = feeValue;
    if (!showFee || !rate || rate <= 0 || value <= 0) {
      feeCost = null;
      return;
    }
    api.feeCost(account.kind, value, rate).then((c) => (feeCost = c)).catch(() => (feeCost = null));
  });
  const costAt = (c: FeeCost, y: number) => {
    const p = c.points.find((x) => x.year === y);
    return p ? p.without_fees_cents - p.with_fees_cents : 0;
  };
  const feeCostOption = $derived.by(() => {
    if (!feeCost) return {};
    const c = feeCost;
    const muted = cssVar("var(--text-muted)");
    const color = cssVar("var(--series-1)");
    const bad = cssVar("var(--bad)");
    return {
      animation: false,
      legend: { top: 0, left: 0, textStyle: { color: cssVar("var(--text-secondary)") }, itemWidth: 14, itemHeight: 8 },
      grid: { left: 8, right: 16, top: 32, bottom: 4, containLabel: true },
      tooltip: {
        trigger: "axis",
        backgroundColor: cssVar("var(--surface-2)"),
        borderColor: cssVar("var(--border)"),
        textStyle: { color: cssVar("var(--text-primary)") },
        formatter: (ps: { dataIndex: number }[]) => {
          const p = c.points[ps[0]?.dataIndex ?? 0];
          const row = (l: string, v: number, strong = false) =>
            `<div style="display:flex;justify-content:space-between;gap:16px"><span style="opacity:.75">${l}</span><span style="${strong ? "font-weight:600" : ""}">${money0(v)}</span></div>`;
          return `<div style="min-width:220px"><div style="opacity:.7;margin-bottom:6px">Dans ${p.year} an${p.year > 1 ? "s" : ""}</div>${row("Sans frais", p.without_fees_cents)}${row("Avec les frais", p.with_fees_cents)}${row("Coût des frais", p.without_fees_cents - p.with_fees_cents, true)}</div>`;
        },
      },
      xAxis: { type: "category", boundaryGap: false, data: c.points.map((p) => (p.year ? `${p.year} an${p.year > 1 ? "s" : ""}` : "auj.")),
        axisLabel: { color: muted, interval: 9 }, axisLine: { lineStyle: { color: cssVar("var(--grid)") } }, axisTick: { show: false } },
      yAxis: { type: "value", axisLabel: { color: muted, formatter: (x: number) => money0(x * 100) }, splitLine: { lineStyle: { color: cssVar("var(--grid)") } } },
      series: [
        // Stacked: the shaded band between the two curves is what the fees cost.
        { name: "Avec les frais", type: "line", stack: "fees", symbol: "none", lineStyle: { width: 2.5, color }, itemStyle: { color },
          data: c.points.map((p) => p.with_fees_cents / 100) },
        { name: "Sans frais", type: "line", stack: "fees", symbol: "none", lineStyle: { width: 1.5, type: "dashed", color: muted }, itemStyle: { color: muted },
          areaStyle: { color: bad, opacity: 0.14 },
          data: c.points.map((p) => (p.without_fees_cents - p.with_fees_cents) / 100) },
      ],
    };
  });

  const pctText = (r: number) => (+(r * 100).toFixed(2)).toLocaleString("fr-FR", { maximumFractionDigits: 2 });
  function setRate(key: "annual_fee" | "interest_rate", text: string) {
    const t = text.trim().replace(/\s|%/g, "").replace(",", ".");
    if (!t) meta[key] = null;
    else {
      const x = Number(t);
      if (!Number.isFinite(x) || x < 0 || x > 15) return void (error = "Taux invalide : écris par exemple 0,5 (pour 0,5 %).");
      meta[key] = x / 100;
    }
    error = "";
    saveMeta();
  }
  /** Summary of the collapsed « Caractéristiques » section. */
  const metaSummary = $derived(
    [
      showFee ? (meta.annual_fee != null ? `frais ${pctText(meta.annual_fee)} %/an` : "frais à préciser") : "",
      feeCost ? `${money0(costAt(feeCost, 20))} de frais en 20 ans` : "",
      showOpened ? (meta.opened_on ? `ouvert le ${frDate(meta.opened_on)}` : "date d'ouverture à préciser") : "",
      showRate && meta.interest_rate != null ? `taux ${pctText(meta.interest_rate)} %` : "",
      showOwn && meta.own_property ? "bien propre" : "",
      meta.held_abroad ? "à l'étranger" : "",
      account.kind === "per" && meta.securities_per ? "compte-titres" : "",
    ]
      .filter(Boolean)
      .join(" · "),
  );
  async function saveMeta() {
    try {
      await api.setAccountMeta(account.id, $state.snapshot(meta) as AccountMeta);
      loadFee();
      onChanged();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  // Beneficiary clause: summarized here, managed in Famille › Transmission › Assurances vie (the only place where it is edited).
  const hasClause = $derived(account.kind === "assurance_vie" || (account.kind === "per" && !meta.securities_per));
  let clause = $state<string | null>(null);
  async function loadClause() {
    if (!hasClause) return;
    const c = (await api.lifeInsuranceReport()).contracts.find((x) => x.account_id === account.id);
    if (!c || !c.beneficiaries.length) return void (clause = "");
    const ranks = [...new Set(c.beneficiaries.map((b) => b.rank))].sort((a, b) => a - b);
    clause = ranks
      .map((r, i) =>
        (i ? "à défaut " : "") +
        c.beneficiaries
          .filter((b) => b.rank === r)
          .map((b) => (b.person_id !== null ? (personById(b.person_id)?.name ?? "?") : b.label))
          .join(", "),
      )
      .join(" · ");
  }

  /** Savings projects held by this account (bridge link to Objectifs). */
  let projects = $state<{ name: string; whole: boolean; cents: number; provision: boolean }[]>([]);
  async function loadProjects() {
    const s = await api.projectsOverview();
    projects = [...s.projects, ...s.provisions]
      .filter((p) => p.project.account_id === account.id)
      .map((p) => ({ name: p.project.name, whole: p.project.whole_account, cents: p.saved_cents, provision: p.project.kind === "provision" }));
  }

  let panel: HTMLElement | undefined = $state();
  const FX_HELP = () => ({
    title: "Compte en devise",
    text: `Les montants de ce compte restent en ${account.currency}, comme sur tes relevés. Pour ton patrimoine, Thunes les convertit en euros avec le taux de référence publié par la Banque centrale européenne chaque jour ouvré vers 16 h : la valeur du jour au dernier taux, chaque opération au taux de sa date. L'effet de change est ce que la variation du cours a fait gagner ou perdre en euros, à montant en devise égal.`,
    example: "1 000 $ quand 1 € = 1,25 $ valent 800 €. Si l'euro baisse à 1,00 $, les mêmes 1 000 $ valent 1 000 € : +200 € d'effet de change.",
    source: "ecb_rates" as const,
  });
  async function retryFx() {
    await api.fxRefresh(true).catch(() => {});
    await load(false);
    onChanged();
  }
  async function load(resetInputs = true) {
    if (resetInputs) loadClause().catch(() => {});
    loadProjects().catch(() => (projects = []));
    if (isForeign(account.currency))
      api.fxSummary().then((sum) => {
        const e = sum.exposures.find((x) => x.currency === account.currency);
        fxInfo = e?.accounts.find((a) => a.account_id === account.id) ?? null;
        fxRate = e?.rate && e.rate_date ? { rate: e.rate, date: e.rate_date } : null;
      }).catch(() => (fxInfo = null));
    else fxInfo = null;
    [valuations, dm, hist] = await Promise.all([
      api.listValuations(account.id),
      api.accountDismemberment(account.id),
      api.accountHistory(account.id).catch(() => null),
    ]);
    loadReco();
    hasDonation = dm ? (await api.transmissionReport()).donations.some((d) => d.account_id === account.id) : true;
    if (!resetInputs) return;
    coupleUnion = await api.coupleUnion().catch(() => null);
    if (showMeta || account.kind === "compte_courant") meta = await api.accountMeta(account.id);
    loadFee();
    investedTouched = false;
    prefillInvested();
    await focusRequested();
  }

  /** Arriving from a warning: cursor in the relevant field, highlighted for a moment. */
  async function focusRequested() {
    const f = navState.focusField;
    if (!f) return;
    navState.focusField = null;
    if (f === "deposit" && showInvested) mode = "deposit";
    if (f === "value" || f === "invested") mode = "value";
    if (["value", "invested", "deposit"].includes(f)) updateOpen = true;
    if (["fee", "opened", "interest_rate"].includes(f)) metaOpen = true;
    if (f === "forecast") upcomingOpen = true;
    if (f === "history") historyOpen = true;
    if (f.startsWith("reconcile:")) {
      historyOpen = true;
      historyTab = "soldes";
      recoMonth = f.slice("reconcile:".length);
      return;
    }
    await tick();
    const el = panel?.querySelector<HTMLElement>(`[data-field="${f}"]`);
    if (!el) return;
    el.scrollIntoView({ block: "center" });
    el.focus();
    el.classList.add("flash");
    setTimeout(() => el.classList.remove("flash"), 1800);
  }

  const euros = (c: number | null) => (c !== null ? (c / 100).toFixed(2).replace(".", ",") : "");
  /** Suggested total deposited: the one known at the chosen date (a running total only changes with a deposit). */
  function prefillInvested() {
    if (!investedTouched) newInvested = euros(investedAt(valuations, newDate));
  }

  /** Last known running total of deposits (valuations are sorted newest to oldest). */
  function lastInvested(): number | null {
    return valuations.find((v) => v.invested_cents !== null)?.invested_cents ?? null;
  }

  const showInvested = $derived(INVESTMENT_KINDS.includes(account.kind));
  const gain = $derived.by(() => {
    const inv = lastInvested();
    const cur = valuations[0]?.value_cents;
    if (inv === null || cur === undefined) return null;
    const on = valuations.find((v) => v.invested_cents !== null)!.date;
    // Total deposited older than 3 months: recent deposits would look like gains.
    const stale = (Date.parse(valuations[0].date) - Date.parse(on)) / 86_400_000 > 92;
    return { delta: cur - inv, pct: inv > 0 ? (cur - inv) / inv : null, inv, on, stale };
  });

  // After a sync or an edit, `account` is a new object for the same account:
  // re-read the values, but only reset the fields when switching accounts
  // (otherwise in-progress input was wiped).
  let loadedId: number | null = null;
  $effect(() => {
    const changed = account.id !== loadedId;
    loadedId = account.id;
    if (changed) confirmDelete = false;
    untrack(() => load(changed));
  });

  const feeText = $derived(fee && fee.source !== "saisi" ? (fee.rate * 100).toLocaleString("fr-FR", { maximumFractionDigits: 2 }) : null);
  const feeChecks = $derived(checkFee(meta.annual_fee != null ? meta.annual_fee * 100 : null));
  const addChecks = $derived.by(() => {
    if (!newValue.trim()) return [];
    const prev = valuations.find((v) => v.date <= newDate) ?? valuations[0];
    return checkValuation({
      kind: account.kind,
      date: newDate,
      today: today(),
      value: parseEuros(newValue),
      invested: showInvested && newInvested.trim() ? parseEuros(newInvested) : null,
      previous: prev ? Math.abs(prev.value_cents) : null,
      openedOn: meta.opened_on,
    });
  });
  const trendChecks = $derived.by(() => {
    const inv = showInvested && mode === "value" && newInvested.trim() ? parseEuros(newInvested) : null;
    if (inv === null) return [];
    return checkInvestedTrend({ invested: inv, ...investedNeighbours(valuations, newDate) });
  });
  const depositChecks = $derived.by(() => {
    const out = checkValuation({
      kind: account.kind,
      date: newDate,
      today: today(),
      value: depositValueKnown && newValue.trim() ? parseEuros(newValue) : null,
      invested: null,
      openedOn: meta.opened_on,
    });
    const amount = depositAmount.trim() ? parseEuros(depositAmount) : null;
    if (depositAmount.trim() && (amount === null || amount <= 0))
      out.push({ level: "block", message: "Montant invalide : écris par exemple 200 ou 1 500,50." });
    else if (amount !== null && depositTotal)
      out.push(...checkDeposit({ kind: account.kind, amount, total: depositTotal.total, largest: largestDeposit(valuations) }));
    return out;
  });
  /** Confirmation message after a deposit is saved. */
  let depositDone = $state("");
  /** What the total deposited will become after this deposit. */
  const depositTotal = $derived.by(() => {
    const amount = depositAmount.trim() ? parseEuros(depositAmount) : null;
    if (amount === null || amount <= 0) return null;
    const later = valuations.filter((v) => v.date > newDate && v.invested_cents !== null).length;
    return { total: (investedAt(valuations, newDate) ?? 0) + amount, later };
  });

  // History: the day's deposit entered instead of the running total.
  const drop = $derived(showInvested ? firstDrop(valuations) : null);
  // An anomaly in the total deposited opens the history, where it is fixed.
  $effect(() => {
    if (drop) historyOpen = true;
  });
  const historySummary = $derived(
    drop
      ? "⚠ total versé à corriger"
      : reco?.to_review.length
        ? `⚠ ${reco.to_review.length} mois rapproché${reco.to_review.length > 1 ? "s" : ""} à revoir`
      : hist?.mismatches.length
        ? `⚠ ${hist.mismatches.length} solde${hist.mismatches.length > 1 ? "s" : ""} à vérifier`
        : hist?.months.length
          ? `${hist.months.length} mois${hist.movements.length ? ` · ${hist.movements.length} ${movementNoun(hist.movements.length)}` : ""}`
          : valuations.length
            ? `${valuations.length} valeur${valuations.length > 1 ? "s" : ""} · dernière le ${date(valuations[0].date)}`
            : "aucune valeur",
  );

  // History in two separate views: the balance (one per month) and the movements.
  let historyTab = $state<"soldes" | "mouvements">("soldes");
  /** The saved values one by one, to fix or delete one. */
  let showStored = $state(false);
  const MOVEMENTS_SHOWN = 30;
  const movementsTitle = $derived(hist?.deposits ? "Versements" : "Opérations");
  function movementNoun(n: number) {
    return hist?.deposits ? (n > 1 ? "versements et retraits" : "versement") : n > 1 ? "opérations" : "opération";
  }
  const ORIGIN_LABELS: Record<HistoryOrigin, string> = {
    saisi: "saisi",
    synchro: "synchro",
    releve: "relevé",
    calcule: "calculé",
    estime: "estimé",
    cours: "cours du jour",
    crypto: "historique crypto",
    marche: "estimation",
  };
  const ORIGIN_HELP: Record<HistoryOrigin, string> = {
    saisi: "Valeur que tu as saisie.",
    synchro: "Solde lu auprès de ta banque à la synchronisation.",
    releve: "Solde repris d'un relevé importé.",
    calcule: "Solde recalculé par Thunes à partir du solde connu le plus proche et des opérations entre les deux.",
    estime: "Valeur estimée d'après tes versements (valeur du jour inconnue).",
    cours: "Valeur de tes lignes au cours du jour.",
    crypto: "Reconstitué à partir de l'historique de tes transactions crypto.",
    marche: "Prix d'achat ou estimation de marché.",
  };
  /** Human-readable source of a saved value. */
  function storedOrigin(source: string): string {
    const map: Record<string, HistoryOrigin> = {
      banque: "synchro", coinbase: "synchro", binance: "synchro", import: "releve", historique: "calcule",
      versement: "estime", lignes: "cours", crypto_historique: "crypto", achat: "marche", estimation: "marche",
    };
    return ORIGIN_LABELS[map[source] ?? "saisi"];
  }
  const monthFmt = new Intl.DateTimeFormat("fr-FR", { month: "long", year: "numeric" });
  const monthLabel = (m: string) => monthFmt.format(new Date(`${m}-01T00:00:00`));
  const isMonthEnd = (iso: string) => new Date(`${iso}T00:00:00`).getDate() === new Date(+iso.slice(0, 4), +iso.slice(5, 7), 0).getDate();
  const mismatchOf = (id: number) => hist?.mismatches.find((m) => m.valuation_id === id) ?? null;
  /** A deposit is edited on its history row. */
  function editMovement(m: HistoryMovement) {
    const v = m.valuation_id !== null ? valuations.find((x) => x.id === m.valuation_id) : undefined;
    if (!v) return;
    showStored = true;
    historyTab = "soldes";
    startEdit(v);
  }
  const repair = $derived(drop ? cumulatePreview(valuations) : []);
  let repairing = $state(false);
  async function cumulate() {
    repairing = true;
    try {
      await api.cumulateInvested(account.id);
      await load(false);
      onChanged();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      repairing = false;
    }
  }

  // Edit a history row.
  let editId = $state<number | null>(null);
  let editDate = $state("");
  let editValue = $state("");
  let editUnknown = $state(false);
  let editInvested = $state("");
  let editError = $state("");
  function startEdit(v: Valuation) {
    editId = v.id;
    editDate = v.date;
    editUnknown = isEstimated(v);
    editValue = editUnknown ? "" : euros(Math.abs(v.value_cents));
    editInvested = euros(v.invested_cents);
    editError = "";
  }
  const editChecks = $derived.by(() => {
    if (editId === null) return [];
    const inv = showInvested && editInvested.trim() ? parseEuros(editInvested) : null;
    return [
      ...checkValuation({
        kind: account.kind,
        date: editDate,
        today: today(),
        value: !editUnknown && editValue.trim() ? parseEuros(editValue) : null,
        invested: inv,
        openedOn: meta.opened_on,
      }),
      ...(inv !== null ? checkInvestedTrend({ invested: inv, ...investedNeighbours(valuations, editDate, editId) }) : []),
    ];
  });
  async function saveEdit(e: SubmitEvent) {
    e.preventDefault();
    if (editId === null || editChecks.some((c) => c.level === "block")) return;
    editError = "";
    let value: number | null = null;
    if (!editUnknown) {
      value = parseEuros(editValue);
      if (value === null) return void (editError = "Valeur invalide : écris par exemple 12 345,67.");
      if (isDebt(account.kind)) value = -Math.abs(value);
    }
    let invested: number | null = null;
    if (showInvested && editInvested.trim()) {
      invested = parseEuros(editInvested);
      if (invested === null) return void (editError = "Total versé invalide : écris par exemple 10 000.");
    }
    try {
      await api.updateValuation(editId, editDate, value, invested);
      editId = null;
      await load(false);
      onChanged();
    } catch (err) {
      editError = errorMessage(err);
    }
  }
  /** Accounts for which transactions make sense (bank flows). */
  const hasOps = $derived(!!account.link_id || ["compte_courant", "livret_a", "ldds", "lep", "livret_jeune", "autre_livret", "cel"].includes(account.kind));
  /** Reconciliation makes sense for a transaction-based account whose balance derives from them. */
  const reconcilable = $derived(hasOps && !!hist?.from_operations);
  function loadReco() {
    if (!reconcilable) return void (reco = null);
    api.reconcileOverview(account.id).then((o) => (reco = o)).catch(() => (reco = null));
  }
  const recoStatus = (m: string): ReconcileStatus | null => reco?.months.find((x) => x.month === m)?.status ?? null;
  const RECO_CHIP: Record<ReconcileStatus, string> = { a_rapprocher: "", en_cours: "en cours", rapproche: "✓ rapproché", a_revoir: "⚠ à revoir" };
  function toggleReco(m: string) {
    recoMonth = recoMonth === m ? null : m;
  }
  /** The last completed month: the one whose statement just arrived. */
  const lastMonth = (() => {
    const d = new Date();
    d.setDate(1);
    d.setMonth(d.getMonth() - 1);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
  })();
  const lastMonthLabel = new Date(lastMonth + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "long" });
  /** Bridge link at the top of the page: opens the month's reconciliation under « Solde mois par mois ». */
  async function openReco(m: string) {
    historyOpen = true;
    historyTab = "soldes";
    recoMonth = m;
    await tick();
    panel?.querySelector(`[aria-label^="Rapprocher"]`)?.scrollIntoView({ block: "start", behavior: "smooth" });
  }

  async function addDeposit(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    if (depositChecks.some((c) => c.level === "block")) return;
    const amount = parseEuros(depositAmount);
    if (amount === null || amount <= 0) return void (error = "Montant invalide : écris par exemple 200.");
    let value: number | null = null;
    if (depositValueKnown) {
      value = parseEuros(newValue);
      if (value === null) return void (error = "Valeur invalide : écris par exemple 12 345,67, ou coche « Je ne sais pas ».");
    }
    try {
      await api.addDeposit(account.id, newDate, amount, value);
      const total = depositTotal?.total;
      depositDone = `✓ Versement de ${money0(amount)} ajouté${total ? ` : total versé ${money0(total)}` : ""}.`;
      setTimeout(() => (depositDone = ""), 6000);
      depositAmount = "";
      newValue = "";
      await load(false);
      investedTouched = false;
      prefillInvested();
      onChanged();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  async function add(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    if (trendChecks.length && !confirmTrend) return void (confirmTrend = true);
    if (addChecks.some((c) => c.level === "block")) return;
    let cents = parseEuros(newValue);
    if (cents === null) {
      error = "Valeur invalide : écris par exemple 12 345,67.";
      return;
    }
    // A debt is entered as a positive amount (outstanding balance) but counts as negative.
    if (isDebt(account.kind)) cents = -Math.abs(cents);
    let invested: number | null = null;
    if (showInvested && newInvested.trim()) {
      invested = parseEuros(newInvested);
      if (invested === null) {
        error = "Total versé invalide : écris par exemple 10 000.";
        return;
      }
    }
    try {
      await api.setValuation(account.id, newDate, cents, invested);
      newValue = "";
      confirmTrend = false;
      await load(false);
      investedTouched = false;
      prefillInvested();
      onChanged();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  /** Row whose deletion awaits confirmation (second click). */
  let removing = $state<number | null>(null);
  let removingTimer: ReturnType<typeof setTimeout> | undefined;
  async function remove(id: number) {
    if (removing !== id) {
      removing = id;
      clearTimeout(removingTimer);
      removingTimer = setTimeout(() => (removing = null), 5000);
      return;
    }
    removing = null;
    try {
      await api.deleteValuation(id);
      await load();
      onChanged();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  async function deleteAccount() {
    await api.deleteAccount(account.id);
    onChanged();
    onClose();
  }

  const color = $derived(cssVar(categoryColorVar(KIND_CATEGORY[account.kind])));

  /** Balance curve: the history engine's one, otherwise the saved values. */
  const chartPoints = $derived(
    hist?.points.length
      ? hist.points.map((p) => ({ date: p.date, value: p.value_cents, invested: p.invested_cents, estimated: p.origin === "estime" }))
      : [...valuations].reverse().map((v) => ({ date: v.date, value: v.value_cents, invested: v.invested_cents, estimated: isEstimated(v) })),
  );
  const showInvestedLine = $derived(showInvested && account.kind !== "crypto" && chartPoints.some((p) => p.invested !== null));
  const option = $derived.by(() => {
    const pts = chartPoints;
    const muted = cssVar("var(--text-muted)");
    return {
      animation: false,
      grid: { left: 8, right: 8, top: 8, bottom: 8, containLabel: false },
      tooltip: {
        trigger: "axis",
        backgroundColor: cssVar("var(--surface-2)"),
        borderColor: cssVar("var(--border)"),
        textStyle: { color: cssVar("var(--text-primary)") },
        valueFormatter: (v: number) => money(v * 100),
        formatter: (ps: { data: unknown; value: [string, number]; seriesIndex: number }[]) => {
          const p = ps.find((x) => x.seriesIndex === 0) ?? ps[0];
          const est = !Array.isArray(p.data);
          const inv = ps.find((x) => x.seriesIndex === 1);
          return `${date(p.value[0])}<br/>${est ? "≈ " : ""}${money(p.value[1] * 100)}${est ? " (estimée)" : ""}${
            inv ? `<br/><span style="color:${muted}">Total versé ${money(inv.value[1] * 100)}</span>` : ""
          }`;
        },
      },
      xAxis: { type: "time", show: false },
      yAxis: { type: "value", show: false, scale: true },
      series: [
        {
          type: "line",
          // Transaction-based account: the balance changes in steps, on the day of each transaction.
          step: hist?.from_operations || !showInvested ? "end" : false,
          showSymbol: pts.length < 30,
          symbolSize: 8,
          lineStyle: { width: 2, color },
          itemStyle: { color },
          areaStyle: { color, opacity: 0.12 },
          data: pts.map((p) =>
            p.estimated ? { value: [p.date, p.value / 100], symbol: "emptyCircle", itemStyle: { opacity: 0.7 } } : [p.date, p.value / 100],
          ),
        },
        ...(showInvestedLine
          ? [
              {
                type: "line",
                name: "Total versé",
                step: "end",
                showSymbol: false,
                lineStyle: { width: 1.5, type: "dashed", color: muted },
                itemStyle: { color: muted },
                data: pts.filter((p) => p.invested !== null).map((p) => [p.date, p.invested! / 100]),
              },
            ]
          : []),
      ],
    };
  });
</script>

<aside class="panel" bind:this={panel} use:sidePanel={onClose} aria-label={account.name}>
  <header>
    <div>
      <div class="kind">
        <span class="dot" style:background={categoryColorVar(KIND_CATEGORY[account.kind])}></span>
        {KIND_LABELS[account.kind]}{account.institution ? ` · ${account.institution}` : ""}
        {#if account.link_id}<span class="chip" title="Mis à jour automatiquement par la synchro">⟳ synchronisé</span>{/if}
      </div>
      <h2>{account.name}</h2>
      <div class="value num">{valuations[0] ? `${isEstimated(valuations[0]) ? "≈ " : ""}${money(valuations[0].value_cents)}` : "—"}</div>
      {#if foreign}
        <div class="fx small-note">
          {#if fxInfo?.eur_cents != null}
            <span class="num">≈ {money0Eur(fxInfo.eur_cents)}</span>
            {#if fxRate}<span class="muted"> · 1 € = {fxRate.rate.toLocaleString("fr-FR", { maximumFractionDigits: 4 })} {account.currency} (taux BCE du {date(fxRate.date)})</span>{/if}
            <Help entry={FX_HELP()} label="Conversion en euros" />
          {:else if valuations[0]}
            <span class="warn-text">Taux de change BCE pas encore téléchargé : ce compte compte pour 0 € dans ton patrimoine.</span>
            <button class="btn ghost small" onclick={retryFx}>Réessayer</button>
          {/if}
          {#if fxInfo?.effect_12m && fxInfo.effect_12m.cents !== 0}
            <div class="num" class:up={fxInfo.effect_12m.cents > 0} class:down={fxInfo.effect_12m.cents < 0}>
              Effet de change depuis le {date(fxInfo.effect_12m.from)} : {signedEur(fxInfo.effect_12m.cents)}
              <span class="muted">({account.currency} {fxInfo.effect_12m.currency_change >= 0 ? "en hausse" : "en baisse"} de {percent(Math.abs(fxInfo.effect_12m.currency_change)).replace(/^[+−-]/, "")} face à l'euro)</span>
            </div>
          {/if}
        </div>
      {/if}
      {#if fc}
        <div class="balances">
          <div><span class="muted">Fin du mois <Help entry={FORECAST_HELP.balances} /></span><b class="num" class:down={fc.end_of_month_cents < 0}>{money0(fc.end_of_month_cents)}</b><span class="muted">{fc.habits === "rares" || fc.habits === "exclues" ? "avec les opérations prévues" : "avec les opérations prévues et tes dépenses courantes"}</span></div>
          <div><span class="muted">Au plus bas</span><b class="num" class:down={fc.lowest_cents < 0}>{money0(fc.lowest_cents)}</b><span class="muted">le {dayShort(fc.lowest_date)}, sur les 30 prochains jours</span></div>
        </div>
        {#if fc.overdraft}<div class="stale small-note">⚠ Découvert probable le {dayShort(fc.overdraft.date)} : un virement de {money0(fc.overdraft.top_up_cents)} l'éviterait.{fc.overdraft.note ? ` ${fc.overdraft.note}` : ""}
          {#if fc.overdraft.note}<button class="bridge" onclick={() => { onClose(); go("budget", "commun"); }}>Compte commun</button>{/if}</div>{/if}
      {/if}
      {#if reconcilable}
        <div class="small-note">
          {#if recoStatus(lastMonth) === "rapproche"}<span class="muted">✓ {lastMonthLabel} rapproché avec ton relevé.</span>
          {:else}<button class="bridge" onclick={() => openReco(lastMonth)}>Rapprocher {lastMonthLabel} avec mon relevé</button>{/if}
        </div>
      {/if}
      {#if gain}
        <div class="gain num" class:up={gain.delta > 0} class:down={gain.delta < 0}>
          {signedMoney(gain.delta)}{gain.pct !== null ? ` (${percent(gain.pct)})` : ""}
          <span class="muted">sur {money0(gain.inv)} {account.kind === "crypto" ? "de prix de revient" : "versés"}</span>
        </div>
      {/if}
      {#if valuations[0] && isEstimated(valuations[0])}
        <div class="stale small-note">Valeur estimée d'après tes versements : saisis la valeur d'aujourd'hui pour un chiffre juste.</div>
      {:else if gain?.stale}
        <div class="stale small-note">⚠ Total versé du {date(gain.on)} : mets-le à jour pour une plus-value juste.</div>
      {/if}
    </div>
    <button class="btn ghost" onclick={onClose} aria-label="Fermer">✕</button>
  </header>

  {#if chartPoints.length > 1}
    <Chart {option} height="140px" />
    {#if showInvestedLine}<p class="legend muted"><span class="swatch" style:background={color}></span>Valeur <span class="swatch dashed"></span>Total versé</p>{/if}
  {/if}

  {#if fc}
    <SheetSection title="Opérations à venir" id="upcoming" collapsible bind:open={upcomingOpen} summary={upcoming.length ? `${upcoming.length} d'ici le ${dayShort(upcoming[upcoming.length - 1].date)}` : "aucune"}>
      {#if upcoming.length}
        <table class="upcoming">
          <tbody>
            {#each upcoming.slice(0, 8) as e, i (i)}
              <tr>
                <td class="muted nowrap">{dayShort(e.due)}{e.late ? " (en retard)" : e.due < e.date ? " (pas encore passée)" : ""}</td>
                <td>{e.label}</td>
                <td class="num right" class:up={e.amount_cents > 0}>{signedMoney(e.amount_cents)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {:else}
        <p class="muted small-note">Aucune opération attendue d'ici le {forecast?.horizon_end ? dayShort(forecast.horizon_end) : "mois prochain"}.</p>
      {/if}
      <button class="bridge" onclick={() => { onClose(); go("budget", "permanentes"); }}>Mes opérations permanentes</button>
      <label class="field">
        <span>Prévision et alerte <Help entry={FORECAST_HELP.mode} /></span>
        <select class="input" data-field="forecast" value={meta.forecast ?? "auto"}
          onchange={(e) => { meta.forecast = e.currentTarget.value as ForecastMode; saveMeta(); }}>
          {#each FORECAST_MODES as [value, label] (value)}<option {value}>{label}</option>{/each}
        </select>
      </label>
      {#if fc.habits === "rares"}<p class="muted small-note">Compte peu utilisé : tes achats passés ne sont pas prolongés dans la prévision.</p>{/if}
    </SheetSection>
  {/if}

  {#if account.kind === "crypto"}
    <SheetSection title="Portefeuille crypto">
      <p class="muted small-note">Coinbase, Binance et tes portefeuilles forment un seul portefeuille, pour les plus-values comme pour l'impôt.</p>
      <div class="bridge-actions">
        <button class="btn small" onclick={() => openCrypto("positions")}>Mes cryptos</button>
        <button class="btn ghost small" onclick={() => openCrypto("historique")}>Historique</button>
        <button class="btn ghost small" onclick={() => openCrypto("impots")}>Déclarer</button>
      </div>
    </SheetSection>
  {/if}

  {#if POSITION_KINDS.includes(account.kind) && hasLines}
    <!-- Account tracked through its holdings: they take precedence over manual value entry. -->
    <Positions {account} onChanged={() => { load(false); onChanged(); }} onLines={onLines} />
  {/if}

  <SheetSection title={updateTitle} id="update-lines" collapsible={hasLines} bind:open={updateOpen}>
    {#if showInvested}
      <Seg label="Que veux-tu noter ?" value={mode} onchange={(m) => { mode = m; modeTouched = true; }}
        options={modeOrder.map((m) => ({ value: m, label: m === "deposit" ? "J'ai fait un versement" : hasLines ? "Corriger la valeur" : "Mettre à jour la valeur" }))} />
    {/if}

    {#if showInvested && mode === "deposit"}
      <form class="add with-invested" onsubmit={addDeposit}>
        <div class="add-grid">
          <label class="field">
            <span>Date <Help topic="valuation.date" /></span>
            <DateField bind:value={newDate} max={today()} />
          </label>
          <label class="field">
            <span>Montant versé <Help topic="deposit.amount" /></span>
            <span class="money" data-cur={curSuffix}><input class="input" data-field="deposit" bind:value={depositAmount} inputmode="decimal" placeholder="200" /></span>
          </label>
          <div class="field">
            <span>Valeur du jour <Help topic="deposit.value" /></span>
            {#if depositValueKnown}
              <span class="money" data-cur={curSuffix}><input class="input" bind:value={newValue} inputmode="decimal" aria-label="Valeur du compte ce jour-là" /></span>
            {/if}
            <label class="check"><input type="checkbox" checked={!depositValueKnown} onchange={(e) => (depositValueKnown = !e.currentTarget.checked)} /> Je ne sais pas</label>
          </div>
        </div>
        {#each depositChecks as c}<small class={c.level === "block" ? "field-error" : "field-warn"}>{c.message}</small>{/each}
        {#if depositDone}<p class="field-ok" role="status">{depositDone}</p>{/if}
        {#if depositTotal}
          <p class="small-note">
            Total versé au {date(newDate)} : <b class="num">{money(depositTotal.total)}</b>{#if depositTotal.later}, et les {depositTotal.later > 1 ? `${depositTotal.later} lignes suivantes augmentent` : "ligne suivante augmente"} d'autant{/if}.
            {#if !depositValueKnown}<span class="muted">La valeur de ce jour-là sera estimée (≈).</span>{/if}
          </p>
        {/if}
        <button class="btn primary" disabled={!depositAmount.trim() || (depositValueKnown && !newValue.trim())}>Ajouter ce versement</button>
      </form>
    {:else}
      <form class="add" class:with-invested={showInvested} onsubmit={add}>
        <div class="add-grid">
          <label class="field">
            <span>Date <Help topic="valuation.date" /></span>
            <DateField bind:value={newDate} max={today()} onchange={prefillInvested} />
          </label>
          <label class="field">
            <span>{isDebt(account.kind) ? "Restant dû" : showInvested ? "Valeur totale" : "Valeur"} <Help topic="account.value" ctx={{ kind: account.kind, institution: account.institution }} /></span>
            <span class="money" data-cur={curSuffix}><input class="input" data-field="value" bind:value={newValue} inputmode="decimal" /></span>
          </label>
          {#if showInvested}
            <label class="field">
              <span>Total versé <Help topic="account.invested" ctx={{ kind: account.kind, institution: account.institution }} /></span>
              <span class="money" data-cur={curSuffix}><input class="input" data-field="invested" bind:value={newInvested} inputmode="decimal"
                oninput={() => { investedTouched = true; confirmTrend = false; }} /></span>
            </label>
          {/if}
        </div>
        {#each [...addChecks, ...trendChecks] as c}<small class={c.level === "block" ? "field-error" : "field-warn"}>{c.message}</small>{/each}
        {#if hasLines}
          <p class="muted small-note">Une valeur saisie pour aujourd'hui remplace celle calculée avec les cours.</p>
        {/if}
        <button class="btn primary" disabled={!newValue.trim()}>{confirmTrend ? "Enregistrer quand même (retrait)" : "Ajouter cette valeur"}</button>
      </form>
    {/if}
    {#if error}<p class="error">{error}</p>{/if}
  </SheetSection>

  {#if POSITION_KINDS.includes(account.kind) && !hasLines}
    <Positions {account} onChanged={() => { load(false); onChanged(); }} onLines={onLines} />
  {/if}

  {#if dm}
    <div class="card-wrap"><Dismemberment {dm} fullValueCents={valuations[0]?.value_cents ?? 0} accountId={account.id} {hasDonation} /></div>
  {/if}

  {#if hasClause && clause !== null}
    <SheetSection title="Bénéficiaires" tone={clause ? "default" : "warn"}>
      <p class="small-note">{clause || "Aucun bénéficiaire désigné : le capital rejoindrait la succession."}</p>
      <button class="bridge start" onclick={() => { openLifeClause(account.id); onClose(); }}>
        {clause ? "Clause et fiscalité au décès" : "Désigner les bénéficiaires"}
      </button>
    </SheetSection>
  {/if}

  {#if projects.length}
    <SheetSection title="Projets">
      {#each projects as p}
        <p class="small-note">{p.provision ? `${money0(p.cents)} dans l'enveloppe « ${p.name} »` : p.whole ? `Compte dédié au projet « ${p.name} »` : `${money0(p.cents)} réservés au projet « ${p.name} »`}</p>
      {/each}
      <button class="bridge start" onclick={() => { go("objectifs", "plan"); onClose(); }}>Voir mes projets</button>
    </SheetSection>
  {/if}

  {#if showMeta}
    <SheetSection title="Caractéristiques" id="meta" collapsible bind:open={metaOpen} summary={metaSummary}>
      <div class="add-grid">
        {#if showFee}
          <label class="field">
            <span>Frais annuels <Help topic="account.fee" ctx={{ kind: account.kind, institution: account.institution, fee }} /></span>
            <span class="pct"><input class="input num" data-field="fee" inputmode="decimal" placeholder={feeText ? `${feeText} estimés` : "estimés"}
              value={meta.annual_fee != null ? pctText(meta.annual_fee) : ""}
              onchange={(e) => setRate("annual_fee", e.currentTarget.value)} /><em>%</em></span>
          </label>
        {/if}
        {#if showOpened}
          <label class="field">
            <span>Ouvert le <Help topic="account.opened" /></span>
            <DateField data-field="opened" max={today()} value={meta.opened_on}
              onchange={(v) => { meta.opened_on = v || null; saveMeta(); }} />
          </label>
        {/if}
        {#if showRate}
          <label class="field">
            <span>Taux d'intérêt <Help topic="account.interest_rate" ctx={{ kind: account.kind }} /></span>
            <span class="pct"><input class="input num" data-field="interest_rate" inputmode="decimal"
              placeholder={account.kind === "pel" ? "selon l'ouverture" : account.kind === "livret_jeune" ? "Livret A" : "1 % supposé"}
              value={meta.interest_rate != null ? pctText(meta.interest_rate) : ""}
              onchange={(e) => setRate("interest_rate", e.currentTarget.value)} /><em>%</em></span>
          </label>
        {/if}
        {#if showAbroad}
          <label class="field">
            <span>{account.kind === "assurance_vie" ? "Contrat" : "Compte"} à l'étranger <Help topic="account.held_abroad" /></span>
            <select class="input" data-field="held_abroad" value={meta.held_abroad == null ? "" : meta.held_abroad ? "oui" : "non"}
              onchange={(e) => { const v = e.currentTarget.value; meta.held_abroad = v ? v === "oui" : null; saveMeta(); }}>
              <option value="">Deviné d'après l'établissement</option>
              <option value="oui">Oui</option>
              <option value="non">Non</option>
            </select>
          </label>
        {/if}
      </div>
      {#if account.kind === "pel" && !meta.opened_on}<small class="field-warn">Sans date d'ouverture, le taux{meta.interest_rate == null ? " (celui d'un PEL ouvert aujourd'hui)" : ""} et l'impôt (30 %) sont supposés : ils peuvent être faux.</small>{/if}
      {#if showOwn}
        <label class="check">
          <input type="checkbox" data-field="own_property" checked={!!meta.own_property}
            onchange={(e) => { meta.own_property = e.currentTarget.checked; saveMeta(); }} />
          Bien propre (déjà à toi avant le mariage, ou reçu par donation ou héritage)
          <Help entry={ESTATE_HELP.own_property} />
        </label>
      {/if}
      {#if account.kind === "per"}
        <label class="check">
          <input type="checkbox" data-field="securities_per" checked={!!meta.securities_per}
            onchange={async (e) => { meta.securities_per = e.currentTarget.checked; await saveMeta(); loadClause(); }} />
          PER compte-titres (banque ou courtier), sans clause bénéficiaire
          <Help entry={ESTATE_HELP.securities_per} />
        </label>
      {/if}
      {#each feeChecks as c}<small class={c.level === "block" ? "field-error" : "field-warn"}>{c.message}</small>{/each}
      {#if showFee && meta.annual_fee == null && fee && feeText}
        <p class="suggest">Laissé vide : Thunes retient {feeText} %/an ({fee.label}), le même chiffre dans Mes comptes et les projections.</p>
      {/if}
      {#if showOpened && OPENED_HELP[account.kind]}<p class="muted small-note">{OPENED_HELP[account.kind]}</p>{/if}
      {#if feeCost}
        {@const c = feeCost}
        <div class="fee-cost">
          <h4>Ce que ces frais te coûtent</h4>
          <p class="small-note">
            Laissés placés à {pctText(c.gross_return)} %/an avant frais, sans nouveau versement, tes {money0(c.value_cents)} perdent
            <b>{money0(costAt(c, 10))}</b> en 10 ans, <b>{money0(costAt(c, 20))}</b> en 20 ans et <b>{money0(costAt(c, 30))}</b> en 30 ans
            à cause de {pctText(c.rate)} %/an de frais, gains perdus compris.
          </p>
          <Chart option={feeCostOption} height="180px" />
          <p class="muted small-note">Rendement avant frais : l'hypothèse par défaut des projections pour ce type de compte. Pour comparer avec tes versements, ouvre <button class="bridge" onclick={() => { go("objectifs", "projections"); onClose(); }}>Projections</button>.</p>
        </div>
      {/if}
    </SheetSection>
  {/if}

  <SheetSection title="Historique" id="history" collapsible bind:open={historyOpen} summary={historySummary} tone={drop ? "warn" : "default"}>
    {#if drop}
      <div class="drop">
        <p>
          <b>Le total versé baisse le {date(drop.at.date)}</b> ({money(drop.at.invested_cents!)} après {money(drop.before.invested_cents!)} le {date(drop.before.date)}).
          Il doit être le cumul de tous tes versements depuis l'ouverture. Si tu as saisi le versement du jour, Thunes peut tout additionner.
        </p>
        {#if repair.length}
          <p class="muted small-note">
            Par exemple, le {date(repair[0].v.date)} passera de {money(repair[0].from)} à {money(repair[0].to)}{repair.length > 1 ? ` (${repair.length} lignes corrigées)` : ""}. Pour un retrait, corrige plutôt la ligne à la main.
          </p>
        {/if}
        <button class="btn small" data-field="history" disabled={repairing} onclick={cumulate}>Additionner mes versements</button>
      </div>
    {/if}
    {#if hist && hist.movements.length}
      <Tabs label="Que veux-tu voir ?" bind:value={historyTab}
        tabs={[{ value: "soldes", label: "Solde mois par mois" }, { value: "mouvements", label: movementsTitle, badge: hist.movements.length }]} />
    {/if}
    {#if hist && historyTab === "mouvements" && hist.movements.length}
      <div class="list">
        <div class="list-head muted"><span>Date · libellé</span><span>Montant</span></div>
        {#each hist.movements.slice(0, MOVEMENTS_SHOWN) as m, i (i)}
          {#if m.valuation_id !== null}
            <button type="button" class="item mv" onclick={() => editMovement(m)} title="Modifier cette ligne de l'historique">
              <span class="mv-label"><span class="muted nowrap">{date(m.date)}</span> {m.label}</span>
              <span class="num" class:up={m.amount_cents > 0} class:down={m.amount_cents < 0}>{signedMoney(m.amount_cents)}</span>
            </button>
          {:else}
            <div class="item mv">
              <span class="mv-label"><span class="muted nowrap">{date(m.date)}</span> {m.label}</span>
              <span class="num" class:up={m.amount_cents > 0} class:down={m.amount_cents < 0}>{signedMoney(m.amount_cents)}</span>
            </div>
          {/if}
        {/each}
      </div>
      {#if hist.deposits}
        <p class="muted small-note">Déduits des hausses et baisses du total versé. Clique sur une ligne pour la corriger.</p>
      {:else}
        <button class="bridge start" onclick={() => { openOperations({ accountIds: [account.id] }); onClose(); }}>
          {hist.movements.length > MOVEMENTS_SHOWN ? `Voir les ${hist.movements.length} opérations` : "Voir dans Opérations"} (catégories, notes, recherche)
        </button>
      {/if}
    {:else}
      {#if hist?.mismatches.length}
        <div class="drop">
          <p>
            <b>{hist.mismatches.length > 1 ? `${hist.mismatches.length} soldes enregistrés ne collent pas` : "Un solde enregistré ne colle pas"} avec les opérations.</b>
            Soit il manque des opérations sur la période (relevé non importé), soit ce solde est faux : supprime-le, la courbe sera recalculée d'après les opérations.
          </p>
          {#each hist.mismatches.slice(0, 3) as m (m.valuation_id)}
            <p class="muted small-note">
              Le {date(m.date)} : {money(m.stored_cents)} enregistrés, les opérations donnent {money(m.computed_cents)} depuis le solde du {date(m.reference_date)}.
            </p>
          {/each}
          {#if !showStored}<button class="btn small" onclick={() => (showStored = true)}>Voir ces valeurs</button>{/if}
        </div>
      {/if}
      {#if hist?.months.length}
        <div class="list">
          {#if reconcilable}
            <p class="muted small-note reco-intro">
              {reco?.followed ? "Clique sur un mois pour le rapprocher avec ton relevé." : "Tu tiens tes comptes au relevé près ? Clique sur un mois pour le comparer au relevé de ta banque et cocher les opérations."}
              <Help entry={RECONCILE_HELP.reconcile} />
            </p>
          {/if}
          <div class="list-head muted"><span>Mois</span><span>{showInvestedLine ? "Solde · total versé" : "Solde"}</span></div>
          {#each hist.months as m (m.month)}
            {@const rs = reconcilable ? recoStatus(m.month) : null}
            {#snippet monthRow()}
              <span class="cap">{monthLabel(m.month)}{#if rs && RECO_CHIP[rs]}<span class="chip reco-chip" class:ok={rs === "rapproche"} class:warn={rs === "a_revoir"}>{RECO_CHIP[rs]}</span>{/if}</span>
              <span class="num right">{m.origin === "estime" ? "≈ " : ""}{money(m.value_cents)}</span>
              <span class="muted small-note">{isMonthEnd(m.date) ? "" : `au ${date(m.date)} · `}{ORIGIN_LABELS[m.origin]}</span>
              <span class="small-note right">
                {#if m.change_cents}<span class="num" class:up={m.change_cents > 0} class:down={m.change_cents < 0}>{signedMoney(m.change_cents)}</span>{/if}
                {#if showInvestedLine && m.invested_cents !== null}<span class="muted num">{m.change_cents ? " · " : ""}versé {money0(m.invested_cents)}</span>{/if}
              </span>
            {/snippet}
            {#if rs}
              <button type="button" class="item month clickable" class:open={recoMonth === m.month} title="Comparer ce mois au relevé de ta banque"
                onclick={() => toggleReco(m.month)} aria-expanded={recoMonth === m.month}>{@render monthRow()}</button>
            {:else}
              <div class="item month" title={ORIGIN_HELP[m.origin]}>{@render monthRow()}</div>
            {/if}
            {#if recoMonth === m.month && rs}
              <Reconcile accountId={account.id} month={m.month} label={monthLabel(m.month)} {money} currency={curSuffix}
                onChanged={() => { load(false); onChanged(); }} onClose={() => (recoMonth = null)} />
            {/if}
          {/each}
        </div>
        {#if hist.from_operations}
          <p class="muted small-note">Soldes de fin de mois recalculés d'après les opérations, à partir du solde connu le plus proche (synchro, relevé ou saisie).</p>
        {/if}
        <button type="button" class="link start" onclick={() => (showStored = !showStored)} aria-expanded={showStored}>
          {showStored ? "Masquer les valeurs enregistrées" : `Corriger une valeur enregistrée (${valuations.length})`}
        </button>
      {/if}
      {#if showStored || !hist?.months.length}
      <div class="list">
        {#if valuations.length}
          <div class="list-head muted"><span>Date</span><span>{showInvested ? "Valeur · total versé · origine" : "Valeur · origine"}</span></div>
        {/if}
        {#each valuations as v (v.id)}
          {#if editId === v.id}
            <form class="edit" onsubmit={saveEdit}>
              <div class="add-grid" class:three={showInvested}>
                <label class="field"><span>Date</span><DateField bind:value={editDate} max={today()} /></label>
                <div class="field">
                  <span>{isDebt(account.kind) ? "Restant dû" : "Valeur"}</span>
                  {#if !editUnknown}<span class="money" data-cur={curSuffix}><input class="input" bind:value={editValue} inputmode="decimal" aria-label="Valeur" /></span>{/if}
                  {#if showInvested}
                    <label class="check"><input type="checkbox" bind:checked={editUnknown} /> Je ne sais pas</label>
                  {/if}
                </div>
                {#if showInvested}
                  <label class="field"><span>Total versé (cumul)</span><span class="money" data-cur={curSuffix}><input class="input" bind:value={editInvested} inputmode="decimal" /></span></label>
                {/if}
              </div>
              {#each editChecks as c}<small class={c.level === "block" ? "field-error" : "field-warn"}>{c.message}</small>{/each}
              {#if editError}<small class="field-error">{editError}</small>{/if}
              <div class="edit-actions">
                <button type="button" class="btn ghost small danger" onclick={() => { editId = null; remove(v.id); }}>Supprimer</button>
                <span class="grow"></span>
                <button type="button" class="btn ghost small" onclick={() => (editId = null)}>Annuler</button>
                <button class="btn primary small" disabled={!editUnknown && !editValue.trim()}>Enregistrer</button>
              </div>
            </form>
          {:else}
            <div class="item" class:estimated={isEstimated(v)}>
              <button class="row" onclick={() => startEdit(v)} title={isEstimated(v) ? "Valeur estimée par Thunes d'après tes versements. Clique pour la modifier." : "Modifier cette ligne"}>
                <span class="muted nowrap">{date(v.date)}</span>
                <span class="num">
                  {isEstimated(v) ? "≈ " : ""}{money(v.value_cents)}
                  {#if isEstimated(v)}<span class="muted small-note"> estimée</span>{/if}
                  {#if v.invested_cents !== null}<span class="muted small-note"> · versé {money0(v.invested_cents)}</span>{/if}
                  <span class="muted small-note"> · {storedOrigin(v.source)}</span>
                  {#if mismatchOf(v.id)}<span class="warn-text small-note" title="Les opérations depuis le solde du {date(mismatchOf(v.id)!.reference_date)} donnent {money(mismatchOf(v.id)!.computed_cents)}."> · ⚠ écart {signedMoney(v.value_cents - mismatchOf(v.id)!.computed_cents)}</span>{/if}
                </span>
              </button>
              {#if removing === v.id}
                <button class="btn danger small" onclick={() => remove(v.id)} title={isEstimated(v) && v.invested_cents !== null ? "Le total versé des lignes suivantes baissera d'autant." : undefined}>Supprimer ?</button>
              {:else}
                <button class="btn ghost small" onclick={() => remove(v.id)} aria-label="Supprimer la ligne du {date(v.date)}">✕</button>
              {/if}
            </div>
          {/if}
        {:else}
          <p class="muted small-note">Aucune valeur saisie pour l'instant.</p>
        {/each}
      </div>
      {/if}
    {/if}
    {#if !account.link_id}
      <button class="bridge start" onclick={openImport}>Importer un relevé</button>
    {/if}
  </SheetSection>

  <SheetSection title="Documents" id="docs" collapsible open={false} summary="relevés, contrats, avis…">
    <DocumentList accountId={account.id} compact />
  </SheetSection>

  {#if hasOps && !hist?.movements.length}
    <nav class="bridges" aria-label="Aller plus loin">
      <button class="bridge" onclick={() => { openOperations({ accountIds: [account.id] }); onClose(); }}>Voir ses opérations</button>
    </nav>
  {/if}

  <footer>
    <button class="btn" onclick={onEdit}>Modifier</button>
    {#if confirmDelete}
      {#if account.link_id}
        <span class="muted note">Compte synchronisé : la synchro l'ignorera désormais (réactivable dans Réglages › Sources et connexions).</span>
      {/if}
      <button class="btn danger" onclick={deleteAccount}>Confirmer la suppression</button>
    {:else}
      <button class="btn ghost danger" onclick={() => (confirmDelete = true)}>Supprimer…</button>
    {/if}
  </footer>
</aside>

<style>
  .panel {
    position: fixed;
    top: 0;
    right: 0;
    bottom: 0;
    width: min(440px, 100%);
    background: var(--surface-1);
    border-left: 1px solid var(--border);
    box-shadow: var(--shadow);
    padding: 24px;
    display: flex;
    flex-direction: column;
    overflow-y: auto;
    /* A sheet never slides sideways under the finger (phone). */
    overflow-x: hidden;
    gap: 12px;
    z-index: 10;
    animation: slide 160ms ease-out;
  }
  /* Phone: the sheet takes the whole screen, its close button stays in reach. */
  @media (max-width: 640px) {
    .panel { padding: 16px; border-left: none; }
  }
  @keyframes slide { from { transform: translateX(24px); opacity: 0; } }
  header { display: flex; justify-content: space-between; align-items: flex-start; }
  .kind { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 12px; margin-bottom: 6px; }
  .value { font-size: 26px; font-weight: 600; margin-top: 6px; }
  .balances { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 12px; margin-top: 8px; font-size: 12px; }
  .balances > div { display: flex; flex-direction: column; gap: 2px; }
  .balances b { font-size: 16px; }
  .upcoming { width: 100%; border-collapse: collapse; font-size: 13px; }
  .upcoming td { padding: 4px 0; }
  .upcoming .right { text-align: right; }
  .fx { color: var(--text-secondary); }
  .add { display: flex; flex-direction: column; gap: 8px; align-items: stretch; }
  .add-grid { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 8px; }
  .add.with-invested .add-grid { grid-template-columns: minmax(132px, 1.2fr) minmax(0, 1fr) minmax(0, 1fr); }
  .add .btn { align-self: flex-end; }
  .gain { font-size: 13px; margin-top: 4px; }
  .small-note { font-size: 12px; margin-top: 4px; }
  .fee-cost { display: flex; flex-direction: column; gap: 4px; margin-top: 10px; padding-top: 10px; border-top: 1px solid var(--border); }
  .fee-cost h4 { margin: 0; font-size: 13px; }
  .list { flex: none; display: flex; flex-direction: column; gap: 2px; }
  .list-head { display: flex; justify-content: space-between; font-size: 11px; padding: 0 8px 4px; text-transform: uppercase; letter-spacing: 0.04em; }
  .chip { font-size: 11px; padding: 1px 8px; border-radius: 999px; background: var(--surface-2); border: 1px solid var(--border); color: var(--text-secondary); }
  .card-wrap { border: 1px solid var(--border); border-radius: var(--radius); padding: 12px 14px; flex: none; }
  .start { align-self: flex-start; }
  .gain .muted { color: var(--text-secondary); }
  .check { white-space: nowrap; display: flex; align-items: center; gap: 6px; font-size: 13px; color: var(--text-secondary); cursor: pointer; }
  .drop { border: 1px solid var(--warn); border-radius: var(--radius); padding: 10px 12px; display: flex; flex-direction: column; gap: 6px; margin-bottom: 8px; font-size: 13px; }
  .drop .btn { align-self: flex-start; }
  .edit { display: flex; flex-direction: column; gap: 6px; padding: 8px; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--surface-2); }
  .edit .add-grid.three { grid-template-columns: minmax(132px, 1.2fr) minmax(0, 1fr) minmax(0, 1fr); }
  .edit-actions { display: flex; gap: 8px; align-items: center; }
  .grow { flex: 1; }
  .nowrap { white-space: nowrap; }
  .add-grid > .field > span:first-child { white-space: nowrap; }
  .row { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 12px; align-items: center; background: none; border: 0; padding: 0; color: inherit; font: inherit; text-align: left; cursor: pointer; }
  .estimated .num { font-style: italic; }
  .item {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 12px;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
  }
  .item:hover { background: var(--surface-2); }
  .small { padding: 2px 8px; }
  .note { font-size: 12px; flex-basis: 100%; }
  .pct { position: relative; display: block; }
  .pct .input { width: 100%; padding-right: 28px; text-align: right; }
  .pct em { position: absolute; right: 10px; top: 50%; transform: translateY(-50%); font-style: normal; color: var(--text-muted); font-size: 12px; }
  .stale { color: var(--warn); }
  .bridges { display: flex; gap: 16px; flex-wrap: wrap; }
  :global(.input.flash) { border-color: var(--accent); box-shadow: 0 0 0 4px color-mix(in srgb, var(--accent) 35%, transparent); transition: box-shadow 300ms; }
  footer { display: flex; flex-wrap: wrap; gap: 8px; justify-content: space-between; border-top: 1px solid var(--border); padding-top: 16px; }
  p { margin: 0; }
  .bridge-actions { display: flex; gap: 6px; flex-wrap: wrap; }
  /* History: month-by-month balance and movements, in two separate tabs. */
  .month .cap { text-transform: capitalize; }
  button.month { width: 100%; background: none; border: 0; color: inherit; font: inherit; text-align: left; }
  .month.clickable { cursor: pointer; }
  .month.open { background: var(--surface-2); }
  .reco-chip { margin-left: 6px; text-transform: none; font-size: 10px; padding: 0 6px; }
  .reco-chip.ok { color: var(--positive, var(--accent)); }
  .reco-chip.warn { color: var(--warn); border-color: var(--warn); }
  .reco-intro { display: flex; align-items: center; gap: 4px; margin: 0 0 4px; }
  .month { row-gap: 0; }
  .month .right { text-align: right; margin-top: 0; }
  .month .small-note { margin-top: 0; }
  .mv { width: 100%; background: none; border: 0; color: inherit; font: inherit; text-align: left; }
  button.mv { cursor: pointer; }
  .mv-label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .link { background: none; border: 0; padding: 0; color: var(--link); font: inherit; font-size: 12px; cursor: pointer; margin-top: 6px; }
  .warn-text { color: var(--warn); }
  .legend { display: flex; align-items: center; gap: 6px; font-size: 11px; margin-top: -6px; }
  .swatch { display: inline-block; width: 14px; height: 2px; border-radius: 1px; }
  .swatch.dashed { background: none; border-top: 2px dashed var(--text-muted); height: 0; margin-left: 8px; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .add.with-invested .add-grid, .edit .add-grid.three { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
    .add.with-invested .add-grid > :first-child, .edit .add-grid.three > :first-child { grid-column: 1 / -1; }
  }
</style>
