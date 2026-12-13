<script lang="ts">
  // Famille › Dossier pour mes proches: what loved ones need to find if you are
  // gone. Accounts, contracts, loans and gifts come from the rest of the app
  // (nothing to re-enter); only contacts, instructions and documents are
  // entered here. The dossier can be read as is (preview), printed, or exported as an
  // encrypted file that opens in a plain browser.
  import { tick, untrack } from "svelte";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import {
    CONTACT_ROLE_LABELS,
    docsApi,
    errorMessage,
    fileSize,
    type Account,
    type Contact,
    type ContactRole,
    type DossierInput,
    type DossierView,
    type SealedDossier,
    type Wishes,
  } from "./api";
  import DocumentList from "./DocumentList.svelte";
  import Help from "./Help.svelte";
  import { DOSSIER_HELP } from "./help";
  import { date } from "./format";
  import { nav, openBilan, openLifeClause } from "./nav.svelte";

  let { accounts = [], refreshKey = 0 }: { accounts?: Account[]; refreshKey?: number } = $props();

  let view = $state<DossierView | null>(null);
  let input = $state<DossierInput>({ contacts: [], wishes: { message: "", will: "", funeral: "", originals: "", digital: "", urgent: "", other: "" }, password_hint: "", sealed_on: null });
  let error = $state("");
  let saved = $state("");
  let showPreview = $state(false);

  // Encrypted file
  let sealOpen = $state(false);
  let password = $state("");
  let password2 = $state("");
  let withDocs = $state(true);
  let sealing = $state(false);
  let sealError = $state("");
  let sealed = $state<SealedDossier | null>(null);
  let printing = $state(false);

  const WISH_ORDER: (keyof Wishes)[] = ["message", "will", "originals", "urgent", "funeral", "digital", "other"];

  async function load() {
    try {
      const v = await docsApi.dossier();
      view = v;
      // Don't overwrite in-progress input: the input is only reloaded on the first load.
      if (!loadedInput) {
        input = v.input;
        loadedInput = true;
      }
      error = "";
    } catch (e) {
      error = errorMessage(e);
    }
  }
  let loadedInput = false;

  $effect(() => {
    void refreshKey;
    untrack(() => load());
  });

  // Arriving through a bridge link (« Ajoute ton notaire », « Joins les documents »…).
  $effect(() => {
    const part = nav.dossierPart;
    if (!part || !view) return;
    untrack(() => {
      nav.dossierPart = null;
      act(part);
    });
  });

  // Automatic saving, like the budget: no button to forget.
  let timer: ReturnType<typeof setTimeout> | undefined;
  function changed() {
    saved = "";
    clearTimeout(timer);
    timer = setTimeout(save, 700);
  }
  async function save() {
    try {
      const clean = await docsApi.saveDossier($state.snapshot(input) as DossierInput);
      input.sealed_on = clean.sealed_on;
      saved = "Enregistré";
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  let editingContact = $state<number | null>(null);
  function addContact(role: ContactRole = "notaire") {
    input.contacts.push({ role, name: "", organisation: "", phone: "", email: "", note: "" });
    editingContact = input.contacts.length - 1;
    tick().then(() => document.getElementById(`contact-${input.contacts.length - 1}`)?.focus());
  }
  function removeContact(i: number) {
    input.contacts.splice(i, 1);
    editingContact = null;
    changed();
  }

  async function scrollTo(id: string, focus = false) {
    await tick();
    const el = document.getElementById(id);
    el?.scrollIntoView({ behavior: "smooth", block: "center" });
    if (focus) (el as HTMLElement | null)?.focus();
  }

  function act(action: string) {
    if (action === "contacts") {
      if (!input.contacts.some((c) => c.role === "notaire")) addContact("notaire");
      else scrollTo("dossier-contacts");
    } else if (action.startsWith("wishes:")) {
      scrollTo(`wish-${action.slice(7)}`, true);
    } else if (action.startsWith("clause:")) {
      openLifeClause(Number(action.slice(7)));
    } else if (action === "documents") {
      scrollTo("dossier-documents");
    } else if (action === "seal") {
      sealOpen = true;
      scrollTo("seal-password", true);
    }
  }

  const strength = $derived(password.length >= 14 ? "bon" : password.length >= 10 ? "correct" : password.length >= 8 ? "court" : "");
  const sealProblem = $derived(
    password.length < 8 ? "Au moins 8 caractères (une phrase de 4 mots est plus simple à transmettre)." : password !== password2 ? "Les deux mots de passe ne sont pas identiques." : "",
  );

  async function seal() {
    if (sealProblem) {
      sealError = sealProblem;
      return;
    }
    sealing = true;
    sealError = "";
    sealed = null;
    try {
      clearTimeout(timer);
      await docsApi.saveDossier($state.snapshot(input) as DossierInput);
      sealed = await docsApi.seal(password, withDocs);
      password = "";
      password2 = "";
      await load();
      input.sealed_on = view?.input.sealed_on ?? input.sealed_on;
    } catch (e) {
      sealError = errorMessage(e);
    }
    sealing = false;
  }

  async function print() {
    printing = true;
    error = "";
    try {
      clearTimeout(timer);
      await docsApi.saveDossier($state.snapshot(input) as DossierInput);
      await docsApi.print();
    } catch (e) {
      error = errorMessage(e);
    }
    printing = false;
  }

  const d = $derived(view?.dossier);
  const counts = $derived(
    d
      ? [
          [d.accounts.length, "compte", "comptes"],
          [d.contracts.length, "contrat d'assurance vie ou PER", "contrats d'assurance vie ou PER"],
          [d.properties.length, "bien immobilier", "biens immobiliers"],
          [d.debts.length, "crédit", "crédits"],
          [d.contacts.length, "contact", "contacts"],
          [d.document_count, "document", "documents"],
        ]
          .filter(([n]) => (n as number) > 0)
          .map(([n, one, many]) => `${n} ${(n as number) > 1 ? many : one}`)
      : [],
  );
</script>

<div class="dossier">
  {#if error}<p class="error" role="alert">{error}</p>{/if}

  <section class="card head" aria-labelledby="dossier-title">
    <div class="intro">
      <h3 id="dossier-title">Ton dossier</h3>
      <p class="muted">
        {#if counts.length}Il contient {counts.join(", ")}.{:else}Il est encore vide.{/if}
        Les comptes, contrats, crédits et donations viennent du reste de l'app : rien à ressaisir. Tu complètes ici les contacts, les consignes et les documents.
      </p>
      <p class="small">Pour un notaire, un banquier ou un conseiller, qui attend des valeurs plutôt que des consignes : <button class="bridge" onclick={openBilan}>le bilan patrimonial en PDF</button></p>
      <p class="small">
        {#if d?.sealed_on}Fichier remis à tes proches : créé le <b>{date(d.sealed_on)}</b>.{:else}<b class="warn">Aucun fichier remis à tes proches pour l'instant.</b>{/if}
      </p>
    </div>
    <div class="cta">
      <button class="btn primary" onclick={() => { sealOpen = !sealOpen; if (sealOpen) scrollTo("seal-password", true); }}>Créer le fichier chiffré</button>
      <button class="btn" disabled={printing} onclick={print}>{printing ? "Ouverture…" : "Imprimer"}</button>
      <button class="btn ghost" onclick={() => (showPreview = !showPreview)} aria-expanded={showPreview}>{showPreview ? "Masquer l'aperçu" : "Voir ce que liront tes proches"}</button>
    </div>

    {#if d?.missing.length}
      <div class="todo">
        <h4>Pour qu'il serve vraiment</h4>
        <ul>
          {#each d.missing as m (m.action)}
            <li><button class="bridge" onclick={() => act(m.action)}>{m.text}</button></li>
          {/each}
        </ul>
      </div>
    {/if}

    {#if sealOpen}
      <div class="seal" role="group" aria-labelledby="seal-title">
        <h4 id="seal-title">Le fichier chiffré pour tes proches <Help entry={DOSSIER_HELP.seal} /></h4>
        <p class="muted small">Un seul fichier .html qui s'ouvre dans n'importe quel navigateur avec ce mot de passe, même sans Thunes. Choisis-en un différent de celui de ton coffre, et transmets-le à part.</p>
        <div class="grid">
          <label class="field"><span>Mot de passe pour tes proches <Help topic="dossier.password" /></span>
            <input id="seal-password" class="input" type="password" autocomplete="new-password" bind:value={password} aria-invalid={!!sealError && password.length < 8} />
            {#if strength}<small class="muted">Longueur : {strength}</small>{/if}
          </label>
          <label class="field"><span>Le même, une seconde fois</span>
            <input class="input" type="password" autocomplete="new-password" bind:value={password2} onkeydown={(e) => e.key === "Enter" && seal()} />
          </label>
          <label class="field wide"><span>Indice (facultatif, affiché avant d'ouvrir) <Help topic="dossier.hint" /></span>
            <input class="input" bind:value={input.password_hint} oninput={changed} placeholder="L'enveloppe chez Me Durand / la phrase de notre voyage de noces" />
          </label>
          <label class="check wide">
            <input type="checkbox" bind:checked={withDocs} />
            Joindre les documents ({d?.document_count ?? 0} document{(d?.document_count ?? 0) > 1 ? "s" : ""}{d && d.document_bytes ? `, ${fileSize(d.document_bytes)}` : ""})
          </label>
        </div>
        <div class="row">
          <button class="btn primary" disabled={sealing} onclick={seal}>{sealing ? "Chiffrement…" : "Créer le fichier"}</button>
          <button class="btn ghost" onclick={() => (sealOpen = false)}>Fermer</button>
        </div>
        {#if sealError}<p class="error" role="alert">{sealError}</p>{/if}
        {#if sealed}
          <div class="callout done" role="status">
            <p>✓ Fichier créé ({fileSize(sealed.bytes)}, {sealed.documents} document{sealed.documents > 1 ? "s" : ""} joint{sealed.documents > 1 ? "s" : ""}) : <code>{sealed.path}</code></p>
            <p class="small">Donne-le à tes proches (clé USB, e-mail, cloud), et le mot de passe séparément. Refais-le après un changement important.</p>
            <div class="actions"><button class="btn" onclick={() => sealed && revealItemInDir(sealed.path).catch(() => {})}>Afficher le fichier</button></div>
          </div>
        {/if}
      </div>
    {/if}
  </section>

  {#if showPreview && view}
    <section class="card preview" aria-label="Aperçu du dossier">
      <!-- Script-free preview: the same page as the one handed to loved ones. -->
      <iframe title="Aperçu du dossier pour mes proches" sandbox="" srcdoc={view.html}></iframe>
    </section>
  {/if}

  <section class="card" id="dossier-contacts" aria-labelledby="contacts-title">
    <h3 id="contacts-title">Qui appeler</h3>
    <p class="muted small">Notaire, banquier, assureur, comptable, une personne de confiance : ceux que tes proches devront joindre.</p>
    {#each input.contacts as c, i (i)}
      {#if editingContact === i}
        <div class="contact">
          <label class="field"><span>Rôle <Help topic="dossier.contact" /></span>
            <select class="input" bind:value={c.role} onchange={changed}>
              {#each Object.entries(CONTACT_ROLE_LABELS) as [k, l] (k)}<option value={k}>{l}</option>{/each}
            </select>
          </label>
          <label class="field"><span>Nom</span><input id={`contact-${i}`} class="input" bind:value={c.name} oninput={changed} placeholder={c.role === "notaire" ? "Me Durand" : "Prénom Nom"} /></label>
          <label class="field"><span>Étude, banque, agence</span><input class="input" bind:value={c.organisation} oninput={changed} /></label>
          <label class="field"><span>Téléphone</span><input class="input" type="tel" bind:value={c.phone} oninput={changed} placeholder="04 78 00 00 00" /></label>
          <label class="field"><span>E-mail</span><input class="input" type="email" bind:value={c.email} oninput={changed} /></label>
          <label class="field"><span>Note</span><input class="input" bind:value={c.note} oninput={changed} placeholder="Connaît le dossier de la maison" /></label>
          <div class="contact-actions">
            <button class="btn" onclick={() => (editingContact = null)}>OK</button>
            <button class="btn ghost danger" onclick={() => removeContact(i)} aria-label={`Retirer ${c.name || "ce contact"}`}>Retirer</button>
          </div>
        </div>
      {:else}
        <div class="contact-line">
          <span class="role">{CONTACT_ROLE_LABELS[c.role]}</span>
          <span class="who"><b>{c.name || "Sans nom"}</b>{#if c.organisation}<span class="muted">&nbsp;· {c.organisation}</span>{/if}{#if c.note}<br /><span class="muted small">{c.note}</span>{/if}</span>
          <span class="reach">{c.phone}{#if c.phone && c.email}<br />{/if}{c.email}</span>
          <button class="btn ghost small" onclick={() => (editingContact = i)}>Modifier</button>
        </div>
      {/if}
    {/each}
    <div class="row">
      <button class="btn" onclick={() => addContact(input.contacts.some((c) => c.role === "notaire") ? "banquier" : "notaire")}>+ Ajouter un contact</button>
      {#if saved}<span class="field-ok" role="status">✓ {saved}</span>{/if}
    </div>
  </section>

  <section class="card" aria-labelledby="wishes-title">
    <h3 id="wishes-title">Mes consignes</h3>
    <p class="muted small">Tout est enregistré au fil de la saisie, chiffré dans ton coffre. N'écris jamais de mot de passe ici.</p>
    {#each WISH_ORDER as k (k)}
      {@const h = DOSSIER_HELP[k]}
      <label class="field wish"><span>{h.label} <Help entry={h} /></span>
        <textarea id={`wish-${k}`} class="input" rows={k === "message" ? 3 : 2} bind:value={input.wishes[k]} oninput={changed} placeholder={h.placeholder}></textarea>
      </label>
    {/each}
  </section>

  <section class="card" id="dossier-documents" aria-labelledby="docs-title">
    <h3 id="docs-title">Documents <Help entry={DOSSIER_HELP.documents} /></h3>
    <p class="muted small">Contrats, actes, offres de prêt, avis d'impôt, livret de famille, testament : rangés dans ton coffre chiffré. Ceux marqués « Dans le dossier » partent dans le fichier de tes proches.</p>
    <DocumentList {accounts} onChanged={load} />
  </section>
</div>

<style>
  .dossier { display: flex; flex-direction: column; gap: 16px; }
  .head { display: flex; flex-direction: column; gap: 12px; }
  .head h3, .card h3 { margin: 0 0 4px; }
  .cta { display: flex; gap: 8px; flex-wrap: wrap; }
  .todo h4, .seal h4 { margin: 4px 0 6px; font-size: 14px; }
  .todo ul { margin: 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: 4px; }
  .todo .bridge { text-align: left; }
  .seal { border-top: 1px solid var(--border); padding-top: 12px; }
  .grid { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 8px 14px; }
  .grid .wide { grid-column: 1 / -1; }
  .check { display: flex; gap: 8px; align-items: center; font-size: 14px; }
  .row { display: flex; gap: 10px; align-items: center; margin-top: 10px; flex-wrap: wrap; }
  .contact { display: grid; grid-template-columns: 180px minmax(0, 1fr) minmax(0, 1fr); gap: 6px 12px; padding: 10px 0; border-bottom: 1px solid var(--border); align-items: end; }
  .contact-actions { display: flex; gap: 8px; align-items: center; }
  .contact-line { display: grid; grid-template-columns: 180px minmax(0, 1fr) 220px auto; gap: 12px; align-items: center; padding: 8px 0; border-bottom: 1px solid var(--border); }
  .contact-line .role { color: var(--text-secondary); font-size: 13px; }
  .contact-line .reach { font-size: 14px; }
  .btn.small { padding: 3px 8px; font-size: 13px; }
  .wish { margin-top: 10px; }
  .wish textarea { resize: vertical; min-height: 44px; font: inherit; }
  .preview iframe { width: 100%; height: 70vh; border: 1px solid var(--border); border-radius: 8px; background: #fff; }
  .small { font-size: 13px; }
  code { word-break: break-all; }
  .callout.done { display: block; }
  .callout.done p { margin: 0 0 6px; }
  @media (max-width: 800px) { .contact { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); } .grid { grid-template-columns: minmax(0, 1fr); } }
  /* Tablet: the role above, name and reach side by side. */
  @media (max-width: 1100px) {
    .contact-line { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto; row-gap: 2px; }
    .contact-line .role { grid-column: 1 / -1; }
  }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .grid, .contact, .contact-line { grid-template-columns: minmax(0, 1fr); }
  }
</style>
