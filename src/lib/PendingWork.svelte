<script lang="ts">
  // « À reprendre » : le point d'entrée unique de tout travail commencé
  // (imports, saisies longues, bulletins à vérifier, historique bancaire).
  // Visible en haut de chaque page dès qu'il y a quelque chose à reprendre.
  import { onMount } from "svelte";
  import { discardWork, refreshWork, resumeWork, work } from "./drafts.svelte";
  import { ago } from "./format";

  let confirm = $state<string | null>(null);
  let root: HTMLDivElement | undefined = $state();

  onMount(() => {
    refreshWork(true);
    const onDoc = (e: MouseEvent) => {
      if (work.open && root && !root.contains(e.target as Node)) work.open = false;
    };
    const onKey = (e: KeyboardEvent) => {
      if (work.open && e.key === "Escape") {
        e.stopPropagation();
        work.open = false;
      }
    };
    document.addEventListener("mousedown", onDoc);
    window.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("mousedown", onDoc);
      window.removeEventListener("keydown", onKey, true);
    };
  });

  async function drop(kind: string) {
    if (confirm !== kind) {
      confirm = kind;
      setTimeout(() => confirm === kind && (confirm = null), 4000);
      return;
    }
    confirm = null;
    await discardWork(kind);
    if (!work.list.length) work.open = false;
  }
</script>

{#if work.list.length}
  <div class="pending" bind:this={root}>
    <button
      class="pill"
      aria-expanded={work.open}
      onclick={() => (work.open = !work.open)}
    >
      <span class="n">{work.list.length}</span> À reprendre
    </button>
    {#if work.open}
      <div class="pop" role="dialog" aria-label="À reprendre">
        <p class="intro">Ce que tu as commencé sans le terminer, gardé dans ton coffre chiffré là où tu t'es arrêté. Ces saisies ne sont pas encore dans tes chiffres : reprends-les pour les enregistrer.</p>
        <ul>
          {#each work.list as w (w.kind)}
            <li>
              <div class="what">
                <b>{w.title}</b>
                <span class="muted">{w.summary}{w.updated_at ? ` · ${ago(w.updated_at)}` : ""}</span>
              </div>
              <div class="acts">
                <button class="btn primary small" onclick={() => resumeWork(w.kind)}>Reprendre</button>
                <button class="btn ghost small" class:danger={confirm === w.kind} onclick={() => drop(w.kind)}
                  title="Abandonner ce travail (ce qui est déjà enregistré ne bouge pas)">
                  {confirm === w.kind ? "Confirmer" : "Abandonner"}
                </button>
              </div>
            </li>
          {/each}
        </ul>
      </div>
    {/if}
  </div>
{/if}

<style>
  .pending { position: relative; }
  .pill {
    display: inline-flex; align-items: center; gap: 8px; font: inherit; font-size: 13px; font-weight: 600; cursor: pointer;
    border: 1px solid var(--accent); background: var(--accent-soft); color: var(--text-primary); border-radius: 999px; padding: 6px 12px 6px 6px;
  }
  .pill:hover { background: var(--accent); color: #fff; }
  .n { min-width: 20px; height: 20px; border-radius: 999px; background: var(--accent); color: #fff; display: grid; place-items: center; font-size: 12px; padding: 0 5px; box-sizing: border-box; }
  .pop {
    position: absolute; right: 0; top: calc(100% + 8px); width: min(460px, 90vw); z-index: 30;
    background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius); box-shadow: var(--shadow); padding: 14px;
    display: flex; flex-direction: column; gap: 10px;
  }
  .intro { margin: 0; font-size: 12px; color: var(--text-secondary); line-height: 1.5; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  li { display: flex; gap: 10px; align-items: center; padding: 10px; border: 1px solid var(--border); border-radius: var(--radius-sm); }
  .what { display: flex; flex-direction: column; gap: 2px; flex: 1; min-width: 0; font-size: 13px; }
  .muted { color: var(--text-secondary); font-size: 12px; }
  .acts { display: flex; gap: 6px; flex: none; }
  .small { padding: 4px 10px; font-size: 12px; }
  .danger { color: var(--bad); border-color: var(--bad); }
</style>
