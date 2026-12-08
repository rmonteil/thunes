<script lang="ts">
  // Tiroir « À faire » : la seule liste de choses à faire, en trois rubriques.
  // 1. Bientôt (échéances datées), 2. À reprendre (travail commencé, imports en
  // cours), 3. À compléter (données manquantes, avec la fiabilité des chiffres).
  import { onMount, tick } from "svelte";
  import Seg from "./Seg.svelte";
  import { AREAS, AREA_ORDER, WEIGHTS, dismissGap, gaps, loadGaps, runFix, undoQuietHoles, type FixHandlers } from "./gaps.svelte";
  import type { DataGap, GapWeight } from "./api";
  import { discardWork, refreshWork, resumeWork } from "./drafts.svelte";
  import { dismissImport } from "./imports.svelte";
  import { nav } from "./nav.svelte";
  import { ago } from "./format";
  import { todo } from "./todo.svelte";
  import GapItem from "./GapItem.svelte";

  let { handlers }: { handlers: FixHandlers } = $props();

  onMount(() => {
    loadGaps();
    refreshWork(true);
  });

  // Arrivée sur une rubrique précise (« Tout voir » d'une carte, une passerelle…).
  $effect(() => {
    const s = nav.todoSection;
    if (!s) return;
    tick().then(() => document.getElementById(`todo-${s}`)?.scrollIntoView({ block: "start" }));
  });

  const WEIGHT_DOT: Record<GapWeight, string> = { essentiel: "var(--bad)", utile: "var(--warn)", bonus: "var(--text-muted)" };
  let weight = $state<GapWeight | "tout">("tout");
  let showDismissed = $state(false);
  let confirm = $state<string | null>(null);
  const report = $derived(gaps.report);
  const shown = $derived(todo.missing.filter((g) => weight === "tout" || g.weight === weight));
  const groups = $derived(
    AREA_ORDER.map((a) => ({ area: a, items: shown.filter((g) => g.area === a) })).filter((g) => g.items.length),
  );
  const count = (w: GapWeight) => todo.missing.filter((g) => g.weight === w).length;
  const fix = (g: DataGap) => g.fix && runFix(g.fix, handlers);
  const dismissedSoon = $derived((report?.dismissed ?? []).filter((g) => g.area === "echeances"));
  const todoTotal = $derived(todo.soon.length + todo.resume.length + todo.missing.length);
  const dismissedMissing = $derived((report?.dismissed ?? []).filter((g) => g.area !== "echeances"));

  function resume(kind: string) {
    nav.gapsOpen = false;
    dismissImport(kind);
    resumeWork(kind);
  }

  async function drop(kind: string) {
    if (confirm !== kind) {
      confirm = kind;
      setTimeout(() => confirm === kind && (confirm = null), 4000);
      return;
    }
    confirm = null;
    dismissImport(kind);
    await discardWork(kind);
  }
</script>

{#if gaps.note}<p class="ok small">{gaps.note}{#if gaps.undoQuiet} <button class="link-btn" onclick={undoQuietHoles}>Annuler</button>{/if}</p>{/if}
{#if gaps.error}<p class="error small">{gaps.error}</p>{/if}

{#if todoTotal}
  <p class="summary">
    {#if todo.count}<b>{todo.count} point{todo.count > 1 ? "s" : ""} important{todo.count > 1 ? "s" : ""}</b> (le nombre de la pastille){todoTotal > todo.count ? ` · ${todoTotal - todo.count} autre${todoTotal - todo.count > 1 ? "s" : ""} à faire quand tu veux` : ""}.
    {:else}Rien d'urgent · {todoTotal} point{todoTotal > 1 ? "s" : ""} à faire quand tu veux.{/if}
  </p>
{/if}

{#if !todo.soon.length && !dismissedSoon.length}
  <p class="empty-line" id="todo-bientot">✓ <b>Bientôt</b> : aucune échéance dans les semaines qui viennent.</p>
{:else}
<section class="card" id="todo-bientot" aria-labelledby="todo-bientot-h">
  <h3 id="todo-bientot-h">Bientôt <span class="muted small">{todo.soon.length || ""}</span></h3>
  <p class="muted small">Ce qui a une date : versement PER avant le 31 décembre, déclarations, découvert prévu, 5 ans d'un PEA ou 8 ans d'une assurance vie, bilan du mois écoulé. « C'est fait » le range jusqu'à la prochaine fois.</p>
  {#if todo.soon.length}
    <ul>
      {#each todo.soon as item (item.id)}
        <GapItem gap={item} onFix={() => fix(item)} onDismiss={() => dismissGap(item)} />
      {/each}
    </ul>
  {:else}
    <p class="small">✓ Aucune échéance dans les semaines qui viennent.</p>
  {/if}
  {#if dismissedSoon.length}
    <details>
      <summary class="linklike small">Déjà faites ({dismissedSoon.length})</summary>
      <ul>
        {#each dismissedSoon as item (item.id)}
          <GapItem gap={item} dismissed onFix={() => {}} onDismiss={() => dismissGap(item, false)} />
        {/each}
      </ul>
    </details>
  {/if}
</section>
{/if}

{#if !todo.resume.length}
  <p class="empty-line" id="todo-reprendre">✓ <b>À reprendre</b> : rien en cours, tout ce que tu as commencé est terminé.</p>
{:else}
<section class="card" id="todo-reprendre" aria-labelledby="todo-reprendre-h">
  <h3 id="todo-reprendre-h">À reprendre <span class="muted small">{todo.resume.length || ""}</span></h3>
  <p class="muted small">Ce que tu as commencé sans le terminer, gardé dans ton coffre chiffré là où tu t'es arrêté : saisies, imports, fichiers lus à vérifier. Rien de cela n'est encore dans tes chiffres.</p>
  {#if todo.resume.length}
    <ul class="work">
      {#each todo.resume as r (r.kind)}
        {@const job = r.job}
        <li>
          <div class="what">
            <b>{r.work?.title ?? job?.label}</b>
            {#if job?.phase === "lecture"}
              <span class="bar" aria-hidden="true"><span style:width={`${(100 * job.done) / Math.max(1, job.total)}%`}></span></span>
              <span class="muted" role="status">Lecture en cours{job.total > 1 ? ` : ${job.done} sur ${job.total}` : ""}{job.current ? ` · ${job.current}` : ""}. Tu peux changer de page, elle continue.</span>
            {:else}
              <span class="muted">{r.work?.summary ?? ""}{r.work?.updated_at ? ` · ${ago(r.work.updated_at)}` : ""}</span>
              {#if job}
                <span class="muted">{job.note || "Lecture finie"}{job.errors.length ? ` · ${job.errors.length} fichier${job.errors.length > 1 ? "s" : ""} illisible${job.errors.length > 1 ? "s" : ""}` : ""}</span>
              {/if}
            {/if}
          </div>
          <div class="acts">
            <button class="btn primary small" onclick={() => resume(r.kind)}>{job?.phase === "lecture" ? "Voir" : "Reprendre"}</button>
            {#if r.work}
              <button class="btn ghost small" class:danger={confirm === r.kind} onclick={() => drop(r.kind)}
                aria-label={confirm === r.kind ? "Confirmer l'abandon" : "Abandonner ce travail (ce qui est déjà enregistré ne bouge pas)"}>
                {confirm === r.kind ? "Confirmer" : "Abandonner"}
              </button>
            {:else if job?.phase === "prêt"}
              <button class="btn ghost small" onclick={() => dismissImport(r.kind)}>Masquer</button>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</section>
{/if}

{#if report}
  <section class="card" id="todo-completer" aria-labelledby="todo-completer-h">
    <h3 id="todo-completer-h">À compléter <span class="muted small">{todo.missing.length || ""}</span></h3>
    <div class="score">
      <b class="num">{report.score} %</b>
      <span class="muted small">fiabilité de tes chiffres ({report.checks} vérifications)</span>
    </div>
    <div class="bar big" role="progressbar" aria-label="Fiabilité des chiffres" aria-valuenow={report.score} aria-valuemin={0} aria-valuemax={100}><span style:width="{report.score}%"></span></div>
    <p class="muted small">
      Chaque point dit ce qu'il fausse et mène à l'endroit où le compléter. Un point qui ne te concerne pas (pas de logement à toi,
      pas de bulletin de paie…) se range avec « Ne me concerne pas » : il compte alors comme fait.
    </p>
    {#if todo.missing.length}
      <Seg label="Importance" bind:value={weight} options={[
        { value: "tout", label: `Tout (${todo.missing.length})` },
        ...(["essentiel", "utile", "bonus"] as GapWeight[]).filter((w) => count(w)).map((w) => ({ value: w, label: `${WEIGHTS[w]} (${count(w)})`, dot: WEIGHT_DOT[w] })),
      ]} />
      {#each groups as g (g.area)}
        <h4>{AREAS[g.area]} <span class="muted small">{g.items.length}</span></h4>
        <ul>
          {#each g.items as item (item.id)}
            <GapItem gap={item} onFix={() => fix(item)} onDismiss={() => dismissGap(item)} />
          {/each}
        </ul>
      {/each}
    {:else}
      <p class="small">✓ Rien ne manque : tous les chiffres de Thunes reposent sur des données complètes.</p>
    {/if}
    {#if dismissedMissing.length}
      <button class="linklike small" aria-expanded={showDismissed} onclick={() => (showDismissed = !showDismissed)}>
        {showDismissed ? "▾" : "▸"} Ne me concernent pas ({dismissedMissing.length})
      </button>
      {#if showDismissed}
        <ul>
          {#each dismissedMissing as item (item.id)}
            <GapItem gap={item} dismissed onFix={() => {}} onDismiss={() => dismissGap(item, false)} />
          {/each}
        </ul>
      {/if}
    {/if}
  </section>
{/if}

<style>
  .link-btn { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; text-decoration: underline; }
  .card { display: flex; flex-direction: column; gap: 8px; scroll-margin-top: 12px; }
  h3 { margin: 0; font-size: 16px; display: flex; gap: 8px; align-items: baseline; }
  h4 { margin: 8px 0 0; font-size: 13px; display: flex; gap: 8px; align-items: baseline; color: var(--text-secondary); }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; }
  p { margin: 0; }
  .summary { font-size: 14px; }
  .empty-line { font-size: 13px; color: var(--text-secondary); padding: 10px 16px; border: 1px dashed var(--border); border-radius: 10px; scroll-margin-top: 12px; }
  .work { gap: 8px; }
  .work li { display: flex; gap: 10px; align-items: center; padding: 10px; border: 1px solid var(--border); border-radius: var(--radius-sm); }
  .what { display: flex; flex-direction: column; gap: 3px; flex: 1; min-width: 0; font-size: 13px; }
  .what .muted { font-size: 12px; }
  .acts { display: flex; gap: 6px; flex: none; }
  .danger { color: var(--bad); border-color: var(--bad); }
  .score { display: flex; align-items: baseline; gap: 10px; }
  .score b { font-size: 24px; }
  .bar { height: 4px; border-radius: 2px; background: var(--surface-3); overflow: hidden; display: block; }
  .bar.big { height: 8px; border-radius: 4px; }
  .bar span { display: block; height: 100%; background: var(--accent-fill, var(--accent)); transition: width 200ms; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .ok { color: var(--good); margin: 0; }
  .linklike { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; text-align: left; }
  details summary { cursor: pointer; }
  .num { font-variant-numeric: tabular-nums; }
</style>
