<script lang="ts">
  // Palette de commandes (Ctrl+K) : aller à une page, ouvrir un compte,
  // chercher une opération, lancer une action. Tout au clavier.
  import type { Account } from "./api";
  import { KIND_LABELS } from "./format";
  import { go, nav, openBudgetEditor, openCrypto, openGaps, openImport, openOperations } from "./nav.svelte";

  type Action = "add-account" | "add-property" | "sync" | "lock" | "theme-light" | "theme-dark" | "theme-auto";
  let {
    accounts,
    onClose,
    onAction,
  }: { accounts: Account[]; onClose: () => void; onAction: (a: Action) => void } = $props();

  type Item = { id: string; label: string; hint?: string; group: string; run: () => void };

  let query = $state("");
  let index = $state(0);
  let input: HTMLInputElement;

  const PAGES: Item[] = [
    { id: "p-patrimoine", group: "Aller à", label: "Patrimoine", hint: "tableau de bord, comptes, santé financière", run: () => go("patrimoine") },
    { id: "p-flux", group: "Aller à", label: "Budget › Vue d'ensemble", hint: "revenus, dépenses, budget prévu", run: () => go("budget", "flux") },
    { id: "p-salaire", group: "Aller à", label: "Budget › Salaire", hint: "bulletins de paie, évolution, plan d'épargne", run: () => go("budget", "salaire") },
    { id: "p-ops", group: "Aller à", label: "Budget › Opérations", hint: "toutes les opérations", run: () => openOperations({}) },
    { id: "p-classer", group: "Aller à", label: "Opérations à classer", run: () => openOperations({ uncategorized: true }) },
    { id: "p-commun", group: "Aller à", label: "Budget › Compte commun", hint: "virements du mois", run: () => go("budget", "commun") },
    { id: "p-manque", group: "Aller à", label: "Ce qu'il manque", hint: "données à compléter, historique manquant, profil", run: () => openGaps() },
    { id: "p-objectifs", group: "Aller à", label: "Objectifs", hint: "indépendance financière, projections, plafonds", run: () => go("objectifs") },
    { id: "p-transmission", group: "Aller à", label: "Transmission", hint: "donations, abattements", run: () => go("transmission") },
    { id: "p-crypto", group: "Aller à", label: "Mes cryptos", hint: "positions, plus-values, historique Coinbase et Binance", run: () => openCrypto("positions") },
    { id: "p-crypto-impots", group: "Aller à", label: "Déclarer mes cryptos", hint: "formulaires 2086, 3916-bis, seuil de 305 €", run: () => openCrypto("impots") },
    { id: "p-sources", group: "Aller à", label: "Réglages › Sources de données", hint: "Coinbase, Binance, banques, relevés", run: () => go("reglages", "sources") },
    { id: "p-personnes", group: "Aller à", label: "Réglages › Personnes", run: () => go("reglages", "personnes") },
    { id: "p-categories", group: "Aller à", label: "Réglages › Catégories", hint: "règles de classement", run: () => go("reglages", "categories") },
    { id: "p-securite", group: "Aller à", label: "Réglages › Sauvegarde et sécurité", hint: "sauvegarde, mot de passe", run: () => go("reglages", "securite") },
    { id: "p-hypotheses", group: "Aller à", label: "Réglages › Hypothèses", hint: "inflation, taux de retrait", run: () => go("reglages", "hypotheses") },
  ];
  const ACTIONS: Item[] = [
    { id: "a-account", group: "Actions", label: "Ajouter un compte", run: () => onAction("add-account") },
    { id: "a-property", group: "Actions", label: "Ajouter un bien immobilier", run: () => onAction("add-property") },
    { id: "a-import", group: "Actions", label: "Importer un relevé", hint: "Ctrl+I", run: () => openImport() },
    { id: "a-sync", group: "Actions", label: "Synchroniser maintenant", run: () => onAction("sync") },
    { id: "a-light", group: "Actions", label: "Thème clair", run: () => onAction("theme-light") },
    { id: "a-dark", group: "Actions", label: "Thème sombre", run: () => onAction("theme-dark") },
    { id: "a-auto", group: "Actions", label: "Thème du système", run: () => onAction("theme-auto") },
    { id: "a-backup", group: "Actions", label: "Créer une sauvegarde", hint: "copie chiffrée de toutes tes données", run: () => go("reglages", "securite") },
    { id: "a-budget", group: "Actions", label: "Modifier mon budget", hint: "revenus, dépenses prévues", run: () => openBudgetEditor() },
    { id: "a-lock", group: "Actions", label: "Verrouiller le coffre", run: () => onAction("lock") },
  ];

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
          go("patrimoine");
          nav.openAccountId = a.id;
        },
      }));
    const all = [...PAGES, ...ACTIONS, ...accountItems];
    const words = q.split(/\s+/).filter(Boolean);
    const found = words.length
      ? all.filter((i) => words.every((w) => norm(`${i.label} ${i.hint ?? ""}`).includes(w)))
      : [...PAGES.slice(0, 6), ...ACTIONS.slice(0, 3)];
    if (q.length >= 2) {
      found.push({ id: "search", group: "Opérations", label: `Chercher « ${query.trim()} » dans les opérations`, run: () => openOperations({ text: query.trim(), from: null, to: null }) });
    }
    return found.slice(0, 12);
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
      placeholder="Aller à, ouvrir un compte, chercher une opération…"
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
    <div class="foot">↑↓ pour choisir · Entrée pour ouvrir · Échap pour fermer</div>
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
