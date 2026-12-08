<script lang="ts">
  // Transmission › "Succession hors assurance vie" (estate outside life insurance): what each heir
  // would receive and pay if the death occurred today. Same net estate as the one
  // that places life insurance (art. 757 B) in the tax scale: a single source.
  import { api, errorMessage, type SuccessionEstimate, type Union } from "./api";
  import Avatar from "./Avatar.svelte";
  import Help from "./Help.svelte";
  import UnionNotice from "./UnionNotice.svelte";
  import { SUCCESSION_HELP } from "./help";
  import { money0, shareOf } from "./format";
  import { personById } from "./scope.svelte";

  let { refreshKey = 0 }: { refreshKey?: number } = $props();
  let pacsed = $state(false);
  let union = $state<Union | null | undefined>(undefined);
  let list = $state<SuccessionEstimate[]>([]);
  let error = $state("");

  $effect(() => {
    void refreshKey;
    api.successionReport().then((r) => { list = r; error = ""; }).catch((e) => (error = errorMessage(e)));
    api.coupleUnion().then((u) => { union = u; pacsed = u === "pacse"; }).catch(() => {});
  });
  const frac = (f: number) => (Math.abs(f - 0.25) < 1e-6 ? "1/4" : Math.abs(f - 1) < 1e-6 ? "tout" : shareOf(f));
</script>

{#if list.length}
  <section class="card succ" aria-labelledby="succ-title">
    <div>
      <h3 id="succ-title">Succession hors assurance vie : au décès</h3>
      <p class="muted small">Tes comptes et biens hors assurance vie, partagés entre tes héritiers légaux (sans testament), et les droits de succession si le décès survenait aujourd'hui.</p>
    </div>
    {#if error}<p class="error">{error}</p>{/if}
    {#if union !== undefined}<UnionNotice {union} consequence="En concubinage, ton conjoint n'hériterait de rien sans testament et paierait 60 % de droits sur ce qu'il recevrait par testament." />{/if}
    {#each list as s (s.deceased_id)}
      {@const p = personById(s.deceased_id)}
      {@const e = s.estate}
      <div class="who">
        <div class="head"><Avatar person={p} size={24} /><b>Au décès de {p?.name ?? "?"}</b>
          <span class="grow"></span><span class="muted small">droits{e.complete ? "" : " (au moins)"}</span><b class="num" class:down={s.duties_cents > 0}>{money0(s.duties_cents)}</b></div>
        <table class="calc">
          <tbody>
            <tr><td>Comptes et biens (sa part) <Help entry={SUCCESSION_HELP.gross} /></td><td class="num">{money0(e.gross_cents)}</td></tr>
            {#if e.main_home_allowance_cents}<tr><td>Abattement de 20 % sur la résidence principale <Help entry={SUCCESSION_HELP.main_home} /></td><td class="num">− {money0(e.main_home_allowance_cents)}</td></tr>{/if}
            {#if e.debts_cents}<tr><td>Dettes restant dues <Help entry={SUCCESSION_HELP.debts} /></td><td class="num">− {money0(e.debts_cents)}</td></tr>{/if}
            {#if e.funeral_cents}<tr><td>Frais d'obsèques (forfait) <Help entry={SUCCESSION_HELP.funeral} /></td><td class="num">− {money0(e.funeral_cents)}</td></tr>{/if}
            <tr class="total"><td>Actif net taxable</td><td class="num">{money0(e.value_cents)}</td></tr>
          </tbody>
        </table>
        {#if e.insurance_repaid_cents}
          <p class="muted small">L'assurance emprunteur rembourserait {money0(e.insurance_repaid_cents)} de crédit : cette dette disparaît, elle n'est donc pas déduite.</p>
        {/if}
        <table class="heirs">
          <thead><tr><th>Héritier</th><th class="num">Part</th><th class="num">Reçoit</th><th class="num">Abattement restant <Help entry={SUCCESSION_HELP.allowance} /></th><th class="num">Droits</th></tr></thead>
          <tbody>
            {#each s.heirs as h (h.person_id)}
              <tr>
                <td><Avatar person={personById(h.person_id)} size={18} /> {h.name}</td>
                <td class="num">{frac(h.fraction)}</td>
                <td class="num">{money0(h.share_cents)}</td>
                <td class="num">{h.exempt ? "exonéré" : money0(h.allowance_cents)}{#if h.recalled_cents}<div class="muted small">{money0(h.recalled_cents)} déjà donnés</div>{/if}</td>
                <td class="num">{h.exempt ? "0 €" : money0(h.duties_cents)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        {#if !e.complete}<p class="muted small">Sans enfant, parents, frères et sœurs peuvent aussi hériter : Thunes ne les compte pas, les droits sont un minimum.</p>{/if}
      </div>
    {/each}
    <p class="muted small">
      Estimation sans testament ni donation au dernier vivant : le conjoint marié reçoit ici 1/4 en pleine propriété.
      {#if pacsed}Un partenaire de PACS n'hérite de rien sans testament (il serait exonéré de droits s'il était désigné).{/if}
      L'assurance vie est à part, juste au-dessus : elle ne fait pas partie de la succession.
    </p>
  </section>
{/if}

<style>
  .succ { display: flex; flex-direction: column; gap: 12px; }
  h3 { margin: 0; font-size: 15px; }
  p { margin: 0; }
  .who { display: flex; flex-direction: column; gap: 8px; padding-top: 10px; border-top: 1px solid var(--border); }
  .head { display: flex; align-items: center; gap: 8px; }
  .grow { flex: 1; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  td, th { padding: 4px 6px; border-bottom: 1px solid var(--border); text-align: left; }
  th { color: var(--text-secondary); font-weight: 500; font-size: 12px; }
  .num { text-align: right; font-variant-numeric: tabular-nums; }
  .total td { font-weight: 600; border-bottom: none; }
  .down { color: var(--bad); }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
</style>
