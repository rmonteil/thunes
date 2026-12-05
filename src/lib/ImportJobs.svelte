<script lang="ts">
  // Imports en cours ou finis hors de leur écran, dans le menu de gauche : on voit
  // que la lecture continue pendant qu'on change de page, et un clic ramène là où
  // l'on vérifie ce qui a été lu.
  import { dismissImport, imports, openImportJob } from "./imports.svelte";
</script>

{#if imports.jobs.length}
  <div class="jobs" role="status" aria-live="polite">
    <div class="head">Imports</div>
    {#each imports.jobs as j (j.kind)}
      <div class="job" class:ready={j.phase === "prêt"}>
        <button class="open" onclick={() => openImportJob(j.kind)}
          title={j.phase === "lecture" ? "Tu peux changer de page : la lecture continue. Clique pour voir où elle en est." : "Aller vérifier ce qui a été lu"}>
          <span class="row">
            {#if j.phase === "lecture"}<span class="dot" aria-hidden="true"></span>{:else}<span class="ok" aria-hidden="true">✓</span>{/if}
            <span class="lbl">{j.label}</span>
            {#if j.phase === "lecture" && j.total > 1}<small class="n">{j.done}/{j.total}</small>{/if}
          </span>
          {#if j.phase === "lecture"}
            <span class="bar" aria-hidden="true"><span style:width={`${(100 * j.done) / Math.max(1, j.total)}%`}></span></span>
            <small class="what">Lecture en cours{j.current ? ` · ${j.current}` : ""}</small>
          {:else}
            <small class="what">{j.note || "Lecture finie"}{j.errors.length ? ` · ${j.errors.length} illisible${j.errors.length > 1 ? "s" : ""}` : ""} · <u>Voir</u></small>
          {/if}
        </button>
        {#if j.phase === "prêt"}
          <button class="x" onclick={() => dismissImport(j.kind)} aria-label="Masquer" title="Masquer (ce qui est à vérifier reste dans « À reprendre »)">✕</button>
        {/if}
      </div>
    {/each}
  </div>
{/if}

<style>
  .jobs { margin: 10px 0 4px; padding: 8px 6px; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--surface-2); display: flex; flex-direction: column; gap: 4px; }
  .head { font-size: 11.5px; font-weight: 650; text-transform: uppercase; letter-spacing: 0.04em; color: var(--text-muted); padding: 0 4px; }
  .job { display: flex; align-items: flex-start; gap: 2px; }
  .open { flex: 1; min-width: 0; border: none; background: none; font: inherit; text-align: left; cursor: pointer; padding: 4px; border-radius: var(--radius-sm); color: var(--text-primary); display: flex; flex-direction: column; gap: 3px; }
  .open:hover { background: var(--surface-3); }
  .row { display: flex; align-items: center; gap: 6px; font-size: 13px; font-weight: 550; }
  .lbl { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .n { font-size: 12px; color: var(--text-muted); font-variant-numeric: tabular-nums; }
  .what { font-size: 12px; color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ready .what { white-space: normal; }
  .ok { color: var(--positive, #2a8); font-weight: 700; }
  .dot { width: 10px; height: 10px; border-radius: 50%; border: 2px solid var(--accent); border-right-color: transparent; animation: spin 900ms linear infinite; flex: none; }
  .bar { height: 4px; border-radius: 2px; background: var(--surface-3); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--accent); transition: width 200ms; }
  .x { border: none; background: none; cursor: pointer; color: var(--text-muted); font-size: 12px; padding: 4px; border-radius: var(--radius-sm); }
  .x:hover { color: var(--text-primary); background: var(--surface-3); }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .dot { animation: none; } }
</style>
