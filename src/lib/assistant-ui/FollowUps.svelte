<script lang="ts">
  import type { ComponentRenderProps } from "@openuidev/svelte-lang";
  import { answerActions } from "./context";
  import type { followUpsSchema } from "./library";
  let { props }: ComponentRenderProps<typeof followUpsSchema> = $props();
  const actions = answerActions();
</script>

{#if props.questions?.length}
  <div class="follow">
    {#each props.questions.slice(0, 3) as q (q)}
      <button class="chip" title="Poser cette question" onclick={() => actions?.ask(q)}>{q}</button>
    {/each}
  </div>
{/if}

<style>
  .follow { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip {
    border: 1px solid var(--border); background: var(--surface-1); border-radius: 14px; padding: 3px 10px;
    font: inherit; font-size: 12.5px; color: var(--text-primary); cursor: pointer; text-align: left;
  }
  .chip:hover { background: var(--surface-3); }
</style>
