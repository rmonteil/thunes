<script lang="ts">
  import type { Person } from "./api";
  import { initials, personColor } from "./scope.svelte";

  let { person, size = 24, title = "" }: { person: Person | undefined; size?: number; title?: string } = $props();
</script>

<span
  class="avatar"
  style:width="{size}px"
  style:height="{size}px"
  style:font-size="{Math.round(size * 0.42)}px"
  style:background={personColor(person)}
  title={title || person?.name || "?"}
>{initials(person?.name ?? "?")}</span>

<style>
  .avatar {
    display: inline-grid;
    place-items: center;
    border-radius: 50%;
    color: #fff;
    font-weight: 650;
    flex-shrink: 0;
    letter-spacing: 0;
    box-shadow: 0 0 0 2px var(--surface-1);
  }
</style>
