<script lang="ts">
  import { thisDevice } from "./platform";
  // History of the assistant's conversations, inside its panel: search,
  // reopen, rename, delete. Everything stays in the vault; nothing here asks
  // anything of the AI.
  import { tick } from "svelte";
  import { assistantApi, errorMessage, type AssistantConversationSummary } from "./api";
  import { assistant, clearConversations, deleteConversation, loadConversations, openConversation, renameConversation } from "./assistant-state.svelte";
  import Icon from "./Icon.svelte";

  let query = $state("");
  let found = $state<AssistantConversationSummary[] | null>(null);
  let renaming = $state<string | null>(null);
  let newTitle = $state("");
  let confirmDelete = $state<string | null>(null);
  let confirmClear = $state(false);
  let error = $state<string | null>(null);
  let search = $state<HTMLInputElement | null>(null);

  $effect(() => {
    loadConversations();
    tick().then(() => search?.focus());
  });

  // Search in the vault (titles, questions and answers), a short pause after typing.
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const q = query.trim();
    void assistant.conversations;
    clearTimeout(timer);
    if (!q) {
      found = null;
      return;
    }
    timer = setTimeout(async () => {
      try {
        found = await assistantApi.conversations(q);
      } catch {
        found = [];
      }
    }, 150);
    return () => clearTimeout(timer);
  });

  const list = $derived(found ?? assistant.conversations);

  function day(iso: string): Date {
    const d = new Date(iso);
    return new Date(d.getFullYear(), d.getMonth(), d.getDate());
  }

  /** « Aujourd'hui », « Hier », « 7 derniers jours »… (dates of the computer). */
  function period(iso: string, now = new Date()): string {
    const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
    const days = Math.round((today.getTime() - day(iso).getTime()) / 86_400_000);
    if (days <= 0) return "Aujourd'hui";
    if (days === 1) return "Hier";
    if (days < 7) return "7 derniers jours";
    if (days < 30) return "30 derniers jours";
    return "Plus ancien";
  }

  function when(iso: string): string {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return "";
    const now = new Date();
    if (period(iso, now) === "Aujourd'hui") return d.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
    return d.toLocaleDateString("fr-FR", { day: "numeric", month: "short", year: d.getFullYear() === now.getFullYear() ? undefined : "numeric" });
  }

  const groups = $derived.by(() => {
    const out: { label: string; items: AssistantConversationSummary[] }[] = [];
    for (const c of list) {
      const label = period(c.updated_at);
      const last = out[out.length - 1];
      if (last?.label === label) last.items.push(c);
      else out.push({ label, items: [c] });
    }
    return out;
  });

  async function open(id: string) {
    if (assistant.busy || renaming) return;
    error = null;
    try {
      await openConversation(id);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function startRename(c: AssistantConversationSummary) {
    renaming = c.id;
    newTitle = c.title;
    confirmDelete = null;
  }

  async function saveRename() {
    const id = renaming;
    if (!id) return;
    renaming = null;
    try {
      await renameConversation(id, newTitle);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function renameKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      saveRename();
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      renaming = null;
    }
  }

  async function remove(id: string) {
    confirmDelete = null;
    try {
      await deleteConversation(id);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function clearAll() {
    confirmClear = false;
    try {
      await clearConversations();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const focus = (node: HTMLInputElement) => {
    node.focus();
    node.select();
  };
</script>

<div class="history">
  <label class="search">
    <span class="sr-only">Chercher dans les conversations</span>
    <Icon name="search" size={15} />
    <input bind:this={search} class="input" type="search" placeholder="Chercher un mot, un montant…" bind:value={query} />
  </label>
  {#if error}<p class="error small">{error}</p>{/if}

  <div class="items">
    {#if list.length === 0}
      <p class="muted small empty">
        {query.trim()
          ? `Aucune conversation ne contient « ${query.trim()} ».`
          : "Aucune conversation pour l'instant. Chaque question que tu poses est gardée ici, chiffrée dans ton coffre, pour la retrouver plus tard."}
      </p>
    {/if}
    {#each groups as g (g.label)}
      <h3 class="group">{g.label}</h3>
      <ul>
        {#each g.items as c (c.id)}
          <li class:current={c.id === assistant.conversationId}>
            {#if renaming === c.id}
              <form class="rename" onsubmit={(e) => { e.preventDefault(); saveRename(); }}>
                <input class="input" use:focus bind:value={newTitle} onkeydown={renameKey} aria-label="Nouveau nom de la conversation" maxlength="120" />
                <button class="btn small primary" type="submit">OK</button>
              </form>
            {:else if confirmDelete === c.id}
              <div class="confirm small">
                <span>Supprimer « {c.title} » ?</span>
                <button class="btn small danger" onclick={() => remove(c.id)}>Supprimer</button>
                <button class="btn small ghost" onclick={() => (confirmDelete = null)}>Annuler</button>
              </div>
            {:else}
              <button class="open" disabled={assistant.busy} onclick={() => open(c.id)} title={assistant.busy ? "Attends la fin de la réponse en cours" : undefined}>
                <span class="title">{c.title}</span>
                {#if c.snippet}<span class="snippet">{c.snippet}</span>{/if}
                <span class="meta">{when(c.updated_at)} · {c.questions} question{c.questions > 1 ? "s" : ""}{c.id === assistant.conversationId ? " · ouverte" : ""}</span>
              </button>
              <span class="actions">
                <button class="icon" onclick={() => startRename(c)} title="Renommer" aria-label={`Renommer « ${c.title} »`}><Icon name="edit" size={15} /></button>
                <button class="icon" onclick={() => { confirmDelete = c.id; renaming = null; }} title="Supprimer" aria-label={`Supprimer « ${c.title} »`}><Icon name="trash" size={15} /></button>
              </span>
            {/if}
          </li>
        {/each}
      </ul>
    {/each}
  </div>

  {#if assistant.conversations.length && !query.trim()}
    <div class="foot small">
      {#if confirmClear}
        <span>Effacer les {assistant.conversations.length} conversations ? C'est définitif.</span>
        <button class="btn small danger" onclick={clearAll}>Tout effacer</button>
        <button class="btn small ghost" onclick={() => (confirmClear = false)}>Annuler</button>
      {:else}
        <span class="muted">Gardées chiffrées dans ton coffre, sur {thisDevice}.</span>
        <button class="link" onclick={() => (confirmClear = true)}>Tout effacer</button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .history { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .search { display: flex; align-items: center; gap: 8px; margin: 12px 14px 4px; padding: 0 10px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface-2); color: var(--text-muted); }
  .search input { flex: 1; border: 0; background: transparent; padding: 8px 0; min-width: 0; font: inherit; box-shadow: none; }
  .search input:focus { outline: none; }
  .search:focus-within { border-color: var(--accent); }
  .items { flex: 1; overflow-y: auto; padding: 4px 8px 12px; }
  .empty { font-size: 13px; padding: 8px 6px; line-height: 1.5; }
  .group { font-size: 12px; font-weight: 600; color: var(--text-muted); margin: 12px 6px 4px; text-transform: none; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 2px; }
  li { display: flex; align-items: flex-start; gap: 2px; border-radius: 8px; }
  li:hover, li:focus-within { background: var(--surface-2); }
  li.current { background: var(--accent-soft, var(--surface-3)); }
  .open { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; text-align: left; border: 0; background: none; padding: 8px 6px; font: inherit; color: var(--text-primary); cursor: pointer; border-radius: 8px; }
  .open:disabled { cursor: not-allowed; opacity: 0.6; }
  .title { font-size: 14px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .snippet { font-size: 12px; color: var(--text-secondary); line-height: 1.4; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .meta { font-size: 12px; color: var(--text-muted); }
  .actions { display: flex; gap: 0; padding-top: 4px; opacity: 0; }
  li:hover .actions, li:focus-within .actions, li.current .actions { opacity: 1; }
  /* Touch screens: no hover, the actions stay visible. */
  @media (hover: none) { .actions { opacity: 1; } }
  .icon { border: 0; background: none; color: var(--text-secondary); padding: 6px; border-radius: 6px; cursor: pointer; display: inline-flex; }
  .icon:hover { background: var(--surface-3); color: var(--text-primary); }
  @media (pointer: coarse) { .icon { padding: 12px; } .open { padding: 10px 6px; } }
  .rename { flex: 1; display: flex; gap: 6px; padding: 6px; }
  .rename input { flex: 1; min-width: 0; }
  .confirm { font-size: 13px; flex: 1; display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 8px 6px; }
  .confirm span { flex-basis: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .foot { font-size: 12px; border-top: 1px solid var(--border); padding: 10px 14px 14px; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; justify-content: space-between; }
  .link { border: 0; background: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; }
  .link:hover { text-decoration: underline; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
</style>
