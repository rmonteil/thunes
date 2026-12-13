<script lang="ts">
  // Home page "À faire" (to-do) card: the first three items of the single
  // inbox (Bientôt/soon, then À reprendre/to resume, then À compléter/to complete). The rest is in the
  // "À faire" drawer, opened by the pill at the top of every page.
  import { onMount } from "svelte";
  import { gaps, loadGaps, dismissGap, runFix, undoQuietHoles, type FixHandlers } from "./gaps.svelte";
  import type { DataGap } from "./api";
  import { resumeWork } from "./drafts.svelte";
  import { dismissImport } from "./imports.svelte";
  import { openTodo, type TodoSection } from "./nav.svelte";
  import { todo, type ResumeItem } from "./todo.svelte";
  import GapItem from "./GapItem.svelte";

  let { version = 0, handlers }: { version?: number; handlers: FixHandlers } = $props();

  onMount(loadGaps);
  $effect(() => {
    void version;
    loadGaps();
  });

  type Row = { key: string; gap: DataGap; work?: undefined } | { key: string; work: ResumeItem; gap?: undefined };
  const rows = $derived(
    [
      ...todo.soon.map((g) => ({ key: g.id, gap: g })),
      ...todo.resume.map((w) => ({ key: `w:${w.kind}`, work: w })),
      ...todo.missing.map((g) => ({ key: g.id, gap: g })),
    ].slice(0, 3) as Row[],
  );
  const total = $derived(todo.soon.length + todo.resume.length + todo.missing.length);
  const parts = $derived(
    [
      todo.soon.length ? { n: todo.soon.length, label: "bientôt", section: "bientot" as TodoSection } : null,
      todo.resume.length ? { n: todo.resume.length, label: "à reprendre", section: "reprendre" as TodoSection } : null,
      todo.missing.length ? { n: todo.missing.length, label: "à compléter", section: "completer" as TodoSection } : null,
    ].filter((p) => p !== null),
  );
</script>

{#if gaps.report && total}
  <section class="card todo" aria-labelledby="todo-title">
    <div class="head">
      <div class="title">
        <h3 id="todo-title">À faire</h3>
        <span class="muted small">
          {#if todo.count}
            <!-- Same sentence as the drawer: the important items, then the others (without counting them twice). -->
            <b class="important">{todo.count} important{todo.count > 1 ? "s" : ""}</b>{#if total > todo.count}{" · "}<button class="link" onclick={() => openTodo()}>{total - todo.count} autre{total - todo.count > 1 ? "s" : ""} quand tu veux</button>{/if}
          {:else}
            {#each parts as p, i}{#if i}{" · "}{/if}<button class="link" onclick={() => openTodo(p.section)}>{p.n} {p.label}</button>{/each}
          {/if}
          {" · "}fiabilité de tes chiffres : {gaps.report.score} %
        </span>
      </div>
      <button class="btn small" onclick={() => openTodo()}>Tout voir</button>
    </div>
    <ul>
      {#each rows as r (r.key)}
        {#if r.gap}
          <GapItem compact gap={r.gap} onFix={(f) => runFix(f, handlers)} onDismiss={() => dismissGap(r.gap)} />
        {:else}
          {@const w = r.work}
          <li class="work">
            <span class="dot" aria-hidden="true"></span>
            <div class="text">
              <b>{w.work?.title ?? w.job?.label}</b>
              <div class="muted small">{w.job?.phase === "lecture" ? `Lecture en cours : ${w.job.done} sur ${w.job.total}` : (w.work?.summary ?? w.job?.note ?? "")}</div>
            </div>
            <button class="btn small" onclick={() => { dismissImport(w.kind); resumeWork(w.kind); }}>{w.job?.phase === "lecture" ? "Voir" : "Reprendre"}</button>
          </li>
        {/if}
      {/each}
    </ul>
    {#if gaps.note}<p class="ok small">{gaps.note}{#if gaps.undoQuiet} <button class="link-btn" onclick={undoQuietHoles}>Annuler</button>{/if}</p>{/if}
    {#if gaps.error}<p class="error small">{gaps.error}</p>{/if}
  </section>
{/if}

<style>
  .link-btn { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; text-decoration: underline; }
  .todo { display: flex; flex-direction: column; gap: 10px; }
  .important { color: var(--bad); font-weight: 600; }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  .title { display: flex; flex-direction: column; gap: 2px; }
  h3 { margin: 0; font-size: 15px; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; }
  .work { display: grid; grid-template-columns: 12px minmax(0, 1fr) auto; gap: 10px; align-items: center; padding: 9px 0; border-top: 1px solid var(--border); }
  .work:first-child { border-top: none; }
  .work .dot { width: 9px; height: 9px; border-radius: 50%; background: var(--accent); }
  .text { min-width: 0; }
  .text b { font-weight: 550; }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; }
  .link:hover { text-decoration: underline; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .ok { color: var(--good); margin: 0; }
  .error { margin: 0; }
</style>
