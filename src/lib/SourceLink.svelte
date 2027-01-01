<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { checkedOn, sourcesOf, type SourceId } from "./sources";

  /** Short link to an official source from the single `sources.ts` table, opened in the browser. */
  let { id }: { id: SourceId } = $props();
  const s = $derived(sourcesOf(id)[0]);
</script>

<button
  type="button"
  class="srclink"
  title={`${s.label} (vérifié le ${checkedOn([s])})`}
  onclick={(e) => {
    e.preventDefault();
    e.stopPropagation();
    openUrl(s.url).catch(() => {});
  }}>Source : {s.site} ↗</button>

<style>
  .srclink {
    background: none;
    border: none;
    padding: 0;
    margin-left: 4px;
    color: var(--link);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .srclink:hover { text-decoration: underline; }
  .srclink:focus-visible { outline: 2px solid var(--link); outline-offset: 2px; }
</style>
