<script lang="ts">
  // Santé financière, en tête de Patrimoine : score, quatre repères et ce qu'il
  // faut retenir. Chaque repère mène à l'écran où vit la donnée.
  import type { Indicators } from "./api";
  import { moneyCompact, money0 } from "./format";
  import { go, runInsightAction as runAction } from "./nav.svelte";
  import { people } from "./scope.svelte";

  import { api } from "./api";
  import { onMount } from "svelte";

  let { ind }: { ind: Indicators } = $props();

  // Rappel de sauvegarde : rien ne protège d'une panne de disque sinon.
  let backupDue = $state(false);
  onMount(() => {
    api.lastBackup().then((d) => {
      backupDue = !d || (Date.now() - Date.parse(d)) / 86_400_000 > 30;
    }).catch(() => {});
  });

  // Ouvert si l'utilisateur l'a laissé ouvert, ou s'il y a une alerte à lire.
  let stored: string | null = null;
  try {
    stored = localStorage.getItem("thunes.health.open");
  } catch {
    /* stockage indisponible */
  }
  let open = $state(stored === "1");
  const hasWarning = $derived(backupDue || ind.insights.some((i) => i.level === "warning"));
  $effect(() => {
    if (hasWarning && stored !== "0") open = true;
  });

  async function backupNow() {
    backupMsg = "";
    try {
      const path = await api.exportBackup();
      backupDue = false;
      backupMsg = `✓ Sauvegarde enregistrée : ${path}`;
    } catch (e) {
      backupMsg = String(e);
    }
  }
  let backupMsg = $state("");

  // Art. 790 A bis : don logement exonéré jusqu'au 31/12/2026 (prolongation 2027 non votée).
  const HOUSING_GIFT_END = "2026-12-31";
  const housingGift = $derived(
    new Date().toISOString().slice(0, 10) <= HOUSING_GIFT_END &&
      people.list.some((p) => !p.archived && !p.death_date && (p.relation === "enfant" || p.relation === "petit_enfant" || p.relation === "parent")),
  );
  function toggle() {
    open = !open;
    stored = open ? "1" : "0";
    try {
      localStorage.setItem("thunes.health.open", stored);
    } catch {
      /* idem */
    }
  }

  const pct = (x: number | null | undefined, digits = 0) =>
    x === null || x === undefined ? "—" : `${(x * 100).toLocaleString("fr-FR", { maximumFractionDigits: digits, minimumFractionDigits: digits })} %`;
  const months = (x: number | null | undefined) =>
    x === null || x === undefined ? "—" : `${x.toLocaleString("fr-FR", { maximumFractionDigits: 1 })} mois`;
  const level = (score: number) => (score >= 0.75 ? "good" : score >= 0.4 ? "mid" : "low");
  const scoreWord = (s: number) => (s >= 80 ? "Excellente" : s >= 65 ? "Solide" : s >= 50 ? "Correcte" : s >= 35 ? "Fragile" : "À renforcer");
  const SOURCE = { operations: "mesuré sur tes opérations", patrimoine: "mesuré sur ton patrimoine", budget: "d'après ton budget prévu", aucune: "" } as const;
</script>

<section class="card health">
  <button class="head" onclick={toggle} aria-expanded={open}>
    <span class="title">
      {#if ind.health.score !== null}
        <span class="ring" style:--p={ind.health.score}><span>{ind.health.score}</span></span>
        <span><span class="muted small">Santé financière</span><br /><b>{scoreWord(ind.health.score)}</b></span>
      {:else}
        <b>Santé financière</b>
      {/if}
    </span>
    <span class="kpis">
      <span class="kpi" title="Taux d'épargne de référence, {SOURCE[ind.savings.source]}">
        <span class="muted small">Taux d'épargne</span><b class="num">{pct(ind.savings.rate)}</b>
      </span>
      <span class="kpi"><span class="muted small">Précaution</span>
        <b class="num" class:down={(ind.emergency.months ?? 99) < 3}>{months(ind.emergency.months)}</b></span>
      <span class="kpi"><span class="muted small">Endettement</span>
        <b class="num" class:down={(ind.debt.ratio ?? 0) > ind.debt.limit}>{pct(ind.debt.ratio, 1)}</b></span>
      <span class="kpi"><span class="muted small">Indépendance</span><b class="num">{pct(ind.fire.progress)}</b></span>
    </span>
    <span class="chev" aria-hidden="true">{open ? "▴" : "▾"}</span>
  </button>

  {#if open}
    <div class="body">
      <div class="parts">
        {#if ind.health.score === null}
          <p class="muted">Renseigne ton budget (Budget › Mon budget) ou connecte ta banque pour obtenir un score.</p>
        {/if}
        {#each ind.health.parts as p}
          <div class="part" title={p.detail}>
            <span class="plabel">{p.label}</span>
            <span class="bar"><i class={level(p.score)} style:width="{Math.round(p.score * 100)}%"></i></span>
            <span class="muted small">{p.detail}</span>
          </div>
        {/each}
        <div class="links small">
          <button class="link" onclick={() => go("budget", "flux")}>Taux d'épargne : {SOURCE[ind.savings.source] || "à mesurer"} →</button>
          <button class="link" onclick={() => go("objectifs")}>Indépendance : objectif {moneyCompact(ind.fire.target_cents)} →</button>
          <span class="muted">Précaution : {money0(ind.emergency.liquid_cents)} disponibles, cible {months(ind.emergency.target_months)}
            ({ind.expenses.source === "operations" ? "dépenses réelles" : ind.expenses.source === "budget" ? "dépenses prévues" : "dépenses inconnues"})</span>
        </div>
      </div>
      <div class="insights">
        <h3>Ce qu'il faut retenir</h3>
        {#if ind.insights.length === 0 && !backupDue && !housingGift}<p class="muted small">Rien à signaler.</p>{/if}
        <ul>
          {#if backupDue}
            <li class="warning">
              <span class="icon" aria-hidden="true">⚠</span>
              <div><b>Pas de sauvegarde récente</b><div class="muted small">Une panne ou un mot de passe oublié, et tout est perdu. Une sauvegarde chiffrée prend 2 secondes.</div>
                <button class="bridge" onclick={backupNow}>Créer une sauvegarde maintenant</button>
                <button class="bridge" onclick={() => go("reglages", "securite")}>Options</button></div>
            </li>
          {/if}
          {#if backupMsg}<li class="info"><span class="icon" aria-hidden="true">ℹ</span><div class="muted small">{backupMsg}</div></li>{/if}
          {#if housingGift}
            <li class="info">
              <span class="icon" aria-hidden="true">ℹ</span>
              <div><b>Don logement sans droits jusqu'au 31/12/2026</b><div class="muted small">Chaque parent ou grand-parent peut donner jusqu'à 100 000 € sans droits à un enfant ou petit-enfant pour un logement neuf ou une rénovation énergétique de sa résidence principale. Les fonds doivent être utilisés dans les 6 mois. La prolongation en 2027 n'est pas encore votée.</div>
                <button class="bridge" onclick={() => go("transmission")}>Simuler un don</button></div>
            </li>
          {/if}
          {#each ind.insights.slice(0, 6) as i}
            <li class={i.level}>
              <span class="icon" aria-hidden="true">{i.level === "warning" ? "⚠" : i.level === "good" ? "✓" : "ℹ"}</span>
              <div><b>{i.title}</b><div class="muted small">{i.detail}</div>
                {#if i.action}<button class="bridge" onclick={() => runAction(i.action!)}>{i.action.label}</button>{/if}</div>
            </li>
          {/each}
        </ul>
      </div>
    </div>
  {/if}
</section>

<style>
  .health { padding: 0; }
  .head {
    display: grid; grid-template-columns: 220px 1fr auto; gap: 16px; align-items: center; width: 100%;
    border: none; background: none; padding: 14px 18px; cursor: pointer; text-align: left; font: inherit; color: inherit;
  }
  .title { display: flex; gap: 12px; align-items: center; }
  .ring {
    --p: 0;
    width: 52px; height: 52px; border-radius: 50%; display: grid; place-items: center; flex: none;
    background: conic-gradient(var(--accent) calc(var(--p) * 1%), var(--surface-3) 0);
  }
  .ring span { width: 42px; height: 42px; border-radius: 50%; background: var(--surface-1); display: grid; place-items: center; font-size: 17px; font-weight: 650; }
  .kpis { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 12px; }
  .kpi { display: flex; flex-direction: column; gap: 2px; }
  .kpi b { font-size: 18px; }
  .chev { color: var(--text-muted); }
  .body { display: grid; grid-template-columns: 1.2fr 1fr; gap: 24px; padding: 4px 18px 18px; border-top: 1px solid var(--border); padding-top: 14px; }
  .parts { display: flex; flex-direction: column; gap: 8px; }
  .part { display: grid; grid-template-columns: 160px 1fr 200px; gap: 12px; align-items: center; font-size: 13px; }
  .bar { height: 6px; background: var(--surface-3); border-radius: 3px; overflow: hidden; }
  .bar i { display: block; height: 100%; border-radius: 3px; background: var(--accent); }
  .bar i.low { background: var(--bad); }
  .bar i.good { background: var(--good); }
  .links { display: flex; flex-direction: column; gap: 4px; margin-top: 6px; align-items: flex-start; }
  .bridge { margin-top: 2px; }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; }
  h3 { font-size: 14px; margin: 0 0 8px; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  li { display: flex; gap: 10px; align-items: flex-start; font-size: 13px; }
  .icon { width: 20px; height: 20px; border-radius: 50%; display: grid; place-items: center; font-size: 12px; flex: none; background: var(--surface-3); }
  .warning .icon { color: var(--bad); }
  .good .icon { color: var(--good); }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .down { color: var(--bad); }
  p { margin: 0; }
  @media (max-width: 1000px) {
    .head { grid-template-columns: 1fr auto; }
    .kpis { grid-column: 1 / -1; grid-row: 2; grid-template-columns: repeat(2, 1fr); }
    .body { grid-template-columns: 1fr; }
    .part { grid-template-columns: 1fr; gap: 4px; }
  }
</style>
