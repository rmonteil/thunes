<script lang="ts">
  // Holdings of a PEA or a securities account (optional): securities, quantities, PRU (average cost),
  // automatic prices, cash, import of the bank's documents.
  import { untrack } from "svelte";
  import { api, errorMessage, type Account, type LineChange, type ParsedLine, type PositionLine, type PositionsView, type SecImportPreview, type SecTx, type SecurityHit } from "./api";
  import { date, money, money0, moneyIn, parseEuros, signedMoney, today } from "./format";
  import Help from "./Help.svelte";
  import { DraftKeeper, refreshWork } from "./drafts.svelte";
  import { hostImport, reading as isReading, runImport } from "./imports.svelte";
  import { dropzone } from "./drop.svelte";
  import SheetSection from "./SheetSection.svelte";
  import { INDICES, KIND_LABEL, SECTORS, isinProblem, looksLikeIsin, parseNumber, pct, qty, unitPrice } from "./securities";

  let { account, onChanged, onLines = () => {} }: { account: Account; onChanged: () => void; onLines?: (n: number) => void } = $props();
  /** Realized gains per year (null when a sale's purchase price is unknown). */
  const realizedYears = $derived.by(() => {
    const by = new Map<number, { year: number; sales: number; gain: number | null }>();
    for (const r of view?.realized ?? []) {
      const y = Number(r.date.slice(0, 4));
      const e = by.get(y) ?? { year: y, sales: 0, gain: 0 };
      e.sales += 1;
      e.gain = e.gain === null || r.gain_cents === null ? null : e.gain + r.gain_cents;
      by.set(y, e);
    }
    return [...by.values()].sort((a, b) => b.year - a.year);
  });

  let view = $state<PositionsView | null>(null);
  let error = $state("");
  let info = $state("");
  let refreshing = $state(false);
  /** Section expanded: always when there are holdings (collapsible only when the account has none). */
  let open = $state(false);
  /** Price status, below the section title: date of the latest known price. */
  const status = $derived.by(() => {
    if (!view?.lines.length) return "facultatif : la valeur suit les cours";
    if (refreshing) return "mise à jour des cours…";
    const last = view.lines.map((l) => l.price_date).filter((d): d is string => !!d).sort().pop();
    return last ? `cours du ${date(last)}` : "cours inconnus";
  });

  async function load() {
    view = await api.positionsView(account.id);
    onLines(view.lines.length);
    cashInput = view.cash_cents ? (view.cash_cents / 100).toFixed(2).replace(".", ",") : "";
  }

  /** Today's prices: at most once a day, unless explicitly requested. */
  async function refreshQuotes(force: boolean) {
    refreshing = true;
    error = "";
    try {
      const r = await api.quotesRefresh(force);
      if (!r.skipped) {
        await load();
        onChanged();
        if (force)
          info = r.error
            ? `Cours non mis à jour (${r.error}) : la valeur garde les derniers cours connus.`
            : r.missing.length
              ? `Cours introuvable pour ${r.missing.join(", ")} : saisis-le à la main en cliquant sur la ligne.`
              : "";
      }
    } catch (e) {
      error = errorMessage(e);
    } finally {
      refreshing = false;
    }
  }

  let loadedId: number | null = null;
  $effect(() => {
    if (account.id === loadedId) return;
    loadedId = account.id;
    untrack(async () => {
      adding = false;
      editId = null;
      preview = null;
      await load();
      await restoreImport();
      if (view?.lines.length) refreshQuotes(false);
    });
  });

  // ------------------------------------------------------------ add a holding
  let adding = $state(false);
  let query = $state("");
  let hits = $state<SecurityHit[]>([]);
  let picked = $state<{ isin: string; name: string } | null>(null);
  let newName = $state("");
  let newQty = $state("");
  let newPru = $state("");
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  function onQuery() {
    picked = null;
    clearTimeout(searchTimer);
    searchTimer = setTimeout(async () => {
      hits = query.trim().length >= 2 ? await api.securitySearch(query) : [];
    }, 150);
  }
  function pick(h: { isin: string; name: string }) {
    picked = h;
    query = h.name;
    hits = [];
  }
  const typedIsin = $derived(query.replace(/\s+/g, "").toUpperCase());
  const queryProblem = $derived(picked ? null : isinProblem(query));
  const unknownIsin = $derived(!picked && looksLikeIsin(query) && !queryProblem && !hits.some((h) => h.isin === typedIsin));
  const existing = $derived(view?.lines.find((l) => l.position.isin === (picked?.isin ?? typedIsin)) ?? null);
  const addChecks = $derived.by(() => {
    const out: { level: "block" | "warn"; message: string }[] = [];
    if (queryProblem) out.push({ level: "block", message: queryProblem });
    const q = newQty.trim() ? parseNumber(newQty) : null;
    if (newQty.trim() && (q === null || q <= 0)) out.push({ level: "block", message: "Quantité invalide : écris par exemple 15 ou 2,5." });
    const p = newPru.trim() ? parseNumber(newPru) : null;
    if (newPru.trim() && (p === null || p <= 0)) out.push({ level: "block", message: "Prix de revient invalide : écris par exemple 52,13." });
    if (existing) out.push({ level: "warn", message: `Tu as déjà ${qty(existing.position.quantity)} part(s) de ce titre : la ligne sera remplacée par la quantité saisie ici (la quantité totale, pas l'achat du jour).` });
    if (p && q && p * q > 1_000_000) out.push({ level: "warn", message: `Cela fait ${money0(Math.round(p * q * 100))} : vérifie la quantité et le prix d'une part.` });
    return out;
  });
  async function addLine(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    if (addChecks.some((c) => c.level === "block")) return;
    const isin = picked?.isin ?? typedIsin;
    const q = parseNumber(newQty);
    if (!isin || q === null || q <= 0) return void (error = "Choisis un titre et sa quantité.");
    try {
      view = await api.positionSave(account.id, isin, picked?.name ?? newName, q, newPru.trim() ? parseNumber(newPru) : null);
      query = newQty = newPru = newName = "";
      picked = null;
      adding = false;
      onChanged();
      refreshQuotes(true);
    } catch (err) {
      error = errorMessage(err);
    }
  }

  // ------------------------------------------------------------ edit a holding
  let editId = $state<number | null>(null);
  let editQty = $state("");
  let editPru = $state("");
  let editPrice = $state("");
  let editIndex = $state<string | null>(null);
  let editSector = $state<string | null>(null);
  let editTer = $state("");
  let confirmRemove = $state(false);
  function startEdit(l: PositionLine) {
    editId = l.position.id;
    editQty = String(l.position.quantity).replace(".", ",");
    editPru = l.position.pru !== null ? String(+l.position.pru.toFixed(4)).replace(".", ",") : "";
    editPrice = "";
    editIndex = l.security.index_code;
    editSector = l.security.sector;
    editTer = l.security.ter !== null ? String(+(l.security.ter * 100).toFixed(2)).replace(".", ",") : "";
    confirmRemove = false;
  }
  async function saveEdit(l: PositionLine) {
    error = "";
    const q = parseNumber(editQty);
    if (q === null || q <= 0) return void (error = "Quantité invalide : écris par exemple 15 ou 2,5.");
    const p = editPru.trim() ? parseNumber(editPru) : null;
    if (editPru.trim() && (p === null || p <= 0)) return void (error = "Prix de revient invalide.");
    try {
      await api.positionSave(account.id, l.position.isin, l.security.name, q, p);
      const sec = { ...l.security };
      const ter = editTer.trim() ? parseNumber(editTer) : null;
      const changed = sec.index_code !== editIndex || sec.sector !== editSector || (ter === null ? null : ter / 100) !== sec.ter;
      if (changed) {
        if (editIndex && sec.kind !== "etf" && sec.kind !== "fonds") sec.kind = "etf";
        if (editSector && !editIndex) sec.kind = "action";
        await api.securityUpdate({ ...sec, index_code: editIndex, sector: editIndex ? null : editSector, ter: ter === null ? null : ter / 100 });
      }
      if (editPrice.trim()) {
        const px = parseNumber(editPrice);
        if (px === null || px <= 0) return void (error = "Cours invalide : écris par exemple 5,62.");
        await api.securitySetPrice(l.position.isin, today(), px);
      }
      editId = null;
      await load();
      onChanged();
    } catch (err) {
      error = errorMessage(err);
    }
  }
  async function removeLine(id: number) {
    if (!confirmRemove) return void (confirmRemove = true);
    try {
      await api.positionDelete(id);
      editId = null;
      await load();
      onChanged();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  // ------------------------------------------------------------ cash
  let cashInput = $state("");
  let editCash = $state(false);
  async function saveCash() {
    const c = cashInput.trim() ? parseEuros(cashInput) : 0;
    if (c === null || c < 0) return void (error = "Espèces invalides : écris par exemple 80 ou 1 250,50.");
    if (c === view?.cash_cents) return;
    try {
      await api.securitiesSetCash(account.id, c);
      await load();
      onChanged();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  // ------------------------------------------------------------ import
  // Documents are read off-screen: you can change page or close the
  // record, what was read is kept as a draft and found here.
  const secKind = $derived(`securities:${account.id}`);
  const reading = $derived(isReading(secKind));
  let preview = $state<SecImportPreview | null>(null);
  let keepTx = $state<Record<string, boolean>>({});
  let keepPos = $state<Record<string, boolean>>({});
  let fileInput: HTMLInputElement | undefined = $state();
  type SecDraft = { preview: SecImportPreview; keepTx: Record<string, boolean>; keepPos: Record<string, boolean> };
  const secTitle = () => `Documents de la banque à vérifier · ${account.name}`;
  const secSummary = (p: SecImportPreview) => `${p.txs.length} opération(s) et ${p.positions.length} ligne(s) lues, rien d'enregistré.`;
  const keeper = new DraftKeeper<SecDraft | null>({
    kind: () => secKind,
    title: secTitle,
    summary: () => (preview ? secSummary(preview) : ""),
    data: () => (preview ? { preview, keepTx, keepPos } : null),
    empty: (d) => d === null,
  });
  async function restoreImport() {
    const d = await keeper.load();
    if (d?.data && !preview) {
      keepTx = d.data.keepTx;
      keepPos = d.data.keepPos;
      preview = d.data.preview;
    }
  }
  async function dropImport() {
    const kind = secKind;
    preview = null;
    await keeper.finish();
    await api.deleteDraft(kind).catch(() => {});
    refreshWork();
  }
  function showPreview(p: SecImportPreview) {
    keepTx = Object.fromEntries(p.txs.map((t) => [t.reference, true]));
    keepPos = Object.fromEntries(p.positions.map((x) => [x.isin, true]));
    preview = p;
  }
  hostImport((k) => k === `securities:${account.id}`, {
    flush: () => keeper.flush(),
    ready: (j) => {
      if (j.errors.length) error = j.errors.join(" ");
      if (j.result) showPreview(j.result as SecImportPreview);
    },
  });
  function readFiles(files: File[]) {
    if (!files.length || reading) return;
    error = "";
    const id = account.id;
    const kind = secKind;
    const title = secTitle();
    runImport<File[], SecImportPreview>({
      kind,
      label: "Documents de la banque",
      items: [files],
      name: (fs) => fs.map((f) => f.name).join(", "),
      read: async (fs) => {
        const payload = await Promise.all(fs.map(async (f) => ({ name: f.name, bytes: Array.from(new Uint8Array(await f.arrayBuffer())) })));
        return [await api.securitiesImportPreview(id, payload)];
      },
      finish: async ([p]) => {
        if (!p) return { note: "" };
        await api.saveDraft({
          kind,
          title,
          summary: secSummary(p),
          updated_at: "",
          data: {
            preview: p,
            keepTx: Object.fromEntries(p.txs.map((t) => [t.reference, true])),
            keepPos: Object.fromEntries(p.positions.map((x) => [x.isin, true])),
          } satisfies SecDraft,
        });
        return { note: `${p.txs.length + p.positions.length} élément(s) à vérifier`, result: p };
      },
    });
  }
  const unreadable = $derived(preview ? preview.docs.filter((d) => d.kind === "inconnu" || (!d.txs.length && !d.positions.length)) : []);
  const notes = $derived(preview ? preview.docs.flatMap((d) => d.notes.map((n) => `${d.file} : ${n}`)) : []);
  async function commit() {
    if (!preview) return;
    const txs: SecTx[] = preview.txs.filter((t) => keepTx[t.reference]);
    const positions: ParsedLine[] = preview.positions.filter((p) => keepPos[p.isin]);
    try {
      const r = await api.securitiesImportCommit(account.id, txs, positions);
      view = r.view;
      await dropImport();
      info = `✓ ${r.saved.added} opération(s) et ${r.lines} ligne(s) enregistrées.`;
      setTimeout(() => (info = ""), 6000);
      onChanged();
      refreshQuotes(true);
    } catch (err) {
      error = errorMessage(err);
    }
  }
  const changeText = (c: LineChange) =>
    c.before_qty === 0 ? `nouvelle ligne : ${qty(c.after_qty)}` : c.after_qty === 0 ? `${qty(c.before_qty)} → vendue en totalité` : `${qty(c.before_qty)} → ${qty(c.after_qty)}`;
  const TX_LABEL: Record<SecTx["kind"], string> = { achat: "Achat", vente: "Vente", dividende: "Dividende" };

  // ------------------------------------------------------------ history
  let showTxs = $state(false);
  let txs = $state<SecTx[]>([]);
  async function toggleTxs() {
    showTxs = !showTxs;
    if (showTxs) txs = await api.secTxs(account.id);
  }
  let removingTx = $state<number | null>(null);
  async function deleteTx(id: number) {
    if (removingTx !== id) return void (removingTx = id);
    await api.secTxDelete(id);
    removingTx = null;
    txs = await api.secTxs(account.id);
    await load();
    onChanged();
  }

  /** Cursor in the field as soon as it opens, and field visible. */
  function focusNow(el: HTMLElement) {
    requestAnimationFrame(() => {
      el.focus();
      el.scrollIntoView?.({ block: "center" });
    });
  }

  const priceNote = (l: PositionLine) =>
    l.price_source === "pru"
      ? "cours inconnu : prix de revient retenu"
      : l.price_date
        ? `cours du ${date(l.price_date)}${l.price_source === "manuel" ? " (saisi)" : l.price_source === "operation" ? " (dernier achat)" : ""}`
        : "cours inconnu";
</script>

{#snippet tools()}
  {#if view?.lines.length}
    <button class="btn ghost small" disabled={refreshing} onclick={() => refreshQuotes(true)} title="Mettre à jour les cours maintenant">{refreshing ? "Cours…" : "⟳ Cours"}</button>
  {/if}
  {#if !adding && !preview}
    <button class="btn ghost small" disabled={reading} onclick={() => fileInput?.click()} title="Avis d'opéré, relevés de coupons BoursoBank ou fichier de positions">{reading ? "Lecture…" : "Importer"}</button>
    <button class="btn small" onclick={() => { adding = true; query = ""; hits = []; }}>+ Ligne</button>
  {/if}
{/snippet}

<div class="positions" use:dropzone={{ accept: [".pdf", ".csv", ".txt"], multiple: true, label: "des avis d'opéré, relevés de coupons ou positions", disabled: reading, onFiles: readFiles }}>
<SheetSection title="Portefeuille" id="positions" summary={view?.lines.length ? "" : status} collapsible={!view?.lines.length} bind:open actions={tools}>
  <input bind:this={fileInput} type="file" multiple accept=".pdf,.csv,.txt" hidden onchange={(e) => { readFiles([...(e.currentTarget.files ?? [])]); e.currentTarget.value = ""; }} />

  {#if view && !view.lines.length && !adding && !preview}
    <p class="muted small-note">
      Facultatif : note tes titres et leur quantité, et la valeur du compte suivra les cours de la bourse. Tu peux aussi glisser ici tes avis d'opéré. <Help topic="position.lines" />
    </p>
  {/if}

  {#if view?.lines.length}
    <ul class="lines">
      {#each view.lines as l (l.position.id)}
        <li>
          {#if editId === l.position.id}
            <div class="edit">
              <b>{l.security.name}</b>
              <span class="muted small-note">{l.security.isin} · {KIND_LABEL[l.security.kind]}</span>
              <div class="grid3">
                <label class="field"><span>Quantité <Help topic="position.quantity" /></span><input class="input num" bind:value={editQty} inputmode="decimal" /></label>
                <label class="field"><span>Prix d'achat moyen (PRU) <Help topic="position.pru" /></span><span class="money"><input class="input num" bind:value={editPru} inputmode="decimal" placeholder="facultatif" /></span></label>
                <label class="field"><span>Cours du jour <Help topic="position.price" /></span><span class="money"><input class="input num" bind:value={editPrice} inputmode="decimal" placeholder={l.price ? unitPrice(l.price).replace(" €", "") : "à saisir"} /></span></label>
              </div>
              {#if l.security.kind === "action"}
                <label class="field"><span>Secteur</span>
                  <select class="input" bind:value={editSector}><option value={null}>Non renseigné</option>{#each SECTORS as s}<option value={s.code}>{s.label}</option>{/each}</select>
                </label>
              {:else}
                <div class="grid2">
                  <label class="field"><span>Indice suivi <Help topic="security.index" /></span>
                    <select class="input" bind:value={editIndex}><option value={null}>Je ne sais pas</option>{#each INDICES as i}<option value={i.code}>{i.label}</option>{/each}</select>
                  </label>
                  <label class="field"><span>Frais du fonds <Help topic="security.ter" /></span><span class="pct"><input class="input num" bind:value={editTer} inputmode="decimal" placeholder="ex. 0,20" /><em>%</em></span></label>
                </div>
                {#if !editIndex && l.security.kind === "autre"}
                  <label class="field"><span>Ou, pour une action : secteur</span>
                    <select class="input" bind:value={editSector}><option value={null}>—</option>{#each SECTORS as s}<option value={s.code}>{s.label}</option>{/each}</select>
                  </label>
                {/if}
              {/if}
              <div class="actions">
                <button type="button" class="btn ghost small danger" onclick={() => removeLine(l.position.id)}>{confirmRemove ? "Retirer la ligne ?" : "Retirer"}</button>
                <span class="grow"></span>
                <button type="button" class="btn ghost small" onclick={() => (editId = null)}>Annuler</button>
                <button type="button" class="btn primary small" onclick={() => saveEdit(l)}>Enregistrer</button>
              </div>
            </div>
          {:else}
            <button class="line" onclick={() => startEdit(l)} title="Modifier la quantité, le prix de revient ou le cours">
              <span class="name" title="{l.security.name} · {l.security.isin} · {KIND_LABEL[l.security.kind]}{l.security.ter !== null ? ` · frais ${pct(l.security.ter, 2)} par an` : ''}">{l.security.name}</span>
              <span class="num right">{l.price_source === "pru" || !l.price ? "≈ " : ""}{money(l.value_cents)}</span>
              <span class="muted small-note sub" class:warn={l.stale}>{qty(l.position.quantity)} × {unitPrice(l.price)}{l.native_price !== null ? ` (${moneyIn(Math.round(l.native_price * 100), l.security.currency)})` : ""}{l.stale || l.price_source !== "marche" ? ` · ${priceNote(l)}` : ""}</span>
              <span class="num right small-note" class:up={(l.gain_cents ?? 0) > 0} class:down={(l.gain_cents ?? 0) < 0}>
                {#if l.gain_cents !== null}{signedMoney(l.gain_cents)}{l.gain_pct !== null ? ` (${pct(l.gain_pct)})` : ""}{:else}<span class="muted">PRU ?</span>{/if}
                {#if l.fx_effect_cents}<span class="muted fxe" title="Part de la plus-value due à la variation du {l.security.currency} face à l'euro depuis tes achats (taux BCE)">dont change {signedMoney(l.fx_effect_cents)}</span>{/if}
              </span>
            </button>
          {/if}
        </li>
      {/each}
      <li>
        {#if editCash}
          <div class="cash-edit">
            <label class="field"><span>Espèces sur le compte <Help topic="position.cash" /></span>
              <span class="money"><input class="input num" bind:value={cashInput} inputmode="decimal" placeholder="0" use:focusNow
                onkeydown={(e) => { if (e.key === "Enter") { e.preventDefault(); saveCash().then(() => (editCash = false)); } if (e.key === "Escape") { e.stopPropagation(); editCash = false; } }} /></span></label>
            <button type="button" class="btn ghost small" onclick={() => (editCash = false)}>Annuler</button>
            <button type="button" class="btn primary small" onclick={() => saveCash().then(() => (editCash = false))}>OK</button>
          </div>
        {:else}
          <button class="line" onclick={() => { cashInput = view?.cash_cents ? (view.cash_cents / 100).toFixed(2).replace(".", ",") : ""; editCash = true; }} title="Modifier les espèces">
            <span class="name">Espèces</span>
            <span class="num right">{money(view.cash_cents)}</span>
            <span class="muted small-note sub">argent pas encore investi</span>
            <span></span>
          </button>
        {/if}
      </li>
    </ul>
    {#if view.gain_cents !== null}
      <div class="gain-row">
        <span>Gain sur tes titres <Help topic="position.gain" /></span>
        <b class="num" class:up={view.gain_cents > 0} class:down={view.gain_cents < 0}>{signedMoney(view.gain_cents)}</b>
        <span class="muted small-note">sur {money0(view.cost_cents ?? 0)} de prix de revient</span>
        {#if view.dividends_cents}<span class="muted small-note right">+ {money0(view.dividends_cents)} de dividendes</span>{:else}<span></span>{/if}
      </div>
    {/if}
  {/if}

  {#if view?.realized?.length}
    {@const isPea = account.kind === "pea" || account.kind === "pea_pme"}
    <details class="realized">
      <summary>
        Titres vendus : plus-values réalisées <Help topic="position.realized" />
      </summary>
      <ul class="years">
        {#each realizedYears as y (y.year)}
          <li>
            <span><b>{y.year}</b> · {y.sales} vente{y.sales > 1 ? "s" : ""}</span>
            {#if y.gain !== null}
              <b class="num" class:up={y.gain > 0} class:down={y.gain < 0}>{signedMoney(y.gain)}</b>
            {:else}
              <span class="muted small-note">achats manquants : importe les avis d'opéré d'achat</span>
            {/if}
            <span class="muted small-note">
              {#if isPea}dans le PEA, rien à déclarer
              {:else if y.gain !== null}case {y.gain >= 0 ? "3VG" : "3VH"} en {y.year + 1} (préremplie si ta banque est française){/if}
            </span>
          </li>
        {/each}
      </ul>
      {#if view.sold_also_elsewhere?.length}
        <p class="field-warn">À vérifier : {view.sold_also_elsewhere.join(", ")} figure aussi sur un autre de tes comptes-titres. Thunes calcule un prix moyen par compte ; calculé sur tous tes comptes, le gain peut être différent.</p>
      {/if}
      <ul class="txs">
        {#each view.realized as r (r.tx_id)}
          <li>
            <span><span class="muted nowrap">{date(r.date)}</span> {qty(r.quantity)} × {r.name}</span>
            <span class="num">{money(r.proceeds_cents)}
              {#if r.gain_cents !== null}<span class="muted"> · prix d'achat {money(r.cost_cents ?? 0)} · </span><b class:up={r.gain_cents > 0} class:down={r.gain_cents < 0}>{signedMoney(r.gain_cents)}</b>
              {:else}<span class="muted"> · prix d'achat inconnu</span>{/if}
            </span>
          </li>
        {/each}
      </ul>
    </details>
  {/if}

  {#if adding}
    <form class="add" onsubmit={addLine}>
      <label class="field search">
        <span>Titre <Help topic="position.isin" /></span>
        <input class="input" bind:value={query} oninput={onQuery} placeholder="Nom, mnémonique (CW8) ou ISIN" autocomplete="off" use:focusNow />
        {#if hits.length}
          <ul class="hits" role="listbox">
            {#each hits as h (h.isin)}
              <li><button type="button" onclick={() => pick(h)}>
                <span>{h.name}</span>
                <span class="muted small-note">{h.isin}{h.symbol ? ` · ${h.symbol.split(".")[0]}` : ""} · {KIND_LABEL[h.kind]}{h.pea ? " · PEA" : h.pea === false ? " · hors PEA" : ""}{h.ter !== null ? ` · ${pct(h.ter, 2)}/an` : ""}</span>
              </button></li>
            {/each}
          </ul>
        {/if}
      </label>
      {#if unknownIsin}
        <label class="field"><span>Nom du titre (facultatif)</span><input class="input" bind:value={newName} placeholder="Thunes le cherchera avec les cours" /></label>
      {/if}
      <div class="grid2">
        <label class="field"><span>Quantité détenue <Help topic="position.quantity" /></span><input class="input num" bind:value={newQty} inputmode="decimal" placeholder="15" /></label>
        <label class="field"><span>Prix d'achat moyen (PRU) <Help topic="position.pru" /></span><span class="money"><input class="input num" bind:value={newPru} inputmode="decimal" placeholder="facultatif" /></span></label>
      </div>
      {#each addChecks as c}<small class={c.level === "block" ? "field-error" : "field-warn"}>{c.message}</small>{/each}
      {#if account.kind !== "cto" && hits.find((h) => h.isin === picked?.isin)?.pea === false}
        <small class="field-warn">Ce titre n'est en principe pas éligible au PEA : vérifie le compte choisi.</small>
      {/if}
      <div class="actions">
        <button type="button" class="btn ghost small" onclick={() => (adding = false)}>Annuler</button>
        <button class="btn primary small" disabled={!(picked || unknownIsin) || !newQty.trim()}>Ajouter la ligne</button>
      </div>
    </form>
    {#if !view?.lines.length}
      <label class="field cash">
        <span>Espèces sur le compte <Help topic="position.cash" /></span>
        <span class="money"><input class="input num" bind:value={cashInput} inputmode="decimal" placeholder="0" onchange={saveCash} /></span>
      </label>
    {/if}
  {/if}

  {#if preview}
    <div class="preview">
      <b>Vérifie avant d'enregistrer</b>
      {#if preview.envelope_warning}<small class="field-warn">{preview.envelope_warning}</small>{/if}
      {#if preview.changes.length}
        <ul class="changes">
          {#each preview.changes as c (c.isin)}
            <li><span>{c.name || c.isin}</span><span class="num muted">{changeText(c)}{c.after_pru !== null && c.after_qty > 0 ? ` · PRU ${unitPrice(c.after_pru)}` : ""}</span></li>
          {/each}
        </ul>
      {/if}
      {#if preview.txs.length}
        <ul class="txs">
          {#each preview.txs as t (t.reference)}
            <li>
              <label class="check"><input type="checkbox" bind:checked={keepTx[t.reference]} />
                <span class="muted nowrap">{date(t.date)}</span> <span>{TX_LABEL[t.kind]} · {t.name}</span></label>
              <span class="num">{t.kind === "dividende" ? "+" : ""}{money(t.net_cents)}{t.kind !== "dividende" ? ` · ${qty(t.quantity)} × ${unitPrice(t.unit_price)}` : ""}</span>
            </li>
          {/each}
        </ul>
      {/if}
      {#if preview.positions.length}
        <ul class="txs">
          {#each preview.positions as p (p.isin)}
            <li><label class="check"><input type="checkbox" bind:checked={keepPos[p.isin]} /> <span>{p.name || p.isin}</span></label>
              <span class="num">{qty(p.quantity)}{p.pru ? ` · PRU ${unitPrice(p.pru)}` : ""}</span></li>
          {/each}
        </ul>
      {/if}
      {#if preview.duplicates}<p class="muted small-note">{preview.duplicates} opération(s) déjà enregistrée(s), ignorée(s).</p>{/if}
      {#each unreadable as d}<small class="field-warn">{d.file} : rien n'a pu être lu.</small>{/each}
      {#each notes as n}<small class="field-warn">{n}</small>{/each}
      <div class="actions">
        <button class="btn ghost small" onclick={dropImport}>Annuler</button>
        <button class="btn primary small" disabled={!Object.values(keepTx).some(Boolean) && !Object.values(keepPos).some(Boolean)} onclick={commit}>Enregistrer</button>
      </div>
    </div>
  {/if}

  {#if view?.lines.length || view?.txs}
    <div class="foot">
      {#if view?.txs}
        <button class="link small-note" onclick={toggleTxs} aria-expanded={showTxs}>{showTxs ? "▾" : "▸"} {view.txs} opération{view.txs > 1 ? "s" : ""} importée{view.txs > 1 ? "s" : ""}{view.dividends_cents ? ` · ${money0(view.dividends_cents)} de dividendes` : ""}</button>
      {:else}<span></span>{/if}
      {#if view?.lines.length}<span class="muted small-note">{status}</span>{/if}
    </div>
  {/if}
  {#if view?.txs}
    {#if showTxs}
      <ul class="txs">
        {#each txs as t (t.id)}
          <li>
            <span><span class="muted nowrap">{date(t.date)}</span> {TX_LABEL[t.kind]} · {t.name}</span>
            <span class="num">{money(t.net_cents)}
              <button class="btn ghost small" class:danger={removingTx === t.id} onclick={() => deleteTx(t.id)} aria-label="Retirer cette opération">{removingTx === t.id ? "Retirer ?" : "✕"}</button></span>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}

  {#if info}<p class="field-ok small-note" role="status">{info}</p>{/if}
  {#if error}<p class="field-error">{error}</p>{/if}
</SheetSection>
</div>

<style>
  .positions { display: flex; flex-direction: column; flex: none; }
  .realized { margin-top: 8px; }
  .realized summary { cursor: pointer; font-size: 13px; }
  .realized .years { list-style: none; padding: 0; margin: 6px 0; display: flex; flex-direction: column; gap: 4px; }
  .realized .years li { display: flex; gap: 10px; align-items: baseline; flex-wrap: wrap; }
  .small-note { font-size: 12px; }
  p { margin: 0; }
  ul { list-style: none; margin: 0; padding: 0; }
  .lines { display: flex; flex-direction: column; }
  .lines li { border-bottom: 1px solid var(--border); }
  .line { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 2px 12px; width: 100%; padding: 7px 0; background: none; border: 0; color: inherit; font: inherit; text-align: left; cursor: pointer; }
  .line:hover { background: var(--surface-2); }
  .name { font-size: 13px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .right { text-align: right; }
  .num { font-variant-numeric: tabular-nums; white-space: nowrap; }
  .sub { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .gain-row { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 0 12px; font-size: 13px; align-items: baseline; }
  .foot { display: flex; justify-content: space-between; gap: 8px; align-items: baseline; }
  .foot .muted::first-letter { text-transform: uppercase; }
  .cash-edit { display: flex; gap: 8px; align-items: flex-end; padding: 6px 0; }
  .cash-edit .field { flex: 1; }
  .edit, .add, .preview { display: flex; flex-direction: column; gap: 6px; padding: 8px; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--surface-2); }
  .grid2 { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 8px; }
  .grid3 { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) minmax(0, 1fr); gap: 8px; }
  .actions { display: flex; gap: 8px; align-items: center; justify-content: flex-end; flex-wrap: wrap; }
  .grow { flex: 1; }
  .search { position: relative; }
  .hits { position: absolute; top: 100%; left: 0; right: 0; z-index: 5; background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius-sm); box-shadow: var(--shadow); max-height: 260px; overflow-y: auto; }
  .hits button { display: flex; flex-direction: column; width: 100%; padding: 6px 8px; background: none; border: 0; color: inherit; font: inherit; text-align: left; cursor: pointer; }
  .hits button:hover { background: var(--surface-2); }
  .changes li, .txs li { display: flex; justify-content: space-between; gap: 8px; font-size: 12px; padding: 3px 0; align-items: center; }
  .check { display: flex; gap: 6px; align-items: center; cursor: pointer; min-width: 0; }
  .nowrap { white-space: nowrap; }
  .cash { max-width: 220px; }
  .link { background: none; border: 0; padding: 0; color: var(--accent); cursor: pointer; text-align: left; font: inherit; font-size: 12px; }
  .warn { color: var(--warn); }
  .up { color: var(--good); }
  .down { color: var(--bad); }
  .muted { color: var(--text-secondary); }
  .pct { position: relative; display: block; }
  .pct .input { width: 100%; padding-right: 28px; text-align: right; }
  .pct em { position: absolute; right: 10px; top: 50%; transform: translateY(-50%); font-style: normal; color: var(--text-muted); font-size: 12px; }
  :global(.positions.drop-over) { outline: 2px dashed var(--accent); outline-offset: 2px; border-radius: var(--radius); }
  .fxe { display: block; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .grid3 { grid-template-columns: minmax(0, 1fr); }
  }
</style>
