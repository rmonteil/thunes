<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { SOURCES, SOURCES_CHECKED_ON, type SourceId } from "./sources";

  /** Lien court vers une source officielle de la table unique `sources.ts`, ouvert dans le navigateur. */
  let { id }: { id: SourceId } = $props();
  const s = $derived(SOURCES[id]);
</script>

<button
  type="button"
  class="srclink"
  title={`${s.label} (vérifié le ${SOURCES_CHECKED_ON})`}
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
