<script lang="ts">
  // Bulk import: dozens of statements at once. Each statement (or
  // each account of a multi-account statement) is checked separately: opening
  // balance + transactions = closing balance, duplicates set aside against what is already
  // in Thunes (imports and bank sync) and between overlapping statements.
  import {
    api,
    errorMessage,
    type Account,
    type AccountKind,
    type BatchSection,
    type ImportAnalysis,
  } from "./api";
  import { KIND_LABELS, date, money } from "./format";
  import { DraftKeeper } from "./drafts.svelte";
  import { hostImport, importJob, reading, runImport } from "./imports.svelte";
  import SavedBadge from "./SavedBadge.svelte";

  let {
    files,
    accounts,
    onClose,
    onDone,
  }: { files: File[]; accounts: Account[]; onClose: () => void; onDone: (msg: string) => void } = $props();

  const NEW = -1;
  const targets = $derived(accounts.filter((a) => !a.archived && a.kind !== "immobilier"));

  interface Item {
    section: BatchSection;
    accountId: number;
    /** Account picked by hand (otherwise it follows the other statements with the same account number). */
    chosen: boolean;
    analysis: ImportAnalysis | null;
    include: boolean;
    open: boolean;
    /** Already saved (out of the draft). */
    saved?: boolean;
  }
  /** `fresh`: read in the background, not yet checked (its checkbox will follow the check). */
  type SavedItem = Pick<Item, "section" | "accountId" | "chosen" | "include"> & { fresh?: boolean };
  interface BatchDraft {
    items: SavedItem[];
    failures: { name: string; error: string }[];
    newAccounts: Record<string, { name: string; institution: string; kind: AccountKind }>;
    acceptErrors: boolean;
  }

  let items = $state<Item[]>([]);
  let failures = $state<{ name: string; error: string }[]>([]);
  let progress = $state({ done: 0, total: 0, phase: "lecture" as "lecture" | "analyse" | "enregistrement" | "fini" });
  let error = $state("");
  let acceptErrors = $state(false);
  /** Accounts to create, by account number found in the statements. */
  let newAccounts = $state<Record<string, { name: string; institution: string; kind: AccountKind }>>({});

  // Draft: statements read, accounts chosen, boxes ticked. Restored on reopening;
  // statements already saved leave it as they go.
  const remaining = $derived(items.filter((it) => !it.saved));
  const keeper = new DraftKeeper<BatchDraft>({
    kind: "import-batch",
    title: () => `Import de ${remaining.length} relevé${remaining.length > 1 ? "s" : ""}`,
    summary: () =>
      progress.phase === "enregistrement" || items.some((it) => it.saved)
        ? `${items.filter((it) => it.saved).length} déjà enregistré(s), ${remaining.length} restant(s)`
        : "Lus et contrôlés, comptes choisis : rien n'est enregistré avant ta validation.",
    data: () => ({
      items: remaining.map((it) => ({ section: it.section, accountId: it.accountId, chosen: it.chosen, include: it.include })),
      failures,
      newAccounts,
      acceptErrors,
    }),
    empty: (d) => d.items.length === 0,
    paused: () => progress.phase === "lecture",
  });
  const itemKey = (s: BatchSection) => `${s.file_hash}#${s.index}`;
  /** Statements restored from the draft, before their first analysis. */
  const restored = new Set<string>();

  async function abandon() {
    await keeper.finish();
    onClose();
  }

  const groupKey = (s: BatchSection) => s.parsed.account_hint ?? `${s.parsed.institution ?? "?"}#${s.file_name}#${s.index}`;

  // Files are read off-screen (imports.svelte.ts): you can
  // change page, it keeps going, and the statements read are added to the draft.
  // The screen (open, or reopened later) always starts again from this draft.
  const job = $derived(importJob("import-batch"));
  $effect(() => {
    if (job?.phase === "lecture") progress = { done: job.done, total: job.total, phase: "lecture" };
  });
  hostImport("import-batch", {
    flush: () => keeper.flush(),
    ready: () => {
      loadDraft();
    },
  });

  function readAll() {
    if (files.length && !reading("import-batch")) startReading(files);
    else if (!reading("import-batch")) loadDraft();
    else progress = { done: job?.done ?? 0, total: job?.total ?? 0, phase: "lecture" };
  }

  function startReading(list: File[]) {
    progress = { done: 0, total: list.length, phase: "lecture" };
    runImport<File, BatchSection>({
      kind: "import-batch",
      label: "Relevés",
      items: list,
      read: (f) => f.arrayBuffer().then((b) => api.importBatchRead(f.name, Array.from(new Uint8Array(b)))),
      finish: async (sections, errors) => {
        const d = await api.getDraft<BatchDraft>("import-batch");
        const saved: SavedItem[] = d?.data.items ?? [];
        const known = new Set(saved.map((it) => itemKey(it.section)));
        let added = 0;
        for (const s of sections) {
          // Statement already in the draft: keep its choices.
          if (known.has(itemKey(s))) continue;
          known.add(itemKey(s));
          saved.push({ section: s, accountId: s.account_id ?? NEW, chosen: false, include: true, fresh: true });
          added++;
        }
        const fails = [
          ...(d?.data.failures ?? []),
          ...errors.map((e) => {
            const at = e.indexOf(" : ");
            return at > 0 ? { name: e.slice(0, at), error: e.slice(at + 3) } : { name: "", error: e };
          }),
        ];
        if (saved.length || fails.length)
          await api.saveDraft({
            kind: "import-batch",
            title: `Import de ${saved.length} relevé${saved.length > 1 ? "s" : ""}`,
            summary: "Lus, à contrôler et à valider : rien n'est enregistré avant ta validation.",
            updated_at: "",
            data: { items: saved, failures: fails, newAccounts: d?.data.newAccounts ?? {}, acceptErrors: d?.data.acceptErrors ?? false } satisfies BatchDraft,
          });
        return { note: added ? `${added} relevé${added > 1 ? "s" : ""} lu${added > 1 ? "s" : ""}, à vérifier` : "rien de nouveau" };
      },
    });
  }

  async function loadDraft() {
    progress = { done: 0, total: 0, phase: "analyse" };
    const read: Item[] = [];
    const draft = await keeper.load();
    restored.clear();
    if (draft) {
      for (const { fresh, ...it } of draft.data.items) {
        read.push({ ...it, analysis: null, open: false });
        if (!fresh) restored.add(itemKey(it.section));
      }
      failures = draft.data.failures ?? [];
      newAccounts = draft.data.newAccounts ?? {};
      acceptErrors = draft.data.acceptErrors ?? false;
    }
    // Statements with the same account number follow the first recognised account.
    for (const it of read) {
      if (it.accountId !== NEW || it.chosen) continue;
      const twin = read.find((o) => o.accountId !== NEW && groupKey(o.section) === groupKey(it.section));
      if (twin) it.accountId = twin.accountId;
    }
    for (const it of read) {
      const k = groupKey(it.section);
      if (it.accountId === NEW && !newAccounts[k]) {
        const inst = it.section.parsed.institution ?? "";
        const hint = it.section.parsed.account_hint;
        const kind = it.section.parsed.account_kind ?? null;
        newAccounts[k] = {
          name: `${inst || "Compte"}${kind ? ` ${KIND_LABELS[kind]}` : ""}${hint ? ` …${hint.slice(-4)}` : ""}`,
          institution: inst,
          kind: kind ?? "compte_courant",
        };
      }
    }
    read.sort((a, b) => (periodStart(a) ?? "").localeCompare(periodStart(b) ?? ""));
    items = read;
    await analyseAll();
  }

  function periodStart(it: Item): string | null {
    const p = it.section.parsed;
    const dates = [...p.operations.map((o) => o.date), ...p.balances.map((b) => b.date)].sort();
    return dates[0] ?? null;
  }

  async function analyseAll() {
    progress = { ...progress, phase: "analyse" };
    error = "";
    try {
      const res = await api.importBatchAnalyze(
        items.map((it) => ({
          parsed: it.section.parsed,
          account_id: it.accountId === NEW ? null : it.accountId,
          previous_import: it.section.previous_import,
        })),
      );
      res.forEach((a, i) => {
        const before = items[i].analysis;
        items[i].analysis = a;
        // A statement with an error or with nothing new is not ticked by default;
        // a statement restored from a draft keeps its checkbox, unless it has nothing new anymore.
        const useful = a.new_operations > 0 || a.valuations.some((v) => v.selected && !sameAsExisting(v));
        if (before || !restored.has(itemKey(items[i].section))) items[i].include = !hasError(a) && useful;
        else items[i].include = items[i].include && useful;
      });
      restored.clear();
    } catch (e) {
      error = errorMessage(e);
    }
    progress = { ...progress, phase: "fini" };
  }

  function setAccount(i: number, value: number) {
    const k = groupKey(items[i].section);
    items[i].accountId = value;
    items[i].chosen = true;
    // Same account number: same destination, unless explicitly chosen.
    for (const it of items) if (!it.chosen && groupKey(it.section) === k) it.accountId = value;
    if (value === NEW && !newAccounts[k]) {
      const p = items[i].section.parsed;
      newAccounts[k] = { name: p.institution ?? "Compte", institution: p.institution ?? "", kind: p.account_kind ?? "compte_courant" };
    }
    analyseAll();
  }

  const hasError = (a: ImportAnalysis | null) => !!a?.checks.some((c) => c.level === "error");
  const sameAsExisting = (v: ImportAnalysis["valuations"][number]) => v.existing?.value_cents === v.value_cents;
  const balanced = (a: ImportAnalysis | null) => !!a?.checks.some((c) => c.level === "ok");

  const included = $derived(items.filter((it) => it.include && it.analysis));
  const totals = $derived({
    ops: included.reduce((n, it) => n + (it.analysis?.new_operations ?? 0), 0),
    dups: items.reduce((n, it) => n + (it.analysis?.duplicate_operations ?? 0), 0),
    errors: items.filter((it) => hasError(it.analysis)).length,
    ok: items.filter((it) => balanced(it.analysis) && !hasError(it.analysis)).length,
  });
  const newGroups = $derived(
    [...new Set(included.filter((it) => it.accountId === NEW).map((it) => groupKey(it.section)))],
  );
  const canSave = $derived(
    progress.phase === "fini" &&
      included.length > 0 &&
      (!included.some((it) => hasError(it.analysis)) || acceptErrors) &&
      newGroups.every((k) => newAccounts[k]?.name.trim()),
  );

  async function save() {
    progress = { done: 0, total: included.length, phase: "enregistrement" };
    error = "";
    const created: Record<string, number> = {};
    let ops = 0;
    let vals = 0;
    let saved = 0;
    try {
      for (const it of included) {
        const a = it.analysis!;
        const k = groupKey(it.section);
        const accountId = it.accountId === NEW ? (created[k] ?? null) : it.accountId;
        const newOps = a.operations.filter((o) => !o.duplicate);
        const valuations = a.valuations.filter((v) => v.selected && !sameAsExisting(v));
        if (newOps.length === 0 && valuations.length === 0) {
          it.saved = true;
          progress.done++;
          continue;
        }
        const r = await api.importCommit({
          file_name: it.section.count > 1 ? `${it.section.file_name} (compte ${it.section.index + 1}/${it.section.count})` : it.section.file_name,
          file_hash: it.section.count > 1 ? `${it.section.file_hash}#${it.section.index}` : it.section.file_hash,
          format: it.section.parsed.format,
          account_hint: it.section.parsed.account_hint,
          account_id: accountId,
          new_account: accountId === null ? { ...newAccounts[k], name: newAccounts[k].name.trim() } : null,
          operations: newOps.map((o) => ({ date: o.date, label: o.label, amount_cents: o.amount_cents })),
          fingerprints: newOps.map((o) => o.fingerprint),
          valuations: valuations.map((v) => ({ date: v.date, value_cents: v.value_cents, invested_cents: v.invested_cents })),
        });
        if (accountId === null) created[k] = r.account_id;
        ops += r.operations_added;
        vals += r.valuations_written;
        saved++;
        it.saved = true;
        progress.done++;
      }
      await keeper.finish();
      onDone(`${saved} relevé(s) enregistré(s) : ${ops} opération(s) et ${vals} valeur(s) ajoutées.`);
    } catch (e) {
      error = `${errorMessage(e)} (${saved} relevé(s) déjà enregistré(s), annulables dans l'historique des imports ; les autres restent en brouillon)`;
      // Saved statements leave the list; a created account is used for the following ones.
      for (const it of items) if (!it.saved && it.accountId === NEW && created[groupKey(it.section)]) it.accountId = created[groupKey(it.section)];
      items = items.filter((it) => !it.saved);
      progress = { ...progress, phase: "fini" };
      analyseAll();
    }
  }

  readAll();

  const ICON = { ok: "✓", info: "i", warning: "!", error: "✕" } as const;
  function status(a: ImportAnalysis | null): { level: "ok" | "info" | "warning" | "error"; text: string } {
    if (!a) return { level: "info", text: "…" };
    const err = a.checks.find((c) => c.level === "error");
    if (err) return { level: "error", text: err.title };
    if (balanced(a)) return { level: "ok", text: "Soldes justes" };
    const warn = a.checks.find((c) => c.level === "warning");
    if (warn) return { level: "warning", text: warn.title };
    return { level: "info", text: "Non vérifiable" };
  }
</script>

<section class="card head">
  <div>
    <h2>{files.length ? `Import de ${files.length} fichier${files.length > 1 ? "s" : ""}` : "Import en masse repris"}</h2>
    <p class="muted">
      {#if progress.phase === "lecture"}
        Lecture {progress.done}/{progress.total}…
      {:else if progress.phase === "analyse"}
        Contrôle des soldes et recherche des doublons…
      {:else if progress.phase === "enregistrement"}
        Enregistrement {progress.done}/{progress.total}…
      {:else}
        {items.length} relevé{items.length > 1 ? "s" : ""} lu{items.length > 1 ? "s" : ""} · rien n'est enregistré avant ta validation.
      {/if}
    </p>
    {#if progress.phase === "fini" && items.length}<SavedBadge keeper={keeper as DraftKeeper<unknown>} what="la sélection" onDiscard={abandon} />{/if}
  </div>
  <button class="btn ghost" onclick={onClose} disabled={progress.phase === "enregistrement"}
    title="La sélection reste en brouillon : tu la retrouves ici ou dans « À faire »">Fermer</button>
</section>

{#if progress.phase === "lecture" || progress.phase === "enregistrement"}
  <div class="bar"><div style:width={`${(100 * progress.done) / Math.max(1, progress.total)}%`}></div></div>
{/if}

{#if error}<p class="error">{error}</p>{/if}

{#if failures.length}
  <section class="card">
    <h3>{failures.length} fichier{failures.length > 1 ? "s" : ""} illisible{failures.length > 1 ? "s" : ""}</h3>
    <ul class="plain">
      {#each failures as f}<li><b>{f.name}</b> <span class="muted">{f.error}</span></li>{/each}
    </ul>
  </section>
{/if}

{#if items.length}
  <section class="stats">
    <div><span class="muted">Opérations nouvelles</span><b>{totals.ops}</b></div>
    <div><span class="muted">Doublons écartés</span><b>{totals.dups}</b></div>
    <div><span class="muted">Relevés justes au centime</span><b class="pos">{totals.ok}</b></div>
    <div><span class="muted">Relevés en erreur</span><b class:neg={totals.errors > 0}>{totals.errors}</b></div>
  </section>

  <section class="card">
    <table>
      <thead>
        <tr>
          <th></th><th>Relevé</th><th>Période</th><th>Compte</th>
          <th class="num">Nouvelles</th><th class="num">Doublons</th><th>Contrôle</th><th></th>
        </tr>
      </thead>
      <tbody>
        {#each items as it, i (it.section.file_hash + it.section.index)}
          {@const a = it.analysis}
          {@const st = status(a)}
          <tr class:off={!it.include}>
            <td><input type="checkbox" bind:checked={it.include} aria-label="Inclure ce relevé" /></td>
            <td class="file" title={it.section.file_name}>
              {it.section.file_name}
              {#if it.section.count > 1}<span class="muted small"> · compte {it.section.index + 1}/{it.section.count}</span>{/if}
              {#if it.section.parsed.account_hint}<div class="muted small">n° {it.section.parsed.account_hint}</div>{/if}
            </td>
            <td class="nowrap">{a?.period ? `${date(a.period[0])} → ${date(a.period[1])}` : "—"}</td>
            <td>
              <select class="input compact" value={it.accountId} onchange={(e) => setAccount(i, +(e.target as HTMLSelectElement).value)}>
                <option value={NEW}>Nouveau compte…</option>
                {#each targets as t}<option value={t.id}>{t.name} · {t.institution}</option>{/each}
              </select>
            </td>
            <td class="num strong">{a?.new_operations ?? "…"}</td>
            <td class="num muted">{a?.duplicate_operations ?? "…"}</td>
            <td><span class="status {st.level}"><span class="icon">{ICON[st.level]}</span>{st.text}</span></td>
            <td><button class="btn ghost small-btn" onclick={() => (it.open = !it.open)}>{it.open ? "Masquer" : "Détail"}</button></td>
          </tr>
          {#if it.open && a}
            <tr class="detail">
              <td></td>
              <td colspan="7">
                <ul class="checks">
                  {#each a.checks as c}
                    <li class={c.level}><span class="icon">{ICON[c.level]}</span><div><b>{c.title}</b> <span class="muted">{c.detail}</span></div></li>
                  {/each}
                </ul>
                <table class="ops">
                  <tbody>
                    {#each a.operations as o}
                      <tr class:off={o.duplicate}>
                        <td class="nowrap">{date(o.date)}</td>
                        <td class="label" title={o.label}>{o.label}</td>
                        <td class="num" class:pos={o.amount_cents > 0}>{money(o.amount_cents)}</td>
                        <td class="muted small">{o.duplicate ? (o.duplicate_of === "banque" ? "déjà reçue de la banque" : "déjà importée") : ""}</td>
                      </tr>
                    {/each}
                  </tbody>
                </table>
              </td>
            </tr>
          {/if}
        {/each}
      </tbody>
    </table>
  </section>

  {#if newGroups.length}
    <section class="card">
      <h3>Comptes à créer</h3>
      {#each newGroups as k}
        <div class="new-account">
          <label class="field"><span>Nom</span><input class="input" bind:value={newAccounts[k].name} /></label>
          <label class="field"><span>Établissement</span><input class="input" bind:value={newAccounts[k].institution} /></label>
          <label class="field">
            <span>Type</span>
            <select class="input" bind:value={newAccounts[k].kind}>
              {#each Object.keys(KIND_LABELS).filter((x) => x !== "immobilier") as kk}<option value={kk}>{KIND_LABELS[kk as AccountKind]}</option>{/each}
            </select>
          </label>
          <span class="muted small hint">{k.includes("#") ? "relevé sans numéro de compte" : `n° ${k}`}</span>
        </div>
      {/each}
    </section>
  {/if}

  <section class="card actions">
    {#if included.some((it) => hasError(it.analysis))}
      <label class="accept"><input type="checkbox" bind:checked={acceptErrors} /> Enregistrer quand même les relevés en erreur</label>
    {/if}
    <span class="spacer"></span>
    <span class="muted">{included.length} relevé(s) · {totals.ops} opération(s)</span>
    <button class="btn" disabled={!canSave} onclick={save}>Enregistrer</button>
  </section>
{/if}

<style>
  .card { background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius); padding: 20px; display: flex; flex-direction: column; gap: 12px; }
  .head { flex-direction: row; justify-content: space-between; align-items: flex-start; }
  h2 { font-size: 16px; }
  h3 { font-size: 14px; }
  p { margin: 0; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  .error { color: var(--bad); margin: 0; }
  .pos { color: var(--good); }
  .neg { color: var(--bad); }
  .bar { height: 4px; background: var(--surface-3); border-radius: 2px; overflow: hidden; }
  .bar div { height: 100%; background: var(--accent); transition: width 150ms; }
  .plain { margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 4px; }
  .stats { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 12px; }
  .stats div { background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius); padding: 14px 16px; display: flex; flex-direction: column; gap: 4px; }
  .stats b { font-size: 22px; font-variant-numeric: tabular-nums; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { text-align: left; font-weight: 500; color: var(--text-secondary); font-size: 12px; padding: 6px 8px; border-bottom: 1px solid var(--border); }
  td { padding: 7px 8px; border-bottom: 1px solid var(--border); vertical-align: middle; }
  .num { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .nowrap { white-space: nowrap; }
  .strong { font-weight: 600; }
  tr.off td { opacity: 0.5; }
  .file { max-width: 260px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .label { max-width: 480px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .compact { padding: 4px 8px; font-size: 12px; max-width: 220px; }
  .detail > td { background: var(--surface-2); }
  .ops td { padding: 4px 8px; }
  .status { display: inline-flex; gap: 6px; align-items: center; white-space: nowrap; }
  .checks { list-style: none; margin: 0 0 8px; padding: 0; display: flex; flex-direction: column; gap: 6px; }
  .checks li { display: flex; gap: 8px; align-items: flex-start; }
  .icon { width: 18px; height: 18px; border-radius: 50%; display: grid; place-items: center; font-size: 12px; font-weight: 700; flex-shrink: 0; color: #fff; }
  .ok .icon { background: var(--good); }
  .info .icon { background: var(--text-muted); }
  .warning .icon { background: var(--series-4); }
  .error .icon { background: var(--bad); }
  .new-account { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) minmax(0, 1fr) 200px; gap: 8px; align-items: end; }
  .hint { padding-bottom: 8px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .actions { flex-direction: row; align-items: center; gap: 12px; position: sticky; bottom: 12px; box-shadow: var(--shadow); }
  .accept { display: flex; gap: 8px; align-items: center; color: var(--bad); }
  .spacer { flex: 1; }
  .small-btn { padding: 4px 10px; font-size: 12px; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .stats { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .new-account { grid-template-columns: minmax(0, 1fr); }
  }
</style>
