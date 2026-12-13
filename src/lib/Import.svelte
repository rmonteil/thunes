<script lang="ts" module>
  export const IMPORT_EXT = [".csv", ".ofx", ".qfx", ".pdf", ".txt", ".tsv"];
</script>

<script lang="ts">
  import DateField from "./DateField.svelte";
  import { go, nav, openAccount, openCrypto, openOperations } from "./nav.svelte";
  import { routeTaxNotices } from "./taxNoticeFiles";
  import {
    api,
    errorMessage,
    type Account,
    type AccountKind,
    type CryptoPreview,
    type ImportPreview,
    type ImportRecord,
    type ProposedValuation,
  } from "./api";
  import { KIND_LABELS, date, money, parseEuros, signedMoney } from "./format";
  import ImportBatch from "./ImportBatch.svelte";
  import { dropzone } from "./drop.svelte";
  import { onMount } from "svelte";
  import { DraftKeeper, fromB64, takeResume, toB64 } from "./drafts.svelte";
  import SavedBadge from "./SavedBadge.svelte";
  import { hostImport, importSaved, reading, runImport } from "./imports.svelte";
  import ResumeBanner from "./ResumeBanner.svelte";

  let { accounts, onChanged }: { accounts: Account[]; onChanged: () => void } = $props();

  const NEW = -1;
  const kinds = (Object.keys(KIND_LABELS) as AccountKind[]).filter((k) => k !== "immobilier");
  const targets = $derived(accounts.filter((a) => !a.archived && a.kind !== "immobilier"));

  let file = $state<{ name: string; bytes: number[] } | null>(null);
  let preview = $state<ImportPreview | null>(null);
  let rows = $state<ProposedValuation[]>([]);
  let accountId = $state<number>(NEW);
  let newName = $state("");
  let newInstitution = $state("");
  let newKind = $state<AccountKind>("compte_courant");
  let closingDate = $state("");
  let closingValue = $state("");
  let showClosing = $state(false);
  let showOps = $state(false);
  let acceptErrors = $state(false);
  let busy = $state(false);
  let error = $state("");
  let done = $state("");
  /** Account fed by the last import, to go straight to it. */
  let doneAccount = $state<number | null>(null);
  let history = $state<ImportRecord[]>([]);
  let confirmUndo = $state<number | null>(null);
  /** Several files dropped: bulk import. */
  let batch = $state<File[] | null>(null);

  // Crypto histories (Coinbase, Binance): they go to « Mes cryptos », not into an account.
  let crypto = $state<{ name: string; bytes: number[]; preview: CryptoPreview }[]>([]);
  let cryptoDone = $state(false);
  /**
   * Every CSV first goes through the crypto reader (Coinbase, Binance, in French or English):
   * if recognized, it goes to « Mes cryptos », wherever it was dropped.
   */
  async function sortCrypto(files: File[]): Promise<File[]> {
    const rest: File[] = [];
    for (const f of files) {
      if (!/\.(csv|tsv|txt)$/i.test(f.name)) {
        rest.push(f);
        continue;
      }
      const bytes = Array.from(new Uint8Array(await f.arrayBuffer()));
      const preview = await api.cryptoImportPreview(bytes, f.name);
      if (preview) crypto = [...crypto.filter((c) => c.name !== f.name), { name: f.name, bytes, preview }];
      else if (/binance|coinbase/i.test(f.name))
        error = `${f.name} : cet export n'est pas encore reconnu. Sur Binance, l'export le plus complet est Commandes › Historique des transactions › Générer tous les relevés ; sur Coinbase, Profil › Relevés › Générer un rapport.`;
      else rest.push(f);
    }
    return rest;
  }
  // Import and price lookup in the background: you can switch pages.
  const cryptoBusy = $derived(reading("import-crypto"));
  hostImport("import-crypto", {
    flush: () => cryptoKeeper.flush(),
    ready: (j) => {
      if (j.result) {
        done = j.result as string;
        cryptoDone = true;
        crypto = [];
        cryptoKeeper.finish();
      }
      if (j.errors.length) error = j.errors.join(" ");
      onChanged();
    },
  });
  function importCrypto() {
    error = "";
    const lines: string[] = [];
    const missing = new Set<string>();
    runImport<{ name: string; bytes: number[] }, true>({
      kind: "import-crypto",
      label: "Historique crypto",
      items: crypto.map((c) => ({ name: c.name, bytes: c.bytes })),
      name: (c) => c.name,
      read: async (c) => {
        const r = await api.cryptoImport(c.bytes, c.name);
        const { added, duplicates, replaced } = r.saved;
        lines.push(
          `${c.name} : ` +
            (added
              ? `${added} opération(s) ajoutée(s)${duplicates ? `, ${duplicates} déjà présente(s)` : ""}${replaced ? `, ${replaced} ancienne(s) lecture(s) remplacée(s)` : ""}.`
              : `${replaced ? `${replaced} ancienne(s) lecture(s) corrigée(s), ` : "rien de nouveau, "}les ${duplicates} opération(s) étaient déjà importées.`),
        );
        r.prices.missing.forEach((m) => missing.add(m));
        return [true];
      },
      finish: async (ok, errors) => {
        importSaved();
        if (!ok.length) return { note: "" };
        // Everything is saved: the import list is no longer needed (except files with errors).
        if (!errors.length) await api.deleteDraft("import-crypto").catch(() => {});
        return {
          note: "importé dans Mes cryptos",
          result: `Historique crypto importé. ${lines.join(" ")}${missing.size ? ` Cours introuvables : ${[...missing].join(", ")}.` : ""}`,
        };
      },
    });
  }
  const CRYPTO_KIND_LABELS: Record<string, string> = { buy: "achats", sell: "ventes", trade: "échanges", deposit: "réceptions", withdrawal: "envois", reward: "revenus", fee: "frais", spend: "paiements" };

  async function pickMany(list: FileList | File[] | null | undefined) {
    let files = Array.from(list ?? []);
    error = "";
    done = "";
    cryptoDone = false;
    busy = true;
    try {
      // A tax notice is not a statement: it goes to « Mon impôt ».
      files = (await routeTaxNotices(files)).rest;
      files = await sortCrypto(files);
    } catch (e) {
      error = errorMessage(e);
      return;
    } finally {
      busy = false;
    }
    if (!files.length) return;
    if (files.length > 1) {
      error = "";
      done = "";
      batch = files;
    } else pick(files[0]);
  }

  // Files dropped elsewhere in the app (outside a drop zone): they land here.
  $effect(() => {
    const files = nav.dropFiles;
    if (!files) return;
    nav.dropFiles = null;
    preview = null;
    batch = null;
    pickMany(files);
  });

  // ---------------------------------------------------------------- drafts
  // Reviewed import of a file: the file (encrypted in the vault) and the choices.
  const MAX_FILE_DRAFT = 15 * 1024 * 1024;
  interface SingleDraft {
    file: { name: string; b64: string };
    accountId: number;
    newName: string;
    newInstitution: string;
    newKind: AccountKind;
    closingDate: string;
    closingValue: string;
    /** Dates of the checked values. */
    selected: string[];
    acceptErrors: boolean;
  }
  let fileB64 = "";
  const single = new DraftKeeper<SingleDraft | null>({
    kind: "import",
    title: () => `Import vérifié · ${file?.name ?? "fichier"}`,
    summary: () => {
      const n = preview?.analysis.operations.filter((o) => !o.duplicate).length ?? 0;
      return `${n} opération(s) et ${rows.filter((r) => r.selected).length} valeur(s) prêtes, rien d'enregistré.`;
    },
    data: () =>
      file && preview && fileB64
        ? {
            file: { name: file.name, b64: fileB64 },
            accountId,
            newName,
            newInstitution,
            newKind,
            closingDate,
            closingValue,
            selected: rows.filter((r) => r.selected).map((r) => r.date),
            acceptErrors,
          }
        : null,
    empty: (d) => d === null,
    paused: () => busy,
  });
  // Crypto histories read but not yet imported.
  type CryptoDraft = { name: string; b64: string; preview: CryptoPreview }[];
  const cryptoKeeper = new DraftKeeper<CryptoDraft>({
    kind: "import-crypto",
    title: () => `Historique crypto · ${crypto.map((c) => c.preview.label).join(", ")}`,
    summary: () => `${crypto.reduce((n, c) => n + c.preview.count, 0)} opération(s) lues, pas encore importées.`,
    data: () => crypto.filter((c) => c.bytes.length <= MAX_FILE_DRAFT).map((c) => ({ name: c.name, b64: toB64(c.bytes), preview: c.preview })),
    empty: (d) => d.length === 0,
  });

  async function restoreSingle(d: SingleDraft) {
    file = { name: d.file.name, bytes: fromB64(d.file.b64) };
    fileB64 = d.file.b64;
    closingDate = d.closingDate;
    closingValue = d.closingValue;
    showClosing = !!(d.closingDate || d.closingValue);
    await analyse(d.accountId);
    if (!preview) return;
    accountId = d.accountId;
    newName = d.newName;
    newInstitution = d.newInstitution;
    newKind = d.newKind;
    const sel = new Set(d.selected);
    for (const r of rows) r.selected = sel.has(r.date);
    acceptErrors = d.acceptErrors;
  }

  /** Bulk import kept as a draft: reopened as is. */
  function resumeBatch() {
    preview = null;
    batch = [];
  }
  async function resumeSingle() {
    const d = await api.getDraft<SingleDraft | null>("import");
    if (d?.data) {
      batch = null;
      await restoreSingle(d.data);
    }
  }
  function resumeKind(kind: string) {
    if (kind === "import-batch") resumeBatch();
    else if (kind === "import") resumeSingle();
    else if (kind === "import-crypto") cryptoKeeper.load().then((d) => restoreCrypto(d?.data));
  }
  function restoreCrypto(d: CryptoDraft | undefined) {
    if (!d?.length) return;
    const names = new Set(crypto.map((c) => c.name));
    crypto = [...crypto, ...d.filter((c) => !names.has(c.name)).map((c) => ({ name: c.name, bytes: fromB64(c.b64), preview: c.preview }))];
  }

  onMount(async () => {
    const [d1, d2] = await Promise.all([single.load(), cryptoKeeper.load()]);
    restoreCrypto(d2?.data);
    const asked = takeResume("import") ?? takeResume("import-batch") ?? takeResume("import-crypto");
    if (asked === "import-batch") resumeBatch();
    else if (d1?.data && !file && !batch) await restoreSingle(d1.data);
  });
  // « Reprendre » chosen while the page is already open.
  $effect(() => {
    const r = nav.resume;
    if (!r || !r.startsWith("import")) return;
    nav.resume = null;
    resumeKind(r);
  });

  async function loadHistory() {
    history = await api.listImports();
  }
  loadHistory();

  // File read in the background: you can switch pages; the parsed statement is
  // kept as a draft (« À reprendre ») and found again here.
  type Picked = { name: string; bytes: number[]; b64: string; preview: ImportPreview };
  const readingOne = $derived(reading("import"));
  hostImport("import", {
    ready: (j) => {
      const r = j.result as Picked | undefined;
      if (j.errors.length) error = j.errors.join(" ");
      if (!r) return;
      batch = null;
      file = { name: r.name, bytes: r.bytes };
      fileB64 = r.b64;
      closingDate = "";
      closingValue = "";
      showClosing = false;
      applyPreview(r.preview, null);
    },
  });
  // A bulk import in progress or finished while away: reopen it.
  hostImport("import-batch", {
    ready: () => {
      if (!batch) {
        preview = null;
        batch = [];
      }
    },
  });
  if (reading("import-batch")) batch = [];

  /** Default choice for a parsed statement: recognized account, or a new account named after the bank. */
  function defaults(p: ImportPreview, fileName: string) {
    const base = p.institution ? `${p.institution}` : fileName.replace(/\.[^.]+$/, "");
    const f = p.format.toLowerCase();
    return {
      accountId: p.account_id ?? NEW,
      newName: p.account_kind ? `${base} ${KIND_LABELS[p.account_kind]}` : base,
      newInstitution: p.institution ?? "",
      newKind: p.account_kind ?? (f.includes("pdf") && p.institution === "Yomoni" ? "assurance_vie" : ("compte_courant" as AccountKind)),
      closingDate: p.analysis.needs_closing_balance && p.analysis.period ? p.analysis.period[1] : "",
    };
  }

  function pick(f: File | undefined) {
    if (!f || readingOne) return;
    error = "";
    done = "";
    single.finish();
    preview = null;
    file = null;
    runImport<File, Picked>({
      kind: "import",
      label: "Relevé",
      items: [f],
      read: async (f) => {
        const buf = new Uint8Array(await f.arrayBuffer());
        const bytes = Array.from(buf);
        const p = await api.importPreview(f.name, bytes, null, null, null);
        return [{ name: f.name, bytes, b64: buf.length <= MAX_FILE_DRAFT ? toB64(buf) : "", preview: p }];
      },
      finish: async ([r]) => {
        if (!r) return { note: "" };
        const d = defaults(r.preview, r.name);
        const n = r.preview.analysis.operations.filter((o) => !o.duplicate).length;
        if (r.b64)
          await api.saveDraft({
            kind: "import",
            title: `Import vérifié · ${r.name}`,
            summary: `${n} opération(s) et ${r.preview.analysis.valuations.filter((v) => v.selected).length} valeur(s) prêtes, rien d'enregistré.`,
            updated_at: "",
            data: {
              file: { name: r.name, b64: r.b64 },
              accountId: d.accountId,
              newName: d.newName,
              newInstitution: d.newInstitution,
              newKind: d.newKind,
              closingDate: d.closingDate,
              closingValue: "",
              selected: r.preview.analysis.valuations.filter((v) => v.selected).map((v) => v.date),
              acceptErrors: false,
            } satisfies SingleDraft,
          });
        return { note: `${n} opération${n > 1 ? "s" : ""} à vérifier`, result: r };
      },
    });
  }

  /** Reads the file on the Rust side and builds the preview. Nothing is saved. */
  async function analyse(forAccount: number | null) {
    if (!file) return;
    busy = true;
    error = "";
    try {
      const cents = closingValue.trim() ? parseEuros(closingValue) : null;
      if (closingValue.trim() && cents === null) throw "Solde de fin invalide.";
      const p = await api.importPreview(
        file.name,
        file.bytes,
        forAccount === NEW ? null : forAccount,
        cents !== null && closingDate ? closingDate : null,
        cents !== null && closingDate ? cents : null,
      );
      applyPreview(p, forAccount);
    } catch (e) {
      preview = null;
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  function applyPreview(p: ImportPreview, forAccount: number | null) {
    preview = p;
    rows = p.analysis.valuations.map((v) => ({ ...v }));
    acceptErrors = false;
    const d = defaults(p, file?.name ?? p.file_name);
    if (forAccount === null) {
      accountId = d.accountId;
      newName = d.newName;
      newInstitution = d.newInstitution;
      newKind = d.newKind;
    }
    if (p.analysis.needs_closing_balance) {
      showClosing = true;
      if (!closingDate && d.closingDate) closingDate = d.closingDate;
    }
  }

  function changeAccount() {
    analyse(accountId);
  }

  function reset() {
    single.finish();
    fileB64 = "";
    file = null;
    preview = null;
    rows = [];
    error = "";
  }

  const hasErrors = $derived(preview?.analysis.checks.some((c) => c.level === "error") ?? false);
  const selected = $derived(rows.filter((r) => r.selected));
  /** Values already present with a different amount, left unchecked. */
  const differing = $derived(
    rows.filter(
      (r) =>
        !r.selected &&
        r.existing &&
        (r.existing.value_cents !== r.value_cents ||
          (r.invested_cents !== null && r.invested_cents !== r.existing.invested_cents)),
    ),
  );
  function replaceDiffering() {
    for (const r of differing) r.selected = true;
  }
  const hasInvested = $derived(rows.some((r) => r.invested_cents !== null));
  const newOps = $derived(preview?.analysis.operations.filter((o) => !o.duplicate) ?? []);
  const canSave = $derived(
    !!preview &&
      !busy &&
      (selected.length > 0 || newOps.length > 0) &&
      (!hasErrors || acceptErrors) &&
      (accountId !== NEW || newName.trim().length > 0),
  );

  async function save() {
    if (!preview || !file) return;
    busy = true;
    error = "";
    try {
      const r = await api.importCommit({
        file_name: preview.file_name,
        file_hash: preview.file_hash,
        format: preview.format,
        account_hint: preview.account_hint,
        account_id: accountId === NEW ? null : accountId,
        new_account: accountId === NEW ? { name: newName.trim(), institution: newInstitution.trim(), kind: newKind } : null,
        operations: newOps.map((o) => ({ date: o.date, label: o.label, amount_cents: o.amount_cents })),
        fingerprints: newOps.map((o) => o.fingerprint),
        valuations: selected.map((v) => ({ date: v.date, value_cents: v.value_cents, invested_cents: v.invested_cents })),
      });
      const name = accountId === NEW ? newName.trim() : targets.find((a) => a.id === accountId)?.name;
      done = `Import enregistré dans « ${name} » : ${r.operations_added} opération(s) et ${r.valuations_written} valeur(s).`;
      doneAccount = r.account_id;
      reset();
      await loadHistory();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  async function undo(id: number) {
    try {
      await api.undoImport(id);
      confirmUndo = null;
      await loadHistory();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const ICON = { ok: "✓", info: "i", warning: "!", error: "✕" } as const;
  const SOURCE = (s: string) =>
    s === "manual" ? "saisie" : s === "import" ? "import" : s === "estimation" || s === "achat" ? "estimation" : "synchro";
</script>

{#if done}
  <p class="done">✓ {done}
    {#if doneAccount !== null}
      <button class="bridge" onclick={() => { go("patrimoine", "comptes"); openAccount(doneAccount!); }}>Voir le compte</button>
      <button class="bridge" onclick={() => { openOperations({ accountIds: [doneAccount!] }); }}>Voir les opérations</button>
    {/if}
    {#if cryptoDone}
      <button class="bridge" onclick={() => { openCrypto("positions"); }}>Voir mes cryptos</button>
      <button class="bridge" onclick={() => { openCrypto("impots"); }}>Ce que je dois déclarer</button>
    {/if}
  </p>
{/if}
{#if error}<p class="error">{error}</p>{/if}

<ResumeBanner
  kinds={["import", "import-batch", "import-crypto"]}
  hide={[...(batch ? ["import-batch"] : []), ...(preview ? ["import"] : []), ...(crypto.length ? ["import-crypto"] : [])]}
  onResume={resumeKind}
/>

{#if crypto.length}
  <section class="card crypto">
    <h2>Historique crypto à importer</h2>
    {#each crypto as c, i (c.name)}
      <div class="crow">
        <div>
          <strong>{c.preview.label}</strong> · {c.preview.format}
          <div class="muted small">
            {c.name} · {c.preview.count} opération(s){#if c.preview.first} du {date(c.preview.first)} au {date(c.preview.last!)}{/if}
            {#if c.preview.known} · {c.preview.known} déjà importée(s){/if}
          </div>
          <div class="muted small">
            {Object.entries(c.preview.kinds).map(([k, n]) => `${n} ${CRYPTO_KIND_LABELS[k] ?? k}`).join(" · ")} · {c.preview.assets.slice(0, 10).join(", ")}{c.preview.assets.length > 10 ? "…" : ""}
          </div>
          {#if c.preview.note}<div class="muted small">{c.preview.note}</div>{/if}
          {#if c.preview.skipped.length}
            <details class="small"><summary class="muted">{c.preview.skipped.reduce((s, [, n]) => s + n, 0)} ligne(s) laissée(s) de côté (mouvements internes, euros…)</summary>
              <ul>{#each c.preview.skipped as [what, n]}<li>{what} : {n}</li>{/each}</ul>
            </details>
          {/if}
        </div>
        <button class="btn ghost" onclick={() => (crypto = crypto.filter((_, j) => j !== i))} aria-label="Retirer">✕</button>
      </div>
    {/each}
    <p class="muted small">
      Les cryptos forment un seul portefeuille : les transferts d'une plateforme à l'autre seront reliés automatiquement et ne
      compteront pas comme des ventes. Tu pourras tout vérifier dans « Mes cryptos ».
    </p>
    <div class="actions">
      <SavedBadge keeper={cryptoKeeper as DraftKeeper<unknown>} what="la liste" />
      <button class="btn ghost" onclick={() => { crypto = []; cryptoKeeper.finish(); }}>Annuler</button>
      <button class="btn primary" disabled={busy || cryptoBusy} onclick={importCrypto}>{cryptoBusy ? "Import et cours…" : "Importer dans Mes cryptos"}</button>
    </div>
  </section>
{:else if batch}
  <ImportBatch
    files={batch}
    {accounts}
    onClose={() => (batch = null)}
    onDone={(msg) => {
      batch = null;
      done = msg;
      loadHistory();
      onChanged();
    }}
  />
{:else if !preview}
  <section class="card">
    <label
      class="drop"
      use:dropzone={{ accept: IMPORT_EXT, multiple: true, label: "relevés et exports", disabled: busy || readingOne, onFiles: pickMany }}
    >
      <input type="file" multiple accept={IMPORT_EXT.join(",")} onchange={(e) => pickMany((e.target as HTMLInputElement).files)} />
      <span class="big">{busy || readingOne ? "Lecture…" : "Dépose un ou plusieurs relevés ici, ou clique pour les choisir"}</span>
      <span class="muted">CSV, OFX ou PDF, jusqu'à des dizaines de relevés d'un coup. Rien n'est enregistré avant ta validation.</span>
    </label>
    <div class="howto">
      <div>
        <h3>BoursoBank</h3>
        <p class="muted">Compte → Mouvements → choisis la période → <b>Exporter</b> en CSV ou OFX. Les relevés PDF mensuels (Documents → Relevés) sont lus opération par opération.</p>
      </div>
      <div>
        <h3>La Banque Postale</h3>
        <p class="muted">Mes comptes → Télécharger les opérations, au format CSV ou OFX. Les relevés PDF mensuels marchent aussi, opérations comprises : dépose-les tous d'un coup pour remonter loin dans le passé.</p>
      </div>
      <div>
        <h3>Coinbase et Binance</h3>
        <p class="muted">Coinbase : Profil → Relevés → <b>Générer un rapport</b> (CSV). Binance : Commandes → Historique des transactions → <b>Générer tous les relevés</b>. Tout l'historique, depuis le premier achat, pour la plus-value et la déclaration.</p>
      </div>
      <div>
        <h3>Yomoni</h3>
        <p class="muted">Documents → relevés de situation en PDF : la valeur du contrat et le total versé sont repérés et te sont montrés avant import.</p>
      </div>
    </div>
  </section>

  {#if history.length}
    <section class="card">
      <h2>Imports précédents</h2>
      <table>
        <thead><tr><th>Fichier</th><th>Compte</th><th>Période</th><th class="num">Opérations</th><th class="num">Valeurs</th><th>Importé</th><th></th></tr></thead>
        <tbody>
          {#each history as h (h.id)}
            <tr class:misread={h.misread}>
              <td class="file-name" title={h.file_name}>{h.file_name}<span class="muted small"> · {h.format}</span>
                {#if h.misread}<div class="misread-note">Mal lu par une ancienne version : montants faux. Annule cet import puis réimporte le fichier.</div>{/if}</td>
              <td>{h.account_name}</td>
              <td>{h.period_start ? `${date(h.period_start)} → ${date(h.period_end!)}` : "—"}</td>
              <td class="num">{h.operations}</td>
              <td class="num">{h.valuations}</td>
              <td>{date(h.imported_at.slice(0, 10))}</td>
              <td class="num">
                {#if confirmUndo === h.id}
                  <button class="btn danger small-btn" onclick={() => undo(h.id)}>Confirmer</button>
                  <button class="btn ghost small-btn" onclick={() => (confirmUndo = null)}>Non</button>
                {:else}
                  <button class="btn small-btn" class:ghost={!h.misread} class:danger={h.misread} title="Retire les opérations et les valeurs ajoutées par cet import" onclick={() => (confirmUndo = h.id)}>Annuler l'import</button>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>
  {/if}
{:else}
  {@const a = preview.analysis}
  <section class="card head">
    <div>
      <h2>{preview.file_name}</h2>
      <p class="muted">
        {preview.format}{preview.institution ? ` · ${preview.institution}` : ""}{preview.account_hint ? ` · compte ${preview.account_hint}` : ""}
        {#if a.period} · du {date(a.period[0])} au {date(a.period[1])}{/if}
      </p>
    </div>
    <div class="target">
      <label class="field">
        <span>Compte à alimenter {preview.suggested ? "(reconnu automatiquement)" : ""}</span>
        <select class="input" bind:value={accountId} onchange={changeAccount} disabled={busy}>
          {#each targets as t (t.id)}<option value={t.id}>{t.name}{t.institution ? ` · ${t.institution}` : ""}</option>{/each}
          <option value={NEW}>+ Nouveau compte…</option>
        </select>
      </label>
      {#if accountId === NEW}
        <div class="new-account">
          <label class="field"><span>Nom</span><input class="input" bind:value={newName} /></label>
          <label class="field"><span>Établissement</span><input class="input" bind:value={newInstitution} /></label>
          <label class="field">
            <span>Type</span>
            <select class="input" bind:value={newKind}>{#each kinds as k}<option value={k}>{KIND_LABELS[k]}</option>{/each}</select>
          </label>
        </div>
      {/if}
    </div>
  </section>

  <section class="card">
    <h2>Contrôles</h2>
    <ul class="checks">
      {#each a.checks as c}
        <li class={c.level}><span class="icon">{ICON[c.level]}</span><div><b>{c.title}</b><p>{c.detail}</p></div></li>
      {:else}
        <li class="ok"><span class="icon">✓</span><div><b>Rien à signaler</b></div></li>
      {/each}
    </ul>
    {#if showClosing || a.operations.length > 0}
      {#if !showClosing}
        <button class="linklike" onclick={() => (showClosing = true)}>Corriger le solde de fin de période</button>
      {:else}
        <form
          class="closing"
          onsubmit={(e) => {
            e.preventDefault();
            analyse(accountId);
          }}
        >
          <label class="field"><span>Solde au</span><DateField bind:value={closingDate} required /></label>
          <label class="field"><span>Montant (€)</span><input class="input" bind:value={closingValue} placeholder="1 234,56" required /></label>
          <button class="btn" disabled={busy}>Recalculer</button>
        </form>
      {/if}
    {/if}
  </section>

  <section class="card">
    <div class="section-head">
      <h2>Valeurs à enregistrer</h2>
      <span class="muted">{selected.length} cochée(s) sur {rows.length}</span>
      {#if differing.length > 0}
        <button class="linklike" onclick={replaceDiffering}>Remplacer les {differing.length} valeur(s) qui diffèrent</button>
      {/if}
    </div>
    {#if rows.length === 0}
      <p class="muted">Aucune valeur proposée.</p>
    {:else}
      <table>
        <thead><tr><th></th><th>Date</th><th class="num">Valeur</th>{#if hasInvested}<th class="num">Versé</th>{/if}<th>Origine</th><th>Déjà dans Thunes</th></tr></thead>
        <tbody>
          {#each rows as r, i (r.date + "-" + i)}
            {@const diff = r.existing ? r.value_cents - r.existing.value_cents : 0}
            <tr class:off={!r.selected}>
              <td><input type="checkbox" bind:checked={r.selected} /></td>
              <td>{date(r.date)}</td>
              <td class="num strong">{money(r.value_cents)}</td>
              {#if hasInvested}<td class="num">{r.invested_cents !== null ? money(r.invested_cents) : ""}</td>{/if}
              <td>
                <span class="tag" class:calc={r.origin === "calculé"} title={r.evidence ?? "Reconstitué à partir des opérations"}>{r.origin}</span>
                {#if r.evidence}<span class="evidence" title={r.evidence}>« {r.evidence} »</span>{/if}
              </td>
              <td>
                {#if r.existing}
                  {money(r.existing.value_cents)} <span class="muted small">({SOURCE(r.existing.source)})</span>
                  {#if diff !== 0}<span class="diff">écart {signedMoney(diff)}</span>{:else}<span class="same">identique</span>{/if}
                {:else}<span class="muted">—</span>{/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </section>

  {#if a.operations.length}
    <section class="card">
      <div class="section-head">
        <h2>Opérations</h2>
        <span class="muted">{a.new_operations} nouvelle(s){a.duplicate_operations ? `, ${a.duplicate_operations} déjà présente(s)` : ""}</span>
        <button class="linklike" onclick={() => (showOps = !showOps)}>{showOps ? "Masquer" : "Afficher"}</button>
      </div>
      {#if showOps}
        <table>
          <tbody>
            {#each a.operations.slice(0, 300) as o}
              <tr class:off={o.duplicate}>
                <td>{date(o.date)}</td>
                <td class="label">{o.label}{#if o.duplicate}<span class="muted small"> · doublon, ignorée</span>{/if}</td>
                <td class="num" class:pos={o.amount_cents > 0}>{money(o.amount_cents)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        {#if a.operations.length > 300}<p class="muted small">… et {a.operations.length - 300} autres.</p>{/if}
      {/if}
    </section>
  {/if}

  <footer class="card actions">
    {#if hasErrors}
      <label class="accept"><input type="checkbox" bind:checked={acceptErrors} /> J'ai vu les incohérences signalées, enregistrer quand même</label>
    {/if}
    <SavedBadge keeper={single as DraftKeeper<unknown>} what="cette vérification" />
    <div class="spacer"></div>
    <button class="btn ghost" onclick={reset}>Abandonner</button>
    <button class="btn primary" disabled={!canSave} onclick={save}>
      Enregistrer {newOps.length} opération(s) et {selected.length} valeur(s)
    </button>
  </footer>
{/if}

<style>
  .card { background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius); padding: 20px; display: flex; flex-direction: column; gap: 12px; }
  h2 { font-size: 16px; }
  h3 { font-size: 14px; margin-bottom: 4px; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  p { margin: 0; line-height: 1.5; }
  .done { color: var(--good); margin: 0; }
  .error { color: var(--bad); margin: 0; }
  .drop {
    position: relative;
    border: 2px dashed var(--border);
    border-radius: var(--radius);
    padding: 40px 20px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    transition: border-color 120ms, background 120ms;
  }
  .drop:hover, .drop:global(.drop-over) { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 6%, transparent); }
  .drop input { position: absolute; inset: 0; opacity: 0; cursor: pointer; }
  .big { font-size: 16px; font-weight: 550; }
  .howto { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 20px; margin-top: 8px; }
  .head { flex-direction: row; justify-content: space-between; align-items: flex-start; gap: 24px; }
  .target { display: flex; flex-direction: column; gap: 10px; min-width: min(320px, 100%); }
  .new-account { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) minmax(0, 1fr); gap: 8px; }
  .checks { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  .checks li { display: flex; gap: 10px; align-items: flex-start; padding: 10px 12px; border-radius: var(--radius-sm); background: var(--surface-2); }
  .checks li p { color: var(--text-secondary); margin-top: 2px; }
  .icon { width: 20px; height: 20px; border-radius: 50%; display: grid; place-items: center; font-size: 12px; font-weight: 700; flex-shrink: 0; color: #fff; }
  .ok .icon { background: var(--good); }
  .info .icon { background: var(--text-muted); }
  .warning .icon { background: var(--series-4); }
  .error .icon { background: var(--bad); }
  .checks li.error { border-left: 3px solid var(--bad); }
  .closing { display: flex; gap: 8px; align-items: flex-end; }
  .closing .field { width: 180px; }
  .section-head { display: flex; align-items: baseline; gap: 12px; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { text-align: left; font-weight: 500; color: var(--text-secondary); font-size: 12px; padding: 6px 8px; border-bottom: 1px solid var(--border); }
  td { padding: 7px 8px; border-bottom: 1px solid var(--border); vertical-align: middle; }
  .num { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .strong { font-weight: 600; }
  .pos { color: var(--good); }
  tr.off td { opacity: 0.5; }
  .label { max-width: 520px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .file-name { max-width: 260px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tag { font-size: 12px; padding: 2px 8px; border-radius: 999px; background: color-mix(in srgb, var(--good) 16%, transparent); color: var(--good); }
  .tag.calc { background: color-mix(in srgb, var(--accent) 16%, transparent); color: var(--accent); }
  .evidence { display: inline-block; max-width: 280px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; vertical-align: bottom; color: var(--text-muted); font-size: 12px; margin-left: 6px; }
  .diff { margin-left: 6px; color: var(--series-4); font-weight: 550; }
  .same { margin-left: 6px; color: var(--good); font-size: 12px; }
  .linklike { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; text-decoration: underline; align-self: flex-start; }
  .actions { flex-direction: row; align-items: center; gap: 8px; position: sticky; bottom: 12px; box-shadow: var(--shadow); }
  .accept { display: flex; gap: 8px; align-items: center; color: var(--bad); }
  .spacer { flex: 1; }
  .small-btn { padding: 4px 10px; font-size: 12px; }
  .crypto { display: flex; flex-direction: column; gap: 10px; }
  .crow { display: flex; justify-content: space-between; gap: 12px; padding: 8px 0; border-bottom: 1px solid var(--border); }
  .crypto .actions { display: flex; gap: 8px; justify-content: flex-end; }
  tr.misread td { background: color-mix(in srgb, var(--bad) 7%, transparent); }
  .misread-note { color: var(--bad); font-size: 12px; white-space: normal; margin-top: 2px; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .howto, .new-account { grid-template-columns: minmax(0, 1fr); }
  }
</style>
