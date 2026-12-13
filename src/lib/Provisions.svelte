<script lang="ts">
  // "Mes dépenses qui reviennent" (recurring expenses), in the Mes projets card: one envelope per
  // large infrequent expense (property tax, insurance…), which fills up each month
  // and empties on the due date. Single engine: thunes_core::projects (provisions).
  import { api, errorMessage, type Account, type Project, type ProjectsSummary, type ProvisionSchedule } from "./api";
  import { money0 } from "./format";
  import { go, nav, openAccount } from "./nav.svelte";
  import { takeResume } from "./drafts.svelte";
  import Help from "./Help.svelte";
  import { PROVISION_HELP } from "./help";
  import ProvisionForm from "./ProvisionForm.svelte";

  let { sum, accounts, onChange }: { sum: ProjectsSummary; accounts: Account[]; onChange: () => void } = $props();

  let editing = $state<{ project: Project | null; preset: { schedule?: ProvisionSchedule; name?: string; period?: number } | null } | null>(null);
  let error = $state("");
  let showDone = $state(false);

  $effect(() => {
    if (nav.intent === "new_provision") {
      nav.intent = null;
      editing = { project: null, preset: null };
    }
  });
  $effect(() => {
    const r = takeResume("provision");
    if (!r) return;
    const key = r.split(":")[1];
    if (key === "new") {
      editing = { project: null, preset: null };
      return;
    }
    const p = [...sum.provisions, ...sum.provisions_done].find((x) => x.project.id === Number(key))?.project;
    if (p) editing = { project: p, preset: null };
  });

  const PERIOD: Record<number, string> = { 1: "chaque mois", 2: "tous les 2 mois", 3: "chaque trimestre", 4: "tous les 4 mois", 6: "chaque semestre", 12: "chaque année", 24: "tous les 2 ans" };
  const dateFr = (iso: string) => {
    const [y, m, d] = iso.split("-").map(Number);
    return new Date(y, m - 1, d).toLocaleDateString("fr-FR", { day: "numeric", month: "long", year: "numeric" });
  };
  const daysUntil = (iso: string) => Math.round((new Date(iso + "T00:00:00").getTime() - new Date(new Date().toDateString()).getTime()) / 86_400_000);
  const when = (iso: string) => {
    const n = daysUntil(iso);
    return n <= 0 ? "aujourd'hui" : n === 1 ? "demain" : n < 45 ? `dans ${n} jours` : `dans ${Math.round(n / 30.4)} mois`;
  };

  async function stop(id: number, stopped: boolean) {
    try {
      await api.setProjectDone(id, stopped);
      onChange();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const EXAMPLES = [
    { name: "Taxe foncière", period: 12 },
    { name: "Assurance auto", period: 12 },
    { name: "Assurance habitation", period: 12 },
    { name: "Entretien de la chaudière", period: 12 },
  ];
</script>

<div class="provisions">
  <div class="head">
    <h4>Mes dépenses qui reviennent <Help entry={PROVISION_HELP.provisions} /></h4>
    {#if sum.provisions.length}
      <span class="muted small">{money0(sum.provisions_cents)} dans les enveloppes · {money0(sum.provisions_monthly_cents)} à mettre de côté par mois</span>
    {/if}
    <button class="btn" onclick={() => (editing = { project: null, preset: null })}>+ Dépense qui revient</button>
  </div>
  {#if error}<p class="error small">{error}</p>{/if}

  {#if !sum.provisions.length && !sum.suggestions.length}
    <p class="muted small">Taxe foncière, assurance payée à l'année, entretien de la chaudière : Thunes en met une part de côté chaque mois dans une enveloppe. Le jour du paiement, l'argent est là, et ce que tu peux dépenser au quotidien en tient compte.</p>
    <div class="examples">
      {#each EXAMPLES as e}<button class="chip" onclick={() => (editing = { project: null, preset: { name: e.name, period: e.period } })}>{e.name}</button>{/each}
    </div>
  {/if}

  {#if sum.suggestions.length}
    <div class="suggest-box">
      <p class="small">À mettre en enveloppe <Help entry={{ text: "Ces opérations permanentes reviennent rarement : une enveloppe évite qu'elles plombent le mois où elles tombent." }} /></p>
      {#each sum.suggestions as s (s.id)}
        <div class="row small">
          <span><b>{s.label}</b> · {money0(s.amount_cents)} {PERIOD[s.period_months] ?? ""}{s.next_due ? `, prochaine le ${dateFr(s.next_due)}` : ""}</span>
          <button class="bridge" onclick={() => (editing = { project: null, preset: { schedule: s } })}>Créer son enveloppe</button>
        </div>
      {/each}
    </div>
  {/if}

  {#if sum.provisions.length}
    <ul class="list">
      {#each sum.provisions as s (s.project.id)}
        <li>
          <div class="top">
            <button class="name" onclick={() => (editing = { project: s.project, preset: null })} title="Modifier">{s.project.name}</button>
            {#if s.state === "suspendue"}
              <span class="badge neutral">Suspendue</span>
            {:else if s.project.target_date}
              <span class="badge {daysUntil(s.project.target_date) < 31 ? 'soon' : 'neutral'}">Le {dateFr(s.project.target_date)}, {when(s.project.target_date)}</span>
            {/if}
            <span class="grow"></span>
            <span class="num" title="Contenu de l'enveloppe aujourd'hui / montant de l'échéance"><b>{money0(s.saved_cents)}</b> <span class="muted">/ {money0(s.project.target_cents)}</span></span>
          </div>
          <div class="progress" role="progressbar" aria-label="Enveloppe {s.project.name}" aria-valuenow={Math.round(s.progress * 100)} aria-valuemin={0} aria-valuemax={100}><i class:full={s.progress >= 0.999} style:width="{Math.round(s.progress * 100)}%"></i></div>
          <div class="facts small">
            {#if s.planned_monthly_cents > 0}<span><b>{money0(s.planned_monthly_cents)}</b> par mois</span>{/if}
            <span>{money0(s.project.target_cents)} {PERIOD[s.project.period_months ?? 12] ?? ""}</span>
            {#if s.project.standing_id}<button class="bridge" onclick={() => go("budget", "permanentes")}>opération permanente</button>{/if}
            {#if s.account_name && s.project.account_id}
              <button class="bridge" onclick={() => openAccount(s.project.account_id!)}>attend sur {s.account_name}</button>
            {:else}
              <span>attend sur tes comptes courants</span>
            {/if}
          </div>
          {#each s.notes.filter((n) => n.level === "warning") as n}<p class="small field-warn">{n.text}</p>{/each}
          <details class="more"><summary>Où garder cette enveloppe ?</summary>
            {#each s.notes.filter((n) => n.level !== "warning") as n}<p class="small muted">{n.text}</p>{/each}
            <p class="small muted">{s.placement}</p>
          </details>
          <div class="actions"><button class="bridge" onclick={() => stop(s.project.id, true)}>Je ne la paie plus</button></div>
        </li>
      {/each}
    </ul>
    <button class="bridge start" onclick={() => go("budget", "flux")}>Ce que tu peux vraiment dépenser, enveloppes déduites</button>
  {/if}

  {#if sum.provisions_done.length}
    <button class="link small" onclick={() => (showDone = !showDone)}>{showDone ? "Masquer" : "Voir"} les dépenses arrêtées ({sum.provisions_done.length})</button>
    {#if showDone}
      <ul class="list done">
        {#each sum.provisions_done as s (s.project.id)}
          <li class="row small"><span>{s.project.name} · {money0(s.project.target_cents)}</span>
            <button class="link small" onclick={() => stop(s.project.id, false)}>Reprendre</button></li>
        {/each}
      </ul>
    {/if}
  {/if}
</div>

{#if editing}
  <ProvisionForm project={editing.project} preset={editing.preset} {accounts} schedules={sum.suggestions}
    onSaved={() => { editing = null; onChange(); }} onClose={() => (editing = null)} />
{/if}

<style>
  .provisions { display: flex; flex-direction: column; gap: 10px; border-top: 1px solid var(--border); padding-top: 14px; margin-top: 4px; }
  .head { display: flex; align-items: baseline; gap: 12px; flex-wrap: wrap; }
  h4 { font-size: 14px; margin: 0 auto 0 0; display: flex; align-items: center; gap: 6px; }
  p { margin: 0; }
  .examples { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip { border: 1px solid var(--border); background: var(--surface-2); color: var(--text-primary); border-radius: 999px; padding: 4px 12px; font: inherit; font-size: 13px; cursor: pointer; }
  .chip:hover { border-color: var(--accent); }
  .suggest-box { display: flex; flex-direction: column; gap: 6px; padding: 10px 12px; border-radius: 8px; background: var(--surface-2); }
  .list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 14px; }
  .list > li { display: flex; flex-direction: column; gap: 6px; }
  .top { display: flex; align-items: baseline; gap: 8px; flex-wrap: wrap; }
  .name { border: 0; background: none; padding: 0; font: inherit; font-weight: 600; color: var(--text-primary); cursor: pointer; text-align: left; }
  .name:hover { text-decoration: underline; }
  .grow { flex: 1; }
  .badge { font-size: 12px; padding: 1px 8px; border-radius: 999px; }
  .badge.neutral { color: var(--text-secondary); background: var(--surface-3); }
  .badge.soon { color: var(--warn); background: color-mix(in srgb, var(--warn) 14%, transparent); }
  .progress { height: 8px; background: var(--surface-3); border-radius: 4px; overflow: hidden; }
  .progress i { display: block; height: 100%; background: var(--accent); border-radius: 4px; }
  .progress i.full { background: var(--good); }
  .facts { display: flex; flex-wrap: wrap; gap: 4px 16px; color: var(--text-secondary); align-items: baseline; }
  .facts b { color: var(--text-primary); }
  .actions { display: flex; gap: 12px; }
  .bridge.start { align-self: flex-start; }
  details summary { cursor: pointer; color: var(--link); }
  details { line-height: 1.5; }
  .row { display: flex; justify-content: space-between; gap: 8px; align-items: baseline; }
  .done li { color: var(--text-secondary); }
  .num { font-variant-numeric: tabular-nums; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .error { color: var(--bad); }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; align-self: flex-start; }
</style>
