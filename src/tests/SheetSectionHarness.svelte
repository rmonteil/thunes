<script lang="ts">
  import SheetSection from "../lib/SheetSection.svelte";
  let open = $state(false);
</script>

<SheetSection title="Historique" id="test-history" collapsible bind:open summary="2 valeurs">
  <p>contenu caché</p>
</SheetSection>
