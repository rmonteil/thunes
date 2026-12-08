<script lang="ts">
  // Reproduces what the main screen does: each save calls
  // `onChanged`, which reloads the data and increments `version`.
  import Budget from "$lib/Budget.svelte";

  let { onRefresh = () => {} }: { onRefresh?: () => void } = $props();
  let version = $state(0);
  export function bump() {
    version++;
  }
</script>

<Budget scope={{ persons: [] } as never} accounts={[]} {version} onChanged={() => { onRefresh(); version++; }} />
