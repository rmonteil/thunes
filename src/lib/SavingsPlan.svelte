<script lang="ts">
  // Objectifs › "Ton plan, dans l'ordre" (your plan, in order): emergency fund, projects, employee savings,
  // PER according to its actual benefit (salary::per engine), then investments. Computed only once (salary::advice
  // engine); Salaire only shows the payroll part of it. It is the answer to
  // the page's question: it comes first, one line per step, and
  // the explanation unfolds under "Pourquoi ?". The emergency-fund target is set
  // in the step itself (it was in Preferences before v0.56).
  import { api, type FinanceProfile, type SalaryAdvice, type SavingsStep, type Scope } from "./api";
  import Help from "./Help.svelte";
  import Disclaimer from "./Disclaimer.svelte";
  import PerVerdict from "./PerVerdict.svelte";
  import { GLOSSARY, HYPOTHESIS_HELP } from "./help";
  import { decimalField, money0, parseDecimal, shareOf } from "./format";
  import { go, openTax, openTaxNotice } from "./nav.svelte";
  import { patchProfile } from "./profile";
  import { usages } from "./usages.svelte";

  let { scope, version = 0, onChanged = () => {} }: { scope: Scope; version?: number; onChanged?: () => void } = $props();
  let a = $state<SalaryAdvice | null>(null);
  let profile = $state<FinanceProfile | null>(null);

  $effect(() => {
    void version;
    const s = JSON.parse(JSON.stringify(scope)) as Scope;
    api.salaryOverview(s).then((o) => (a = o.advice)).catch(() => (a = null));
    api.financeProfile().then((p) => (profile = p)).catch(() => (profile = null));
  });

  function act(s: SavingsStep) {
    if (s.view) go(s.view as "budget", (s.tab ?? undefined) as never);
  }

  async function setTarget(e: Event & { currentTarget: HTMLInputElement }) {
    const v = parseDecimal(e.currentTarget.value);
    if (v === null || v < 0 || v > 60 || !profile) {
      e.currentTarget.value = decimalField(profile?.emergency_target_months ?? 3, 0);
      return;
    }
    profile = await patchProfile({ emergency_target_months: Math.round(v) });
    onChanged();
  }
  /** Self-employed ("Ce qui te concerne") with a small target: 6 months recommended. */
  const freelanceHint = $derived(!!usages.list?.includes("independant") && (profile?.emergency_target_months ?? 99) <= 3);
</script>

{#if a && a.steps.length}
  <section class="card plan">
    <div class="card-head">
      <h3>Ton plan, dans l'ordre</h3>
      <span class="muted small">
        {#if a.actual_monthly_cents !== null && a.actual_monthly_cents > 0}Tu épargnes en ce moment environ <b>{money0(a.actual_monthly_cents)}</b> par mois{/if}
        {#if a.max_monthly_cents > 0 && a.expenses_source !== "aucune"}{a.actual_monthly_cents ? " · " : ""}au plus {money0(a.max_monthly_cents)} en ne gardant que l'indispensable <Help entry={GLOSSARY.epargne_max} />{/if}
      </span>
    </div>
    <ol class="steps">
      {#each a.steps as s, i (s.key)}
        <li class:done={s.done} class:skipped={s.skipped}>
          <div class="step-head">
            <span class="dot" aria-hidden="true">{s.done ? "✓" : s.skipped ? "–" : i + 1}</span>
            <b>{s.title}</b>
            {#if s.gain_cents}<span class="gain small">+{money0(s.gain_cents)} par an</span>{/if}
          </div>
          {#if s.key === "precaution" && profile}
            <label class="target small">
              Cible : <input class="input num" inputmode="numeric" aria-label="Épargne de précaution visée, en mois de dépenses"
                value={decimalField(profile.emergency_target_months, 0)} onchange={setTarget} /> mois de dépenses
              <Help entry={HYPOTHESIS_HELP.emergency} />
            </label>
            {#if freelanceHint}<p class="field-warn small">Indépendant(e) : tes revenus varient, 6 mois de dépenses sont plus prudents.</p>{/if}
          {/if}
          {#if s.key === "per" && a.per}<div class="per-box"><PerVerdict p={a.per} titled /></div>{/if}
          <div class="actions">
            {#if s.action && s.view && s.view !== "objectifs"}<button class="bridge" onclick={() => act(s)}>{s.action}</button>{/if}
            {#if s.key === "abondement" || s.key === "interessement"}<button class="bridge" onclick={() => go("revenus", "salaire")}>Noter un versement</button>{/if}
            {#if s.key === "per"}<button class="bridge" onclick={() => (a?.tax?.from_notice ? openTax() : openTaxNotice())}>{a.tax?.from_notice ? "Mon impôt et mon plafond PER" : "Saisir mon avis d'impôt pour un chiffre exact"}</button>{/if}
            {#if s.detail}
              <details class="why">
                <summary class="small">Pourquoi ?</summary>
                <p class="muted small">{s.detail}</p>
              </details>
            {/if}
          </div>
        </li>
      {/each}
    </ol>
    {#if a.tax}<p class="muted small">Tranche d'imposition {shareOf(a.tax.marginal_rate)} {a.tax.from_notice ? "d'après ton avis d'impôt" : "estimée d'après tes revenus"}.</p>{/if}
    <Disclaimer />
  </section>
{/if}

<style>
  .card { display: flex; flex-direction: column; gap: 10px; }
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; flex-wrap: wrap; }
  h3 { font-size: 15px; margin: 0; }
  p { margin: 0; }
  .steps { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 10px; }
  .steps li { display: flex; flex-direction: column; gap: 4px; align-items: flex-start; padding-bottom: 10px; border-bottom: 1px solid var(--border); }
  .steps li:last-child { border-bottom: none; padding-bottom: 0; }
  .steps li.done, .steps li.skipped { opacity: 0.75; }
  .step-head { display: flex; gap: 10px; align-items: baseline; font-size: 14px; width: 100%; flex-wrap: wrap; }
  .dot { flex: 0 0 22px; height: 22px; border-radius: 50%; border: 1.5px solid var(--accent); display: inline-flex; align-items: center; justify-content: center;
    font-size: 12px; color: var(--accent); font-weight: 600; align-self: center; }
  .done .dot { border-color: var(--good); color: var(--good); }
  .skipped .dot { border-color: var(--text-secondary); color: var(--text-secondary); }
  .gain { color: var(--good); font-weight: 600; }
  .actions, .target, .steps .field-warn, .per-box { margin-left: 32px; }
  .actions { display: flex; gap: 6px 16px; flex-wrap: wrap; align-items: baseline; }
  /* Opened, the explanation takes the whole line instead of a narrow column. */
  .why[open] { flex: 1 0 100%; }
  .target { display: inline-flex; gap: 6px; align-items: center; color: var(--text-secondary); }
  .target input { width: 56px; height: 28px; text-align: right; padding: 2px 8px; }
  .why summary { cursor: pointer; color: var(--link); list-style: none; }
  .why summary::-webkit-details-marker { display: none; }
  .why summary::before { content: "▸ "; font-size: 12px; }
  .why[open] summary::before { content: "▾ "; }
  .why[open] { flex-basis: 100%; }
  .why p { margin-top: 4px; line-height: 1.5; max-width: 860px; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  /* Phone: the number stays beside a long title instead of sitting alone on its line. */
  @media (max-width: 640px) {
    .step-head { display: grid; grid-template-columns: 22px minmax(0, 1fr); row-gap: 2px; }
    .step-head .gain { grid-column: 2; }
    .step-head .dot { width: 22px; align-self: start; }
    .actions, .target, .steps .field-warn, .per-box { margin-left: 0; }
    .steps li > :not(.step-head) { margin-left: 32px; }
  }
</style>
