<script lang="ts">
  // Recent expenses that look exceptional (single engine: thunes_core::exceptional).
  // One click marks them « exceptionnelle » (they leave every usual average:
  // budget conseillé, dépenses réelles offered as a budget, emergency fund,
  // savings rate, forecast) or answers « Non, normale » (never suggested again).
  // Shown in Budget › Vue d'ensemble and in the joint account's « Budget conseillé ».
  import { api, errorMessage, type ExceptionalSuggestion } from "./api";
  import Help from "./Help.svelte";
  import { EXCEPTIONAL_HELP } from "./help";
  import { keyLabel } from "./financeLabels";
  import { date, money0 } from "./format";
  import { refreshWork } from "./drafts.svelte";

  let {
    items,
    compact = false,
    onChanged,
  }: {
    items: ExceptionalSuggestion[];
    /** Inside another card: no frame of its own. */
    compact?: boolean;
    onChanged: () => void;
  } = $props();

  const SHOWN = 3;
  let all = $state(false);
  let busy = $state(false);
  let error = $state("");
  /** Answered in this session: hidden at once, before the reload. */
  let answered = $state<number[]>([]);

  const left = $derived((items ?? []).filter((s) => !answered.includes(s.id)));
  const rows = $derived(all ? left : left.slice(0, SHOWN));

  function why(s: ExceptionalSuggestion): string {
    const share = s.usual_month_cents > 0 ? Math.round((s.amount_cents / s.usual_month_cents) * 100) : 0;
    const payee = s.usual_cents === null ? "jamais payé à ce bénéficiaire" : `${money0(s.usual_cents)} d'habitude chez ce bénéficiaire`;
    return `${payee} · ${share} % d'un mois habituel (${money0(s.usual_month_cents)})`;
  }

  async function answer(ids: number[], exceptional: boolean) {
    busy = true;
    try {
      await api.setOperationsExceptional(ids, exceptional);
      answered = [...answered, ...ids];
      error = "";
      onChanged();
      refreshWork();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

{#if error}<p class="error">{error}</p>{/if}
{#if left.length}
  <section class="exc" class:card={!compact} class:compact aria-label="Dépenses qui sortent de l'ordinaire">
    <div class="head">
      <h3>{left.length > 1 ? `${left.length} dépenses sortent` : "Une dépense sort"} de l'ordinaire <Help entry={EXCEPTIONAL_HELP.suggestions} /></h3>
      <span class="muted small">Exceptionnelle{left.length > 1 ? "s" : ""} ? Elle{left.length > 1 ? "s" : ""} ne fausser{left.length > 1 ? "ont" : "a"} plus tes dépenses habituelles ni le budget conseillé. <Help entry={EXCEPTIONAL_HELP.what} /></span>
    </div>
    <ul>
      {#each rows as s (s.id)}
        <li>
          <span class="what">
            <b class="label" title={s.label}>{s.label}</b>
            <span class="muted small">{date(s.date)} · {keyLabel(s.category_key)} · {why(s)}</span>
          </span>
          <b class="num">{money0(-s.amount_cents)}</b>
          <span class="actions">
            <button class="btn primary small-btn" disabled={busy} onclick={() => answer([s.id], true)}>Exceptionnelle</button>
            <button class="btn ghost small-btn" disabled={busy} onclick={() => answer([s.id], false)} title="Une dépense normale : elle reste dans tes dépenses habituelles et ne sera plus proposée">Non, normale</button>
          </span>
        </li>
      {/each}
    </ul>
    {#if left.length > SHOWN}
      <button class="link small" onclick={() => (all = !all)}>{all ? "Réduire" : `Voir les ${left.length - SHOWN} autres`}</button>
    {/if}
  </section>
{/if}

<style>
  .exc { display: flex; flex-direction: column; gap: 8px; }
  .exc.card { border: 1px solid var(--accent); }
  .exc.compact { border-top: 1px solid var(--border); padding-top: 10px; margin-top: 4px; }
  .head { display: flex; flex-direction: column; gap: 2px; }
  h3 { font-size: 14px; font-weight: 600; margin: 0; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; }
  li { display: grid; grid-template-columns: minmax(0, 1fr) auto auto; gap: 10px; align-items: center; font-size: 13px; }
  .what { display: flex; flex-direction: column; min-width: 0; }
  .label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
  .num { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .actions { display: inline-flex; gap: 6px; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  .error { color: var(--bad); margin: 0; }
  .small-btn { padding: 4px 10px; font-size: 12px; }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; align-self: flex-start; }
  @media (max-width: 700px) {
    li { grid-template-columns: minmax(0, 1fr) auto; }
    .actions { grid-column: 1 / -1; }
  }
</style>
