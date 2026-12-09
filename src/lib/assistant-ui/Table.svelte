<script lang="ts">
  import type { ComponentRenderProps } from "@openuidev/svelte-lang";
  import type { tableSchema } from "./library";
  import { formatValue } from "./format";
  let { props }: ComponentRenderProps<typeof tableSchema> = $props();
  const unitOf = (i: number) => props.units?.[i] ?? "texte";
</script>

<div class="wrap">
  <table>
    <thead><tr>{#each props.columns ?? [] as c, i (i)}<th class:num={unitOf(i) !== "texte"}>{c}</th>{/each}</tr></thead>
    <tbody>
      {#each props.rows ?? [] as row, r (r)}
        <tr>{#each row as cell, i (i)}<td class:num={unitOf(i) !== "texte"}>{formatValue(cell, unitOf(i))}</td>{/each}</tr>
      {/each}
    </tbody>
  </table>
</div>

<style>
  .wrap { overflow-x: auto; }
  table { border-collapse: collapse; width: 100%; font-size: 13px; }
  th { text-align: left; font-weight: 600; color: var(--text-secondary); border-bottom: 1px solid var(--border); padding: 4px 8px; }
  td { padding: 4px 8px; border-bottom: 1px solid var(--border); }
  .num { text-align: right; font-variant-numeric: tabular-nums; white-space: nowrap; }
</style>
