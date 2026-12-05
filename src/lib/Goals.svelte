<script lang="ts">
  import Help from "./Help.svelte";
  // Objectifs : indépendance financière, scénarios de projection, plafonds et
  // avantages fiscaux. Tout ce qui regarde vers l'avenir, au même endroit.
  import { api, errorMessage, type Indicators, type Person, type Scope } from "./api";
  import Projections from "./Projections.svelte";
  import Retirement from "./Retirement.svelte";
  import SavingsPlan from "./SavingsPlan.svelte";
  import Projects from "./Projects.svelte";
  import { KIND_LABELS, date, money0, moneyCompact } from "./format";
  import { go, openAccount, openFreelance, openPayslipForm, openRetirement, openTaxNotice } from "./nav.svelte";
  import { pagePath } from "./pages";

  let {
    scope,
    persons = [],
    version = 0,
    part = "plan",
  }: { scope: Scope; persons?: Person[]; version?: number; part?: "plan" | "projections" | "retraite" | "plafonds" } = $props();

  let ind = $state<Indicators | null>(null);
  let error = $state("");
  /** Un projet modifié change le plan d'épargne et l'épargne de précaution. */
  let bump = $state(0);

  $effect(() => {
    void version;
    void bump;
    const s = JSON.parse(JSON.stringify(scope)) as Scope;
    api.financeIndicators(s).then((x) => { ind = x; error = ""; }).catch((e) => (error = errorMessage(e)));
  });

  const pct = (x: number | null | undefined, digits = 0) =>
    x === null || x === undefined ? "—" : `${(x * 100).toLocaleString("fr-FR", { maximumFractionDigits: digits, minimumFractionDigits: digits })} %`;
  const months = (x: number | null | undefined) =>
    x === null || x === undefined ? "—" : `${x.toLocaleString("fr-FR", { maximumFractionDigits: 1 })} mois`;
  const yearsMonths = (m: number) => {
    const y = Math.floor(m / 12);
    const r = m % 12;
    return [y ? `${y} an${y > 1 ? "s" : ""}` : "", r ? `${r} mois` : ""].filter(Boolean).join(" et ") || "maintenant";
  };
</script>

<div class="wrap">
  {#if error}<p class="error">{error}</p>{/if}

  {#if part === "plan"}<Projects {scope} {version} onChange={() => bump++} />{/if}

  {#if ind && part === "plan"}
    {@const f = ind.fire}
    <section class="card fire">
      <div class="card-head">
        <h3>Indépendance financière <Help topic="glossary.fire" /></h3>
        <span class="muted small">objectif = dépenses annuelles ÷ {pct(f.withdrawal_rate, 1)} ·
          <button class="link" onclick={() => go("reglages", "hypotheses")}>hypothèses</button></span>
      </div>
      <div class="progress"><i style:width="{Math.min(100, (f.progress ?? 0) * 100)}%"></i></div>
      <div class="stats">
        <div><span class="muted small">Patrimoine retenu</span><b class="num">{money0(f.assets_cents)}</b></div>
        <div><span class="muted small">Objectif{f.pension_monthly_cents !== null ? " (retraites comprises)" : ""}</span><b class="num">{money0(f.target_cents)}</b>
          {#if f.pension_monthly_cents !== null && f.target_without_pension_cents !== f.target_cents}<span class="muted small">{money0(f.target_without_pension_cents)} sans elles</span>{/if}</div>
        <div><span class="muted small">Dépenses annuelles {ind.expenses.source === "operations" ? "réelles" : "prévues"}</span><b class="num">{money0(f.annual_spending_cents)}</b></div>
        <div><span class="muted small">Revenu passif possible <Help topic="glossary.revenu_passif" /></span><b class="num">{money0(f.passive_income_monthly_cents)} / mois</b>
          <button class="bridge small" onclick={() => go("budget", "passifs")}>Ce que tu touches déjà</button></div>
      </div>
      <p class="lead">
        {#if (f.progress ?? 0) >= 1}
          Tu as atteint l'indépendance financière : ton patrimoine peut couvrir tes dépenses indéfiniment selon cette règle.
        {:else if f.months_to_fire !== null && f.fire_date}
          En épargnant <b>{money0(f.monthly_savings_cents)}</b> par mois ({f.savings_source === "measured" ? "ton rythme mesuré" : "ton budget prévu"}) avec un rendement réel de
          <b>{pct(f.expected_real_return, 1)}</b> après frais, tu l'atteins dans <b>{yearsMonths(f.months_to_fire)}</b>, vers <b>{date(f.fire_date)}</b>{f.fire_age ? `, à ${f.fire_age} ans` : ""}.
          {#if f.months_saved_per_100}100 € de plus par mois t'y amèneraient {f.months_saved_per_100} mois plus tôt.{/if}
        {:else}
          Au rythme actuel, l'objectif n'est pas atteignable : il faut une épargne mensuelle positive (connecte ta banque ou renseigne ton budget).
        {/if}
      </p>
      {#if f.pension_monthly_cents !== null}
        <p class="small">Retraite obligatoire <Help topic="glossary.fire_retraite" /> : <b>{money0(f.pension_monthly_cents)} nets par mois</b>{f.pension_start ? ` à partir de ${date(f.pension_start)}` : ""} en travaillant jusque-là.
          Ton patrimoine n'a qu'à couvrir tes dépenses jusqu'au départ, puis ce que la pension ne couvre pas.
          {#if f.target_at_fire_cents !== null && f.pension_at_fire_monthly_cents !== null && f.fire_date}
            En arrêtant de travailler vers {date(f.fire_date)}, tu valides moins de trimestres : pension estimée à {money0(f.pension_at_fire_monthly_cents)}, objectif {money0(f.target_at_fire_cents)} à cette date.
          {/if}
          <button class="bridge" onclick={() => go("objectifs", "retraite")}>Voir ma retraite</button></p>
      {:else}
        <p class="muted small">Ta retraite obligatoire n'est pas comptée : <button class="bridge" onclick={() => openRetirement("import")}>importe ton relevé de carrière</button> pour réduire l'objectif d'autant.</p>
      {/if}
      {#if f.coast_target_cents}
        <p class="muted small">« Coast FIRE » <Help topic="glossary.coast" /> : avec {money0(f.coast_target_cents)} placés aujourd'hui, sans plus rien verser, tu atteindrais l'objectif à {f.coast_age ?? 64} ans.
          {f.assets_cents >= f.coast_target_cents ? "C'est déjà le cas." : `Il manque ${money0(f.coast_target_cents - f.assets_cents)}.`}</p>
      {/if}
      <p class="muted small">Pour un calcul avec la fiscalité, les plafonds et l'aléa des marchés, choisis cet objectif dans un scénario de
        <button class="link" onclick={() => go("objectifs", "projections")}>Projections</button>.</p>
    </section>

    <section class="kpis">
      <div class="card kpi"><span class="muted small">Autonomie avec tout le financier</span><b class="num">{ind.runway.financial_months !== null ? yearsMonths(Math.round(ind.runway.financial_months)) : "—"}</b><span class="muted small">en ne gardant que les dépenses contraintes</span></div>
      {#if ind.debt.borrowing_capacity_25y_cents !== null}
        <div class="card kpi"><span class="muted small">Capacité d'emprunt (25 ans)</span><b class="num">{moneyCompact(ind.debt.borrowing_capacity_25y_cents)}</b>
          <span class="muted small">{money0(ind.debt.extra_capacity_monthly_cents ?? 0)} / mois de marge à {pct(ind.debt.assumed_rate, 1)}, assurance comprise, hors apport et frais de notaire</span></div>
      {/if}
      {#if ind.peers}
        <div class="card kpi"><span class="muted small">Face aux ménages de {ind.peers.bracket}</span><b class="num">{pct(ind.peers.ratio)}</b>
          <span class="muted small">de la médiane Insee ({moneyCompact(ind.peers.median_gross_cents)} brut)</span></div>
      {/if}
    </section>
  {/if}

  {#if part === "projections"}
    {#key JSON.stringify(scope)}
      <Projections fireTarget={ind?.fire.target_cents ?? null} spendingCents={ind?.fire.annual_spending_cents ?? null}
        withdrawalRate={ind?.fire.withdrawal_rate ?? 0.04} {version} />
    {/key}
  {/if}

  {#if part === "retraite"}<Retirement {scope} {version} />{/if}

  {#if part === "plan"}<SavingsPlan {scope} version={version + bump} />{/if}

  {#if part === "plafonds" && ind && !(ind.ceilings.accounts.length || ind.ceilings.maturities.length || ind.ceilings.per.length)}
    <p class="card muted">Ni livret, ni PEA, ni assurance vie, ni PER dans ce périmètre : aucun plafond ni échéance à suivre.</p>
  {/if}
  {#if part === "plafonds" && ind && (ind.ceilings.accounts.length || ind.ceilings.maturities.length || ind.ceilings.per.length)}
    <section class="grid">
      <div class="card">
        <h3>Plafonds de versement</h3>
        {#each ind.ceilings.accounts as c}
          <div class="ceil">
            <div class="row-between"><span><button class="bridge plain" onclick={() => openAccount(c.account_id)}>{c.name}</button>{#if c.name !== KIND_LABELS[c.kind]} <span class="muted small">{KIND_LABELS[c.kind]}</span>{/if}</span>
              <span class="num small">{money0(c.used_cents)} / {money0(c.limit_cents)}</span></div>
            <div class="progress thin"><i class:full={c.fill >= 0.999} style:width="{Math.min(100, c.fill * 100)}%"></i></div>
            <div class="muted small">{c.room_cents > 0 ? `encore ${money0(c.room_cents)} de versements possibles` : c.from_invested ? "plafond atteint" : "plafond atteint avec les intérêts : plus de versement possible, les intérêts continuent de courir"}{c.from_invested || c.room_cents <= 0 ? "" : " · d'après la valeur (intérêts compris)"}</div>
          </div>
        {/each}
        {#if ind.ceilings.accounts.length === 0}<p class="muted small">Aucun livret ni PEA dans le périmètre.</p>{/if}
        {#each ind.ceilings.per as p}
          <p class="small">Plafond de déduction PER{persons.length > 1 && p.person_id !== null ? ` de ${persons.find((x) => x.id === p.person_id)?.name ?? "?"}` : ""} : <b class="num">{money0(p.ceiling_cents)}</b>{#if p.paid_this_year_cents} <span class="muted">· {money0(p.paid_this_year_cents)} déjà versés cette année, reste <b class="num">{money0(p.room_cents ?? 0)}</b></span>{/if}
            {#if p.from_invoices}
              <span class="muted">Calculé sur ton revenu d'indépendant d'après tes factures ({money0(p.professional_income_cents)} par an{p.from_payslips ? ", salaires compris" : ""}, après abattement micro). Au réel, le plafond Madelin peut être plus élevé : il est indiqué dans Revenus › Indépendant. Le montant exact figure sur ton avis d'impôt.</span>
              <button class="bridge small" onclick={() => openFreelance()}>Voir mes factures</button>
            {:else if p.from_payslips}
              <span class="muted">Calculé sur le net imposable de tes bulletins de paie ({money0(p.professional_income_cents)} par an), abattement de 10 % déduit. Le montant exact figure sur ton avis d'impôt (rubrique « plafond épargne retraite »), avec les plafonds non utilisés des années passées (reportables 5 ans à partir de ceux de 2026).</span>
              <button class="bridge small" onclick={() => openTaxNotice()}>Saisir mon avis d'impôt</button>
            {:else}
              <span class="muted">Estimation : 10 % de tes revenus d'activité, remontés du net versé au net imposable. Le montant exact figure sur ton avis d'impôt (rubrique « plafond épargne retraite »), avec les plafonds non utilisés des années passées.</span>
              <button class="bridge small" onclick={() => openPayslipForm()}>Le calculer depuis mes bulletins de paie</button>
            {/if}</p>
        {/each}
      </div>
      <div class="card">
        <h3>Avantages fiscaux à l'ancienneté</h3>
        <table>
          <tbody>
            {#each ind.ceilings.maturities as m}
              <tr><td>{m.name}<div class="muted small">{KIND_LABELS[m.kind]} · {m.kind === "assurance_vie" ? "8 ans" : "5 ans"}</div></td>
                <td class="right">{#if m.matures_on}{m.mature ? "✓ atteint" : `${m.opened_estimated ? "au plus tard le " : ""}${date(m.matures_on)}`}{#if m.opened_estimated}<div><button class="bridge small" title="Calculé depuis la première valeur connue ; la date d'ouverture réelle peut être plus ancienne" onclick={() => openAccount(m.account_id, "opened")}>Préciser la date d'ouverture</button></div>{/if}{:else}<button class="bridge" onclick={() => openAccount(m.account_id, "opened")}>Indiquer la date d'ouverture</button>{/if}</td></tr>
              {#if m.tax_free_withdrawal_cents}
                <tr class="sub"><td colspan="2" class="muted small">Tu peux retirer jusqu'à <b class="num">{money0(m.tax_free_withdrawal_cents)}</b> cette année sans impôt sur le revenu (le double pour un couple marié ou pacsé) ; seuls les prélèvements sociaux de 17,2 % s'appliquent à la part de gains. <Help topic="glossary.purge_av" /></td></tr>
              {/if}
            {/each}
            {#if ind.ceilings.maturities.length === 0}<tr><td class="muted">Ni assurance vie ni PEA.</td></tr>{/if}
          </tbody>
        </table>
      </div>
    </section>
  {/if}
</div>

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .card { display: flex; flex-direction: column; gap: 8px; }
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; flex-wrap: wrap; }
  h3 { font-size: 15px; margin: 0; }
  p { margin: 0; }
  .lead { line-height: 1.6; }
  .stats { display: grid; grid-template-columns: repeat(auto-fit, minmax(160px, 1fr)); gap: 12px; }
  .stats div { display: flex; flex-direction: column; gap: 2px; }
  .stats b { font-size: 17px; }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 12px; }
  .kpi { gap: 4px; }
  .kpi b { font-size: 22px; }
  .progress { height: 10px; background: var(--surface-3); border-radius: 5px; overflow: hidden; }
  .progress.thin { height: 6px; margin: 4px 0; }
  .progress i { display: block; height: 100%; background: var(--accent); border-radius: 5px; }
  .progress i.full { background: var(--good); }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(340px, 1fr)); gap: 16px; align-items: start; }
  .ceil { margin-bottom: 10px; }
  .row-between { display: flex; justify-content: space-between; gap: 8px; font-size: 13px; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  td { padding: 8px; border-bottom: 1px solid var(--border); }
  tr:last-child td { border-bottom: none; }
  .right { text-align: right; }
  .num { font-variant-numeric: tabular-nums; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .error { color: var(--bad); }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; }
  .bridge.plain { color: inherit; font-size: inherit; }
  .bridge.plain::after { content: ""; }
</style>
