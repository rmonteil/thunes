<script lang="ts">
  import { sidePanel } from "./sidePanel";
  // Assistant chat, in a panel that slides over the page on the right (the
  // page underneath does not move), like the account sheets: a click beside
  // it or Échap closes it, full screen on a phone. Shown only once the
  // assistant is turned on. Nothing leaves without a click or Entrée:
  // examples, the palette and the history only fill the field or reopen.
  import { tick } from "svelte";
  import { assistantApi, isCloudEngine, type AssistantFound, type AssistantSource } from "./api";
  import AnswerUi from "./assistant-ui/AnswerUi.svelte";
  import AssistantHistory from "./AssistantHistory.svelte";
  import Help from "./Help.svelte";
  import Icon from "./Icon.svelte";
  import { ASSISTANT_MODEL_HELP } from "./help";
  import { assistant, askAssistant, CLOUD_MODELS, examplesFor, newConversation, saveAssistant, scopeNames, stopAssistant } from "./assistant-state.svelte";
  import { discreet } from "./discreet.svelte";
  import { go, nav, type Tab, type View } from "./nav.svelte";
  import { mobile, shortcut, thisDevice } from "./platform";

  let { onClose }: { onClose: () => void } = $props();

  const settings = $derived(assistant.settings);
  const cloud = $derived(isCloudEngine(settings?.engine));
  /** Discreet mode with Claude or ChatGPT: no question is sent. */
  const blocked = $derived(cloud && discreet.on);
  const provider = $derived(settings?.engine === "codex" ? { name: "ChatGPT", company: "OpenAI" } : { name: "Claude", company: "Anthropic" });

  // ---- Model choice: list of the engine (Claude/ChatGPT: documented models; local: those installed).
  let local = $state<AssistantFound | null>(null);
  let localLoaded = $state(false);
  async function loadLocalModels() {
    if (cloud || localLoaded || !settings) return;
    localLoaded = true;
    try {
      local = (await assistantApi.detect()).find((f) => f.url === settings.url) ?? null;
    } catch {
      local = null;
    }
  }
  $effect(() => {
    // Reading the models installed on this computer asks nothing of the AI.
    if (settings && !cloud) loadLocalModels();
  });
  const models = $derived.by((): { id: string; label: string }[] => {
    if (!settings) return [];
    const list = cloud
      ? (CLOUD_MODELS[settings.engine] ?? [])
      : (local?.models ?? []).filter((m) => m.tools !== false).map((m) => ({ id: m.name, label: [m.name, m.parameter_size].filter(Boolean).join(" · ") }));
    return list.some((m) => m.id === settings.model) ? list : [{ id: settings.model, label: settings.model || "Par défaut" }, ...list];
  });
  async function chooseModel(model: string) {
    if (!settings || model === settings.model) return;
    await saveAssistant({ ...settings, model });
  }

  // ---- Conversation.
  let listEl = $state<HTMLElement | null>(null);
  let field = $state<HTMLTextAreaElement | null>(null);

  $effect(() => {
    void assistant.chat.length;
    void assistant.busy;
    tick().then(() => listEl?.lastElementChild?.scrollIntoView({ block: "end", behavior: "smooth" }));
  });
  // Field ready to type in when the panel opens or a question is prefilled.
  $effect(() => {
    void assistant.draft;
    if (assistant.open && !assistant.showHistory) tick().then(() => field?.focus());
  });

  const sameDay = (a: Date, b: Date) => a.toDateString() === b.toDateString();
  /** « le 3 déc. » (year shown when it is not this one). */
  function onDay(iso: string | null | undefined): string {
    const d = iso ? new Date(iso) : null;
    if (!d || Number.isNaN(d.getTime())) return "";
    const now = new Date();
    return `le ${d.toLocaleDateString("fr-FR", { day: "numeric", month: "short", year: d.getFullYear() === now.getFullYear() ? undefined : "numeric" })}`;
  }
  /** Reopened conversation whose last question is not from today: its figures may have changed. */
  const olderDay = $derived.by(() => {
    const last = [...assistant.chat].reverse().find((c) => c.at)?.at;
    if (!last || assistant.busy) return "";
    return sameDay(new Date(last), new Date()) ? "" : onDay(last);
  });
  /** Answer of another day: its date before the time it took. */
  const answeredOn = (at: string | null | undefined) => (at && !sameDay(new Date(at), new Date()) ? `${onDay(at).replace(/^le/, "Le")} · répondu` : "Répondu");

  /** Title of the conversation on screen (its own name, or its first question). */
  const title = $derived(
    assistant.title || (assistant.conversationId ? assistant.conversations.find((c) => c.id === assistant.conversationId)?.title : "") || assistant.chat[0]?.question || "",
  );

  function send() {
    if (blocked) return;
    askAssistant(assistant.draft);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      send();
    }
  }

  function openSource(s: AssistantSource) {
    if (!s.view) return;
    go(s.view as View, (s.tab || undefined) as Tab | undefined);
  }

  /** Page of a generated "PageLink" button ("budget/operations"). */
  function openPage(page: string) {
    const [view, tab] = page.split("/");
    go(view as View, (tab || undefined) as Tab | undefined);
  }

  /** The model's text, stripped of the most common Markdown syntax. */
  function plain(text: string): string {
    return text
      .replace(/\*\*(.+?)\*\*/g, "$1")
      .replace(/^#+\s*/gm, "")
      .replace(/^\s*[-*]\s+/gm, "• ")
      // No line break inside an amount (« 3 300 € », « 12,5 % »).
      .replace(/(\d) (?=\d{3}\b)/g, "$1\u202f")
      .replace(/(\d) (€|%)/g, "$1\u00a0$2");
  }

  /** Figures to check, written the French way (« 2 800 », not « 2800 »). */
  const frNumber = (x: string) => {
    const n = Number(x.replace(",", "."));
    return x.trim() !== "" && Number.isFinite(n) ? n.toLocaleString("fr-FR") : x;
  };

  const examples = $derived(examplesFor(nav.view));
  /** People of the filter on screen: the answers are about them, like the pages. */
  const forWhom = $derived(scopeNames() ?? "");
</script>

<aside class="assistant-panel" aria-label="Assistant" use:sidePanel={onClose}>
  <header>
    {#if assistant.showHistory}
      <button class="icon" onclick={() => (assistant.showHistory = false)} title="Revenir à la conversation" aria-label="Revenir à la conversation"><Icon name="back" size={16} /></button>
      <h2>Historique</h2>
    {:else}
      <h2>Assistant</h2>
      {#if cloud}<span class="muted small">· {provider.name}</span>{/if}
    {/if}
    <span class="spacer"></span>
    {#if !assistant.showHistory}
      <button class="icon labeled" onclick={() => (assistant.showHistory = true)} title="Retrouver une conversation passée" aria-label="Historique des conversations">
        <Icon name="history" size={17} /><span>Historique</span>
      </button>
    {/if}
    {#if assistant.chat.length || assistant.showHistory}
      <button class="icon labeled" disabled={assistant.busy} onclick={newConversation} title={assistant.busy ? "Attends la fin de la réponse en cours" : "Nouvelle conversation (celle-ci reste dans l'historique)"} aria-label="Nouvelle conversation">
        <Icon name="plus" size={17} /><span>Nouvelle</span>
      </button>
    {/if}
    <button class="icon" onclick={onClose} title="Fermer ({shortcut('Ctrl+J')} ou Échap)" aria-label="Fermer l'assistant"><Icon name="close" size={17} /></button>
  </header>

  {#if assistant.showHistory}
    <AssistantHistory />
  {:else}
  {#if title}<p class="current small" title={title}>{title}</p>{/if}
  <div class="engine small">
    <label>
      <span class="muted">Modèle</span>
      <select class="input" value={settings?.model ?? ""} disabled={assistant.busy} onchange={(e) => chooseModel((e.currentTarget as HTMLSelectElement).value)}>
        {#each models as m (m.id)}<option value={m.id}>{m.label}</option>{/each}
      </select>
    </label>
    <Help entry={ASSISTANT_MODEL_HELP} />
    <button class="link" onclick={() => go("assistant")}>Réglages</button>
  </div>

  <div class="list" bind:this={listEl}>
    {#if assistant.chat.length === 0}
      <p class="muted small">Pose ta question sur tes comptes, en français. Par exemple :</p>
      <div class="examples">
        {#each examples as ex (ex)}
          <button class="example" disabled={blocked || assistant.busy} onclick={() => askAssistant(ex)}>{ex}</button>
        {/each}
      </div>
    {/if}
    {#if olderDay}
      <p class="stale">Conversation du {olderDay.replace(/^le /, "")} : les chiffres des réponses datent de ce jour-là. Repose la question pour les avoir à jour.</p>
    {/if}
    {#each assistant.chat as c, i (i)}
      <div class="q">{c.question}</div>
      {#if c.answer}
        <div class="a">
          {#if c.answer.text}<p class="text">{plain(c.answer.text)}</p>{/if}
          {#if c.answer.ui}<AnswerUi code={c.answer.ui} actions={{ ask: (q) => askAssistant(q), open: openPage }} />{/if}
          {#if c.answer.unverified.length}
            <p class="check warn small">
              À vérifier : {[...new Set(c.answer.unverified.map(frNumber))].join(" ; ")}. Ces chiffres ne figurent pas dans les données que l'assistant a lues ; ils viennent du modèle et peuvent être faux.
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
          <p class="muted tiny">{c.forWhom ? `Pour ${c.forWhom} · ` : ""}{answeredOn(c.at)} en {c.answer.seconds.toLocaleString("fr-FR")} s</p>
        </div>
      {:else if c.error}
        <div class="a"><p class="error small">{c.error}</p></div>
      {:else if c.stopped}
        <div class="a"><p class="muted small">Question arrêtée.</p></div>
      {:else}
        <div class="a">
          <p class="muted small">
            L'assistant lit tes données et réfléchit… {assistant.elapsed} s{assistant.elapsed > 20
              ? cloud
                ? " (il lit parfois plusieurs pages de Thunes avant de répondre)"
                : " (sans carte graphique, une réponse peut prendre une minute ou deux)"
              : ""}
          </p>
          <p class="muted tiny">Tu peux continuer à naviguer pendant ce temps.</p>
        </div>
      {/if}
    {/each}
  </div>

  <div class="ask">
    {#if blocked}
      <p class="warn small">Mode discret activé : Thunes n'envoie aucun chiffre à {provider.name}. Coupe-le (l'œil en haut{mobile ? "" : `, ou ${shortcut("Ctrl+Maj+M")}`}) pour poser ta question.</p>
    {:else}
      {#if forWhom}<p class="tiny muted">Réponses pour {forWhom}, comme le filtre affiché.</p>{/if}
      <p class="privacy tiny muted">
        {cloud
          ? `Ta question et les chiffres lus pour y répondre partent chez ${provider.company}, sous ton compte ${provider.name}.`
          : `Tout reste sur ${thisDevice}. L'assistant lit tes chiffres, ne modifie rien.`}
      </p>
    {/if}
    {#if assistant.saveError}<p class="warn tiny">Pas gardée dans l'historique : {assistant.saveError}</p>{/if}
    <textarea data-keep-draft bind:this={field} class="input" rows="3" placeholder="Pose ta question sur tes comptes… (Entrée pour envoyer)" bind:value={assistant.draft} onkeydown={onKey}
      disabled={assistant.busy}></textarea>
    <div class="row">
      {#if assistant.busy}
        <button class="btn" onclick={stopAssistant}>Arrêter</button>
      {:else}
        <button class="btn primary" disabled={blocked || !assistant.draft.trim()} onclick={send}>Demander</button>
      {/if}
    </div>
  </div>
  {/if}
</aside>

<style>
  /* Over the page, which keeps its width (it used to shift to make room). */
  .assistant-panel {
    position: fixed; right: 0; top: 0; bottom: 0; height: 100dvh; width: min(440px, 100vw); z-index: 30;
    box-sizing: border-box; border-left: 1px solid var(--border); box-shadow: var(--shadow);
    background: var(--surface-1); display: flex; flex-direction: column; min-width: 0;
    animation: slide 160ms ease-out;
  }
  @keyframes slide { from { transform: translateX(24px); opacity: 0; } }
  @media (prefers-reduced-motion: reduce) { .assistant-panel { animation: none; } }
  /* Phone: full screen. */
  @media (max-width: 640px) { .assistant-panel { border-left: none; } }
  header { display: flex; align-items: center; gap: 2px; padding: 10px 8px 4px 14px; }
  h2 { font-size: 16px; margin: 0 4px 0 0; }
  .spacer { flex: 1; }
  .icon { border: 0; background: none; color: var(--text-secondary); padding: 7px; border-radius: 6px; cursor: pointer; display: inline-flex; }
  .icon:hover:not(:disabled) { background: var(--surface-2); color: var(--text-primary); }
  .icon:disabled { opacity: 0.4; cursor: not-allowed; }
  .icon.labeled { gap: 6px; align-items: center; font: inherit; font-size: 13px; padding: 6px 8px; }
  @media (pointer: coarse) { .icon { padding: 12px; } }
  @media (max-width: 420px) { .icon.labeled span { display: none; } }
  .stale { margin: 0; font-size: 13px; padding: 8px 10px; border-radius: 8px; background: var(--surface-2); color: var(--text-secondary); line-height: 1.45; }
  .current { margin: 0 14px 6px; color: var(--text-secondary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .engine { display: flex; align-items: center; gap: 8px; padding: 0 14px 10px; border-bottom: 1px solid var(--border); }
  .engine label { display: flex; align-items: center; gap: 6px; flex: 1; min-width: 0; }
  .engine select { flex: 1; min-width: 0; font-size: 13px; padding: 3px 6px; }
  .link { border: 0; background: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; }
  .link:hover { text-decoration: underline; }
  .list { flex: 1; overflow-y: auto; display: flex; flex-direction: column; gap: 10px; padding: 12px 14px; }
  .examples { display: flex; flex-direction: column; gap: 6px; }
  .example, .chip {
    border: 1px solid var(--border); background: var(--surface-2); border-radius: 14px; padding: 4px 10px;
    font: inherit; font-size: 13px; color: var(--text-primary); cursor: pointer; text-align: left;
  }
  .example:hover, .chip:hover { background: var(--surface-3); }
  .example:disabled { opacity: 0.5; cursor: not-allowed; }
  .chip { font-size: 12px; padding: 2px 8px; }
  .q { align-self: flex-end; max-width: 90%; background: var(--accent-soft, var(--surface-3)); border-radius: 12px 12px 2px 12px; padding: 8px 12px; white-space: pre-wrap; }
  .a { align-self: stretch; background: var(--surface-2); border-radius: 12px 12px 12px 2px; padding: 8px 12px; }
  .a p { margin: 0 0 6px; }
  .a p:last-child { margin-bottom: 0; }
  .text { white-space: pre-wrap; line-height: 1.5; }
  .sources { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
  .tiny { font-size: 12px; }
  .ask { border-top: 1px solid var(--border); padding: 10px 14px 14px; display: flex; flex-direction: column; gap: 6px; }
  .ask p { margin: 0; }
  .ask textarea { resize: vertical; min-height: 60px; font: inherit; }
  .row { display: flex; justify-content: flex-end; }
</style>
