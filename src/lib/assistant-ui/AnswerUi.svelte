<script lang="ts">
  // Visual part of an answer (OpenUI Lang written by the model), drawn with
  // Thunes' own components. If the model wrote something unreadable, it is
  // simply left out: the text of the answer remains.
  import { Renderer, type OpenUIError, type ParseResult } from "@openuidev/svelte-lang";
  import { library } from "./library";
  import { setAnswerActions, type AnswerActions } from "./context";

  let { code, actions }: { code: string; actions: AnswerActions } = $props();
  setAnswerActions({ ask: (q) => actions.ask(q), open: (p) => actions.open(p) });

  let empty = $state(false);
  const onParseResult = (r: ParseResult | null) => (empty = !r?.root);
  // Errors are expected from small models: the readable part is still shown.
  const onError = (_errors: OpenUIError[]) => {};
</script>

<svelte:boundary>
  <div class="answer-ui" class:hidden={empty}>
    <Renderer response={code} {library} isStreaming={false} {onParseResult} {onError} />
  </div>
  {#snippet failed()}{/snippet}
</svelte:boundary>

<style>
  .hidden { display: none; }
</style>
