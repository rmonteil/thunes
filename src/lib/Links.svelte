<script lang="ts">
  import { thisDevice } from "./platform";
  import { dropzone } from "./drop.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, errorMessage, type Aspsp, type Link, type RemoteAccount, type SyncReport } from "./api";
  import { tick } from "svelte";
  import { ago } from "./format";
  import Help from "./Help.svelte";
  import { CRYPTO_HELP } from "./help";
  import { nav, openCrypto } from "./nav.svelte";
  import { DraftKeeper, refreshWork } from "./drafts.svelte";
  import SavedBadge from "./SavedBadge.svelte";
  import ResumeBanner from "./ResumeBanner.svelte";

  let {
    onChanged,
    onAddAccount,
    onImport,
  }: {
    onChanged: () => void;
    /** Opens the prefilled account form (PEA, life insurance… not provided via PSD2). */
    onAddAccount?: (kind: "pea" | "assurance_vie" | "cto", institution: string) => void;
    onImport?: () => void;
  } = $props();

  let formEl = $state<HTMLElement | null>(null);
  /** Opens an add form and scrolls it into view. */
  async function open(kind: "coinbase" | "binance" | "bank") {
    if (kind === "bank" && adding !== "bank") return openBank();
    if (kind === "bank") resetBank();
    adding = adding === kind ? null : kind;
    await tick();
    formEl?.scrollIntoView({ behavior: "smooth", block: "start" });
  }

  let links = $state<Link[]>([]);
  let busy = $state<number | "all" | null>(null);
  let reports = $state<Record<number, SyncReport>>({});
  let confirmDelete = $state<number | null>(null);
  let adding = $state<"coinbase" | "binance" | "bank" | null>(null);
  const bankLinks = $derived(links.filter((l) => l.provider === "enable_banking"));

  async function load() {
    links = await api.listLinks();
    const entries = await Promise.all(
      links
        .filter((l) => l.provider === "enable_banking")
        .map(async (l) => [l.id, await api.bankAccounts(l.id).catch(() => [])] as const),
    );
    remote = Object.fromEntries(entries);
  }

  // ------------------------------------- accounts provided: followed or ignored
  let remote = $state<Record<number, RemoteAccount[]>>({});
  let showAccounts = $state<Record<number, boolean>>({});
  let confirmIgnore = $state<string | null>(null);

  function accountSummary(list: RemoteAccount[]) {
    const followed = list.filter((a) => a.followed).length;
    const cards = list.filter((a) => !a.followed && a.card).length;
    const others = list.length - followed - cards;
    const parts = [`${followed} compte${followed > 1 ? "s" : ""} suivi${followed > 1 ? "s" : ""}`];
    if (cards) parts.push(`${cards} carte${cards > 1 ? "s" : ""} ignorée${cards > 1 ? "s" : ""}`);
    if (others) parts.push(`${others} autre${others > 1 ? "s" : ""} ignoré${others > 1 ? "s" : ""}`);
    return parts.join(" · ");
  }

  async function setFollowed(linkId: number, a: RemoteAccount, followed: boolean) {
    confirmIgnore = null;
    await api.setBankAccountFollowed(linkId, a.uid, followed);
    if (followed) {
      // fetch its balance and history right away
      await sync(linkId);
    } else {
      await load();
      onChanged();
    }
  }
  load();

  async function sync(id: number, full = false) {
    busy = id;
    if (full) refreshWork(true); // the fetch shows up right away in "À reprendre"
    try {
      reports[id] = full ? await api.bankFetchHistory(id) : await api.syncLink(id);
    } finally {
      busy = null;
      await load();
      onChanged();
      refreshWork();
    }
  }

  /** "Tout l'historique" (full history) interrupted (app closed, bank unreachable): restarted from here. */
  function resumeHistory(kind: string) {
    const id = Number(kind.split(":")[1]);
    if (Number.isFinite(id) && busy === null) sync(id, true);
  }
  $effect(() => {
    const r = nav.resume;
    if (r === "bank-connect") {
      nav.resume = null;
      if (adding !== "bank") openBank();
      return;
    }
    if (!r?.startsWith("bank-history:")) return;
    nav.resume = null;
    resumeHistory(r);
  });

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

  /** Accepts the JSON file downloaded from Coinbase ({ name, privateKey }). */
  function fillFromJson(text: string) {
    try {
      const j = JSON.parse(text);
      if (j && (j.name || j.id) && j.privateKey) {
        cbName = j.name ?? j.id;
        cbKey = j.privateKey;
        return true;
      }
    } catch {
      /* not JSON: key pasted as-is */
    }
    return false;
  }

  function coinbaseFile(text: string) {
    if (!fillFromJson(text)) cbError = "Fichier non reconnu.";
  }
  function bankKeyFile(name: string, text: string) {
    bkKey = text;
    const m = name.match(/^([0-9a-f-]{36})\.pem$/i);
    if (m && !bkAppId) bkAppId = m[1];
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

  // ------------------------------------------------------------ Binance
  let bnKey = $state("");
  let bnSecret = $state("");
  let bnError = $state("");
  let bnBusy = $state(false);
  async function addBinance(e: SubmitEvent) {
    e.preventDefault();
    bnError = "";
    bnBusy = true;
    try {
      const r = await api.addBinance(bnKey.trim(), bnSecret.trim());
      reports[r.link_id] = r;
      bnKey = bnSecret = "";
      adding = null;
      await load();
      onChanged();
    } catch (err) {
      bnError = errorMessage(err);
    } finally {
      bnBusy = false;
    }
  }

  // ------------------------------------------------------------ banks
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

  // Bank connection draft (three-step setup, ~20 min):
  // key, chosen bank, authorisation in progress. Kept in the encrypted vault.
  interface BankDraft {
    step: 1 | 2 | 3;
    appId: string;
    key: string;
    choice: Aspsp | null;
    redirect: string;
    linkId: number | null;
    authUrl: string;
  }
  const BK_STEPS = ["la clé Enable Banking", "le choix de la banque", "l'autorisation"];
  const bankKeeper = new DraftKeeper<BankDraft>({
    kind: "bank-connect",
    title: () => `Connexion bancaire${bkChoice ? ` · ${bkChoice.name}` : ""}`,
    summary: () => `Étape ${bkStep} sur 3 : ${BK_STEPS[bkStep - 1]}`,
    data: () => ({ step: bkStep, appId: bkAppId, key: bkKey, choice: bkChoice, redirect: bkRedirect, linkId: bkLinkId, authUrl: bkAuthUrl }),
    empty: (d) => !d.appId.trim() && !d.key.trim() && d.linkId === null,
    paused: () => adding !== "bank" || bkBusy,
  });
  async function openBank() {
    resetBank();
    adding = "bank";
    await tick();
    formEl?.scrollIntoView({ behavior: "smooth", block: "start" });
    const d = await bankKeeper.load();
    if (!d) return;
    const b = d.data;
    bkAppId = b.appId;
    bkKey = b.key;
    bkRedirect = b.redirect;
    bkLinkId = b.linkId;
    bkAuthUrl = b.authUrl;
    bkChoice = b.choice;
    if (b.step === 3 && b.linkId !== null) return void (bkStep = 3);
    if (b.step === 2 && b.appId && b.key) {
      // the list of banks is re-read (it is not kept)
      bkBusy = true;
      try {
        const setup = await api.bankSetup(b.appId, b.key);
        bkAspsps = setup.aspsps;
        bkRedirects = setup.redirect_urls;
        if (!bkRedirects.includes(bkRedirect)) bkRedirect = setup.redirect_urls[0] ?? "";
        bkChoice = b.choice ? (setup.aspsps.find((a) => a.name === b.choice!.name && a.country === b.choice!.country) ?? null) : null;
        bkStep = 2;
      } catch (err) {
        bkError = errorMessage(err);
      } finally {
        bkBusy = false;
      }
    }
  }
  async function startOverBank() {
    await bankKeeper.discard();
    resetBank();
    bkAppId = bkKey = "";
    bankKeeper.start();
  }
  function closeBank() {
    adding = null;
    resetBank();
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
      await bankKeeper.finish();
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

<ResumeBanner
  kinds={["bank-history", "bank-connect"]}
  hide={[...(busy !== null ? [`bank-history:${busy}`] : []), ...(adding === "bank" ? ["bank-connect"] : [])]}
  onResume={(k) => (k === "bank-connect" ? openBank() : resumeHistory(k))}
/>

<section class="card">
  <div class="head">
    <div>
      <h3>Connexions automatiques</h3>
      <p class="muted">
        Thunes lit tes soldes et les enregistre chaque jour où il se synchronise. Les clés sont
        stockées dans ton coffre chiffré et ne quittent jamais {thisDevice}.
      </p>
    </div>
    <div class="actions">
      <button class="btn" onclick={() => open("coinbase")}>+ Coinbase</button>
      <button class="btn" onclick={() => open("binance")}>+ Binance</button>
      <button class="btn" onclick={() => open("bank")} title="Configuration avancée, environ 20 minutes">+ Banque <small class="adv">avancé</small></button>
    </div>
  </div>

  {#if links.length === 0 && !adding}
    <div class="empty muted">
      Aucune connexion. Coinbase et Binance se connectent en 2 minutes. La connexion d'une banque passe par Enable Banking, un service
      gratuit mais technique (compte développeur, fichier de clé) : compte une vingtaine de minutes. Si tu n'es pas à l'aise,
      {#if onImport}<button class="bridge" onclick={onImport}>importe plutôt tes relevés</button>{:else}importe plutôt tes relevés{/if}
      une fois par mois : c'est aussi fiable.
    </div>
  {/if}

  <div class="links">
    {#each links as l (l.id)}
      <div class="link">
        <div class="logo" class:cb={l.provider === "coinbase"} class:bn={l.provider === "binance"}>{l.provider === "coinbase" ? "C" : l.provider === "binance" ? "B" : "€"}</div>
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
          {#if remote[l.id]?.length}
            <button class="linklike small accounts-toggle" aria-expanded={!!showAccounts[l.id]}
              onclick={() => (showAccounts[l.id] = !showAccounts[l.id])}>
              {showAccounts[l.id] ? "▾" : "▸"} {accountSummary(remote[l.id])}
            </button>
            {#if showAccounts[l.id]}
              <ul class="remote">
                {#each remote[l.id] as a (a.uid)}
                  <li class:ignored={!a.followed}>
                    <span class="rname">
                      {a.name}
                      {#if a.card}<span class="pill tag">Carte</span>{/if}
                    </span>
                    <span class="muted small">{a.followed ? "Synchronisé" : "Ignoré : jamais réimporté"}</span>
                    {#if !a.followed}
                      <button class="btn small" disabled={busy !== null} onclick={() => setFollowed(l.id, a, true)}>Suivre</button>
                    {:else if confirmIgnore === a.uid}
                      <button class="btn small danger" onclick={() => setFollowed(l.id, a, false)}
                        title="Le compte et son historique sont retirés de Thunes">Confirmer</button>
                    {:else}
                      <button class="btn small ghost" onclick={() => (confirmIgnore = a.uid)}>Ignorer</button>
                    {/if}
                  </li>
                {/each}
              </ul>
              <p class="muted small">
                Les cartes à débit différé sont ignorées d'office : leurs achats sont déjà comptés par le
                prélèvement mensuel sur ton compte courant. Ignorer un compte le retire de Thunes avec son
                historique ; « Suivre » le réimporte entièrement.
              </p>
            {/if}
          {/if}
          {#if (l.provider === "coinbase" || l.provider === "binance") && l.status !== "error"}
            <button class="linklike small" onclick={() => openCrypto("positions")}>Voir mes cryptos (toutes plateformes)</button>
          {/if}
          {#if busy === l.id && l.provider === "enable_banking"}
            <div class="small muted">Tu peux fermer Thunes sans rien perdre : une récupération interrompue reprend d'elle-même à la synchro suivante.</div>
          {/if}
          {#if (l.provider === "coinbase" || l.provider === "binance") && l.status === "error"}
            <div class="small muted">Si la clé a été révoquée, supprime cette connexion puis ajoute-en une nouvelle.</div>
          {/if}
        </div>
        <div class="row-actions">
          {#if l.provider === "enable_banking" && l.status !== "active"}
            <button class="btn" disabled={bkBusy} onclick={() => bankAuthorize(l.id)}>Reconnecter</button>
          {/if}
          <button class="btn" disabled={busy !== null} onclick={() => sync(l.id)}>
            {busy === l.id ? "Synchro…" : "Synchroniser"}
          </button>
          {#if l.provider === "enable_banking" && l.status === "active"}
            <button class="btn ghost" disabled={busy !== null} onclick={() => sync(l.id, true)}
              title="Redemande toutes les opérations que la banque accepte de fournir (souvent 13 à 24 mois au mieux)">
              {busy === l.id ? "Récupération…" : "Tout l'historique"}
            </button>
          {/if}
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

{#if bankLinks.length}
  <div class="callout">
    <span class="icon" aria-hidden="true">ℹ</span>
    <div>
      <p>
        <strong>Ton PEA n'apparaît pas ? C'est normal.</strong> Les banques ne transmettent par cette connexion que
        les comptes courants et les livrets (règle européenne DSP2). PEA, compte-titres et assurance vie
        s'ajoutent autrement :
      </p>
      <div class="actions">
        {#if onAddAccount}
          <button class="btn" onclick={() => onAddAccount("pea", bankLinks[0].label)}>Ajouter mon PEA</button>
          <button class="btn" onclick={() => onAddAccount("assurance_vie", "")}>Ajouter une assurance vie</button>
        {/if}
        {#if onImport}<button class="btn ghost" onclick={onImport}>Importer un relevé</button>{/if}
      </div>
    </div>
  </div>
{/if}

{#if adding === "coinbase"}
  <section class="card form" bind:this={formEl}>
    <h3>Connecter Coinbase</h3>
    <ol class="help muted">
      <li>Ouvre <button class="linklike" onclick={() => openUrl("https://portal.cdp.coinbase.com/projects/api-keys")}>le portail développeur Coinbase</button> et connecte-toi avec ton compte Coinbase.</li>
      <li>Crée une clé d'API « Secret API Key » avec <strong>uniquement la permission « View »</strong> (lecture seule).</li>
      <li>Télécharge le fichier JSON de la clé, puis importe-le ci-dessous (ou colle son contenu).</li>
    </ol>
    <form onsubmit={addCoinbase} use:dropzone={{ accept: [".json"], label: "le fichier JSON de la clé Coinbase", onFiles: async (f) => coinbaseFile(await f[0].text()) }}>
      <label class="btn file">
        Importer le fichier JSON
        <input type="file" accept=".json,application/json" onchange={(e) => readFile(e, coinbaseFile)} />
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

{#if adding === "binance"}
  <section class="card form" bind:this={formEl}>
    <h3>Connecter Binance</h3>
    <ol class="help muted">
      <li>Sur <button class="linklike" onclick={() => openUrl("https://www.binance.com/fr/my/settings/api-management")}>Binance › Gestion des API</button>, crée une clé « générée par le système ».</li>
      <li>Laisse cochée <strong>uniquement « Activer la lecture »</strong> : la clé ne pourra ni vendre ni retirer.</li>
      <li>Copie la clé d'API et la clé secrète (affichée une seule fois) ci-dessous.</li>
      <li>L'API ne remonte qu'un an de dépôts, retraits et conversions : pour ta déclaration,
        {#if onImport}<button class="linklike" onclick={onImport}>importe aussi l'export complet</button>{:else}importe aussi l'export complet{/if}
        (Commandes › Historique des transactions › Générer tous les relevés).</li>
    </ol>
    <form onsubmit={addBinance}>
      <label class="field">
        <span>Clé d'API <Help entry={CRYPTO_HELP.binanceKey} /></span>
        <input class="input" bind:value={bnKey} autocomplete="off" spellcheck="false" />
      </label>
      <label class="field">
        <span>Clé secrète <Help entry={CRYPTO_HELP.binanceSecret} /></span>
        <input class="input" type="password" bind:value={bnSecret} autocomplete="off" spellcheck="false" />
      </label>
      {#if bnKey.trim() && bnKey.trim().length !== 64}<small class="field-warn">Une clé Binance fait 64 caractères (tu en as collé {bnKey.trim().length}) : vérifie la copie.</small>{/if}
      {#if bnError}<p class="error">{bnError}</p>{/if}
      <div class="form-actions">
        <button type="button" class="btn ghost" onclick={() => (adding = null)}>Annuler</button>
        <button class="btn primary" disabled={bnBusy || !bnKey.trim() || !bnSecret.trim()}>{bnBusy ? "Lecture de l'historique…" : "Connecter"}</button>
      </div>
    </form>
  </section>
{/if}

{#if adding === "bank"}
  <section class="card form" bind:this={formEl}>
    <h3>Connecter une banque</h3>
    <SavedBadge keeper={bankKeeper as DraftKeeper<unknown>} what="la configuration" onDiscard={startOverBank} />
    <ol class="stepper" aria-label="Étapes">
      {#each ["Clé Enable Banking", "Choix de la banque", "Autorisation"] as label, i}
        <li class:done={bkStep > i + 1} class:current={bkStep === i + 1}><span>{i + 1}</span>{label}</li>
      {/each}
    </ol>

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
      <form onsubmit={bankCheck} use:dropzone={{ accept: [".pem"], label: "la clé privée .pem", onFiles: async (f) => bankKeyFile(f[0].name, await f[0].text()) }}>
        <label class="field">
          <span>Identifiant de l'application</span>
          <input class="input" bind:value={bkAppId} placeholder="aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee" />
        </label>
        <label class="btn file">
          Importer le fichier .pem
          <input type="file" accept=".pem" onchange={(e) => readFile(e, (t) => bankKeyFile((e.target as HTMLInputElement).files?.[0]?.name ?? "", t))} />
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
          <button type="button" class="btn ghost" onclick={closeBank}>Fermer</button>
          <button class="btn primary" disabled={bkBusy || !bkReturn.trim()}>{bkBusy ? "Synchronisation…" : "Terminer"}</button>
        </div>
      </form>
    {/if}
  </section>
{/if}

<style>
  .adv { font-size: 12px; color: var(--text-muted); margin-left: 2px; }
  .head { display: flex; justify-content: space-between; gap: 24px; align-items: flex-start; }
  .head p { margin: 6px 0 0; max-width: 620px; line-height: 1.5; }
  .stepper { list-style: none; display: flex; gap: 18px; padding: 0; margin: 4px 0 8px; font-size: 13px; color: var(--text-secondary); }
  .stepper li { display: flex; align-items: center; gap: 8px; }
  .stepper span {
    width: 22px; height: 22px; border-radius: 50%; display: grid; place-items: center; font-size: 12px;
    border: 1px solid var(--border); background: var(--surface-2);
  }
  .stepper li.current { color: var(--text-primary); font-weight: 550; }
  .stepper li.current span { background: var(--accent-fill); border-color: var(--accent-fill); color: #fff; }
  .stepper li.done span { background: color-mix(in srgb, var(--good) 20%, transparent); border-color: var(--good); }
  .actions { display: flex; gap: 8px; flex-shrink: 0; }
  h3 { font-size: 15px; }
  .empty { padding: 32px 0 12px; text-align: center; }
  .links { display: flex; flex-direction: column; margin-top: 12px; }
  .link {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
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
  .logo.bn { background: #f0b90b; color: #1e2026; font-weight: 700; }
  .title { display: flex; align-items: center; gap: 10px; font-weight: 550; margin-bottom: 2px; }
  .info { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .small { font-size: 12px; }
  .okmsg { color: var(--text-secondary); }
  .pill { font-size: 12px; font-weight: 500; padding: 2px 8px; border-radius: 999px; }
  .pill.ok { background: color-mix(in srgb, var(--good) 16%, transparent); color: var(--good); }
  .pill.err { background: color-mix(in srgb, var(--bad) 16%, transparent); color: var(--bad); }
  .pill.warn { background: color-mix(in srgb, var(--series-4) 18%, transparent); color: var(--series-4); }
  .row-actions { display: flex; gap: 6px; }
  .accounts-toggle { align-self: flex-start; text-decoration: none; color: var(--text-secondary); margin-top: 2px; }
  .remote { list-style: none; margin: 6px 0 4px; padding: 0; display: flex; flex-direction: column; }
  .remote li {
    display: grid; grid-template-columns: minmax(0, 1fr) auto auto; gap: 12px; align-items: center;
    padding: 6px 0; border-top: 1px dashed var(--border);
  }
  .remote li.ignored .rname { color: var(--text-secondary); text-decoration: line-through; }
  .rname { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .pill.tag { background: var(--surface-3); color: var(--text-secondary); }
  .btn.small { padding: 3px 10px; font-size: 12px; }
  .form { display: flex; flex-direction: column; gap: 14px; }
  .form form { display: flex; flex-direction: column; gap: 14px; }
  .help { margin: 0; padding-left: 20px; display: flex; flex-direction: column; gap: 6px; line-height: 1.5; }
  .help code { background: var(--surface-3); padding: 1px 5px; border-radius: 4px; font-size: 12px; }
  .linklike { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; text-decoration: underline; }
  .file { align-self: flex-start; position: relative; overflow: hidden; }
  .file input { position: absolute; inset: 0; opacity: 0; cursor: pointer; }
  .area { height: 110px; line-height: 1.4; padding: 10px 12px; font-family: ui-monospace, monospace; font-size: 12px; resize: vertical; }
  .form-actions { display: flex; justify-content: flex-end; gap: 8px; }
  .banks {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(200px, 100%), 1fr));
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
  @media (max-width: 640px) {
    .head { flex-direction: column; gap: 12px; }
    .actions { flex-shrink: 1; }
  }
</style>
