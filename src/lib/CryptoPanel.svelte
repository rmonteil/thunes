<script lang="ts">
  import { cardsPhone } from "./cardsPhone";
  import { shownQty } from "./discreet.svelte";
  import DateField from "./DateField.svelte";
  // Global crypto portfolio (all platforms): positions, full history
  // with linked transfers, capital gains and tax filing help.
  // The only place this information is shown; the Coinbase / Binance
  // account pages link here.
  import { tick, untrack } from "svelte";
  import Seg from "./Seg.svelte";
  import Autocomplete from "./Autocomplete.svelte";
  import Tabs from "./Tabs.svelte";
  import {
    api,
    errorMessage,
    type CryptoClass,
    type CryptoManualEntry,
    type CryptoPlatformInfo,
    type CryptoTx,
    type CryptoView,
    type CryptoYear,
    type TaxEstimate,
  } from "./api";
  import { date, money, money0, parseEuros, percent, signedMoney, today } from "./format";
  import Help from "./Help.svelte";
  import { CRYPTO_HELP } from "./help";
  import { go, nav, openAccount, openImport, openTax, openTaxNotice, type CryptoTab } from "./nav.svelte";

  let { version = 0, onChanged }: { version?: number; onChanged: () => void } = $props();

  let view = $state<CryptoView | null>(null);
  let error = $state("");
  let refreshing = $state(false);
  let refreshNote = $state("");
  /** Household tax bracket (avis d'impôt or estimate) for the progressive-scale option. */
  let tax = $state<TaxEstimate | null>(null);

  async function load() {
    try {
      view = await api.cryptoView();
      error = "";
      tax = await api.householdTax().catch(() => null);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Platform currently being reconciled with its history. */
  let aligning = $state<string | null>(null);
  async function useHistory(platform: string) {
    aligning = platform;
    try {
      await api.cryptoUseHistory(platform);
      await load();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      aligning = null;
    }
  }

  /** Missing or stale prices: updated in the background. */
  async function refreshPrices(force = false) {
    if (!view || (!force && !stalePrices())) return;
    refreshing = true;
    refreshNote = "";
    try {
      const r = await api.cryptoRefresh();
      if (r.error) refreshNote = `Cours non mis à jour : ${r.error}`;
      else if (r.missing.length) refreshNote = `Pas de cours trouvé pour ${r.missing.join(", ")} : saisis-le dans l'historique si besoin.`;
      else if (force) refreshNote = "Cours à jour.";
      await load();
      onChanged();
    } finally {
      refreshing = false;
    }
  }
  function stalePrices() {
    if (!view?.txs.length) return false;
    if (!view.prices_until) return true;
    return Date.now() - Date.parse(view.prices_until) > 36 * 3600_000;
  }

  $effect(() => {
    void version;
    untrack(async () => {
      await load();
      refreshPrices();
    });
  });

  const report = $derived(view?.report ?? null);
  const label = (p: string) => view?.platforms.find((x) => x.platform === p)?.label ?? (p === "perso" ? "Portefeuille personnel" : p);
  const roles = $derived(new Map((report?.roles ?? []).map((r) => [r.tx_id, r])));
  const issuesByTx = $derived.by(() => {
    const m = new Map<number, string[]>();
    for (const i of report?.issues ?? []) if (i.tx_id !== null) m.set(i.tx_id, [...(m.get(i.tx_id) ?? []), i.message]);
    return m;
  });
  const pctPlain = (x: number) => `${(x * 100).toLocaleString("fr-FR", { maximumFractionDigits: 1 })} %`;
  const shortDate = (iso: string) => iso.slice(0, 10).split("-").reverse().join("/");
  const qty = (q: number) => shownQty(q.toLocaleString("fr-FR", { maximumFractionDigits: Math.abs(q) >= 1 ? 4 : 8 }));
  const flatRate = (y: number) => 0.128 + (y >= 2025 ? 0.186 : 0.172);
  const thisYear = new Date().getFullYear();
  /** Tax if everything were sold today (current year's flat tax). */
  const latentTax = $derived(report && report.latent_gain_cents > 0 ? Math.round(report.latent_gain_cents * flatRate(thisYear)) : 0);

  function setTab(t: CryptoTab) {
    nav.cryptoTab = t;
  }

  // -------------------------------------------------------- what if I sold?
  let simInput = $state("");
  const sim = $derived.by(() => {
    const c = parseEuros(simInput);
    if (!report || c === null || c <= 0 || report.value_cents <= 0) return null;
    const v = Math.max(report.value_cents, c);
    const fraction = Math.round((report.net_acquisition_cents * c) / v);
    const gain = c - fraction;
    const sold = (report.years.find((y) => y.year === thisYear)?.total_price_cents ?? 0) + c;
    const exempt = sold <= 305_00;
    return { c, gain, fraction, exempt, tax: exempt || gain <= 0 ? 0 : Math.round(gain * flatRate(thisYear)), over: c > report.value_cents };
  });

  // --------------------------------------------------------------------- history
  let fPlatform = $state("");
  let fShow = $state<"tout" | "imposables" | "transferts" | "verifier">("tout");
  let fYear = $state("");
  let fText = $state("");
  let limit = $state(150);
  let openTx = $state<number | null>(null);

  const KIND_LABEL: Record<string, string> = {
    achat: "Achat",
    cession: "Vente imposable",
    echange: "Échange",
    transfert: "Transfert",
    envoi: "Envoi",
    reception: "Réception",
    revenu: "Revenu (staking, intérêts…)",
    frais: "Frais",
    don: "Don",
    perte: "Perte",
  };

  const filtered = $derived.by(() => {
    if (!view) return [];
    const text = fText.trim().toUpperCase();
    return view.txs
      .filter((t) => {
        if (fPlatform && t.platform !== fPlatform) return false;
        if (fYear && !t.ts.startsWith(fYear)) return false;
        const r = roles.get(t.id);
        if (fShow === "imposables" && !(r?.taxable || r?.role === "don")) return false;
        if (fShow === "transferts" && !["transfert", "envoi", "reception"].includes(r?.role ?? "")) return false;
        if (fShow === "verifier" && !issuesByTx.has(t.id)) return false;
        if (text && !t.legs.some((l) => l.asset.includes(text)) && !t.label.toUpperCase().includes(text)) return false;
        return true;
      })
      .reverse();
  });
  const years = $derived([...new Set((view?.txs ?? []).map((t) => t.ts.slice(0, 4)))].sort().reverse());

  function legsText(t: CryptoTx) {
    const main = t.legs.filter((l) => !l.fee);
    const out = main.filter((l) => l.qty < 0).map((l) => `−${qty(-l.qty)} ${l.asset}`);
    const inn = main.filter((l) => l.qty > 0).map((l) => `+${qty(l.qty)} ${l.asset}`);
    const fees = t.legs.filter((l) => l.fee).map((l) => `${qty(-l.qty)} ${l.asset}`);
    return [out.join(", "), inn.join(", ")].filter(Boolean).join(" → ") + (fees.length ? ` · frais ${fees.join(", ")}` : "");
  }

  async function showTx(id: number) {
    fPlatform = fYear = fText = "";
    fShow = "tout";
    setTab("historique");
    const idx = view?.txs.length ? [...view.txs].reverse().findIndex((t) => t.id === id) : -1;
    if (idx >= limit) limit = idx + 20;
    await tick();
    startReview(id);
    document.getElementById(`ctx-${id}`)?.scrollIntoView({ block: "center" });
  }

  // Reviewing a transaction: unlinked send or receive, disposal.
  let rClass = $state<CryptoClass>("auto");
  let rAcq = $state("");
  let rPortfolio = $state("");
  let rNote = $state("");
  let rError = $state("");
  function startReview(id: number) {
    const t = view?.txs.find((x) => x.id === id);
    if (!t) return;
    openTx = openTx === id ? null : id;
    rClass = t.class;
    rAcq = t.acq_cents !== null ? String(t.acq_cents / 100).replace(".", ",") : "";
    rPortfolio = t.portfolio_cents !== null ? String(t.portfolio_cents / 100).replace(".", ",") : "";
    rNote = t.note;
    rError = "";
  }
  async function saveReview(t: CryptoTx) {
    const acq = rAcq.trim() ? parseEuros(rAcq) : null;
    const portfolio = rPortfolio.trim() ? parseEuros(rPortfolio) : null;
    if ((rAcq.trim() && acq === null) || (rPortfolio.trim() && portfolio === null)) {
      rError = "Montant invalide : écris par exemple 1 500.";
      return;
    }
    try {
      await api.cryptoReview({ id: t.id, class: rClass, acq_cents: acq, portfolio_cents: portfolio, note: rNote });
      openTx = null;
      await load();
      onChanged();
    } catch (e) {
      rError = errorMessage(e);
    }
  }

  // ------------------------------------------------- transactions entered by hand
  /** Platforms without export nor API (Revolut, Kraken…): entered one by one. */
  const PLATFORM_SUGGESTIONS = ["Revolut", "Kraken", "Bitpanda", "Crypto.com", "Bitstamp", "Bitvavo", "Bybit", "KuCoin", "OKX", "Nexo", "Paymium", "Coinhouse", "Portefeuille personnel"];
  const MANUAL_KINDS: { value: CryptoManualEntry["kind"]; label: string }[] = [
    { value: "buy", label: "Achat" },
    { value: "sell", label: "Vente" },
    { value: "deposit", label: "Réception" },
    { value: "withdrawal", label: "Envoi" },
    { value: "reward", label: "Récompense" },
  ];
  let manual = $state<{ platform: string; date: string | null; kind: CryptoManualEntry["kind"]; asset: string; qty: string; eur: string } | null>(null);
  let manualError = $state("");
  let manualSaved = $state("");
  let manualBusy = $state(false);
  const platformOptions = $derived.by(() => {
    const known = (view?.platforms ?? []).map((p) => p.label);
    return [...new Set([...known, ...PLATFORM_SUGGESTIONS])].map((label) => ({ label }));
  });
  const assetOptions = $derived.by(() => {
    const held = (report?.holdings ?? []).map((h) => h.asset);
    return [...new Set([...held, "BTC", "ETH", "SOL", "USDC", "USDT", "XRP", "ADA", "DOT"])].map((label) => ({ label }));
  });
  function startManual(platform = "") {
    manual = { platform, date: today(), kind: "buy", asset: "", qty: "", eur: "" };
    manualError = manualSaved = "";
  }
  const manualEurLabel = $derived(
    !manual ? "" :
    manual.kind === "buy" ? "Prix payé en euros, frais compris" :
    manual.kind === "sell" ? "Montant reçu en euros, frais déduits" :
    manual.kind === "deposit" ? "Prix payé ou valeur reçue, en euros" :
    manual.kind === "reward" ? "Valeur le jour de réception" : "",
  );
  async function saveManual() {
    if (!manual) return;
    const qtyN = Number(manual.qty.replace(/\s/g, "").replace(",", "."));
    const eur = manual.eur.trim() ? parseEuros(manual.eur) : null;
    if (!manual.platform.trim()) { manualError = "Indique la plateforme."; return; }
    if (!manual.date) { manualError = "Indique la date."; return; }
    if (!manual.asset.trim()) { manualError = "Indique la crypto (BTC, ETH…)."; return; }
    if (!Number.isFinite(qtyN) || qtyN <= 0) { manualError = "Quantité invalide : écris par exemple 0,015."; return; }
    if (manual.eur.trim() && eur === null) { manualError = "Montant invalide : écris par exemple 1 500."; return; }
    if ((manual.kind === "buy" || manual.kind === "sell") && !eur) { manualError = "Indique le montant en euros."; return; }
    manualBusy = true;
    try {
      await api.cryptoAddManual({
        platform: manual.platform.trim(),
        date: manual.date,
        kind: manual.kind,
        asset: manual.asset.trim(),
        qty: qtyN,
        eur_cents: manual.kind === "withdrawal" ? null : eur,
      });
      manualSaved = `${MANUAL_KINDS.find((k) => k.value === manual!.kind)?.label} de ${manual.qty} ${manual.asset.trim().toUpperCase()} enregistré.`;
      // Next entry on the same platform.
      manual = { ...manual, asset: "", qty: "", eur: "" };
      manualError = "";
      await load();
      onChanged();
    } catch (e) {
      manualError = errorMessage(e);
    } finally {
      manualBusy = false;
    }
  }
  async function deleteManual(t: CryptoTx) {
    try {
      await api.cryptoDeleteManual(t.id);
      openTx = null;
      await load();
      onChanged();
    } catch (e) {
      rError = errorMessage(e);
    }
  }
  const SOURCE_LABEL: Record<string, string> = { csv: "fichier importé", csv_partiel: "fichier importé", api: "API", manuel: "saisie à la main" };

  // Manually entered price (asset without a price).
  let priceFor = $state<{ asset: string; date: string } | null>(null);
  let priceValue = $state("");
  async function savePrice() {
    if (!priceFor) return;
    const v = Number(priceValue.replace(/\s/g, "").replace(",", "."));
    if (!(v > 0)) return;
    await api.cryptoSetPrice(priceFor.asset, priceFor.date, v);
    priceFor = null;
    priceValue = "";
    await load();
    onChanged();
  }

  // ----------------------------------------------------------------------- taxes
  const taxYears = $derived(report?.years ?? []);
  const recentYears = $derived(taxYears.filter((y) => !y.old_regime));
  let yearSel = $state<number | null>(null);
  const year = $derived<CryptoYear | null>(taxYears.find((y) => y.year === yearSel) ?? taxYears[0] ?? null);
  /** Year of the next tax return: the past year (filed the following spring). */
  const declYear = new Date().getMonth() < 6 ? thisYear - 1 : thisYear;
  let copied = $state("");
  async function copy(v: number, key: string) {
    try {
      await navigator.clipboard.writeText(String(Math.round(v / 100)));
      copied = key;
      setTimeout(() => (copied === key ? (copied = "") : null), 1500);
    } catch {
      /* clipboard unavailable */
    }
  }
  const LINES: [string, string, (c: CryptoYear["cessions"][number]) => number | string][] = [
    ["211", "Date de la cession", (c) => date(c.date)],
    ["212", "Valeur globale du portefeuille au moment de la cession", (c) => c.portfolio_cents],
    ["213", "Prix de cession", (c) => c.price_cents],
    ["214", "Frais de cession", (c) => c.fees_cents],
    ["215", "Prix de cession net des frais (213 − 214)", (c) => c.net_price_cents],
    ["216", "Soulte reçue ou versée lors de la cession", () => 0],
    ["217", "Prix de cession net des soultes (213 − 216)", (c) => c.price_cents],
    ["218", "Prix de cession net des frais et soultes (215 − 216)", (c) => c.net_price_cents],
    ["220", "Prix total d'acquisition", (c) => c.acquisitions_cents],
    ["221", "Fractions de capital initial des cessions antérieures", (c) => c.prior_fractions_cents],
    ["222", "Soultes reçues lors d'échanges antérieurs", () => 0],
    ["223", "Prix total d'acquisition net (220 − 221 − 222)", (c) => c.net_acquisition_cents],
    ["224", "Plus-value ou moins-value : 218 − [223 × 217 / 212]", (c) => c.gain_cents],
  ];

  // Accounts for form 3916-bis.
  let editInfo = $state<CryptoPlatformInfo | null>(null);
  let infoSaved = $state("");
  async function saveInfo() {
    if (!editInfo) return;
    await api.cryptoSetPlatform($state.snapshot(editInfo) as CryptoPlatformInfo);
    infoSaved = editInfo.platform;
    editInfo = null;
    await load();
  }
  /** Accounts to declare for a year: open at some point during the year. */
  function openDuring(info: CryptoPlatformInfo, y: number) {
    if (info.platform === "perso") return false;
    const opened = info.opened_on ? Number(info.opened_on.slice(0, 4)) : -Infinity;
    const closed = info.closed_on ? Number(info.closed_on.slice(0, 4)) : Infinity;
    return opened <= y && closed >= y;
  }
  const accountsToDeclare = $derived((view?.platforms ?? []).filter((p) => openDuring(p.info, declYear)));

  const hasData = $derived((view?.txs.length ?? 0) > 0);
  const TABS: [CryptoTab, string][] = [
    ["positions", "Positions"],
    ["historique", "Historique"],
    ["impots", "Impôts"],
  ];
</script>

{#if error}<p class="error">{error}</p>{/if}

{#if view && report}
  <section class="kpis">
    <div>
      <span class="muted small">Valeur totale</span>
      <strong class="num">{money0(report.value_cents)}</strong>
      <span class="muted small">{view.platforms.filter((p) => p.value_cents > 0).map((p) => p.label).join(" · ") || "—"}</span>
    </div>
    <div>
      <span class="muted small">Prix d'acquisition restant <Help entry={CRYPTO_HELP.acquisition} /></span>
      <strong class="num">{money0(report.net_acquisition_cents)}</strong>
      <span class="muted small">{money0(report.acquisitions_cents)} payés depuis le début</span>
    </div>
    <div>
      <span class="muted small">Plus-value latente <Help entry={CRYPTO_HELP.latent} /></span>
      <strong class="num" class:up={report.latent_gain_cents > 0} class:down={report.latent_gain_cents < 0}>
        {signedMoney(report.latent_gain_cents)}
      </strong>
      <span class="muted small">
        {#if report.net_acquisition_cents > 0}{percent(report.latent_gain_cents / report.net_acquisition_cents)} · {/if}
        {latentTax > 0 ? `≈ ${money0(latentTax)} d'impôt si tu vendais tout` : "pas d'impôt si tu vendais tout"}
      </span>
    </div>
    <div>
      <span class="muted small">Plus-values réalisées</span>
      {#if recentYears.length}
        <strong class="num">{signedMoney(recentYears.reduce((s, y) => s + y.gain_cents, 0))}</strong>
        <button class="linklike small" onclick={() => setTab("impots")}>depuis {recentYears.at(-1)!.year} · détail par année</button>
      {:else}
        <strong class="num">0 €</strong><span class="muted small">aucune vente contre des euros</span>
      {/if}
    </div>
  </section>

  {#if report.issues.length}
    <details class="callout warn issues" open={report.issues.length <= 3}>
      <summary><strong>{report.issues.length} point{report.issues.length > 1 ? "s" : ""} à vérifier</strong> pour un calcul juste</summary>
      <ul>
        {#each report.issues.slice(0, 12) as i}
          <li>
            {i.message}
            {#if i.tx_id !== null}<button class="linklike" onclick={() => showTx(i.tx_id!)}>Voir l'opération</button>{/if}
          </li>
        {/each}
      </ul>
      {#if report.issues.length > 12}
        <button class="linklike" onclick={() => { setTab("historique"); fShow = "verifier"; }}>Voir les {report.issues.length} points</button>
      {/if}
    </details>
  {/if}

  <div class="tabs-row">
    <Tabs label="Crypto" tabs={TABS.map(([value, label]) => ({ value, label }))} value={nav.cryptoTab} onchange={(k) => setTab(k)} />
    <span class="spacer"></span>
    <button class="btn ghost small-btn" disabled={refreshing} onclick={() => refreshPrices(true)}
      title="Télécharge les cours historiques manquants (Binance, Coinbase, BCE)">
      {refreshing ? "Actualisation…" : "↻ Actualiser les cours"}
    </button>
  </div>
  {#if refreshNote}<p class="muted small">{refreshNote}</p>{/if}

  {#if nav.cryptoTab === "positions"}
    <section class="platforms">
      {#each view.platforms as p (p.platform)}
        <div class="card platform">
          <div class="p-head">
            <strong>{p.label}</strong>
            <span class="num">{money0(p.value_cents)}</span>
          </div>
          <div class="muted small">
            {#if p.csv_range}Historique importé du {date(p.csv_range[0])} au {date(p.csv_range[1])}
              {#if (Date.now() - new Date(p.csv_range[1]).getTime()) / 86400000 > 92 && !p.link_id}· <button class="bridge" onclick={() => { openImport(); }}>à compléter</button>{/if}<br />{/if}
            {#if p.link_id}Clé d'API : soldes à jour{#if p.api_range}, opérations jusqu'au {date(p.api_range[1])}{/if}<br />{/if}
            {#if p.manual_range}Saisi à la main du {date(p.manual_range[0])} au {date(p.manual_range[1])}<br />{/if}
            {#if !p.csv_range && !p.link_id && !p.manual_range && p.platform !== "perso"}Aucune source{/if}
            {#if p.platform === "perso"}Cryptos envoyées hors des plateformes{/if}
          </div>
          {#if !p.link_id && p.history_complete && p.value_cents > 0 && Math.abs((p.account_value_cents ?? 0) - p.value_cents) > Math.max(1000, p.value_cents * 0.01)}
            <div class="mismatch small" role="status">
              <span>
                {#if p.account_id}Ton patrimoine compte <b class="num">{money0(p.account_value_cents ?? 0)}</b> pour ce compte, l'historique en trouve <b class="num">{money0(p.value_cents)}</b> : une valeur saisie à la main ne suit plus l'historique.
                {:else}Ces <b class="num">{money0(p.value_cents)}</b> ne sont pas encore comptés dans ton patrimoine.{/if}
              </span>
              <button class="btn small" disabled={aligning === p.platform} onclick={() => useHistory(p.platform)}>
                {p.account_id ? "Prendre la valeur de l'historique" : "Les compter"}
              </button>
            </div>
          {/if}
          {#if p.gaps.length}
            <details class="gaps">
              <summary class="field-warn">
                {p.gaps.length === 1 ? `1 jeton ne correspond pas` : `${p.gaps.length} jetons ne correspondent pas`} au solde lu par l'API{#if p.api_balances_on} le {date(p.api_balances_on)}{/if}
              </summary>
              <ul class="small">
                {#each p.gaps as g (g.asset)}
                  <li>
                    <strong>{g.asset}</strong> : API {qty(g.api_qty)}, historique {qty(g.history_qty)}
                    <span class="muted">({g.api_qty > g.history_qty ? "+" : "−"}{qty(Math.abs(g.api_qty - g.history_qty))}{#if g.value_cents !== null}, ≈ {money0(Math.abs(g.value_cents))}{/if})</span>
                  </li>
                {/each}
              </ul>
              <p class="muted small">
                {#if p.csv_range}Ton export couvre du {date(p.csv_range[0])} au {date(p.csv_range[1])} : vérifie qu'il part bien de l'ouverture du compte.{/if}
                Plus sur l'API : réceptions ou récompenses (staking, Earn) absentes de l'historique.
                Moins sur l'API : envois ou frais de réseau absents. Les plus-values restent calculées, mais elles seront plus justes avec l'export complet.
              </p>
            </details>
          {/if}
          <div class="p-actions">
            {#if p.account_id}<button class="linklike small" onclick={() => { openAccount(p.account_id!); }}>Fiche du compte</button>{/if}
            {#if p.platform !== "perso" && !p.csv_range && (p.platform === "coinbase" || p.platform === "binance")}
              <button class="linklike small" onclick={openImport}>Importer l'historique</button>
            {/if}
            {#if !p.link_id && !p.csv_range}
              <button class="linklike small" onclick={() => startManual(p.label)}>Saisir une opération</button>
            {/if}
            {#if p.platform !== "perso" && !p.link_id && (p.platform === "coinbase" || p.platform === "binance")}
              <button class="linklike small" onclick={() => { go("reglages", "sources"); }}>Connecter</button>
            {/if}
          </div>
        </div>
      {/each}
    </section>

    {#if manual}
      <section class="card manual" aria-label="Saisir une opération">
        <h3>Saisir une opération <Help entry={CRYPTO_HELP.manual} /></h3>
        <div class="manual-grid">
          <label class="field"><span>Plateforme</span>
            <Autocomplete bind:value={manual.platform} options={platformOptions} placeholder="Revolut, Kraken…" />
          </label>
          <label class="field"><span>Date</span><DateField bind:value={manual.date} /></label>
          <label class="field"><span>Crypto</span>
            <Autocomplete bind:value={manual.asset} options={assetOptions} placeholder="BTC" />
          </label>
          <label class="field"><span>Quantité</span><input class="input num" bind:value={manual.qty} inputmode="decimal" placeholder="0,015" /></label>
        </div>
        <Seg label="Type d'opération" options={MANUAL_KINDS} bind:value={manual.kind} />
        {#if manual.kind !== "withdrawal"}
          <label class="field">
            <span>{manualEurLabel} {#if manual.kind === "deposit" || manual.kind === "reward"}<em class="opt">facultatif</em>{/if}</span>
            <span class="money"><input class="input" bind:value={manual.eur} inputmode="decimal" placeholder="1 500" /></span>
            {#if manual.kind === "deposit"}<small class="muted">Laisse vide si ces cryptos viennent d'un de tes comptes déjà suivis : Thunes reliera le transfert.</small>{/if}
            {#if manual.kind === "reward"}<small class="muted">Staking, intérêts, parrainage : comptés pour 0 € dans ton prix d'acquisition, sauf s'ils ont été déclarés en revenus.</small>{/if}
          </label>
        {:else}
          <p class="muted small">Un envoi vers un autre de tes comptes est relié automatiquement ; sinon, Thunes te demandera où sont allées ces cryptos.</p>
        {/if}
        {#if manualError}<p class="error">{manualError}</p>{/if}
        {#if manualSaved}<p class="ok small" role="status">✓ {manualSaved}</p>{/if}
        <div class="actions">
          <button class="btn ghost" onclick={() => (manual = null)}>Fermer</button>
          <button class="btn primary" disabled={manualBusy} onclick={saveManual}>Enregistrer</button>
        </div>
      </section>
    {:else}
      <p class="muted small">
        Une plateforme sans export ni clé d'API (Revolut, Kraken, Bitpanda…) ?
        <button class="linklike small" onclick={() => startManual()}>Saisis ses opérations à la main</button>
      </p>
    {/if}

    {#if !hasData}
      <div class="card empty">
        <h3>Ton historique crypto complet, en 2 minutes</h3>
        <p class="muted">
          Pour connaître ta vraie plus-value et ce qu'il faut déclarer, Thunes a besoin de toutes tes opérations depuis ton
          premier achat, sur chaque plateforme. Les transferts entre plateformes (Binance → Coinbase…) sont reconnus et ne
          comptent pas comme des ventes.
        </p>
        <p class="muted small"><Help entry={CRYPTO_HELP.csv} label="Où trouver les exports ?" /> {CRYPTO_HELP.csv.where}</p>
        <div class="actions">
          <button class="btn primary" onclick={openImport}>Importer un export Coinbase ou Binance</button>
          <button class="btn" onclick={() => { go("reglages", "sources"); }}>Connecter une clé d'API</button>
          <button class="btn" onclick={() => startManual()}>Saisir à la main (Revolut, Kraken…)</button>
        </div>
      </div>
    {:else}
      <div class="card">
        <table class="holdings" use:cardsPhone>
          <thead>
            <tr><th>Actif</th><th class="right">Quantité</th><th class="right">Cours</th><th class="right">Valeur</th><th>Où</th></tr>
          </thead>
          <tbody>
            {#each report.holdings.filter((h) => (h.value_cents ?? 1) >= 100 || h.value_cents === null) as h (h.asset)}
              <tr class="static">
                <td><strong>{h.asset}</strong></td>
                <td class="right num">{qty(h.qty)}</td>
                <td class="right num">
                  {#if h.price_eur !== null}{money(Math.round(h.price_eur * 100))}
                  {:else}<button class="linklike small" onclick={() => (priceFor = { asset: h.asset, date: new Date().toISOString().slice(0, 10) })}>saisir</button>{/if}
                </td>
                <td class="right num">{h.value_cents !== null ? money0(h.value_cents) : "—"}</td>
                <td class="small muted">{h.locations.map((l) => label(l.platform)).join(", ")}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        {#if report.holdings.some((h) => h.value_cents !== null && h.value_cents < 100)}
          <p class="muted small">Les poussières (moins de 1 €) ne sont pas listées.</p>
        {/if}
      </div>

      <div class="card sim">
        <h3>Et si je vendais ? <Help entry={CRYPTO_HELP.simulate} /></h3>
        <label class="field inline">
          <span>Montant vendu contre des euros</span>
          <span class="money"><input class="input" bind:value={simInput} inputmode="decimal" placeholder="2 000" /></span>
        </label>
        {#if sim}
          <p>
            Plus-value imposable : <strong class="num">{signedMoney(sim.gain)}</strong>
            ({money0(sim.fraction)} de prix d'acquisition consommé).
            {#if sim.exempt}
              <br /><span class="up">Exonéré : tes ventes de {thisYear} resteraient sous 305 €.</span>
            {:else if sim.gain > 0}
              <br />Impôt estimé : <strong class="num">{money0(sim.tax)}</strong> (flat tax {pctPlain(flatRate(thisYear))}).
            {:else}
              <br />Moins-value : elle réduirait tes autres plus-values crypto de {thisYear}.
            {/if}
            {#if sim.over}<br /><span class="field-warn">Plus que la valeur de ton portefeuille.</span>{/if}
          </p>
          <p class="muted small">
            Échanger contre une autre crypto ou un stablecoin (USDC, USDT…) n'est pas imposable : seule la vente contre des
            euros (ou un paiement en crypto) l'est.
          </p>
        {/if}
      </div>
    {/if}

    {#if priceFor}
      <div class="card">
        <h3>Cours de {priceFor.asset}</h3>
        <div class="row">
          <label class="field"><span>Date</span><DateField bind:value={priceFor.date} /></label>
          <label class="field"><span>Cours en euros pour 1 {priceFor.asset}</span><input class="input" bind:value={priceValue} inputmode="decimal" /></label>
        </div>
        <div class="actions">
          <button class="btn ghost" onclick={() => (priceFor = null)}>Annuler</button>
          <button class="btn primary" onclick={savePrice}>Enregistrer</button>
        </div>
      </div>
    {/if}
  {:else if nav.cryptoTab === "historique"}
    <div class="filters">
      <select class="input" bind:value={fPlatform} aria-label="Plateforme">
        <option value="">Toutes les plateformes</option>
        {#each report.platforms as p}<option value={p}>{label(p)}</option>{/each}
      </select>
      <select class="input" bind:value={fShow} aria-label="Type">
        <option value="tout">Toutes les opérations</option>
        <option value="imposables">Ventes imposables et dons</option>
        <option value="transferts">Transferts, envois, réceptions</option>
        <option value="verifier">À vérifier ({issuesByTx.size})</option>
      </select>
      <select class="input" bind:value={fYear} aria-label="Année">
        <option value="">Toutes les années</option>
        {#each years as y}<option value={y}>{y}</option>{/each}
      </select>
      <input class="input" bind:value={fText} placeholder="BTC, ETH…" aria-label="Rechercher un actif" />
    </div>
    <p class="muted small">
      {filtered.length} opération{filtered.length > 1 ? "s" : ""} · {report.transfers.length} transfert{report.transfers.length > 1 ? "s" : ""} entre plateformes reliés automatiquement
    </p>
    <ul class="txs">
      {#each filtered.slice(0, limit) as t (t.id)}
        {@const r = roles.get(t.id)}
        {@const issues = issuesByTx.get(t.id)}
        <li id="ctx-{t.id}" class:check={!!issues} class:taxable={r?.taxable}>
          <button class="tx-row" onclick={() => startReview(t.id)} aria-expanded={openTx === t.id}>
            <span class="d num">{shortDate(t.ts)}</span>
            <span class="p">{label(t.platform)}</span>
            <span class="k">
              {KIND_LABEL[r?.role ?? "frais"]}
              {#if r?.role === "transfert" && r.matched_id !== null}
                {@const other = view.txs.find((x) => x.id === r.matched_id)}
                {#if other}<span class="muted">{t.kind === "withdrawal" ? "→" : "←"} {label(other.platform)}</span>{/if}
              {/if}
              {#if issues}<span class="pill warn-pill">à vérifier</span>{/if}
            </span>
            <span class="l num">{legsText(t)}</span>
            <span class="v num right">{r?.value_cents != null ? money0(r.value_cents) : ""}</span>
          </button>
          {#if openTx === t.id}
            <div class="review">
              {#each issues ?? [] as m}<p class="field-warn">{m}</p>{/each}
              <p class="muted small">{t.label} · source : {SOURCE_LABEL[t.source] ?? t.source}</p>
              {#if t.kind === "withdrawal" && r?.role !== "transfert"}
                <fieldset>
                  <legend>Où sont allées ces cryptos ?</legend>
                  <label><input type="radio" bind:group={rClass} value="own" /> Vers un portefeuille à moi (Ledger, Metamask…) <Help entry={CRYPTO_HELP.ownWallet} /></label>
                  <label><input type="radio" bind:group={rClass} value="gift" /> Données à quelqu'un (pas imposable pour toi ; au-delà des abattements, le bénéficiaire déclare un don manuel, formulaire 2735)</label>
                  <label><input type="radio" bind:group={rClass} value="payment" /> Payé un bien ou un service (vente imposable)</label>
                  <label><input type="radio" bind:group={rClass} value="lost" /> Perdues (piratage, faillite de plateforme) : pas de moins-value déductible</label>
                </fieldset>
              {:else if t.kind === "deposit" && r?.role !== "transfert" || t.kind === "deposit" && t.class !== "auto"}
                <fieldset>
                  <legend>D'où viennent ces cryptos ?</legend>
                  <label><input type="radio" bind:group={rClass} value="own" /> D'un portefeuille à moi (déjà compté)</label>
                  <label><input type="radio" bind:group={rClass} value="external" /> Achetées ailleurs, reçues en cadeau ou en paiement</label>
                </fieldset>
                {#if rClass !== "own"}
                  <label class="field">
                    <span>Prix payé (ou valeur reçue) en euros <Help entry={CRYPTO_HELP.extPrice} /></span>
                    <span class="money"><input class="input" bind:value={rAcq} inputmode="decimal" placeholder="1 500" /></span>
                  </label>
                {/if}
              {:else if t.kind === "buy" && t.eur_cents === null && !t.legs.some((l) => !l.fee && l.qty < 0)}
                <label class="field">
                  <span>Prix payé en euros, frais compris <em class="opt">absent de l'export</em></span>
                  <span class="money"><input class="input" bind:value={rAcq} inputmode="decimal" placeholder="valeur de marché du jour" /></span>
                  <small class="muted">Le relevé Binance ne donne pas le montant payé par carte ou virement : retrouve-le sur ton relevé bancaire, ou importe l'historique « Acheter des cryptos ».</small>
                </label>
              {:else if t.kind === "reward"}
                <label class="field">
                  <span>Valeur déjà imposée, à ajouter au prix d'acquisition <em class="opt">facultatif</em></span>
                  <span class="money"><input class="input" bind:value={rAcq} inputmode="decimal" /></span>
                  <small class="muted">Par défaut, les revenus de staking comptent pour 0 € dans le prix d'acquisition (prudent). Ne saisis une valeur que si elle figure sur ta déclaration de revenus de l'année de réception (BNC).</small>
                </label>
              {/if}
              {#if r?.taxable && t.ts < "2019"}
                <label class="field">
                  <span>Prix d'acquisition retenu à l'époque <em class="opt">vente avant 2019</em></span>
                  <span class="money"><input class="input" bind:value={rAcq} inputmode="decimal" placeholder="calculé par Thunes" /></span>
                  <small class="muted">Sous l'ancien régime, on retire du prix d'acquisition celui des cryptos vendues, tel que calculé à l'époque.</small>
                </label>
              {/if}
              {#if r?.taxable || (t.kind === "withdrawal" && (rClass === "payment" || rClass === "gift"))}
                <label class="field">
                  <span>Valeur globale du portefeuille juste avant <em class="opt">facultatif</em> <Help entry={CRYPTO_HELP.portfolio} /></span>
                  <span class="money"><input class="input" bind:value={rPortfolio} inputmode="decimal" placeholder="calculée par Thunes" /></span>
                </label>
              {/if}
              <label class="field"><span>Note</span><input class="input" bind:value={rNote} placeholder="ex. envoi vers mon Ledger" /></label>
              {#if rError}<p class="error">{rError}</p>{/if}
              <div class="actions">
                {#if t.source === "manuel"}<button class="btn ghost danger" onclick={() => deleteManual(t)}>Supprimer cette saisie</button>{/if}
                <button class="btn ghost" onclick={() => (openTx = null)}>Fermer</button>
                <button class="btn primary" onclick={() => saveReview(t)}>Enregistrer</button>
              </div>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
    {#if filtered.length > limit}<button class="btn" onclick={() => (limit += 300)}>Afficher plus</button>{/if}
  {:else}
    <!-- Taxes -->
    {#if !hasData}
      <div class="card empty">
        <p class="muted">Importe d'abord ton historique pour calculer tes plus-values.</p>
        <button class="btn primary" onclick={openImport}>Importer un export Coinbase ou Binance</button>
      </div>
    {:else}
      {#if taxYears.length}
        <Seg label="Année" options={taxYears.map((y) => ({ value: y.year, label: `${y.year}${y.old_regime ? " (ancien régime)" : ""}` }))}
          value={year?.year ?? taxYears[0].year} onchange={(v) => (yearSel = v)} />
      {/if}

      {#if year}
        <section class="card">
          <h3>Cessions de {year.year} <span class="muted small">à déclarer au printemps {year.year + 1}</span></h3>
          <p>
            Total des ventes contre des euros : <strong class="num">{money0(year.total_price_cents)}</strong>
            <Help entry={CRYPTO_HELP.exemption} />
            · plus-value nette : <strong class="num" class:up={year.gain_cents > 0} class:down={year.gain_cents < 0}>{signedMoney(year.gain_cents)}</strong>
          </p>
          {#if year.old_regime}
            <p class="callout">
              Avant 2019, ces ventes relevaient de l'ancien régime : rien à reporter sur la 2086 aujourd'hui. Elles comptent
              seulement pour réduire ton prix d'acquisition. Le montant à retirer est le prix d'acquisition retenu à l'époque :
              saisis-le sur chaque vente (onglet Historique) si tu le connais, sinon Thunes l'estime avec la formule actuelle.
            </p>
          {:else if year.exempt}
            <p class="callout ok-box">
              Exonéré : le total des ventes du foyer ({money0(year.total_price_cents)}) ne dépasse pas 305 €. Pas d'impôt, mais le
              formulaire 2086 se joint quand même à la déclaration (notice officielle). Ces ventes réduisent quand même ton prix d'acquisition pour la suite, et le 3916-bis reste dû.
            </p>
          {:else if year.gain_cents > 0}
            <p>
              Impôt estimé (flat tax) : <strong class="num">{money0(year.ir_cents + year.social_cents)}</strong>
              <span class="muted">= {money0(year.ir_cents)} d'impôt sur le revenu (12,8 %) + {money0(year.social_cents)} de prélèvements sociaux ({pctPlain(year.social_rate)}{year.year === 2025 ? ", taux à confirmer sur ton avis d'impôt" : ""})</span>
            </p>
            <p class="muted small">
              Option pour le barème (case 3CN de la 2042 C) : propre aux cryptos, indépendante de l'option 2OP des autres placements.
              Elle n'est intéressante que si ta tranche est à 0 % ou 11 % ; les prélèvements sociaux restent dus.
              {#if tax}
                {@const bareme = Math.round(year.gain_cents * tax.effective_rate)}
                Avec ta tranche à {pctPlain(tax.marginal_rate)} ({tax.from_notice ? "d'après ton avis d'impôt" : "estimée"}) :
                {money0(bareme)} d'impôt sur le revenu au barème, contre {money0(year.ir_cents)} au taux de 12,8 %.
                {bareme < year.ir_cents ? "Coche la case 3CN." : "Reste au taux de 12,8 % (ne coche pas 3CN)."}
              {/if}
              <button class="bridge" onclick={() => (tax?.from_notice ? openTax() : openTaxNotice())}>{tax?.from_notice ? "Mon impôt" : "Saisir mon avis d'impôt"}</button>
            </p>
          {:else}
            <p>Moins-value : pas d'impôt. Elle s'impute seulement sur les plus-values crypto de la même année et ne se reporte pas.</p>
          {/if}
        </section>

        {#if !year.old_regime}
        <section class="card steps">
          <h3>1. Formulaire 2086 <span class="muted small">« Déclaration des plus ou moins-values sur actifs numériques »</span></h3>
          <p class="muted small">
            Une colonne par vente, dans l'ordre. Clique sur un montant pour le copier (en euros, sans centimes). Sur impots.gouv.fr :
            Déclarer mes revenus › Annexes › cocher « 2086 ».
          </p>
          <div class="scroll">
            <table class="form2086">
              <thead>
                <tr><th>Ligne</th><th></th>{#each year.cessions as c, i}<th class="right">Cession {i + 1}<div class="muted small">{c.asset} · {label(c.platform)}</div></th>{/each}</tr>
              </thead>
              <tbody>
                {#each LINES as [code, text, get]}
                  <tr class="static" class:total={code === "224"}>
                    <td class="code num">{code}</td>
                    <td class="small">{text}</td>
                    {#each year.cessions as c}
                      {@const v = get(c)}
                      <td class="right num">
                        {#if typeof v === "string"}{v}
                        {:else}
                          <button class="copy" onclick={() => copy(v, `${code}-${c.tx_id}`)} title="Copier">
                            {copied === `${code}-${c.tx_id}` ? "copié ✓" : money0(v)}
                          </button>
                          {#if code === "212" && (c.missing_prices.length || c.portfolio_manual)}
                            <div class="small" class:field-warn={c.missing_prices.length > 0}>
                              {c.portfolio_manual ? "saisie" : `sans ${c.missing_prices.join(", ")}`}
                            </div>
                          {/if}
                        {/if}
                      </td>
                    {/each}
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
          {#if year.gifts.length}
            <p class="muted small">
              {year.gifts.length} don{year.gifts.length > 1 ? "s" : ""} de cryptos cette année : pas à déclarer sur la 2086 (pas imposables),
              mais ils réduisent ton prix d'acquisition (déjà pris en compte).
            </p>
          {/if}
        </section>

        <section class="card steps">
          <h3>2. Déclaration de revenus (2042 C)</h3>
          {#if year.exempt}
            <p>Pas d'impôt : cessions exonérées (305 € ou moins). Joins quand même la 2086, même vide de gain.</p>
          {:else if year.box_3an_cents > 0}
            <p>Case <strong>3AN</strong> (plus-value) : <button class="copy big" onclick={() => copy(year.box_3an_cents, "3an")}>{copied === "3an" ? "copié ✓" : money0(year.box_3an_cents)}</button></p>
          {:else}
            <p>Case <strong>3BN</strong> (moins-value) : <button class="copy big" onclick={() => copy(year.box_3bn_cents, "3bn")}>{copied === "3bn" ? "copié ✓" : money0(year.box_3bn_cents)}</button></p>
          {/if}
          <p class="muted small">Le report se fait tout seul depuis la 2086 en ligne : vérifie simplement que le montant correspond.</p>
        </section>
        {/if}
      {:else}
        <section class="card">
          <h3>Aucune vente contre des euros</h3>
          <p class="muted">
            Tant que tu n'as fait qu'acheter, échanger entre cryptos ou transférer entre tes comptes, il n'y a pas de plus-value à
            déclarer (pas de formulaire 2086). La déclaration des comptes ci-dessous reste obligatoire.
          </p>
        </section>
      {/if}

      <section class="card steps">
        <h3>{year && !year.old_regime ? "3" : "1"}. Comptes ouverts à l'étranger (3916-bis)</h3>
        <p class="muted small">
          Chaque compte sur une plateforme établie hors de France se déclare chaque année, même vide ou sans opération. Oubli :
          750 € d'amende par compte (1 500 € si l'ensemble a dépassé 50 000 € dans l'année), et l'administration peut contrôler
          plus longtemps en arrière (délai de reprise allongé). Sur impots.gouv.fr : Annexes › cocher « 3916-3916 bis ». Tes portefeuilles personnels
          (Ledger, Metamask…) ne se déclarent pas.
        </p>
        <table use:cardsPhone>
          <thead><tr><th>Compte</th><th>Organisme</th><th>Ouvert le</th><th>Clos le</th><th>{declYear}</th><th></th></tr></thead>
          <tbody>
            {#each view.platforms.filter((p) => p.platform !== "perso") as p (p.platform)}
              <tr class="static">
                <td><strong>{p.label}</strong>{#if p.info.account_ref}<div class="muted small">{p.info.account_ref}</div>{/if}</td>
                <td class="small">{p.info.entity || "—"}{#if p.info.country}<div class="muted">{p.info.country}</div>{/if}</td>
                <td class="small">{p.info.opened_on ? date(p.info.opened_on) : "—"}</td>
                <td class="small">{p.info.closed_on ? date(p.info.closed_on) : "ouvert"}</td>
                <td class="small">
                  {#if !openDuring(p.info, declYear)}—
                  {:else if p.info.country.trim().toLowerCase() === "france"}<span class="muted">compte français : non</span>
                  {:else}<span class="pill warn-pill">à déclarer</span>{/if}
                </td>
                <td><button class="linklike small" onclick={() => (editInfo = { ...p.info })}>{infoSaved === p.platform ? "✓ modifier" : "Compléter"}</button></td>
              </tr>
            {/each}
          </tbody>
        </table>
        {#if accountsToDeclare.some((p) => p.platform === "binance")}
          <p class="muted small">
            Binance : depuis le 1er juillet 2026, Binance France SAS n'est plus autorisée en France (fin du statut PSAN au 30 juin,
            sans agrément MiCA) et tes cryptos peuvent être conservées par une entité étrangère. Vérifie l'entité dans tes conditions d'utilisation ; dans le doute, déclare le
            compte : c'est gratuit, l'oubli coûte 750 €, ou 1 500 € si tes comptes crypto à l'étranger ont dépassé 50 000 € dans l'année.
          </p>
        {/if}
        {#if editInfo}
          <div class="info-form">
            <label class="field"><span>Organisme qui tient le compte <Help entry={CRYPTO_HELP.platformEntity} /></span><input class="input" bind:value={editInfo.entity} /></label>
            <label class="field"><span>Adresse de l'organisme</span><input class="input" bind:value={editInfo.address} /></label>
            <label class="field"><span>Pays</span><input class="input" bind:value={editInfo.country} placeholder="Luxembourg" /></label>
            <label class="field"><span>Numéro ou identifiant du compte <Help entry={CRYPTO_HELP.accountRef} /></span><input class="input" bind:value={editInfo.account_ref} /></label>
            <label class="field"><span>Ouvert le <Help entry={CRYPTO_HELP.opened} /></span><DateField bind:value={editInfo.opened_on} /></label>
            <label class="field"><span>Clos le <em class="opt">vide si ouvert</em></span><DateField bind:value={editInfo.closed_on} /></label>
            <div class="actions">
              <button class="btn ghost" onclick={() => (editInfo = null)}>Annuler</button>
              <button class="btn primary" onclick={saveInfo}>Enregistrer</button>
            </div>
          </div>
        {/if}
        <p class="muted small">
          Sur le 3916-bis, coche « compte d'actifs numériques », usage « personnel », ta qualité (titulaire), et indique si le
          compte a été ouvert, détenu, utilisé ou clos dans l'année.
        </p>
      </section>

      <p class="muted small disclaimer">
        Calcul selon l'article 150 VH bis du CGI (méthode du prix total d'acquisition, portefeuille global toutes plateformes).
        Thunes est une aide : garde tes exports comme justificatifs (10 ans pour les comptes à l'étranger) et fais vérifier les
        cas particuliers (activité habituelle de trading, minage, NFT, prêts DeFi) par un professionnel.
      </p>
    {/if}
  {/if}
{:else if !error}
  <p class="muted">Chargement…</p>
{/if}

<style>
  .mismatch { display: flex; gap: 10px; align-items: center; justify-content: space-between; flex-wrap: wrap; padding: 8px 10px; border-radius: 8px; background: color-mix(in srgb, var(--warn) 10%, transparent); border: 1px solid color-mix(in srgb, var(--warn) 35%, transparent); }
  .kpis { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 12px; }
  .kpis > div { background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius); padding: 12px 14px; display: flex; flex-direction: column; gap: 4px; }
  .kpis strong { font-size: 20px; }
  .small { font-size: 12px; }
  .issues ul { margin: 8px 0 0; padding-left: 18px; display: flex; flex-direction: column; gap: 6px; }
  .issues { display: block; }
  .issues summary { cursor: pointer; }
  .spacer { flex: 1; }
  .small-btn { padding: 4px 10px; font-size: 13px; }
  .platforms { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(220px, 100%), 1fr)); gap: 12px; }
  .platform { display: flex; flex-direction: column; gap: 6px; }
  .manual { display: flex; flex-direction: column; gap: 10px; }
  .manual-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(160px, 100%), 1fr)); gap: 10px; }
  .ok { color: var(--good); }
  .gaps summary { cursor: pointer; }
  .gaps ul { margin: 6px 0; padding-left: 18px; }
  .gaps li { margin: 2px 0; }
  .p-head { display: flex; justify-content: space-between; }
  .p-actions { display: flex; gap: 12px; flex-wrap: wrap; }
  table { width: 100%; border-collapse: collapse; }
  th, td { padding: 6px 8px; border-bottom: 1px solid var(--border); text-align: left; vertical-align: top; }
  th { font-weight: 500; color: var(--text-secondary); font-size: 13px; }
  .right { text-align: right; }
  .linklike { background: none; border: none; color: var(--link); cursor: pointer; padding: 0; font: inherit; text-decoration: underline; text-align: left; }
  .linklike.small { font-size: 12px; }
  .empty { display: flex; flex-direction: column; gap: 10px; }
  .actions { display: flex; gap: 8px; flex-wrap: wrap; justify-content: flex-end; }
  .empty .actions { justify-content: flex-start; }
  .sim p { margin: 8px 0 0; }
  .field.inline { max-width: 260px; }
  .money { position: relative; display: block; }
  .row { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 12px; }
  .filters { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) 140px minmax(0, 1fr); gap: 8px; }
  .txs { list-style: none; margin: 0; padding: 0; border: 1px solid var(--border); border-radius: var(--radius); overflow: hidden; }
  .txs li { border-bottom: 1px solid var(--border); }
  .txs li:last-child { border-bottom: none; }
  .txs li.check { background: color-mix(in srgb, var(--warn) 7%, transparent); }
  .tx-row { display: grid; grid-template-columns: 90px 110px 190px minmax(0, 1fr) 90px; gap: 8px; width: 100%; background: none; border: none; text-align: left; padding: 8px 12px; cursor: pointer; font: inherit; color: inherit; align-items: baseline; }
  .tx-row:hover { background: var(--surface-2); }
  .taxable .k { font-weight: 600; }
  .l { overflow-wrap: anywhere; font-size: 13px; }
  .pill { display: inline-block; white-space: nowrap; font-size: 12px; padding: 1px 6px; border-radius: 99px; margin-left: 4px; }
  .warn-pill { background: color-mix(in srgb, var(--warn) 20%, transparent); color: var(--warn); }
  .review { padding: 4px 12px 12px; display: flex; flex-direction: column; gap: 10px; }
  .review p { margin: 0; }
  fieldset { border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 8px 12px; display: flex; flex-direction: column; gap: 6px; }
  legend { color: var(--text-secondary); font-size: 13px; }
  .opt { color: var(--text-secondary); font-style: normal; font-size: 12px; }
  .steps h3 { margin-top: 0; }
  .scroll { overflow-x: auto; }
  .form2086 td.code { color: var(--text-secondary); width: 40px; }
  .form2086 tr.total td { font-weight: 600; border-top: 2px solid var(--border); }
  .copy { background: none; border: 1px dashed transparent; border-radius: 4px; padding: 1px 4px; cursor: copy; font: inherit; color: inherit; }
  .copy:hover { border-color: var(--border); background: var(--surface-2); }
  .copy.big { font-size: 16px; font-weight: 600; }
  .ok-box { border-color: var(--good); }
  .info-form { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 10px; margin-top: 10px; }
  .info-form .actions { grid-column: 1 / -1; }
  .disclaimer { margin-top: 4px; }
  .error { color: var(--bad); }
  @media (max-width: 900px) {
    .kpis { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
    .tx-row { grid-template-columns: 80px minmax(0, 1fr); }
  }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .filters { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
    .row, .info-form { grid-template-columns: minmax(0, 1fr); }
    .holdings th, .holdings td { padding-left: 3px; padding-right: 3px; font-size: 13px; }
  }
</style>
