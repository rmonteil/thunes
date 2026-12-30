<script lang="ts">
  import "../app.css";
  import { mobile } from "$lib/platform";
  let { children } = $props();

  // Styles meant for the phone app only (app.css, `html.android`).
  document.documentElement.classList.toggle("android", mobile);
</script>

{@render children()}
