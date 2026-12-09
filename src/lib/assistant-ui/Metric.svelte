<script lang="ts">
  import type { ComponentRenderProps } from "@openuidev/svelte-lang";
  import type { metricSchema } from "./library";
  import { formatValue } from "./format";
  let { props }: ComponentRenderProps<typeof metricSchema> = $props();
</script>

<div class="metric">
  <span class="label">{props.label}</span>
  <strong class="value">{formatValue(props.value, props.unit)}</strong>
  {#if props.note}<span class="note">{props.note}</span>{/if}
</div>

<style>
  .metric { background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 8px 10px; display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .label, .note { font-size: 12px; color: var(--text-muted); }
  .value { font-size: 17px; font-variant-numeric: tabular-nums; }
</style>
