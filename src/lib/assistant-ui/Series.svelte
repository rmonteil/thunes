<!-- Data only: a chart reads its series, nothing is drawn on its own. -->
<script lang="ts">
  import type { ComponentRenderProps } from "@openuidev/svelte-lang";
  import type { seriesSchema } from "./library";
  let { props: _props }: ComponentRenderProps<typeof seriesSchema> = $props();
</script>
