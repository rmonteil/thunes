<script lang="ts">
  // Income and tax: Mon impôt (my tax; the only page that shows the tax bracket and the
  // PER ceiling), Salaire (salary), Factures (invoices) and Revenus du patrimoine (investment income).
  // The sub-page is chosen in the left menu.
  import { api, errorMessage, type Indicators, type PerAdvice, type Person, type Scope, type TaxEstimate } from "./api";
  import DeclarationGuide from "./DeclarationGuide.svelte";
  import Help from "./Help.svelte";
  import PerVerdict from "./PerVerdict.svelte";
  import Freelance from "./Freelance.svelte";
  import PassiveIncome from "./PassiveIncome.svelte";
  import Salary from "./Salary.svelte";
  import TaxCard from "./TaxCard.svelte";
  import { money0 } from "./format";
  import { go, nav, openFreelance, openPayslipForm } from "./nav.svelte";

  let {
    scope,
    persons = [],
    version = 0,
    onChanged,
  }: { scope: Scope; persons?: Person[]; version?: number; onChanged: () => void } = $props();

  let tax = $state<TaxEstimate | null>(null);
  let ind = $state<Indicators | null>(null);
  let per = $state<PerAdvice | null>(null);
  let error = $state("");
  let bump = $state(0);
  let declGain = $state(0);
  // During the tax-return season (April to June), the guide moves to the top of the page.
  const season = (() => { const m = new Date().getMonth() + 1; return m >= 4 && m <= 6; })();

  $effect(() => {
    if (nav.incomeTab !== "impot") return;
    void version;
    void bump;
    const s = JSON.parse(JSON.stringify(scope)) as Scope;
    Promise.all([api.householdTax(s), api.financeIndicators(s), api.perVerdict(s)])
      .then(([t, i, p]) => {
        tax = t;
        ind = i;
        per = p;
        error = "";
      })
      .catch((e) => (error = errorMessage(e)));
  });

  const nameOf = (id: number | null) => (id === null ? "" : (persons.find((x) => x.id === id)?.name ?? "?"));
</script>

<div class="wrap">
  {#if nav.incomeTab === "salaire"}
    <Salary {scope} {persons} {version} {onChanged} />
  {:else if nav.incomeTab === "factures"}
    <Freelance {scope} {persons} {version} {onChanged} />
  {:else if nav.incomeTab === "patrimoine"}
    <PassiveIncome {scope} {version} />
  {:else}
    {#if error}<p class="error">{error}</p>{/if}
    {#if season}<DeclarationGuide {scope} version={version + bump} bind:gain={declGain} />{/if}
    <section class="grid2">
      <TaxCard {tax} declarationGain={declGain} onChanged={() => { bump++; onChanged(); }} />
      {#if ind}
        <div class="card per" id="per-card">
          <h3>Plafond PER : ce que tu peux encore déduire</h3>
          <!-- A deceased person keeps no ceiling to use. -->
          {#each ind.ceilings.per.filter((c) => !persons.find((x) => x.id === c.person_id)?.death_date) as p}
            <div class="line">
              <p class="small">{persons.length > 1 && p.person_id !== null ? `${nameOf(p.person_id)} : ` : ""}plafond de <b class="num">{money0(p.ceiling_cents)}</b>{#if p.paid_this_year_cents}, dont <b class="num">{money0(p.paid_this_year_cents)}</b> déjà versés cette année{/if}.
                <Help label="D'où vient ce plafond" entry={{ title: "D'où vient ce plafond", source: "per", text: tax?.from_notice && tax.per_room_cents != null && tax.per_room_year === new Date().getFullYear()
                  ? `Estimation d'après tes revenus de l'an dernier. Ton avis d'impôt donne le montant exact pour le foyer, plafonds non utilisés des années passées compris : ${money0(tax.per_room_cents)}. C'est lui que Thunes retient pour le calcul ci-dessous.`
                  : p.from_invoices
                    ? `De ton revenu d'indépendant d'après tes factures (${money0(p.professional_income_cents)} par an${p.from_payslips ? ", salaires compris" : ""}, après abattement micro). Au réel, le plafond Madelin peut être plus élevé. Le montant exact figure sur ton avis d'impôt.`
                    : p.from_payslips
                      ? `Du net imposable de tes bulletins de paie (${money0(p.professional_income_cents)} par an), abattement de 10 % déduit. À retrancher toi-même : les cotisations à un PER obligatoire (ancien « article 83 ») et les jours de compte épargne-temps versés sur un plan retraite. Le montant exact figure sur ton avis d'impôt, avec les plafonds non utilisés des années passées.`
                      : p.professional_income_cents === 0 ? `Sans revenu d'activité, le plafond est de ${money0(p.floor_cents)} par an. Un couple marié ou pacsé peut mettre ses deux plafonds en commun.`
                      : `Estimation : 10 % de tes revenus d'activité remontés du net versé au net imposable (au moins ${money0(p.floor_cents)}). Le montant exact figure sur ton avis d'impôt, avec les plafonds non utilisés des années passées.` }} />
                Reste <b class="num big">{money0(p.room_cents ?? p.ceiling_cents)}</b> déductibles avant le 31 décembre.</p>
              <!-- Where the ceiling comes from: in the « ? » (audit v19, R5); the action stays visible. -->
              {#if !tax?.from_notice && p.from_invoices}
                <p class="acts"><button class="bridge small" onclick={() => openFreelance()}>Voir mes factures</button></p>
              {:else if !tax?.from_notice && !p.from_payslips}
                <p class="acts"><button class="bridge small" onclick={() => openPayslipForm()}>Ajouter mes bulletins de paie</button></p>
              {/if}
            </div>
          {/each}
          {#if !ind.ceilings.per.length}<p class="muted small">Aucun revenu d'activité connu : renseigne ton salaire ou tes factures pour estimer ton plafond.</p>{/if}
          {#if per}
            <PerVerdict p={per} compact brief />
            <p class="acts small"><button class="bridge plain" onclick={() => go("objectifs", "plan")}>Comparer avec un PEA ou une assurance vie</button>
              <button class="bridge plain" onclick={() => document.getElementById("decl-per")?.scrollIntoView({ behavior: "smooth", block: "center" })}>La case de ta déclaration</button></p>
          {:else}
            <p class="muted small">Un versement sur un PER se déduit de ton revenu imposable. Pour savoir s'il est intéressant pour toi, Thunes a besoin de ton impôt : saisis ton avis ou tes revenus.</p>
          {/if}
        </div>
      {/if}
    </section>
    {#if !season}<DeclarationGuide {scope} version={version + bump} bind:gain={declGain} />{/if}
  {/if}
</div>

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .grid2 { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(340px, 100%), 1fr)); gap: 16px; align-items: start; }
  .card { display: flex; flex-direction: column; gap: 8px; }
  .line { display: flex; flex-direction: column; gap: 4px; padding-bottom: 8px; border-bottom: 1px solid var(--border); }
  .line:last-of-type { border-bottom: none; }
  .acts { display: flex; gap: 12px; flex-wrap: wrap; }
  h3 { font-size: 15px; margin: 0; }
  p { margin: 0; }
  .big { font-size: 15px; }
  .num { font-variant-numeric: tabular-nums; }
  .small { font-size: 12.5px; }
  .muted { color: var(--text-secondary); }
  .error { color: var(--bad); }
  .bridge.plain { font-size: inherit; }
</style>
