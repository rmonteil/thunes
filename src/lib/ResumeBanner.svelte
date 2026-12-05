<script lang="ts">
  // Bandeau « travail commencé » en tête d'un écran : le même que dans la liste
  // « À reprendre », limité aux travaux de cet écran.
  import { discardWork, work } from "./drafts.svelte";
  import { ago } from "./format";

  let {
    kinds,
    hide = [],
    onResume,
  }: {
    /** Sortes concernées (préfixes : « import » couvre « import », pas « import-batch »). */
    kinds: string[];
    /** Sortes déjà ouvertes à l'écran : pas de bandeau pour elles. */
    hide?: string[];
    onResume: (kind: string) => void;
  } = $props();

  const items = $derived(
    work.list.filter(
      (w) => kinds.some((k) => w.kind === k || w.kind.startsWith(`${k}:`)) && !hide.includes(w.kind),
    ),
  );
  let confirm = $state<string | null>(null);
  async function drop(kind: string) {
    if (confirm !== kind) {
      confirm = kind;
      setTimeout(() => confirm === kind && (confirm = null), 4000);
      return;
    }
    confirm = null;
    await discardWork(kind);
  }
</script>

{#each items as w (w.kind)}
  <div class="resume" role="status">
    <span class="icon" aria-hidden="true">↺</span>
    <div class="what">
      <b>{w.title}</b>
      <span>{w.summary}{w.updated_at ? ` · enregistré ${ago(w.updated_at)}` : ""}</span>
    </div>
    <button class="btn ghost" class:danger={confirm === w.kind} onclick={() => drop(w.kind)}>{confirm === w.kind ? "Confirmer l'abandon" : "Abandonner"}</button>
    <button class="btn primary" onclick={() => onResume(w.kind)}>Reprendre</button>
  </div>
{/each}

<style>
  .resume { display: flex; align-items: center; gap: 12px; padding: 12px 16px; border: 1px solid var(--accent); background: var(--accent-soft); border-radius: var(--radius); }
  .icon { width: 28px; height: 28px; border-radius: 50%; background: var(--accent); color: #fff; display: grid; place-items: center; font-weight: 700; flex: none; }
  .what { display: flex; flex-direction: column; gap: 2px; flex: 1; min-width: 0; font-size: 13px; }
  .what span { color: var(--text-secondary); font-size: 12px; }
  .danger { color: var(--bad); }
</style>
