<script lang="ts">
  import Help from "./Help.svelte";
  // Goals: financial independence, projection scenarios, caps and
  // tax advantages. Everything forward-looking, in one place.
  import { api, errorMessage, type FinanceProfile, type Indicators, type Person, type Scope } from "./api";
  import { HYPOTHESIS_HELP } from "./help";
  import { patchProfile } from "./profile";
  import Projections from "./Projections.svelte";
  import Retirement from "./Retirement.svelte";
  import SavingsPlan from "./SavingsPlan.svelte";
  import Projects from "./Projects.svelte";
  import { KIND_LABELS, amountField, date, decimalField, money0, parseAmount, parseDecimal } from "./format";
  import { go, nav, openAccount, openRetirement, openTax } from "./nav.svelte";

  let {
    scope,
    persons = [],
    version = 0,
    part = "plan",
  }: { scope: Scope; persons?: Person[]; version?: number; part?: "plan" | "projections" | "retraite" | "plafonds" } = $props();

  let ind = $state<Indicators | null>(null);
  let error = $state("");
  /** A modified project changes the savings plan and the emergency fund. */
  let bump = $state(0);
  /** Caps card: expanded when arriving through a « plafonds » bridge link. */
  let foldOpen = $state(false);
  $effect(() => {
    if (part === "plafonds" && nav.anchor === "plafonds" && ind) {
      nav.anchor = null;
      foldOpen = true;
      setTimeout(() => document.getElementById("plafonds")?.scrollIntoView({ behavior: "smooth", block: "start" }), 50);
    }
  });

  $effect(() => {
    void version;
    void bump;
    const s = JSON.parse(JSON.stringify(scope)) as Scope;
    api.financeIndicators(s).then((x) => { ind = x; error = ""; }).catch((e) => (error = errorMessage(e)));
    if (part === "plan") api.financeProfile().then((p) => (profile = p)).catch(() => {});
  });

  /** Financial independence assumptions: set here, where they change the result. */
  let profile = $state<FinanceProfile | null>(null);
  let hypOpen = $state(false);
  async function patch(p: Partial<FinanceProfile>) {
    try {
      profile = await patchProfile(p);
      bump++;
    } catch (e) {
      error = errorMessage(e);
    }
  }
  // Arriving via « hypothèses » (Preferences, old routes): the collapsible opens.
  $effect(() => {
    if (part === "plan" && nav.anchor === "hypotheses" && ind) {
      nav.anchor = null;
      hypOpen = true;
      setTimeout(() => document.getElementById("hypotheses")?.scrollIntoView?.({ behavior: "smooth", block: "center" }), 80);
    }
  });

  const pct = (x: number | null | undefined, digits = 0) =>
    x === null || x === undefined ? "—" : `${(x * 100).toLocaleString("fr-FR", { maximumFractionDigits: digits, minimumFractionDigits: digits })} %`;
  const yearsMonths = (m: number) => {
    const y = Math.floor(m / 12);
    const r = m % 12;
    return [y ? `${y} an${y > 1 ? "s" : ""}` : "", r ? `${r} mois` : ""].filter(Boolean).join(" et ") || "maintenant";
  };
</script>

<div class="wrap">
  {#if error}<p class="error">{error}</p>{/if}

  {#if part === "plan"}
    <!-- The answer to the page's question first: where to put your savings, in order. -->
    <SavingsPlan {scope} version={version + bump} onChanged={() => bump++} />
    <Projects {scope} {version} onChange={() => bump++} />
  {/if}

  {#if ind && part === "plan"}
    {@const f = ind.fire}
    {@const target = f.target_cents}
    <section class="card fire">
      <div class="card-head">
        <h3>Indépendance financière <Help topic="glossary.fire" /></h3>
        <span class="muted small">vivre de ton patrimoine, sans travailler</span>
      </div>
      <p class="lead">
        {#if (f.progress ?? 0) >= 1}
          <b>C'est atteint</b> : ton patrimoine peut couvrir tes dépenses selon la règle des {pct(f.withdrawal_rate, 1)}, avec une forte probabilité de tenir 30 ans.
        {:else if f.months_to_fire !== null && f.fire_date}
          Tu pourrais vivre de ton patrimoine vers <b>{date(f.fire_date)}</b>{f.fire_age ? `, à ${f.fire_age} ans` : ""}, dans {yearsMonths(f.months_to_fire)}.
        {:else}
          Au rythme actuel, ce n'est pas atteignable : il faut épargner chaque mois (importe tes relevés ou renseigne ton budget).
        {/if}
      </p>
      <div class="progress" title="{pct(f.progress)} de l'objectif"><i style:width="{Math.min(100, (f.progress ?? 0) * 100)}%"></i></div>
      <div class="stats">
        <div><span class="muted small">Patrimoine retenu</span><b class="num">{money0(f.assets_cents)}</b><span class="muted small">{pct(f.progress)} de l'objectif</span></div>
        <div><span class="muted small">Objectif{f.target_at_fire_cents !== null && f.fire_date ? ` en ${new Date(f.fire_date + "T00:00:00").getFullYear()}` : ""}</span><b class="num">{money0(target)}</b>
          <span class="muted small">{f.pension_monthly_cents !== null ? "retraite obligatoire comprise" : `dépenses ÷ ${pct(f.withdrawal_rate, 1)}`}</span></div>
        <div><span class="muted small">Revenu passif possible <Help topic="glossary.revenu_passif" /></span><b class="num">{money0(f.passive_income_monthly_cents)} / mois</b>
          <button class="bridge small" onclick={() => go("revenus", "patrimoine")}>Ce que tu touches déjà</button></div>
      </div>
      {#if (f.progress ?? 0) < 1 && f.months_to_fire !== null}
        <p class="muted small">En épargnant {money0(f.monthly_savings_cents)} par mois ({f.savings_source === "measured" ? "ton rythme mesuré" : "ton budget prévu"}{f.home_principal_monthly_cents ? `, sans les ${money0(f.home_principal_monthly_cents)} de crédit remboursé sur ta résidence principale, qui n'est pas comptée ici` : ""}) avec un rendement de
          {pct(f.expected_real_return, 1)} par an au-dessus de l'inflation, après frais.{f.months_saved_per_100 ? ` 100 € de plus par mois : ${f.months_saved_per_100} mois plus tôt.` : ""}</p>
      {/if}

      <details class="fold sub" id="hypotheses" bind:open={hypOpen}>
        <summary><span class="chev" aria-hidden="true">▸</span> Mes hypothèses <span class="muted small">règle des {pct(f.withdrawal_rate, 1)} · {money0(f.annual_spending_cents)} de dépenses par an{profile?.fire_include_main_residence ? " · résidence principale comptée" : ""}</span></summary>
        {#if profile}
          <div class="hyp">
            <label class="field">
              <span>Taux de retrait « sûr » <Help entry={HYPOTHESIS_HELP.withdrawal_rate} /></span>
              <div class="suffix"><input class="input num" inputmode="decimal" value={decimalField(profile.withdrawal_rate * 100)}
                onchange={(e) => { const v = parseDecimal(e.currentTarget.value); if (v !== null && v > 0 && v <= 10) patch({ withdrawal_rate: v / 100 }); else e.currentTarget.value = decimalField(profile!.withdrawal_rate * 100); }} /><em>%</em></div>
            </label>
            <label class="field">
              <span>Dépenses par an une fois libre <Help entry={HYPOTHESIS_HELP.fire_spending} /></span>
              <div class="suffix"><input class="input num" inputmode="decimal" placeholder="{amountField(Math.round(ind.fire.annual_spending_cents / 100) * 100)} (actuelles)"
                value={profile.fire_annual_spending_cents ? amountField(profile.fire_annual_spending_cents) : ""}
                onchange={(e) => { const raw = e.currentTarget.value.trim(); const c = raw ? parseAmount(raw) : null; if (raw && c === null) { e.currentTarget.setAttribute("aria-invalid", "true"); return; } e.currentTarget.removeAttribute("aria-invalid"); patch({ fire_annual_spending_cents: c && c > 0 ? c : null }); }} /><em>€</em></div>
              <small class="muted">Vide : tes dépenses {ind.expenses.source === "operations" ? "réelles" : "prévues"}.</small>
            </label>
            <label class="field">
              <span>Épargne mensuelle prise en compte <Help entry={HYPOTHESIS_HELP.savings_source} /></span>
              <select class="input" value={profile.savings_source} onchange={(e) => patch({ savings_source: e.currentTarget.value as FinanceProfile["savings_source"] })}>
                <option value="auto">Automatique</option>
                <option value="declared">Celle de mon budget prévu</option>
                <option value="measured">Mesurée sur mon patrimoine</option>
              </select>
            </label>
            <label class="check">
              <input type="checkbox" checked={profile.fire_include_main_residence} onchange={(e) => patch({ fire_include_main_residence: e.currentTarget.checked })} />
              Compter ma résidence principale <Help entry={HYPOTHESIS_HELP.main_residence} />
            </label>
          </div>
          <p class="muted small">L'inflation et les rendements se règlent dans <button class="link" onclick={() => go("objectifs", "projections")}>Projections</button>.</p>
        {/if}
      </details>

      <details class="fold sub">
        <summary><span class="chev" aria-hidden="true">▸</span> Détail du calcul</summary>
        {#if f.pension_monthly_cents !== null}
          <p class="small">Retraite obligatoire <Help topic="glossary.fire_retraite" /> : <b>{money0(f.pension_monthly_cents)} nets par mois</b>{f.pension_start ? ` à partir de ${date(f.pension_start)}` : ""} en travaillant jusque-là.
            Ton patrimoine n'a qu'à couvrir tes dépenses jusqu'au départ, puis ce que la pension ne couvre pas.
            {#if f.pension_at_fire_monthly_cents !== null && f.fire_date}
              En arrêtant de travailler vers {date(f.fire_date)}, tu valides moins de trimestres : pension estimée à {money0(f.pension_at_fire_monthly_cents)} par mois, d'où l'objectif de {money0(target)}.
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
      </details>
    </section>
  {/if}

  {#if part === "projections"}
    {#key JSON.stringify(scope)}
      <Projections fireTarget={ind?.fire.target_cents ?? null} spendingCents={ind?.fire.annual_spending_cents ?? null}
        withdrawalRate={ind?.fire.withdrawal_rate ?? 0.04} {version} />
    {/key}
  {/if}

  {#if part === "retraite"}<Retirement {scope} {version} />{/if}


  {#if part === "plafonds" && ind && (ind.ceilings.accounts.length || ind.ceilings.maturities.length || ind.ceilings.per.length)}
    <!-- Card from Patrimoine › Mes comptes: what can still be deposited, and when an investment becomes advantageous. -->
    <details class="fold" id="plafonds" bind:open={foldOpen}>
      <summary><h3><span class="chev" aria-hidden="true">▸</span> Échéances et plafond PER</h3><span class="muted small">Quand ton PEA et tes assurances vie deviennent avantageux.</span></summary>
    <section class="grid">
      <div class="card">
        <h3>Avantages fiscaux à l'ancienneté</h3>
        <table>
          <tbody>
            {#each ind.ceilings.maturities as m}
              <tr><td>{m.name}<div class="muted small">{KIND_LABELS[m.kind]} · {m.kind === "assurance_vie" ? "8 ans" : "5 ans"}</div></td>
                <td class="right">{#if m.matures_on}{m.mature ? "✓ atteint" : `${m.opened_estimated ? "au plus tard le " : ""}${date(m.matures_on)}`}{#if m.opened_estimated}<div><button class="bridge small" title="Calculé depuis la première valeur connue ; la date d'ouverture réelle peut être plus ancienne" onclick={() => openAccount(m.account_id, "opened")}>Préciser la date d'ouverture</button></div>{/if}{:else}<button class="bridge" onclick={() => openAccount(m.account_id, "opened")}>Indiquer la date d'ouverture</button>{/if}</td></tr>
            {/each}
            {#each ind.ceilings.life_insurance as w}
              <tr class="sub"><td colspan="2" class="muted small">{w.accounts.length > 1 || ind.ceilings.life_insurance.length > 1 ? `${w.accounts.join(", ")} : retrait` : "Retrait"} possible de <b class="num">{money0(w.withdrawal_cents)}</b> cette année sans impôt sur le revenu, dont {money0(w.gains_cents)} de gains{w.accounts.length > 1 ? ", tous contrats réunis" : ""}{w.joint ? " (abattement commun à ton couple)" : ""}. Les prélèvements sociaux restent dus. <Help topic="glossary.purge_av" /></td></tr>
            {/each}
            {#if ind.ceilings.maturities.length === 0}<tr><td class="muted">Ni assurance vie ni PEA.</td></tr>{/if}
          </tbody>
        </table>
        {#if ind.ceilings.per.length}<p class="small">Plafond de déduction PER : <button class="bridge plain" onclick={openTax}>{ind.ceilings.per.length > 1 ? "un par personne, " : ""}{money0(ind.ceilings.per.reduce((n, p) => n + (p.room_cents ?? p.ceiling_cents), 0))} encore déductibles cette année</button></p>{/if}
      </div>
    </section>
    </details>
  {/if}
</div>

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .card { display: flex; flex-direction: column; gap: 8px; }
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; flex-wrap: wrap; }
  h3 { font-size: 15px; margin: 0; }
  p { margin: 0; }
  .lead { line-height: 1.6; }
  .stats { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(160px, 100%), 1fr)); gap: 12px; }
  .stats div { display: flex; flex-direction: column; gap: 2px; }
  .stats b { font-size: 17px; }
  .progress { height: 10px; background: var(--surface-3); border-radius: 5px; overflow: hidden; }
  .progress i { display: block; height: 100%; background: var(--accent); border-radius: 5px; }
  .fold { display: flex; flex-direction: column; gap: 12px; }
  .fold summary { cursor: pointer; display: flex; flex-direction: column; gap: 2px; padding: 4px 0; }
  .fold summary h3 { display: inline; }
  .fold summary { list-style: none; }
  .fold summary::-webkit-details-marker { display: none; }
  .chev { display: inline-block; font-size: 12px; color: var(--text-secondary); transition: transform 0.15s; }
  .fold[open] .chev { transform: rotate(90deg); }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(340px, 100%), 1fr)); gap: 16px; align-items: start; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  td { padding: 8px; border-bottom: 1px solid var(--border); }
  tr:last-child td { border-bottom: none; }
  .right { text-align: right; }
  .num { font-variant-numeric: tabular-nums; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .error { color: var(--bad); }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; }
  .fold.sub { border-top: 1px solid var(--border); padding-top: 8px; gap: 10px; }
  .fold.sub summary { flex-direction: row; gap: 8px; align-items: baseline; font-size: 13px; font-weight: 600; flex-wrap: wrap; }
  .fold.sub summary .muted { font-weight: 400; }
  .hyp { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(220px, 100%), 1fr)); gap: 12px; align-items: start; }
  .field { display: flex; flex-direction: column; gap: 4px; font-size: 13px; }
  .suffix { position: relative; }
  .suffix em { position: absolute; right: 12px; top: 50%; transform: translateY(-50%); font-style: normal; color: var(--text-muted); pointer-events: none; font-size: 12px; }
  .suffix .input { width: 100%; padding-right: 28px; text-align: right; }
  .stats .bridge { align-self: flex-start; }
  .check { display: inline-flex; gap: 8px; align-items: center; font-size: 13px; align-self: end; padding-bottom: 8px; }
  .bridge.plain { color: inherit; font-size: inherit; }
  .bridge.plain::after { content: ""; }
</style>
