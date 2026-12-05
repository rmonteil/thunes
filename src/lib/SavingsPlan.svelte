<script lang="ts">
  // Objectifs › « Ton plan d'épargne, dans l'ordre » : précaution, abondement,
  // intéressement placé, PER selon la tranche, puis placements. Calculé une
  // seule fois (moteur salary::advice) ; Salaire n'en montre que la partie paie.
  import { api, type SalaryAdvice, type SavingsStep, type Scope } from "./api";
  import Help from "./Help.svelte";
  import { GLOSSARY } from "./help";
  import { money0, shareOf } from "./format";
  import { go, openTax, openTaxNotice } from "./nav.svelte";

  let { scope, version = 0 }: { scope: Scope; version?: number } = $props();
  let a = $state<SalaryAdvice | null>(null);

  $effect(() => {
    void version;
    const s = JSON.parse(JSON.stringify(scope)) as Scope;
    api.salaryOverview(s).then((o) => (a = o.advice)).catch(() => (a = null));
  });

  function act(s: SavingsStep) {
    if (s.view) go(s.view as "budget", (s.tab ?? undefined) as never);
  }
</script>

{#if a && a.steps.length}
  <section class="card plan">
    <div class="card-head">
      <h3>Ton plan d'épargne, dans l'ordre</h3>
      {#if a.max_monthly_cents > 0 && a.expenses_source !== "aucune"}
        <span class="muted small">au plus {money0(a.max_monthly_cents)} par mois si tu ne gardais que les dépenses contraintes <Help entry={GLOSSARY.epargne_max} /></span>
      {/if}
    </div>
    <ol class="steps">
      {#each a.steps as s (s.key)}
        <li class:done={s.done} class:skipped={s.skipped}>
          <div class="step-head"><span class="dot" aria-hidden="true">{s.done ? "✓" : s.skipped ? "–" : ""}</span><b>{s.title}</b></div>
          <p class="muted small">{s.detail}</p>
          {#if s.gain_cents}<p class="small gain">Gain estimé : {money0(s.gain_cents)} par an</p>{/if}
          {#if s.action && s.view && s.view !== "objectifs"}<button class="bridge" onclick={() => act(s)}>{s.action}</button>{/if}
          {#if s.key === "abondement" || s.key === "interessement"}<button class="bridge" onclick={() => go("revenus", "salaire")}>Noter un versement</button>{/if}
          {#if s.key === "per"}<button class="bridge" onclick={() => (a?.tax?.from_notice ? openTax() : openTaxNotice())}>{a.tax?.from_notice ? "Mon impôt et mon plafond PER" : "Saisir mon avis d'impôt pour un chiffre exact"}</button>{/if}
        </li>
      {/each}
    </ol>
    {#if a.tax}<p class="muted small">Tranche d'imposition {shareOf(a.tax.marginal_rate)} {a.tax.from_notice ? "d'après ton avis d'impôt" : "estimée"}.</p>{/if}
  </section>
{/if}

<style>
  .card { display: flex; flex-direction: column; gap: 8px; }
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; flex-wrap: wrap; }
  h3 { font-size: 15px; margin: 0; }
  p { margin: 0; }
  .steps { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 12px; }
  .steps li { display: flex; flex-direction: column; gap: 4px; align-items: flex-start; }
  .steps li.done, .steps li.skipped { opacity: 0.75; }
  .step-head { display: flex; gap: 8px; align-items: baseline; font-size: 13px; width: 100%; }
  .dot { flex: 0 0 16px; height: 16px; border-radius: 50%; border: 1.5px solid var(--accent); display: inline-flex; align-items: center; justify-content: center; font-size: 12px; color: var(--good); }
  .done .dot { border-color: var(--good); }
  .skipped .dot { border-color: var(--text-secondary); color: var(--text-secondary); }
  .steps p { padding-left: 24px; }
  .steps .bridge { margin-left: 24px; }
  .gain { color: var(--good); }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
</style>
