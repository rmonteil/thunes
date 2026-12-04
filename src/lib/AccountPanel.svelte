<script lang="ts">
  import { untrack } from "svelte";
  import { api, errorMessage, type Account, type AccountKind, type AccountMeta, type Dismemberment as DM, type Valuation } from "./api";
  import Dismemberment from "./Dismemberment.svelte";
  import { INVESTMENT_KINDS, KIND_LABELS, KIND_CATEGORY, categoryColorVar, date, isDebt, money, parseEuros, percent, signedMoney, today } from "./format";
  import Chart from "./Chart.svelte";
  import { cssVar } from "./theme.svelte";
  import Help from "./Help.svelte";
  import { checkFee, checkValuation } from "./checks";
  import { typicalFee } from "./institutions";
  import { parseCoinbaseCsv } from "./coinbase";
  import { go, nav as navState, openImport, openLifeClause, openOperations } from "./nav.svelte";
  import { tick } from "svelte";
  import { personById } from "./scope.svelte";

  let cbInput: HTMLInputElement | undefined = $state();
  let coinbaseNote = $state("");
  async function coinbaseFile(e: Event) {
    const file = (e.currentTarget as HTMLInputElement).files?.[0];
    if (!file) return;
    try {
      const s = parseCoinbaseCsv(await file.text());
      newInvested = (s.investedCents / 100).toFixed(2).replace(".", ",");
      coinbaseNote = `${s.buys} achat(s) − ${s.sells} vente(s) en euros : ${money(s.investedCents)}.${s.skipped ? ` ${s.skipped} opération(s) dans une autre devise ignorée(s).` : ""}`;
    } catch (err) {
      coinbaseNote = errorMessage(err);
    }
  }

  let {
    account,
    onChanged,
    onEdit,
    onClose,
  }: { account: Account; onChanged: () => void; onEdit: () => void; onClose: () => void } = $props();

  let valuations = $state<Valuation[]>([]);
  let dm = $state<DM | null>(null);
  let hasDonation = $state(true);
  let newDate = $state(today());
  let newValue = $state("");
  let newInvested = $state("");
  let error = $state("");
  let confirmDelete = $state(false);

  // Caractéristiques du compte : saisies ici seulement (frais, ouverture).
  const FEE_KINDS: AccountKind[] = ["pea", "pea_pme", "cto", "assurance_vie", "per", "epargne_salariale", "crypto", "scpi", "metaux", "autre"];
  const OPENED_KINDS: AccountKind[] = ["assurance_vie", "pea", "pea_pme", "per", "pel"];
  const OPENED_HELP: Partial<Record<AccountKind, string>> = {
    assurance_vie: "Après 8 ans, abattement annuel sur les gains retirés.",
    pea: "Après 5 ans, gains soumis aux seuls prélèvements sociaux.",
    pea_pme: "Après 5 ans, gains soumis aux seuls prélèvements sociaux.",
    per: "Sert au suivi de l'ancienneté du plan.",
    pel: "Le taux du PEL est fixé à l'ouverture (2 % en 2026, 1 % entre 2016 et 2022…).",
  };
  let meta = $state<AccountMeta>({ annual_fee: null, opened_on: null });
  const showFee = $derived(FEE_KINDS.includes(account.kind));
  const showOpened = $derived(OPENED_KINDS.includes(account.kind));
  async function saveMeta() {
    try {
      await api.setAccountMeta(account.id, $state.snapshot(meta) as AccountMeta);
      onChanged();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  // Clause bénéficiaire : résumé ici, gérée dans Transmission (seul endroit où on la modifie).
  const hasClause = $derived(account.kind === "assurance_vie" || account.kind === "per");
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

  let panel: HTMLElement | undefined = $state();
  async function load(resetInputs = true) {
    if (resetInputs) loadClause().catch(() => {});
    [valuations, dm] = await Promise.all([api.listValuations(account.id), api.accountDismemberment(account.id)]);
    hasDonation = dm ? (await api.transmissionReport()).donations.some((d) => d.account_id === account.id) : true;
    if (!resetInputs) return;
    if (showFee || showOpened) meta = await api.accountMeta(account.id);
    newInvested = lastInvested() !== null ? (lastInvested()! / 100).toFixed(2).replace(".", ",") : "";
    await focusRequested();
  }

  /** Arrivée depuis une alerte : curseur dans le champ concerné, mis en évidence un instant. */
  async function focusRequested() {
    const f = navState.focusField;
    if (!f) return;
    navState.focusField = null;
    await tick();
    const el = panel?.querySelector<HTMLInputElement>(`[data-field="${f}"]`);
    if (!el) return;
    el.scrollIntoView({ block: "center" });
    el.focus();
    el.classList.add("flash");
    setTimeout(() => el.classList.remove("flash"), 1800);
  }

  /** Dernier cumul de versements connu (les valorisations sont triées de la plus récente à la plus ancienne). */
  function lastInvested(): number | null {
    return valuations.find((v) => v.invested_cents !== null)?.invested_cents ?? null;
  }

  const showInvested = $derived(INVESTMENT_KINDS.includes(account.kind));
  const gain = $derived.by(() => {
    const inv = lastInvested();
    const cur = valuations[0]?.value_cents;
    if (inv === null || cur === undefined) return null;
    const on = valuations.find((v) => v.invested_cents !== null)!.date;
    // Versé ancien de plus de 3 mois : les versements récents passent pour de la plus-value.
    const stale = (Date.parse(valuations[0].date) - Date.parse(on)) / 86_400_000 > 92;
    return { delta: cur - inv, pct: inv > 0 ? (cur - inv) / inv : null, inv, on, stale };
  });

  // Après une synchro ou une saisie, `account` est un nouvel objet pour le même compte :
  // on relit les valeurs, mais on ne remet les champs à zéro qu'en changeant de compte
  // (sinon la saisie en cours était effacée).
  let loadedId: number | null = null;
  $effect(() => {
    const changed = account.id !== loadedId;
    loadedId = account.id;
    if (changed) confirmDelete = false;
    untrack(() => load(changed));
  });

  const typical = $derived(typicalFee(account.institution, account.kind));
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
  /** Comptes dont les opérations ont un sens (flux bancaires). */
  const hasOps = $derived(!!account.link_id || ["compte_courant", "livret_a", "ldds", "lep", "livret_jeune", "autre_livret", "cel"].includes(account.kind));

  async function add(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    if (addChecks.some((c) => c.level === "block")) return;
    let cents = parseEuros(newValue);
    if (cents === null) {
      error = "Valeur invalide : écris par exemple 12 345,67.";
      return;
    }
    // Une dette se saisit en positif (restant dû) mais compte en négatif.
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
      await load();
      onChanged();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  async function remove(id: number) {
    await api.deleteValuation(id);
    await load();
    onChanged();
  }

  async function deleteAccount() {
    await api.deleteAccount(account.id);
    onChanged();
    onClose();
  }

  const color = $derived(cssVar(categoryColorVar(KIND_CATEGORY[account.kind])));

  const option = $derived.by(() => {
    const pts = [...valuations].reverse();
    return {
      animation: false,
      grid: { left: 8, right: 8, top: 8, bottom: 8, containLabel: false },
      tooltip: {
        trigger: "axis",
        backgroundColor: cssVar("var(--surface-2)"),
        borderColor: cssVar("var(--border)"),
        textStyle: { color: cssVar("var(--text-primary)") },
        valueFormatter: (v: number) => money(v * 100),
      },
      xAxis: { type: "time", show: false },
      yAxis: { type: "value", show: false, scale: true },
      series: [
        {
          type: "line",
          step: "end",
          showSymbol: pts.length < 30,
          symbolSize: 8,
          lineStyle: { width: 2, color },
          itemStyle: { color },
          areaStyle: { color, opacity: 0.12 },
          data: pts.map((v) => [v.date, v.value_cents / 100]),
        },
      ],
    };
  });
</script>

<aside class="panel" bind:this={panel}>
  <header>
    <div>
      <div class="kind">
        <span class="dot" style:background={categoryColorVar(KIND_CATEGORY[account.kind])}></span>
        {KIND_LABELS[account.kind]}{account.institution ? ` · ${account.institution}` : ""}
      </div>
      <h2>{account.name}</h2>
      <div class="value num">{valuations[0] ? money(valuations[0].value_cents) : "—"}</div>
      {#if gain}
        <div class="gain num" class:up={gain.delta > 0} class:down={gain.delta < 0}>
          {signedMoney(gain.delta)}{gain.pct !== null ? ` (${percent(gain.pct)})` : ""}
          <span class="muted">de plus-value latente sur {money(gain.inv)} versés</span>
        </div>
        {#if gain.stale}
          <div class="stale small-note">⚠ Total versé du {date(gain.on)} : mets-le à jour pour une plus-value juste.</div>
        {/if}
      {/if}
      {#if account.link_id}
        <div class="muted small-note">⟳ Mis à jour automatiquement</div>
      {/if}
    </div>
    <button class="btn ghost" onclick={onClose} aria-label="Fermer">✕</button>
  </header>

  {#if valuations.length > 1}
    <Chart {option} height="140px" />
  {/if}

  <form class="add" class:with-invested={showInvested} onsubmit={add}>
    <h3 class="muted">Ajouter une valeur</h3>
    <div class="add-grid">
      <label class="field">
        <span>Date <Help topic="valuation.date" /></span>
        <input class="input" type="date" bind:value={newDate} max={today()} />
      </label>
      <label class="field">
        <span>{isDebt(account.kind) ? "Restant dû" : "Valeur"} <Help topic="account.value" ctx={{ kind: account.kind, institution: account.institution }} /></span>
        <span class="money"><input class="input" data-field="value" bind:value={newValue} inputmode="decimal" /></span>
      </label>
      {#if showInvested}
        <label class="field">
          <span>Total versé <Help topic="account.invested" ctx={{ kind: account.kind, institution: account.institution }} /></span>
          <span class="money"><input class="input" data-field="invested" bind:value={newInvested} inputmode="decimal" /></span>
        </label>
      {/if}
    </div>
    {#each addChecks as c}<small class={c.level === "block" ? "field-error" : "field-warn"}>{c.message}</small>{/each}
    {#if showInvested}
      <p class="muted small-note">Le total versé reprend la dernière saisie ; modifie-le si tu as versé depuis.</p>
    {/if}
    {#if account.kind === "crypto"}
      <p class="suggest">
        <button type="button" onclick={() => cbInput?.click()}>Calculer le total versé depuis l'historique Coinbase (CSV)</button>
        <input bind:this={cbInput} hidden type="file" accept=".csv,text/csv" onchange={coinbaseFile} />
        {#if coinbaseNote}<br />{coinbaseNote}{/if}
      </p>
    {/if}
    <button class="btn primary" disabled={!newValue.trim()}>Ajouter cette valeur</button>
  </form>
  {#if error}<p class="error">{error}</p>{/if}

  {#if dm}
    <div class="dm-wrap"><Dismemberment {dm} fullValueCents={valuations[0]?.value_cents ?? 0} accountId={account.id} {hasDonation} /></div>
  {/if}

  {#if showFee || showOpened}
    <section class="meta">
      <h3 class="muted">Caractéristiques</h3>
      <div class="add-grid">
        {#if showFee}
          <label class="field">
            <span>Frais annuels <Help topic="account.fee" ctx={{ kind: account.kind, institution: account.institution }} /></span>
            <span class="pct"><input class="input num" data-field="fee" type="number" step="0.05" min="0" max="10" placeholder="estimés"
              value={meta.annual_fee != null ? +(meta.annual_fee * 100).toFixed(2) : ""}
              onchange={(e) => { meta.annual_fee = e.currentTarget.value === "" ? null : parseFloat(e.currentTarget.value) / 100; saveMeta(); }} /><em>%</em></span>
          </label>
        {/if}
        {#if showOpened}
          <label class="field">
            <span>Ouvert le <Help topic="account.opened" /></span>
            <input class="input" data-field="opened" type="date" max={today()} value={meta.opened_on ?? ""}
              onchange={(e) => { meta.opened_on = e.currentTarget.value || null; saveMeta(); }} />
          </label>
        {/if}
      </div>
      {#each feeChecks as c}<small class={c.level === "block" ? "field-error" : "field-warn"}>{c.message}</small>{/each}
      {#if showFee && meta.annual_fee == null && typical}
        <p class="suggest">
          Frais habituels chez {account.institution} : {(typical.rate * 100).toLocaleString("fr-FR")} %/an.
          <button type="button" onclick={() => { meta.annual_fee = typical.rate; saveMeta(); }}>Utiliser</button>
        </p>
      {/if}
      <p class="muted small-note">
        {#if showFee}Frais de gestion + frais des supports : ils comptent dans les projections et le coût sur 20 ans.{/if}
        {#if showOpened} {OPENED_HELP[account.kind]}{/if}
      </p>
    </section>
  {/if}

  {#if hasClause && clause !== null}
    <section class="meta">
      <h3 class="muted">Bénéficiaires</h3>
      <p class="small-note">{clause || "Aucun bénéficiaire désigné : le capital rejoindrait la succession."}</p>
      <button class="btn ghost small" onclick={() => { openLifeClause(account.id); onClose(); }}>
        {clause ? "Clause et fiscalité au décès" : "Désigner les bénéficiaires"} →
      </button>
    </section>
  {/if}

  <div class="list">
    <h3 class="muted">Historique des valeurs</h3>
    {#each valuations as v (v.id)}
      <div class="item">
        <span class="muted">{date(v.date)}</span>
        <span class="num">
          {money(v.value_cents)}
          {#if v.invested_cents !== null}<span class="muted small-note"> · versé {money(v.invested_cents)}</span>{/if}
        </span>
        <button class="btn ghost small" onclick={() => remove(v.id)} aria-label="Supprimer">✕</button>
      </div>
    {:else}
      <p class="muted">Aucune valeur saisie. Ajoute le solde actuel ci-dessus.</p>
    {/each}
  </div>

  <nav class="bridges" aria-label="Aller plus loin">
    {#if hasOps}
      <button class="bridge" onclick={() => { openOperations({ accountIds: [account.id] }); onClose(); }}>Voir ses opérations</button>
    {/if}
    {#if !account.link_id}
      <button class="bridge" onclick={openImport}>Importer un relevé</button>
    {/if}
  </nav>

  <footer>
    <button class="btn" onclick={onEdit}>Modifier</button>
    {#if confirmDelete}
      {#if account.link_id}
        <span class="muted note">Compte synchronisé : la synchro l'ignorera désormais (réactivable dans Réglages › Sources de données).</span>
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
    width: 440px;
    background: var(--surface-1);
    border-left: 1px solid var(--border);
    box-shadow: var(--shadow);
    padding: 24px;
    display: flex;
    flex-direction: column;
    overflow-y: auto;
    gap: 16px;
    z-index: 10;
    animation: slide 160ms ease-out;
  }
  @keyframes slide { from { transform: translateX(24px); opacity: 0; } }
  header { display: flex; justify-content: space-between; align-items: flex-start; }
  .kind { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 12px; margin-bottom: 6px; }
  .value { font-size: 26px; font-weight: 600; margin-top: 6px; }
  .add { display: flex; flex-direction: column; gap: 8px; align-items: stretch; }
  .add h3 { font-size: 12px; font-weight: 500; }
  .add-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .add.with-invested .add-grid { grid-template-columns: 1.1fr 1fr 1fr; }
  .add .btn { align-self: flex-end; }
  .gain { font-size: 13px; margin-top: 4px; }
  .small-note { font-size: 12px; margin-top: 4px; }
  .list { flex: none; display: flex; flex-direction: column; gap: 2px; }
  .list h3 { font-size: 12px; font-weight: 500; margin-bottom: 8px; }
  .item {
    display: grid;
    grid-template-columns: 1fr auto auto;
    align-items: center;
    gap: 12px;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
  }
  .item:hover { background: var(--surface-2); }
  .small { padding: 2px 8px; }
  .note { font-size: 12px; flex-basis: 100%; }
  .dm-wrap { padding: 4px 0; }
  .meta { display: flex; flex-direction: column; gap: 8px; }
  .meta h3 { font-size: 12px; font-weight: 500; }
  .pct { position: relative; display: block; }
  .pct .input { width: 100%; padding-right: 28px; text-align: right; }
  .pct em { position: absolute; right: 10px; top: 50%; transform: translateY(-50%); font-style: normal; color: var(--text-muted); font-size: 12px; }
  .stale { color: var(--warn); }
  .bridges { display: flex; gap: 16px; flex-wrap: wrap; }
  :global(.input.flash) { border-color: var(--accent); box-shadow: 0 0 0 4px color-mix(in srgb, var(--accent) 35%, transparent); transition: box-shadow 300ms; }
  footer { display: flex; flex-wrap: wrap; gap: 8px; justify-content: space-between; border-top: 1px solid var(--border); padding-top: 16px; }
  p { margin: 0; }
</style>
