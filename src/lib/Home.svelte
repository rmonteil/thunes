<script lang="ts">
  // Home: where the household stands, and what needs action. Home computes
  // nothing: every figure comes from its page and links to it (one fact, one place).
  import type { Dashboard, Indicators, Person } from "./api";
  import Health from "./Health.svelte";
  import TodoCard from "./TodoCard.svelte";
  import { runFix, type FixHandlers } from "./gaps.svelte";
  import { date, money0, percent, shareOf, signedMoney } from "./format";
  import { go, openBudgetEditor, openTodo } from "./nav.svelte";
  import { daysUntil, inDays, todo } from "./todo.svelte";

  let {
    data,
    ind,
    me = null,
    version = 0,
    handlers,
  }: { data: Dashboard; ind: Indicators | null; me?: Person | null; version?: number; handlers: FixHandlers } = $props();

  const hour = new Date().getHours();
  const hello = $derived(`${hour >= 18 || hour < 5 ? "Bonsoir" : "Bonjour"}${me ? ` ${me.name}` : ""}`);
  const main30 = $derived(data.changes.find((c) => c.days === 30) ?? null);
  /** Next deadline: the first one in « À faire › Bientôt » (one fact, one place). */
  const soon = $derived(todo.next);
  /** No upcoming deadline: the next date of a PEA or a life insurance policy (Plafonds et échéances). */
  const next = $derived(
    (ind?.ceilings.maturities ?? [])
      .filter((m) => !m.mature && m.matures_on)
      .sort((a, b) => (a.matures_on! < b.matures_on! ? -1 : 1))[0] ?? null,
  );
</script>

<p class="hello">{hello}. Voici l'essentiel ; chaque carte t'emmène à la bonne page.</p>

<section class="tiles">
  <button class="card tile" onclick={() => go("patrimoine", "vue")}>
    <span class="cap">Patrimoine net</span>
    <b class="big num">{money0(data.total_cents)}</b>
    {#if main30}
      <span class="small num" class:up={main30.delta_cents > 0} class:down={main30.delta_cents < 0}>
        {signedMoney(main30.delta_cents)}{main30.pct !== null ? ` (${percent(main30.pct)})` : ""} <span class="muted">sur 30 jours</span>
      </span>
    {/if}
    <span class="go">Voir mon patrimoine →</span>
  </button>
  <button class="card tile" onclick={() => (ind && ind.savings.income_monthly_cents > 0 ? go("budget", "flux") : openBudgetEditor())}>
    <span class="cap">Ton épargne</span>
    {#if ind && ind.savings.income_monthly_cents > 0}
      <b class="big num">{money0(ind.savings.monthly_cents)}<span class="unit"> /mois</span></b>
      <span class="small muted">{#if ind.savings.rate !== null}soit {shareOf(ind.savings.rate)} de tes {money0(ind.savings.income_monthly_cents)} de revenus mensuels{ind.savings.contributions_monthly_cents ? ` et ${money0(ind.savings.contributions_monthly_cents)} d'apports` : ""}{:else}sur {money0(ind.savings.income_monthly_cents)} de revenus mensuels{/if}</span>
      <span class="go">Voir mon budget →</span>
    {:else}
      <span class="small muted">Renseigne tes revenus et tes dépenses pour savoir ce que tu épargnes.</span>
      <span class="go">Renseigner mon budget →</span>
    {/if}
  </button>
  {#if soon}
    {@const n = daysUntil(soon.due!)}
    <button class="card tile" onclick={() => (soon.fix ? runFix(soon.fix, handlers) : openTodo("bientot"))}>
      <span class="cap">Prochaine échéance</span>
      <b class="mid">{soon.title}</b>
      <span class="small" class:down={n <= 7}>{inDays(n)}, le {date(soon.due!)}{todo.soon.length > 1 ? ` · ${todo.soon.length - 1} autre${todo.soon.length > 2 ? "s" : ""} ensuite` : ""}</span>
      <span class="go">{soon.fix?.label ?? "Voir"} →</span>
    </button>
  {:else}
    <button class="card tile" onclick={() => go("objectifs", "plafonds")}>
      <span class="cap">Prochaine échéance</span>
      {#if next}
        <b class="mid">{next.name} : {next.kind === "assurance_vie" ? "8 ans" : "5 ans"}</b>
        <span class="small muted">{next.opened_estimated ? "au plus tard le " : "le "}{date(next.matures_on!)} : fiscalité plus douce sur les retraits</span>
      {:else}
        <span class="small muted">Rien à faire dans les semaines qui viennent, et aucune échéance de PEA ou d'assurance vie à venir.</span>
      {/if}
      <span class="go">Voir plafonds et échéances →</span>
    </button>
  {/if}
</section>

<TodoCard {version} {handlers} />

{#if ind}<Health {ind} />{/if}

<style>
  .hello { margin: -6px 0 0; color: var(--text-secondary); }
  .tiles { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(240px, 100%), 1fr)); gap: 16px; }
  .tile {
    display: flex; flex-direction: column; gap: 6px; text-align: left; font: inherit; color: inherit; cursor: pointer;
    border: 1px solid var(--border);
  }
  .tile:hover { border-color: var(--text-muted); }
  .tile:hover .go { text-decoration: underline; }
  .cap { font-size: 12px; font-weight: 600; letter-spacing: 0.04em; text-transform: uppercase; color: var(--text-secondary); }
  .big { font-size: 28px; font-weight: 650; letter-spacing: -0.01em; }
  .mid { font-size: 16px; }
  .unit { font-size: 15px; font-weight: 500; color: var(--text-secondary); }
  .go { margin-top: auto; padding-top: 6px; color: var(--link); font-size: 13px; }
  .small { font-size: 13px; }
  .muted { color: var(--text-secondary); }
  .num { font-variant-numeric: tabular-nums; }
  .up { color: var(--good); }
  .down { color: var(--bad); }
</style>
