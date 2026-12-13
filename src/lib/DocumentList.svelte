<script lang="ts">
  import DateField from "./DateField.svelte";
  import { onMount } from "svelte";
  import Help from "./Help.svelte";
  import { DOC_KIND_LABELS, docsApi, errorMessage, fileSize, type Account, type DocKind, type DocumentEdit, type DocumentInfo } from "./api";
  import { dropzone } from "./drop.svelte";
  import { date } from "./format";
  import { openDossier } from "./nav.svelte";
  import { hostImport, reading as isReading, runImport } from "./imports.svelte";

  /**
   * Document vault. With `accountId`: an account's documents (its detail page),
   * added directly to that account. Without: all documents (Famille › Dossier
   * pour mes proches), the only place where they are all shown.
   */
  let {
    accountId = null,
    accounts = [],
    compact = false,
    onChanged = () => {},
  }: { accountId?: number | null; accounts?: Account[]; compact?: boolean; onChanged?: () => void } = $props();

  let docs = $state<DocumentInfo[]>([]);
  let loaded = $state(false);
  let busy = $state(false);
  let error = $state("");
  let added = $state("");
  let editing = $state<number | null>(null);
  let form = $state<DocumentEdit>({ account_id: null, title: "", kind: "autre", doc_date: null, note: "", in_dossier: true });
  let confirmDelete = $state<number | null>(null);
  let copied = $state("");
  let input: HTMLInputElement | undefined = $state();

  const shown = $derived(accountId === null ? docs : docs.filter((d) => d.account_id === accountId));
  const accountName = (id: number | null) => (id === null ? "Papiers personnels" : (accounts.find((a) => a.id === id)?.name ?? "Compte supprimé"));
  /** All documents, grouped by account (personal papers first). */
  const groups = $derived.by(() => {
    const m = new Map<number | null, DocumentInfo[]>();
    for (const d of shown) m.set(d.account_id, [...(m.get(d.account_id) ?? []), d]);
    return [...m.entries()].sort((a, b) => (a[0] === null ? -1 : b[0] === null ? 1 : accountName(a[0]).localeCompare(accountName(b[0]), "fr")));
  });

  async function load() {
    try {
      docs = await docsApi.list();
    } catch (e) {
      error = errorMessage(e);
    }
    loaded = true;
  }
  onMount(load);

  // Filing runs in the background: you can switch pages while large files
  // are being encrypted; it keeps going and shows in the left menu.
  const docKind = $derived(`documents:${accountId ?? "coffre"}`);
  $effect(() => {
    busy = isReading(docKind);
  });
  hostImport((k) => k === `documents:${accountId ?? "coffre"}`, {
    ready: async (j) => {
      if (j.errors.length) error = j.errors.join(" ");
      const ok = (j.result as number | undefined) ?? 0;
      if (ok) added = ok > 1 ? `✓ ${ok} documents rangés dans le coffre chiffré` : "✓ Document rangé dans le coffre chiffré";
      await load();
      onChanged();
    },
  });
  function addFiles(files: FileList | File[] | null) {
    if (!files || !files.length || busy) return;
    error = "";
    added = "";
    const list = [...files];
    if (input) input.value = "";
    const target = accountId;
    runImport<File, true>({
      kind: docKind,
      label: "Documents",
      items: list,
      read: async (f) => {
        await docsApi.add(f, target);
        return [true];
      },
      finish: async (ok) => ({ note: ok.length > 1 ? `${ok.length} documents rangés` : ok.length ? "document rangé" : "", result: ok.length }),
    });
  }

  function edit(d: DocumentInfo) {
    editing = d.id;
    confirmDelete = null;
    form = { account_id: d.account_id, title: d.title, kind: d.kind, doc_date: d.doc_date, note: d.note, in_dossier: d.in_dossier };
  }

  async function save(id: number) {
    error = "";
    try {
      await docsApi.update(id, { ...$state.snapshot(form), doc_date: form.doc_date || null });
      editing = null;
      await load();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function toggleDossier(d: DocumentInfo) {
    try {
      await docsApi.update(d.id, { account_id: d.account_id, title: d.title, kind: d.kind, doc_date: d.doc_date, note: d.note, in_dossier: !d.in_dossier });
      await load();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function remove(id: number) {
    try {
      await docsApi.remove(id);
      confirmDelete = null;
      editing = null;
      await load();
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function open(id: number) {
    error = "";
    try {
      await docsApi.open(id);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function saveCopy(id: number) {
    try {
      copied = await docsApi.saveCopy(id);
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<div
  class="docs"
  class:compact
  use:dropzone={{ multiple: true, label: accountId === null ? "des documents à ranger dans le coffre" : "des documents pour ce compte", disabled: busy, onFiles: addFiles }}
>
  {#if !compact || shown.length}
    {#each accountId === null ? groups : [[accountId, shown] as [number | null, DocumentInfo[]]] as [acc, list] (acc)}
      {#if accountId === null}<h4 class="group">{accountName(acc)}</h4>{/if}
      <ul>
        {#each list as d (d.id)}
          <li>
            {#if editing === d.id}
              <div class="edit">
                <label class="field"><span>Nom</span><input class="input" bind:value={form.title} /></label>
                <label class="field"><span>Sorte <Help topic="doc.kind" /></span>
                  <select class="input" bind:value={form.kind}>
                    {#each Object.entries(DOC_KIND_LABELS) as [k, l] (k)}<option value={k}>{l}</option>{/each}
                  </select>
                </label>
{#if accounts.length}
                <label class="field"><span>Rattaché à <Help topic="doc.account" /></span>
                  <select class="input" bind:value={form.account_id}>
                    <option value={null}>Papiers personnels (aucun compte)</option>
                    {#each accounts.filter((a) => !a.archived) as a (a.id)}<option value={a.id}>{a.name}{a.institution ? ` · ${a.institution}` : ""}</option>{/each}
                  </select>
                </label>
                {/if}
                <label class="field"><span>Date du document</span><DateField bind:value={form.doc_date} /></label>
                <label class="field wide"><span>Note</span><input class="input" bind:value={form.note} placeholder="Original rangé dans le classeur bleu…" /></label>
                <label class="check wide"><input type="checkbox" bind:checked={form.in_dossier} /> Joindre au dossier pour mes proches <Help topic="doc.dossier" /></label>
                <div class="actions wide">
                  <button class="btn primary" onclick={() => save(d.id)}>Enregistrer</button>
                  <button class="btn ghost" onclick={() => (editing = null)}>Fermer</button>
                  <span class="spacer"></span>
                  {#if confirmDelete === d.id}
                    <span class="muted">Supprimer définitivement ?</span>
                    <button class="btn danger" onclick={() => remove(d.id)}>Oui, supprimer</button>
                    <button class="btn ghost" onclick={() => (confirmDelete = null)}>Non</button>
                  {:else}
                    <button class="btn ghost danger" onclick={() => (confirmDelete = d.id)}>Supprimer</button>
                  {/if}
                </div>
              </div>
            {:else}
              <button class="name" title="Ouvrir avec l'application habituelle" onclick={() => open(d.id)}>
                <span class="ico" aria-hidden="true">{d.mime.startsWith("image/") ? "🖼" : "📄"}</span>
                <span class="t">{d.title}</span>
              </button>
              <span class="meta muted">{DOC_KIND_LABELS[d.kind as DocKind]}{d.doc_date ? ` · ${date(d.doc_date)}` : ""} · {fileSize(d.size)}{d.note ? ` · ${d.note}` : ""}</span>
              {#if !compact}
                <button class="pill" class:off={!d.in_dossier} title="Joindre ou non au fichier remis à tes proches" onclick={() => toggleDossier(d)}>
                  {d.in_dossier ? "Dans le dossier" : "Hors dossier"}
                </button>
              {/if}
              <button class="btn ghost small" onclick={() => saveCopy(d.id)} title="Enregistrer une copie dans Téléchargements">Copie</button>
              <button class="btn ghost small" onclick={() => edit(d)}>Modifier</button>
            {/if}
          </li>
        {/each}
      </ul>
    {/each}
  {/if}
  {#if loaded && !shown.length && !compact}
    <p class="muted empty">Aucun document pour l'instant. Glisse ici un contrat, un acte, une offre de prêt, ton livret de famille…</p>
  {/if}

  <div class="add">
    <button class="btn" disabled={busy} onclick={() => input?.click()}>{busy ? "Rangement…" : compact ? "+ Joindre un document" : "+ Ajouter des documents"}</button>
    <span class="muted hint">ou glisse-les ici. Ils restent dans ton coffre chiffré.</span>
    <input bind:this={input} type="file" multiple hidden onchange={(e) => addFiles(e.currentTarget.files)} />
    {#if compact}<button class="bridge link" onclick={() => openDossier("documents")}>Tous les documents</button>{/if}
  </div>
  {#if added}<p class="field-ok" role="status">{added}</p>{/if}
  {#if copied}<p class="small muted" role="status">✓ Copie en clair enregistrée dans <code>{copied}</code></p>{/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</div>

<style>
  .docs { border-radius: 10px; }
  ul { list-style: none; margin: 0 0 6px; padding: 0; }
  li { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; padding: 6px 0; border-bottom: 1px solid var(--border); }
  li:last-child { border-bottom: 0; }
  .group { margin: 14px 0 4px; font-size: 13px; color: var(--text-secondary); font-weight: 600; }
  .name { display: inline-flex; gap: 6px; align-items: center; background: none; border: 0; padding: 0; color: var(--text-primary); cursor: pointer; font-weight: 600; text-align: left; }
  .name:hover .t { text-decoration: underline; }
  .meta { flex: 1; font-size: 13px; min-width: 160px; }
  .pill { border: 1px solid var(--accent); color: var(--accent); background: transparent; border-radius: 999px; padding: 1px 10px; font-size: 12px; cursor: pointer; }
  .pill.off { border-color: var(--border); color: var(--text-secondary); }
  .btn.small { padding: 3px 8px; font-size: 13px; }
  .add { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin-top: 8px; }
  .hint { font-size: 13px; }
  .link { margin-left: auto; }
  .empty { margin: 6px 0; }
  .edit { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 8px 12px; width: 100%; padding: 6px 0; }
  .edit .wide { grid-column: 1 / -1; }
  .check { display: flex; gap: 8px; align-items: center; font-size: 14px; }
  .actions { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .spacer { flex: 1; }
  .compact li { padding: 4px 0; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .edit { grid-template-columns: minmax(0, 1fr); }
  }
</style>
