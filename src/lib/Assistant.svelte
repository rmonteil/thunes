<script lang="ts">
  // Assistant IA facultatif : une seule page pour l'activer et pour lui poser
  // des questions. Claude ou ChatGPT avec le compte de l'utilisateur (Claude
  // Code, Codex), ou un modèle sur cet ordinateur. Il ne lit tes données qu'à
  // travers les moteurs de Thunes, ne modifie rien, et chaque chiffre de sa
  // réponse est comparé aux données lues.
  import { tick } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { assistantApi, errorMessage, isCloudEngine, type AssistantAccount, type AssistantEngine, type AssistantFound, type AssistantSettings, type AssistantSource } from "./api";
  import Help from "./Help.svelte";
  import { ASSISTANT_ACCOUNT_HELP, ASSISTANT_LOCAL_HELP, ASSISTANT_MODEL_HELP } from "./help";
  import { discreet } from "./discreet.svelte";
  import { assistant, EXAMPLES, saveAssistant, SUGGESTED_MODELS } from "./assistant-state.svelte";
  import { go, type Tab, type View } from "./nav.svelte";
  import { SOURCES } from "./sources";
  import { os, terminalHint } from "./platform";

  /** Guide officiel « ouvrir un terminal » de Claude Code (relu le 08/12/2026). */
  const TERMINAL_GUIDE = "https://code.claude.com/docs/en/terminal-guide";

  const settings = $derived(assistant.settings);
  const cloud = $derived(isCloudEngine(settings?.engine));
  const enabled = $derived(!!settings?.enabled && (cloud || !!settings?.model));
  /** Mode discret avec Claude ou ChatGPT : aucune question ne part. */
  const blocked = $derived(cloud && discreet.on);

  /** Claude et ChatGPT, par leur programme officiel (commandes relues le 08/12/2026). */
  const PROVIDERS: Record<
    string,
    { name: string; via: string; company: string; install: string; login: string; doc: string; plans: string; plansUrl: string; privacy: string; privacyUrl: string; settingsUrl: string }
  > = {
    claude_code: {
      name: "Claude", via: "Claude Code", company: "Anthropic",
      // Commandes officielles (code.claude.com/docs/en/setup, relue le 08/12/2026) : PowerShell sous Windows.
      install: os === "windows" ? "irm https://claude.ai/install.ps1 | iex" : "curl -fsSL https://claude.ai/install.sh | bash", login: "claude",
      doc: "https://code.claude.com/docs/en/setup",
      plans: "Il faut un abonnement Claude payant (Pro, Max, Ultra, Team ou Enterprise) : le forfait gratuit de claude.ai ne donne pas accès à Claude Code.",
      plansUrl: SOURCES["claude_code_offres"].url,
      privacy: "Avec un compte personnel (Free, Pro, Max, Ultra), Anthropic peut utiliser tes échanges pour entraîner ses modèles si tu l'as accepté dans les réglages de confidentialité de ton compte (ils sont alors gardés 5 ans au lieu de 30 jours).",
      privacyUrl: SOURCES["claude_donnees"].url,
      settingsUrl: "https://claude.ai/settings/data-privacy-controls",
    },
    codex: {
      name: "ChatGPT", via: "Codex", company: "OpenAI",
      install: os === "windows" ? 'powershell -ExecutionPolicy ByPass -c "irm https://chatgpt.com/codex/install.ps1 | iex"' : "curl -fsSL https://chatgpt.com/codex/install.sh | sh", login: "codex login",
      doc: "https://learn.chatgpt.com/docs/codex/cli",
      plans: "Codex est inclus dans toutes les formules ChatGPT, gratuite comprise ; seules les limites d'utilisation changent selon la formule.",
      plansUrl: SOURCES["codex_offres"].url,
      privacy: "Avec un compte ChatGPT personnel, le réglage « Améliorer le modèle pour tout le monde » (Paramètres › Contrôles des données, activé au départ) s'applique aussi à Codex : tes échanges peuvent servir à entraîner les modèles d'OpenAI tant que tu ne le coupes pas.",
      privacyUrl: SOURCES["openai_donnees"].url,
      settingsUrl: "https://chatgpt.com/",
    },
  };
  const methodLabel = (m: string) =>
    m === "claude.ai" ? "abonnement Claude" : m === "ChatGPT" ? "compte ChatGPT" : m === "api_key" ? "clé API" : m;

  // Claude Code et Codex : vérification locale (installé ? connecté ?), sans rien demander au modèle.
  let accounts = $state<AssistantAccount[] | null>(null);
  let checking = $state(false);
  let consent = $state(false);
  let cloudModel = $state("");
  let testing = $state<AssistantEngine | "">("");
  let tested = $state<Record<string, { ok: boolean; text: string }>>({});

  async function checkAccounts() {
    checking = true;
    try {
      accounts = await assistantApi.accounts();
    } catch (e) {
      setupError = errorMessage(e);
      accounts = [];
    } finally {
      checking = false;
    }
  }

  $effect(() => {
    if (assistant.loaded && (!enabled || showSetup) && accounts === null && !checking) checkAccounts();
  });

  async function chooseCloud(kind: AssistantEngine) {
    setupError = "";
    try {
      await saveAssistant({ enabled: true, engine: kind, url: settings?.url ?? "", model: cloudModel.trim() });
      showSetup = false;
    } catch (e) {
      setupError = errorMessage(e);
    }
  }

  /** Bouton « Tester » : une question minuscule, sans aucune de tes données. */
  async function testCloud(kind: AssistantEngine) {
    testing = kind;
    try {
      const r = await assistantApi.test(kind, cloudModel.trim());
      tested[kind] = { ok: true, text: `Ça marche : réponse reçue en ${r.seconds.toLocaleString("fr-FR")} s.` };
    } catch (e) {
      tested[kind] = { ok: false, text: errorMessage(e) };
    } finally {
      testing = "";
    }
  }

  let found = $state<AssistantFound[] | null>(null);
  let searching = $state(false);
  let setupError = $state("");
  let showSetup = $state(false);
  let question = $state("");
  let busy = $state(false);
  let elapsed = $state(0);
  let listEl = $state<HTMLElement | null>(null);

  // Adresse saisie à la main (moteur sur un autre port).
  let customUrl = $state("");

  async function detect() {
    searching = true;
    setupError = "";
    try {
      found = await assistantApi.detect();
    } catch (e) {
      setupError = errorMessage(e);
    } finally {
      searching = false;
    }
  }

  $effect(() => {
    if (assistant.loaded && (!enabled || showSetup) && found === null && !searching) detect();
  });

  async function choose(engine: AssistantFound, model: string) {
    setupError = "";
    try {
      await saveAssistant({ enabled: true, engine: engine.kind, url: engine.url, model });
      showSetup = false;
    } catch (e) {
      setupError = errorMessage(e);
    }
  }

  async function saveUrl() {
    if (!settings) return;
    setupError = "";
    try {
      await saveAssistant({ ...settings, url: customUrl.trim() });
      found = null;
      await detect();
    } catch (e) {
      setupError = errorMessage(e);
    }
  }

  async function disable() {
    if (!settings) return;
    await saveAssistant({ ...settings, enabled: false });
    showSetup = false;
  }

  async function ask(text = question) {
    const q = text.trim();
    if (!q || busy || blocked) return;
    question = "";
    const history = assistant.chat
      .filter((c) => c.answer)
      .flatMap((c) => [
        { role: "user" as const, content: c.question },
        { role: "assistant" as const, content: c.answer!.text },
      ]);
    const entry = { question: q, answer: null, error: null };
    assistant.chat.push(entry);
    const i = assistant.chat.length - 1;
    busy = true;
    elapsed = 0;
    const timer = setInterval(() => (elapsed += 1), 1000);
    await scrollDown();
    try {
      assistant.chat[i].answer = await assistantApi.ask(q, history);
    } catch (e) {
      assistant.chat[i].error = errorMessage(e);
    } finally {
      clearInterval(timer);
      busy = false;
      await scrollDown();
    }
  }

  async function scrollDown() {
    await tick();
    listEl?.lastElementChild?.scrollIntoView({ block: "end", behavior: "smooth" });
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      ask();
    }
  }

  function openSource(s: AssistantSource) {
    if (!s.view) return;
    go(s.view as View, (s.tab || undefined) as Tab | undefined);
  }

  /** Le texte du modèle, sans la syntaxe Markdown la plus courante. */
  function plain(text: string): string {
    return text
      .replace(/\*\*(.+?)\*\*/g, "$1")
      .replace(/^#+\s*/gm, "")
      .replace(/^\s*[-*]\s+/gm, "• ");
  }

  const gb = (b: number | null) => (b ? `${(b / 1e9).toLocaleString("fr-FR", { maximumFractionDigits: 1 })} Go` : "");
  /** Nom de l'appli qui écoute d'habitude à cette adresse (même table que le cœur, llm::app_name). */
  const APP_BY_PORT: Record<string, string> = { "1234": "LM Studio", "1337": "Jan", "9931": "llama.cpp", "8080": "llama.cpp", "11434": "Ollama" };
  const engineName = (s: AssistantSettings | AssistantFound) => {
    const kind = "kind" in s ? s.kind : s.engine;
    if (isCloudEngine(kind)) return `${PROVIDERS[kind].name}, avec ton compte (via ${PROVIDERS[kind].via})`;
    if ("app" in s && s.app) return s.app;
    const port = s.url.replace(/\/v1\/?$/, "").replace(/\/$/, "").split(":").pop() ?? "";
    return APP_BY_PORT[port] ?? (("kind" in s ? s.kind : s.engine) === "ollama" ? "Ollama" : "serveur compatible OpenAI");
  };

  /** Commande d'installation officielle sous Linux (ollama.com/download/linux, relue le 06/12/2026). */
  const OLLAMA_INSTALL = "curl -fsSL https://ollama.com/install.sh | sh";
  let copied = $state("");
  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      copied = text;
      setTimeout(() => (copied === text ? (copied = "") : null), 2000);
    } catch {
      copied = "";
    }
  }
</script>

<section class="card intro">
  {#if cloud && settings && PROVIDERS[settings.engine]}
    <p>
      Pose tes questions sur tes finances en français. Tu utilises <strong>ton compte {PROVIDERS[settings.engine].name}</strong> : chaque question,
      et les chiffres que l'assistant lit pour y répondre, partent chez {PROVIDERS[settings.engine].company}. Le reste de tes données reste dans ton
      coffre chiffré. Il ne peut rien modifier, et chaque montant qu'il cite est comparé à tes données : ceux qu'on ne retrouve pas sont signalés.
    </p>
  {:else}
    <p>
      Pose tes questions sur tes finances en français, à Claude ou ChatGPT avec ton compte, ou à une IA installée sur cet ordinateur. L'assistant lit
      tes chiffres à travers les calculs de Thunes, ne peut rien modifier, et chaque montant qu'il cite est comparé à tes données : ceux qu'on ne
      retrouve pas sont signalés.
    </p>
  {/if}
  <p class="muted small">
    Facultatif et désactivé tant que tu ne l'as pas allumé. Rien ne part sans que tu cliques sur « Demander ». Il informe, il ne conseille pas :
    pour décider, les pages de Thunes restent la référence.
  </p>
</section>

{#if !assistant.loaded}
  <p class="muted">Chargement…</p>
{:else if !enabled || showSetup}
  <section class="card">
    <h3>{enabled ? "Réglages de l'assistant" : "Activer l'assistant"}</h3>

    <h4>Avec ton compte Claude ou ChatGPT <Help entry={ASSISTANT_ACCOUNT_HELP} /></h4>
    <p class="notice small">
      Tes questions, et les chiffres que l'assistant lit pour y répondre (seulement ceux-là), partent chez Anthropic pour Claude ou OpenAI pour
      ChatGPT, sous ton compte. En mode discret, rien ne part.
    </p>
    {#if checking}
      <p class="muted small">Recherche de Claude Code et Codex sur cet ordinateur…</p>
    {:else if accounts}
      <label class="consent small"><input type="checkbox" bind:checked={consent} />
        J'ai compris que mes questions et les chiffres lus pour y répondre partent chez le fournisseur choisi.</label>
      <details class="custom">
        <summary class="small">Choisir un autre modèle (facultatif)</summary>
        <label class="model small">Modèle <Help entry={ASSISTANT_MODEL_HELP} />
          <input class="input" bind:value={cloudModel} placeholder="celui de ton compte" maxlength="60" /></label>
      </details>
      {#each accounts as a (a.kind)}
        {@const P = PROVIDERS[a.kind]}
        <div class="engine">
          <p class="small"><strong>{P.name}</strong> <span class="muted">· via {P.via}</span>
            {#if a.logged_in}<span class="muted"> · connecté{a.method ? `, ${methodLabel(a.method)}` : ""}</span>{/if}</p>
          <p class="muted small">{P.plans} <button class="link" onclick={() => openUrl(P.plansUrl)}>Source</button></p>
          <p class="muted small">{P.privacy} <button class="link" onclick={() => openUrl(P.settingsUrl)}>Voir ce réglage</button> ·
            <button class="link" onclick={() => openUrl(P.privacyUrl)}>Source</button></p>
          {#if !a.installed}
            <p class="muted small">
              {P.via} n'est pas installé. Ouvre un terminal ({terminalHint} ; <button class="link" onclick={() => openUrl(TERMINAL_GUIDE)}>jamais utilisé ?</button>)
              et colle cette commande, d'après <button class="link" onclick={() => openUrl(P.doc)}>le guide officiel</button> :
              <span class="cmd"><code>{P.install}</code><button class="btn small" onclick={() => copy(P.install)}>{copied === P.install ? "Copié ✓" : "Copier"}</button></span>
              puis <code>{P.login}</code> pour te connecter à ton compte {P.name}, et <button class="link" onclick={checkAccounts}>vérifie à nouveau</button>.
            </p>
          {:else if !a.logged_in}
            <p class="warn small">{a.problem}</p>
            <p class="muted small">Pas sûr de savoir ouvrir un terminal ? {terminalHint[0].toUpperCase() + terminalHint.slice(1)}, ou <button class="link" onclick={() => openUrl(TERMINAL_GUIDE)}>le guide officiel</button>.
              Une fois connecté, <button class="link" onclick={checkAccounts}>vérifie à nouveau</button>.</p>
          {:else}
            {#if a.method === "api_key"}<p class="muted small">Connecté avec une clé API : c'est ce compte-là qui sera facturé, pas ton abonnement.</p>{/if}
            <p class="row">
              <button class="btn small primary" disabled={!consent} title={consent ? "" : "Coche d'abord la case ci-dessus"}
                onclick={() => chooseCloud(a.kind)}>{enabled && settings?.engine === a.kind ? "Utilisé" : `Utiliser ${P.name}`}</button>
              <button class="btn small" disabled={testing !== ""} onclick={() => testCloud(a.kind)}
                title="Envoie une question minuscule, sans aucune de tes données">{testing === a.kind ? "Test en cours…" : "Tester"}</button>
              {#if tested[a.kind]}<span class="small" class:error={!tested[a.kind].ok}>{tested[a.kind].text}</span>{/if}
            </p>
          {/if}
        </div>
      {/each}
      <p><button class="btn small ghost" onclick={checkAccounts}>Vérifier à nouveau</button></p>
    {/if}

    <h4>Sur cet ordinateur, rien ne sort <Help entry={ASSISTANT_LOCAL_HELP} /></h4>
    {#if searching}
      <p class="muted small">Recherche d'une IA sur cet ordinateur…</p>
    {:else if found && found.length}
      <p>Choisis le modèle à utiliser :</p>
      {#each found as f (f.url)}
        <div class="engine">
          <p class="small"><strong>{engineName(f)}</strong> {f.version ? `version ${f.version}` : ""} <span class="muted">· {f.url}</span></p>
          {#if f.models.length === 0}
            <p class="muted small">
              {#if f.kind === "ollama"}
                Aucun modèle installé. Dans un terminal :
                <code>ollama pull {SUGGESTED_MODELS[0].name}</code>, puis
              {:else}
                Aucun modèle chargé. Dans {f.app}, télécharge un modèle (par exemple Qwen 3.5 ou Ministral) et charge-le, puis
              {/if}
              <button class="link" onclick={detect}>cherche à nouveau</button>.
            </p>
          {:else}
            <ul class="models">
              {#each f.models as m (m.name)}
                <li>
                  <button class="btn small" class:primary={settings?.model === m.name && settings?.url === f.url} disabled={m.tools === false}
                    onclick={() => choose(f, m.name)}>{settings?.model === m.name && settings?.url === f.url && enabled ? "Utilisé" : "Utiliser"}</button>
                  <span>{m.name}</span>
                  <span class="muted small">{[m.parameter_size, gb(m.size_bytes)].filter(Boolean).join(" · ")}</span>
                  {#if m.tools === false}<span class="warn small">ne sait pas consulter tes données (pas d'appel d'outils) : choisis-en un autre</span>{/if}
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      {/each}
      <p><button class="btn small ghost" onclick={detect}>Chercher à nouveau</button></p>
    {:else}
      <p>Aucune IA trouvée sur cet ordinateur. Le plus simple : une appli gratuite, avec une fenêtre, sans terminal.</p>
      <ol class="steps">
        <li>
          Installe <button class="link" onclick={() => openUrl("https://lmstudio.ai/download")}>LM Studio</button>
          ou <button class="link" onclick={() => openUrl("https://www.jan.ai/download")}>Jan</button>.
        </li>
        <li>
          Dans l'appli, télécharge un modèle qui sait consulter des outils, par exemple Qwen 3.5 (9B, ou 4B pour un ordinateur modeste) ou Ministral 3 (8B, de Mistral AI).
        </li>
        <li>
          Allume son serveur local : dans LM Studio, onglet <em>Developer</em>, interrupteur <em>Start server</em> ; dans Jan, <em>Settings › Local API Server</em>, choisis ton modèle puis <em>Start Server</em> (d'après <button class="link" onclick={() => openUrl("https://docs.jan.ai/desktop/api-server")}>la documentation de Jan</button>).
          Laisse l'appli ouverte pendant que tu utilises l'assistant.
        </li>
        <li><button class="btn small primary" onclick={detect}>Chercher sur cet ordinateur</button></li>
      </ol>
      <details class="custom">
        <summary class="small">Tu préfères le terminal ? Avec Ollama</summary>
        <ol class="steps">
          <li>
            Installe <button class="link" onclick={() => openUrl("https://ollama.com/download")}>Ollama</button> (gratuit, licence MIT).
            {#if os === "linux"}Sous Linux, d'après sa page de téléchargement :
              <span class="cmd"><code>{OLLAMA_INSTALL}</code><button class="btn small" onclick={() => copy(OLLAMA_INSTALL)}>{copied === OLLAMA_INSTALL ? "Copié ✓" : "Copier"}</button></span>
            {:else}Sur {os === "macos" ? "Mac" : "Windows"}, télécharge l'installeur depuis sa page et lance-le.{/if}
          </li>
          <li>
            Télécharge un modèle qui sait consulter des outils :
            <ul class="suggest">
              {#each SUGGESTED_MODELS as s (s.name)}
                <li>
                  <span class="cmd"><code>ollama pull {s.name}</code><button class="btn small" onclick={() => copy(`ollama pull ${s.name}`)}>{copied === `ollama pull ${s.name}` ? "Copié ✓" : "Copier"}</button></span>
                  <span class="muted small">— {s.size}, licence {s.license}. {s.who}
                    <button class="link" onclick={() => openUrl(s.url)}>Fiche du modèle</button></span>
                </li>
              {/each}
            </ul>
          </li>
          <li><button class="btn small" onclick={detect}>Chercher sur cet ordinateur</button></li>
        </ol>
        <p class="muted small">
          Tu utilises déjà llama.cpp ? Lance <code>llama-server -m ton-modele.gguf</code> (port 9931 par défaut d'après
          <button class="link" onclick={() => openUrl("https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md")}>sa documentation</button>) :
          Thunes le trouve aussi.
        </p>
      </details>
    {/if}

    <details class="custom">
      <summary class="small">Mon moteur écoute sur une autre adresse</summary>
      <div class="row">
        <input class="input" placeholder="http://127.0.0.1:11434" bind:value={customUrl} />
        <button class="btn small" disabled={!customUrl.trim()} onclick={saveUrl}>Essayer</button>
      </div>
      <p class="muted small">Uniquement une adresse de cet ordinateur (127.0.0.1 ou localhost) : Thunes refuse d'envoyer tes données ailleurs.</p>
    </details>

    {#if setupError}<p class="error small">{setupError}</p>{/if}
    {#if enabled}
      <p class="actions">
        <button class="btn small ghost" onclick={() => (showSetup = false)}>Revenir aux questions</button>
        <button class="btn small danger" onclick={disable}>Désactiver l'assistant</button>
      </p>
    {/if}
  </section>
{:else}
  <section class="card chat">
    <header class="chat-head">
      <span class="muted small">{[settings?.model, settings ? engineName(settings) : ""].filter(Boolean).join(" · ")}</span>
      <span class="spacer"></span>
      {#if assistant.chat.length}<button class="btn small ghost" disabled={busy} onclick={() => (assistant.chat = [])}>Effacer la conversation</button>{/if}
      <button class="btn small ghost" onclick={() => (showSetup = true)}>Réglages</button>
    </header>

    {#if assistant.chat.length === 0}
      <p class="muted small">Par exemple :</p>
      <div class="examples">
        {#each EXAMPLES as ex (ex)}
          <button class="example" disabled={blocked} onclick={() => ask(ex)}>{ex}</button>
        {/each}
      </div>
    {/if}

    <div class="list" bind:this={listEl}>
      {#each assistant.chat as c, i (i)}
        <div class="q">{c.question}</div>
        {#if c.answer}
          <div class="a">
            <p class="text">{plain(c.answer.text)}</p>
            {#if c.answer.unverified.length}
              <p class="check warn small">
                À vérifier : {c.answer.unverified.join(", ")}. Ces chiffres ne figurent pas dans les données que l'assistant a lues ; ils viennent du modèle
                et peuvent être faux.
              </p>
            {:else if c.answer.no_data}
              <p class="check warn small">Réponse donnée sans consulter tes données : ne t'y fie pas pour tes chiffres.</p>
            {/if}
            {#if c.answer.sources.some((s) => s.view)}
              <p class="sources small">
                <span class="muted">D'après :</span>
                {#each c.answer.sources.filter((s) => s.view) as s (s.tool + (s.detail ?? ""))}
                  <button class="chip" title="Ouvrir la page" onclick={() => openSource(s)}>{s.label}{s.detail ? ` (${s.detail})` : ""}</button>
                {/each}
              </p>
            {/if}
            <p class="muted tiny">Répondu en {c.answer.seconds.toLocaleString("fr-FR")} s</p>
          </div>
        {:else if c.error}
          <div class="a"><p class="error small">{c.error}</p></div>
        {:else}
          <div class="a"><p class="muted small">L'assistant lit tes données et réfléchit… {elapsed} s{elapsed > 20 ? (cloud ? " (il lit parfois plusieurs pages de Thunes avant de répondre)" : " (sans carte graphique, une réponse peut prendre une minute ou deux)") : ""}</p></div>
        {/if}
      {/each}
    </div>

    <div class="ask">
      <textarea class="input" rows="2" placeholder="Ta question (Entrée pour envoyer, Maj+Entrée pour aller à la ligne)" bind:value={question} onkeydown={onKey}
        disabled={busy}></textarea>
      <button class="btn primary" disabled={busy || blocked || !question.trim()} onclick={() => ask()}>Demander</button>
    </div>
    {#if blocked}
      <p class="warn small">Mode discret activé : Thunes n'envoie aucun chiffre à {settings ? PROVIDERS[settings.engine]?.name : ""}. Coupe-le (l'œil en haut à droite, ou Ctrl+Maj+M) pour poser ta question.</p>
    {/if}
  </section>
{/if}

<style>
  .intro p { margin: 0 0 6px; }
  h4 { margin: 14px 0 6px; }
  .notice { background: var(--surface-2); border-left: 3px solid var(--warning, #c98a00); padding: 6px 10px; border-radius: 4px; margin: 0 0 8px; }
  .consent { display: flex; gap: 6px; align-items: flex-start; margin: 6px 0; }
  .model { display: flex; gap: 6px; align-items: center; margin: 6px 0; }
  .model .input { max-width: 200px; }
  .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; margin: 6px 0 0; }
  .engine { border-top: 1px solid var(--border); padding-top: 8px; margin-top: 8px; }
  .models, .suggest { list-style: none; padding: 0; margin: 6px 0; display: flex; flex-direction: column; gap: 6px; }
  .models li { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .steps { padding-left: 20px; display: flex; flex-direction: column; gap: 8px; }
  code { font-size: 12.5px; background: var(--surface-2); padding: 1px 5px; border-radius: 4px; user-select: all; }
  .custom { margin-top: 12px; }
  .custom .row { display: flex; gap: 8px; margin: 8px 0 4px; }
  .custom .input { flex: 1; max-width: 340px; }
  .actions { display: flex; gap: 8px; margin-top: 12px; }
  .link { border: 0; background: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; }
  .link:hover { text-decoration: underline; }
  .chat { display: flex; flex-direction: column; gap: 10px; }
  .chat-head { display: flex; align-items: center; gap: 8px; }
  .spacer { flex: 1; }
  .examples { display: flex; flex-wrap: wrap; gap: 6px; }
  .example, .chip {
    border: 1px solid var(--border); background: var(--surface-2); border-radius: 14px; padding: 4px 10px;
    font: inherit; font-size: 13px; color: var(--text-primary); cursor: pointer; text-align: left;
  }
  .example:hover, .chip:hover { background: var(--surface-3); }
  .example:disabled { opacity: 0.5; cursor: not-allowed; }
  .chip { font-size: 12px; padding: 2px 8px; }
  .list { display: flex; flex-direction: column; gap: 10px; }
  .q { align-self: flex-end; max-width: 80%; background: var(--accent-soft, var(--surface-3)); border-radius: 12px 12px 2px 12px; padding: 8px 12px; white-space: pre-wrap; }
  .a { align-self: flex-start; max-width: 90%; background: var(--surface-2); border-radius: 12px 12px 12px 2px; padding: 8px 12px; }
  .a p { margin: 0 0 6px; }
  .a p:last-child { margin-bottom: 0; }
  .text { white-space: pre-wrap; line-height: 1.5; }
  .sources { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
  .tiny { font-size: 11.5px; }
  .ask { display: flex; gap: 8px; align-items: flex-end; }
  .ask textarea { flex: 1; resize: vertical; min-height: 44px; font: inherit; }
  .cmd { display: inline-flex; align-items: center; gap: 8px; margin: 2px 0; }
</style>
