<script lang="ts">
  import type { Person } from "./api";
  import { initials, personColor, photos } from "./scope.svelte";

  let { person, size = 24, title = "" }: { person: Person | undefined; size?: number; title?: string } = $props();
  const photo = $derived(person ? photos.byId[person.id] : undefined);
</script>

<span
  class="avatar"
  class:photo={!!photo}
  style:width="{size}px"
  style:height="{size}px"
  style:font-size="{Math.round(size * 0.42)}px"
  style:background={personColor(person)}
  style:--ring={personColor(person)}
  title={title || person?.name || "?"}
>{#if photo}<img src={photo} alt="" draggable="false" />{:else}{initials(person?.name ?? "?")}{/if}</span>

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
    overflow: hidden;
  }
  /* The person's color stays visible as a thin ring around the photo. */
  .avatar.photo {
    box-shadow: 0 0 0 2px var(--surface-1), 0 0 0 3px var(--ring);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
</style>
