<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, errorMessage, type Aspsp, type Link, type SyncReport } from "./api";
  import { ago } from "./format";

  let { onChanged }: { onChanged: () => void } = $props();

  let links = $state<Link[]>([]);
  let busy = $state<number | "all" | null>(null);
  let reports = $state<Record<number, SyncReport>>({});
  let confirmDelete = $state<number | null>(null);
  let adding = $state<"coinbase" | "bank" | null>(null);

  async function load() {
    links = await api.listLinks();
  }
  load();

  async function sync(id: number) {
    busy = id;
    try {
      reports[id] = await api.syncLink(id);
    } finally {
      busy = null;
      await load();
      onChanged();
    }
  }

  async function remove(id: number) {
    await api.deleteLink(id);
    confirmDelete = null;
    await load();
  }

  const STATUS: Record<Link["status"], { label: string; cls: string }> = {
    active: { label: "À jour", cls: "ok" },
    error: { label: "Erreur", cls: "err" },
    expired: { label: "À reconnecter", cls: "warn" },
  };

  // ----------------------------------------------------------- Coinbase
  let cbName = $state("");
  let cbKey = $state("");
  let cbError = $state("");
  let cbBusy = $state(false);

  /** Accepte le fichier JSON téléchargé depuis Coinbase ({ name, privateKey }). */
  function fillFromJson(text: string) {
    try {
      const j = JSON.parse(text);
      if (j && (j.name || j.id) && j.privateKey) {
        cbName = j.name ?? j.id;
        cbKey = j.privateKey;
        return true;
      }
    } catch {
      /* pas du JSON : clé collée telle quelle */
    }
    return false;
  }

  async function readFile(e: Event, then: (text: string) => void) {
    const f = (e.currentTarget as HTMLInputElement).files?.[0];
    if (f) then(await f.text());
  }

  async function addCoinbase(e: SubmitEvent) {
    e.preventDefault();
    cbError = "";
    fillFromJson(cbKey);
    cbBusy = true;
    try {
      const r = await api.addCoinbase(cbName, cbKey);
      reports[r.link_id] = r;
      cbName = cbKey = "";
      adding = null;
      await load();
      onChanged();
    } catch (err) {
      cbError = errorMessage(err);
    } finally {
      cbBusy = false;
    }
  }

  // ------------------------------------------------------------ banques
  let bkStep = $state<1 | 2 | 3>(1);
  let bkAppId = $state("");
  let bkKey = $state("");
  let bkAspsps = $state<Aspsp[]>([]);
  let bkRedirects = $state<string[]>([]);
  let bkRedirect = $state("");
  let bkFilter = $state("");
  let bkChoice = $state<Aspsp | null>(null);
  let bkLinkId = $state<number | null>(null);
  let bkAuthUrl = $state("");
  let bkReturn = $state("");
  let bkError = $state("");
  let bkBusy = $state(false);

  const bkVisible = $derived(
    bkAspsps.filter((a) => a.name.toLowerCase().includes(bkFilter.trim().toLowerCase())).slice(0, 60),
  );

  function resetBank() {
    bkStep = 1;
    bkError = "";
    bkChoice = null;
    bkLinkId = null;
    bkAuthUrl = bkReturn = bkFilter = "";
  }

  async function bankCheck(e: SubmitEvent) {
    e.preventDefault();
    bkError = "";
    bkBusy = true;
    try {
      const setup = await api.bankSetup(bkAppId, bkKey);
      bkAspsps = setup.aspsps;
      bkRedirects = setup.redirect_urls;
      bkRedirect = setup.redirect_urls[0] ?? "";
      bkStep = 2;
    } catch (err) {
      bkError = errorMessage(err);
    } finally {
      bkBusy = false;
    }
  }

  async function bankAuthorize(linkId?: number) {
    bkError = "";
    bkBusy = true;
    try {
      const r = linkId
        ? await api.bankAuthorize({ link_id: linkId })
        : await api.bankAuthorize({ app_id: bkAppId, private_key: bkKey, aspsp: bkChoice!, redirect_url: bkRedirect });
      bkLinkId = r.link_id;
      bkAuthUrl = r.url;
      bkStep = 3;
      adding = "bank";
      await openUrl(r.url).catch(() => {});
      await load();
    } catch (err) {
      bkError = errorMessage(err);
      if (linkId) reports[linkId] = { link_id: linkId, label: "", ok: false, message: bkError };
    } finally {
      bkBusy = false;
    }
  }

  async function bankComplete(e: SubmitEvent) {
    e.preventDefault();
    bkError = "";
    bkBusy = true;
    try {
      const r = await api.bankComplete(bkLinkId!, bkReturn);
      reports[r.link_id] = r;
      adding = null;
      resetBank();
      await load();
      onChanged();
    } catch (err) {
      bkError = errorMessage(err);
    } finally {
      bkBusy = false;
    }
  }
</script>

<section class="card">
  <div class="head">
    <div>
      <h3>Connexions automatiques</h3>
      <p class="muted">
        Thunes lit tes soldes et les enregistre chaque jour où il se synchronise. Les clés sont
        stockées dans ton coffre chiffré et ne quittent jamais cet ordinateur.
      </p>
    </div>
    <div class="actions">
      <button class="btn" onclick={() => { adding = adding === "coinbase" ? null : "coinbase"; }}>+ Coinbase</button>
      <button class="btn" onclick={() => { resetBank(); adding = adding === "bank" ? null : "bank"; }}>+ Banque</button>
    </div>
  </div>

  {#if links.length === 0 && !adding}
    <div class="empty muted">Aucune connexion. Ajoute Coinbase ou ta banque pour automatiser le suivi.</div>
  {/if}

  <div class="links">
    {#each links as l (l.id)}
      <div class="link">
        <div class="logo" class:cb={l.provider === "coinbase"}>{l.provider === "coinbase" ? "₿" : "🏦"}</div>
        <div class="info">
          <div class="title">
            {l.label}
            <span class="pill {STATUS[l.status].cls}">{STATUS[l.status].label}</span>
          </div>
          <div class="muted small">
            {l.last_sync_at ? `Synchronisé ${ago(l.last_sync_at)}` : "Jamais synchronisé"}
            {#if l.expires_at}· autorisation jusqu'au {new Date(l.expires_at).toLocaleDateString("fr-FR")}{/if}
          </div>
          {#if reports[l.id]}
            <div class="small" class:error={!reports[l.id].ok} class:okmsg={reports[l.id].ok}>{reports[l.id].message}</div>
          {:else if l.last_error}
            <div class="small error">{l.last_error}</div>
          {/if}
          {#if l.provider === "enable_banking"}
            <div class="small muted dsp2">
              Seuls les comptes courants et livrets passent par cette connexion (DSP2). PEA, compte-titres
              et assurance vie : ajoute-les depuis « Patrimoine » ou importe leur relevé dans « Imports ».
            </div>
          {/if}
        </div>
        <div class="row-actions">
          {#if l.provider === "enable_banking" && l.status !== "active"}
            <button class="btn" disabled={bkBusy} onclick={() => bankAuthorize(l.id)}>Reconnecter</button>
          {/if}
          <button class="btn" disabled={busy !== null} onclick={() => sync(l.id)}>
            {busy === l.id ? "Synchro…" : "Synchroniser"}
          </button>
          {#if confirmDelete === l.id}
            <button class="btn danger" onclick={() => remove(l.id)}>Confirmer</button>
          {:else}
            <button class="btn ghost" title="Supprimer la connexion (les comptes et leur historique sont conservés)"
              onclick={() => (confirmDelete = l.id)}>✕</button>
          {/if}
        </div>
      </div>
    {/each}
  </div>
</section>

{#if adding === "coinbase"}
  <section class="card form">
    <h3>Connecter Coinbase</h3>
    <ol class="help muted">
      <li>Ouvre <button class="linklike" onclick={() => openUrl("https://portal.cdp.coinbase.com/projects/api-keys")}>le portail développeur Coinbase</button> et connecte-toi avec ton compte Coinbase.</li>
      <li>Crée une clé d'API « Secret API Key » avec <strong>uniquement la permission « View »</strong> (lecture seule).</li>
      <li>Télécharge le fichier JSON de la clé, puis importe-le ci-dessous (ou colle son contenu).</li>
    </ol>
    <form onsubmit={addCoinbase}>
      <label class="btn file">
        Importer le fichier JSON
        <input type="file" accept=".json,application/json" onchange={(e) => readFile(e, (t) => { if (!fillFromJson(t)) cbError = "Fichier non reconnu."; })} />
      </label>
      <label class="field">
        <span>Nom de la clé</span>
        <input class="input" bind:value={cbName} placeholder="organizations/…/apiKeys/…" />
      </label>
      <label class="field">
        <span>Clé privée</span>
        <textarea class="input area" bind:value={cbKey} placeholder="-----BEGIN EC PRIVATE KEY----- …" spellcheck="false"></textarea>
      </label>
      {#if cbError}<p class="error">{cbError}</p>{/if}
      <div class="form-actions">
        <button type="button" class="btn ghost" onclick={() => (adding = null)}>Annuler</button>
        <button class="btn primary" disabled={cbBusy || !cbKey.trim()}>{cbBusy ? "Vérification…" : "Connecter"}</button>
      </div>
    </form>
  </section>
{/if}

{#if adding === "bank"}
  <section class="card form">
    <h3>Connecter une banque <span class="muted small">· étape {bkStep} sur 3</span></h3>

    {#if bkStep === 1}
      <ol class="help muted">
        <li>
          Crée un compte gratuit sur
          <button class="linklike" onclick={() => openUrl("https://enablebanking.com/")}>Enable Banking</button>,
          un agrégateur agréé qui donne accès aux banques européennes (DSP2).
        </li>
        <li>
          Dans le panneau de contrôle, enregistre une application <strong>Production</strong> : génère la clé
          dans le navigateur (un fichier <code>.pem</code> est téléchargé) et indique une URL de retour en
          https, par exemple <code>https://localhost/thunes</code>.
        </li>
        <li>
          Active-la en liant tes propres comptes : c'est le mode gratuit, réservé à tes comptes personnels.
        </li>
        <li>
          Bon à savoir : la DSP2 ne donne accès qu'aux comptes courants et aux livrets. Les PEA,
          comptes-titres et assurances vie ne sont pas transmis par les banques ; suis-les par saisie
          ou par import de relevé.
        </li>
        <li>Renseigne ci-dessous l'identifiant de l'application et son fichier <code>.pem</code>.</li>
      </ol>
      <form onsubmit={bankCheck}>
        <label class="field">
          <span>Identifiant de l'application</span>
          <input class="input" bind:value={bkAppId} placeholder="aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee" />
        </label>
        <label class="btn file">
          Importer le fichier .pem
          <input type="file" accept=".pem" onchange={(e) => readFile(e, (t) => { bkKey = t; const m = (e.target as HTMLInputElement).files?.[0]?.name.match(/^([0-9a-f-]{36})\.pem$/i); if (m && !bkAppId) bkAppId = m[1]; })} />
        </label>
        <label class="field">
          <span>Clé privée</span>
          <textarea class="input area" bind:value={bkKey} placeholder="-----BEGIN PRIVATE KEY----- …" spellcheck="false"></textarea>
        </label>
        {#if bkError}<p class="error">{bkError}</p>{/if}
        <div class="form-actions">
          <button type="button" class="btn ghost" onclick={() => (adding = null)}>Annuler</button>
          <button class="btn primary" disabled={bkBusy || !bkAppId.trim() || !bkKey.trim()}>{bkBusy ? "Vérification…" : "Continuer"}</button>
        </div>
      </form>
    {:else if bkStep === 2}
      <label class="field">
        <span>Ta banque</span>
        <input class="input" bind:value={bkFilter} placeholder="Rechercher : Boursorama, Banque Postale…" />
      </label>
      <div class="banks">
        {#each bkVisible as a (a.name)}
          <button class="bank" class:selected={bkChoice?.name === a.name} onclick={() => (bkChoice = a)}>
            {#if a.logo}<img src={a.logo} alt="" />{/if}
            {a.name}
          </button>
        {:else}
          <p class="muted">Aucune banque ne correspond.</p>
        {/each}
      </div>
      {#if bkRedirects.length > 1}
        <label class="field">
          <span>URL de retour</span>
          <select class="input" bind:value={bkRedirect}>
            {#each bkRedirects as r}<option value={r}>{r}</option>{/each}
          </select>
        </label>
      {/if}
      {#if bkError}<p class="error">{bkError}</p>{/if}
      <div class="form-actions">
        <button class="btn ghost" onclick={() => (bkStep = 1)}>Retour</button>
        <button class="btn primary" disabled={bkBusy || !bkChoice} onclick={() => bankAuthorize()}>
          {bkBusy ? "Préparation…" : "Se connecter à la banque"}
        </button>
      </div>
    {:else}
      <ol class="help muted">
        <li>
          La page de ta banque s'est ouverte dans ton navigateur.
          <button class="linklike" onclick={() => openUrl(bkAuthUrl)}>La rouvrir</button>
        </li>
        <li>Connecte-toi et autorise l'accès à tes comptes.</li>
        <li>
          Tu arrives ensuite sur l'URL de retour (la page peut afficher une erreur, c'est normal).
          Copie l'adresse complète de cette page et colle-la ici.
        </li>
      </ol>
      <form onsubmit={bankComplete}>
        <label class="field">
          <span>Adresse de la page de retour</span>
          <input class="input" bind:value={bkReturn} placeholder="https://localhost/thunes?state=…&code=…" />
        </label>
        {#if bkError}<p class="error">{bkError}</p>{/if}
        <div class="form-actions">
          <button type="button" class="btn ghost" onclick={() => { adding = null; resetBank(); }}>Annuler</button>
          <button class="btn primary" disabled={bkBusy || !bkReturn.trim()}>{bkBusy ? "Synchronisation…" : "Terminer"}</button>
        </div>
      </form>
    {/if}
  </section>
{/if}

<style>
  .dsp2 { margin-top: 4px; line-height: 1.45; max-width: 620px; }
  .head { display: flex; justify-content: space-between; gap: 24px; align-items: flex-start; }
  .head p { margin: 6px 0 0; max-width: 620px; line-height: 1.5; }
  .actions { display: flex; gap: 8px; flex-shrink: 0; }
  h3 { font-size: 15px; }
  .empty { padding: 32px 0 12px; text-align: center; }
  .links { display: flex; flex-direction: column; margin-top: 12px; }
  .link {
    display: grid;
    grid-template-columns: auto 1fr auto;
    gap: 14px;
    align-items: center;
    padding: 14px 0;
    border-top: 1px solid var(--border);
  }
  .logo {
    width: 36px;
    height: 36px;
    border-radius: 10px;
    display: grid;
    place-items: center;
    background: var(--surface-3);
    font-size: 18px;
  }
  .logo.cb { background: #0052ff; color: #fff; font-weight: 700; }
  .title { display: flex; align-items: center; gap: 10px; font-weight: 550; margin-bottom: 2px; }
  .info { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .small { font-size: 12px; }
  .okmsg { color: var(--text-secondary); }
  .pill { font-size: 11px; font-weight: 500; padding: 2px 8px; border-radius: 999px; }
  .pill.ok { background: color-mix(in srgb, var(--good) 16%, transparent); color: var(--good); }
  .pill.err { background: color-mix(in srgb, var(--bad) 16%, transparent); color: var(--bad); }
  .pill.warn { background: color-mix(in srgb, var(--series-4) 18%, transparent); color: var(--series-4); }
  .row-actions { display: flex; gap: 6px; }
  .form { display: flex; flex-direction: column; gap: 14px; }
  .form form { display: flex; flex-direction: column; gap: 14px; }
  .help { margin: 0; padding-left: 20px; display: flex; flex-direction: column; gap: 6px; line-height: 1.5; }
  .help code { background: var(--surface-3); padding: 1px 5px; border-radius: 4px; font-size: 12px; }
  .linklike { background: none; border: none; padding: 0; color: var(--accent); cursor: pointer; text-decoration: underline; }
  .file { align-self: flex-start; position: relative; overflow: hidden; }
  .file input { position: absolute; inset: 0; opacity: 0; cursor: pointer; }
  .area { height: 110px; line-height: 1.4; padding: 10px 12px; font-family: ui-monospace, monospace; font-size: 12px; resize: vertical; }
  .form-actions { display: flex; justify-content: flex-end; gap: 8px; }
  .banks {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
    gap: 8px;
    max-height: 280px;
    overflow-y: auto;
  }
  .bank {
    display: flex;
    align-items: center;
    gap: 10px;
    text-align: left;
    border: 1px solid var(--border);
    background: var(--surface-2);
    border-radius: var(--radius-sm);
    padding: 10px 12px;
    cursor: pointer;
  }
  .bank img { width: 22px; height: 22px; object-fit: contain; border-radius: 4px; background: #fff; }
  .bank.selected { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 12%, var(--surface-2)); }
  p { margin: 0; }
</style>
