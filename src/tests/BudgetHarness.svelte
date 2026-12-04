<script lang="ts">
  // Reproduit ce que fait l'écran principal : chaque enregistrement appelle
  // `onChanged`, qui recharge les données et incrémente `version`.
  import Budget from "$lib/Budget.svelte";

  let { onRefresh = () => {} }: { onRefresh?: () => void } = $props();
  let version = $state(0);
  export function bump() {
    version++;
  }
</script>

<Budget scope={{ persons: [] } as never} accounts={[]} {version} onChanged={() => { onRefresh(); version++; }} />
