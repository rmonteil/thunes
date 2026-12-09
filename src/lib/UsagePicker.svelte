<script lang="ts">
  // "Ce qui te concerne" ("What applies to you"): checkable tiles. Same component on first launch,
  // on the Home page (vaults already filled, once only) and in Preferences.
  import { USAGE_LIST, type Usage } from "./usages.svelte";

  let { value = $bindable([]), onchange }: { value?: Usage[]; onchange?: (v: Usage[]) => void } = $props();

  function toggle(u: Usage) {
    value = value.includes(u) ? value.filter((x) => x !== u) : [...value, u];
    onchange?.(value);
  }
</script>

<div class="usages" role="group" aria-label="Ce qui te concerne">
  {#each USAGE_LIST as u (u.id)}
    {@const on = value.includes(u.id)}
    <button type="button" class="usage" class:on aria-pressed={on} onclick={() => toggle(u.id)}>
      <span class="box" aria-hidden="true">{on ? "✓" : ""}</span>
      <span class="txt"><b>{u.label}</b><small>{u.hint}</small></span>
    </button>
  {/each}
</div>

<style>
  .usages { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(230px, 100%), 1fr)); gap: 8px; }
  .usage { display: flex; gap: 10px; align-items: flex-start; text-align: left; padding: 12px; border-radius: var(--radius-sm); border: 1px solid var(--border);
    background: var(--surface-2); cursor: pointer; font: inherit; color: inherit; }
  .usage:hover { border-color: var(--accent); }
  .usage.on { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 10%, var(--surface-2)); }
  .box { flex: 0 0 18px; height: 18px; border-radius: 4px; border: 1.5px solid var(--text-secondary); display: inline-flex; align-items: center; justify-content: center;
    font-size: 12px; color: #fff; margin-top: 1px; }
  .on .box { background: var(--accent-fill); border-color: var(--accent-fill); }
  .txt { display: flex; flex-direction: column; gap: 2px; }
  .txt small { color: var(--text-secondary); line-height: 1.35; font-size: 12px; }
</style>
