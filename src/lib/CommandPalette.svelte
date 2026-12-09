<script lang="ts">
  // Command palette (Ctrl+K): go to a page, open an account,
  // search for a transaction, run an action. All from the keyboard.
  import type { Account } from "./api";
  import { KIND_LABELS } from "./format";
  import { go, nav, openBilan, openBudgetEditor, openCrypto, openTodo, openImport, openOperations } from "./nav.svelte";
  import { SECTIONS, SETTINGS } from "./pages";
  import { shortcut } from "./platform";
  import { askAssistant, assistant, assistantReady, openAssistant, openConversation } from "./assistant-state.svelte";

  type Action = "discreet" | "add-account" | "add-property" | "sync" | "lock" | "theme-light" | "theme-dark" | "theme-auto";
  let {
    accounts,
    onClose,
    onAction,
  }: { accounts: Account[]; onClose: () => void; onAction: (a: Action) => void } = $props();

  type Item = { id: string; label: string; hint?: string; group: string; run: () => void };

  let query = $state("");
  let index = $state(0);
  let input: HTMLInputElement;

  // Every page of the site map (even those hidden from the menu), plus a few shortcuts.
  const PAGES: Item[] = [
    ...[...SECTIONS, SETTINGS].flatMap((sec): Item[] =>
      sec.subs.length
        ? sec.subs.map((p) => ({
            id: `p-${sec.view}-${p.tab}`,
            group: "Aller à",
            label: `${sec.label} › ${p.label}`,
            hint: `${p.question}${p.keywords ? ` ${p.keywords}` : ""}`,
            run: () => go(sec.view, p.tab),
          }))
        : [{ id: `p-${sec.view}`, group: "Aller à", label: sec.label, hint: sec.question, run: () => go(sec.view) }],
    ),
    { id: "p-classer", group: "Aller à", label: "Opérations à classer", run: () => openOperations({ uncategorized: true }) },
    { id: "p-manque", group: "Aller à", label: "À faire", hint: "échéances, travail à reprendre, données à compléter (ce qu'il manque)", run: () => openTodo() },
    { id: "p-crypto-impots", group: "Aller à", label: "Déclarer mes cryptos", hint: "formulaires 2086, 3916-bis, seuil de 305 €", run: () => openCrypto("impots") },
  ];
  const ACTIONS: Item[] = [
    { id: "a-account", group: "Actions", label: "Ajouter un compte", run: () => onAction("add-account") },
    { id: "a-property", group: "Actions", label: "Ajouter un bien immobilier", run: () => onAction("add-property") },
    { id: "a-import", group: "Actions", label: "Importer un relevé", hint: shortcut("Ctrl+I"), run: () => openImport() },
    { id: "a-sync", group: "Actions", label: "Synchroniser maintenant", run: () => onAction("sync") },
    { id: "a-light", group: "Actions", label: "Thème clair", run: () => onAction("theme-light") },
    { id: "a-dark", group: "Actions", label: "Thème sombre", run: () => onAction("theme-dark") },
    { id: "a-auto", group: "Actions", label: "Thème du système", run: () => onAction("theme-auto") },
    { id: "a-bilan", group: "Actions", label: "Exporter le bilan patrimonial (PDF)", hint: "pour un banquier, un notaire ou un conseiller : actif, passif, revenus, transmission", run: () => openBilan() },
    { id: "a-backup", group: "Actions", label: "Créer une sauvegarde", hint: "copie chiffrée de toutes tes données", run: () => go("reglages", "securite") },
    { id: "a-budget", group: "Actions", label: "Modifier mon budget", hint: "revenus, dépenses prévues", run: () => openBudgetEditor() },
    { id: "a-discreet", group: "Actions", label: "Mode discret : masquer ou montrer les montants", hint: `${shortcut("Ctrl+Maj+M")} · cacher les soldes pour montrer l'écran`, run: () => onAction("discreet") },
    { id: "a-lock", group: "Actions", label: "Verrouiller le coffre", run: () => onAction("lock") },
    { id: "a-vault", group: "Actions", label: "Changer de coffre ou en créer un", hint: "un coffre par profil : toi, un proche, un essai, la démonstration", run: () => onAction("lock") },
  ];

  // Only once the user turned the assistant on (Réglages › Préférences otherwise).
  const ASSISTANT: Item[] = assistantReady()
    ? [{ id: "a-assistant", group: "Actions", label: "Ouvrir l'assistant", hint: `${shortcut("Ctrl+J")} · poser une question sur mes finances, chat, IA, historique des conversations`, run: () => openAssistant() }]
    : // Off: found only when searched, straight to its page (not the top of Préférences).
      [{ id: "a-assistant", group: "Actions", label: "Assistant IA : le découvrir et l'activer", hint: "facultatif · chat, IA, Claude, ChatGPT", run: () => go("assistant") }];

  const norm = (s: string) => s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();

  const items = $derived.by((): Item[] => {
    const q = norm(query.trim());
    const accountItems: Item[] = accounts
      .filter((a) => !a.archived)
      .map((a) => ({
        id: `c-${a.id}`,
        group: "Comptes",
        label: a.name,
        hint: [KIND_LABELS[a.kind], a.institution].filter(Boolean).join(" · "),
        run: () => {
          go("patrimoine", "comptes");
          nav.openAccountId = a.id;
        },
      }));
    // Past conversations with the assistant, found by their title.
    const conversationItems: Item[] = assistantReady()
      ? assistant.conversations.map((c) => ({
          id: `conv-${c.id}`,
          group: "Conversations",
          label: c.title,
          hint: "conversation avec l'assistant, historique",
          run: () => openConversation(c.id),
        }))
      : [];
    const all = [...PAGES, ...ACTIONS, ...ASSISTANT, ...accountItems, ...conversationItems];
    const words = q.split(/\s+/).filter(Boolean);
    // Title first: typing « Revenus du patrimoine » in full must open that
    // page, not another one whose keywords alone contain those words.
    const score = (i: Item) => {
      const label = norm(i.label);
      if (label.includes(q)) return label.endsWith(q) ? 0 : 1;
      return words.every((w) => label.includes(w)) ? 2 : 3;
    };
    const found = words.length
      ? all
          .filter((i) => words.every((w) => norm(`${i.label} ${i.hint ?? ""}`).includes(w)))
          .map((i, n) => ({ i, n, s: score(i) }))
          .sort((a, b) => a.s - b.s || a.n - b.n)
          .map((x) => x.i)
      : [...PAGES.slice(0, 6), ...ACTIONS.slice(0, 3)];
    if (q.length >= 2) {
      found.push({ id: "search", group: "Opérations", label: `Chercher « ${query.trim()} » dans les opérations`, run: () => openOperations({ text: query.trim(), from: null, to: null }) });
    }
    const list = found.slice(0, 12);
    // Typed text that reads as a question goes to the assistant: first when
    // nothing else matches, last otherwise (Tab jumps to it).
    if (assistantReady() && words.length >= 2) {
      const ask: Item = { id: "ask", group: "Assistant", label: `Demander à l'assistant : « ${query.trim()} »`, run: () => askAssistant(query.trim()) };
      return list.some((i) => i.group !== "Opérations") ? [...list, ask] : [ask, ...list];
    }
    return list;
  });

  $effect(() => {
    void query;
    index = 0;
  });
  $effect(() => input?.focus());

  function run(i: Item | undefined) {
    if (!i) return;
    onClose();
    i.run();
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      index = Math.min(items.length - 1, index + 1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      index = Math.max(0, index - 1);
    } else if (e.key === "Tab" && items.some((i) => i.id === "ask")) {
      e.preventDefault();
      index = items.findIndex((i) => i.id === "ask");
    } else if (e.key === "Enter") {
      e.preventDefault();
      run(items[index]);
    } else if (e.key === "Escape") {
      e.preventDefault();
      onClose();
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="veil" onclick={(e) => e.target === e.currentTarget && onClose()}>
  <div class="palette card" role="dialog" aria-label="Palette de commandes">
    <input
      bind:this={input}
      class="q"
      placeholder={assistantReady() ? "Aller à, ouvrir un compte, chercher une opération, ou poser une question…" : "Aller à, ouvrir un compte, chercher une opération…"}
      bind:value={query}
      onkeydown={onKey}
      role="combobox"
      aria-expanded="true"
      aria-controls="palette-list"
      aria-activedescendant={items[index] ? `pi-${items[index].id}` : undefined}
    />
    <ul id="palette-list" role="listbox">
      {#each items as it, i (it.id)}
        {#if i === 0 || items[i - 1].group !== it.group}<li class="group" role="presentation">{it.group}</li>{/if}
        <li id="pi-{it.id}" role="option" aria-selected={i === index}>
          <button class:active={i === index} onmouseenter={() => (index = i)} onclick={() => run(it)}>
            <span>{it.label}</span>{#if it.hint}<span class="hint">{it.hint}</span>{/if}
          </button>
        </li>
      {:else}
        <li class="empty">Rien ne correspond.</li>
      {/each}
    </ul>
    <div class="foot">↑↓ pour choisir · Entrée pour ouvrir{assistantReady() ? " · Tab pour demander à l'assistant" : ""} · Échap pour fermer</div>
  </div>
</div>

<style>
  .veil { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); z-index: 40; display: flex; justify-content: center; align-items: flex-start; padding-top: 12vh; }
  .palette { width: min(620px, 92vw); padding: 0; overflow: hidden; box-shadow: var(--shadow); display: flex; flex-direction: column; }
  .q { border: none; border-bottom: 1px solid var(--border); background: transparent; padding: 16px 18px; font: inherit; font-size: 16px; color: var(--text-primary); outline: none; }
  ul { list-style: none; margin: 0; padding: 6px; max-height: 52vh; overflow-y: auto; }
  .group { font-size: 12px; text-transform: uppercase; letter-spacing: 0.04em; color: var(--text-muted); padding: 8px 10px 4px; }
  li button { width: 100%; display: flex; justify-content: space-between; gap: 12px; align-items: baseline; border: none; background: none; text-align: left; padding: 8px 10px; border-radius: var(--radius-sm); cursor: pointer; font: inherit; color: var(--text-primary); }
  li button.active { background: var(--surface-3); }
  .hint { color: var(--text-muted); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .empty { padding: 12px; color: var(--text-muted); }
  .foot { border-top: 1px solid var(--border); padding: 8px 14px; font-size: 12px; color: var(--text-muted); }
</style>
