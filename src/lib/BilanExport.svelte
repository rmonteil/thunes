<script lang="ts">
  import { yourDevice } from "./platform";
  // Net-worth statement as PDF: choose the recipient and the sections, see what
  // needs checking before sending it, then create the file in Documents.
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { BILAN_DEFAULTS, bilanApi, fileSize, type Bilan, type BilanAudience, type BilanFile, type BilanSections } from "./api";
  import { backdrop } from "./backdrop";
  import { date, money0 } from "./format";
  import { openAccount, openBudgetEditor, openLifeClause } from "./nav.svelte";
  import { scopeValue } from "./scope.svelte";

  let { onClose }: { onClose: () => void } = $props();

  const AUDIENCES: { value: BilanAudience; label: string; hint: string }[] = [
    { value: "banque", label: "Banquier ou courtier", hint: "Dossier de prêt : ce que tu possèdes, tes crédits en cours, tes revenus et ton taux d'endettement." },
    { value: "notaire", label: "Notaire", hint: "Succession, donation, contrat de mariage : qui détient quoi, usufruit, bénéficiaires, donations passées." },
    { value: "conseiller", label: "Conseiller en patrimoine", hint: "Tout : patrimoine détaillé, lignes de bourse, budget, transmission et évolution." },
    { value: "moi", label: "Pour moi", hint: "Tout, pour garder une photo de ton patrimoine à date." },
  ];
  const SECTIONS: { key: keyof BilanSections; label: string; hint: string }[] = [
    { key: "family", label: "Situation familiale", hint: "Membres du foyer, âges, mariage ou PACS." },
    { key: "budget", label: "Revenus, charges et endettement", hint: "Revenus et dépenses par mois (moyennes mesurées), mensualités, taux d'endettement, épargne, avis d'impôt." },
    { key: "transmission", label: "Transmission", hint: "Bénéficiaires des assurances vie et PER, donations des 15 dernières années." },
    { key: "positions", label: "Lignes de bourse", hint: "Le détail de chaque PEA et compte-titres (titre, ISIN, quantité, cours)." },
    { key: "history", label: "Évolution du patrimoine", hint: "La courbe du patrimoine net, mois par mois." },
  ];
  /** Beyond this, a value should be updated before sending the statement. */
  const STALE_DAYS = 92;

  let audience = $state<BilanAudience>("banque");
  let sections = $state<BilanSections>({ ...BILAN_DEFAULTS.banque });
  let preview = $state<Bilan | null>(null);
  let error = $state("");
  let busy = $state(false);
  let file = $state<BilanFile | null>(null);
  const scope = scopeValue();

  function pick(a: BilanAudience) {
    audience = a;
    sections = { ...BILAN_DEFAULTS[a] };
    file = null;
  }

  $effect(() => {
    const options = { audience, sections: { ...sections } };
    bilanApi.preview(scope, options).then((b) => { preview = b; error = ""; }).catch((e) => (error = String(e)));
  });

  const daysOld = (iso: string | null, asOf: string) =>
    iso ? (new Date(asOf + "T00:00:00").getTime() - new Date(iso + "T00:00:00").getTime()) / 86_400_000 : Infinity;

  type Check = { text: string; action: string; run: () => void };
  const checks = $derived.by((): Check[] => {
    const b = preview;
    if (!b) return [];
    const out: Check[] = [];
    const go = (fn: () => void) => () => { onClose(); fn(); };
    for (const g of b.groups) {
      for (const r of g.rows) {
        if (r.origin !== "synchro" && r.origin !== "cours" && daysOld(r.value_date, b.as_of) > STALE_DAYS) {
          out.push({
            text: `« ${r.name} » : dernière valeur ${r.value_date ? `au ${date(r.value_date)}` : "inconnue"}.`,
            action: "Mettre à jour",
            run: go(() => openAccount(r.account_id, "value")),
          });
        }
      }
    }
    for (const p of b.properties) {
      if (p.origin === "prix_achat" && daysOld(p.value_date, b.as_of) > 365) {
        out.push({ text: `« ${p.name} » figure à son prix d'achat : un banquier ou un notaire attend sa valeur d'aujourd'hui.`, action: "Estimer le bien", run: go(() => openAccount(p.account_id, "value")) });
      }
    }
    if (sections.budget && b.budget && b.budget.income_monthly_cents <= 0) {
      out.push({ text: "Tes revenus ne sont pas renseignés : le taux d'endettement ne pourra pas être calculé.", action: "Saisir mes revenus", run: go(openBudgetEditor) });
    }
    if (sections.transmission && b.transmission) {
      for (const c of b.transmission.contracts) {
        if (c.beneficiaries.length === 0 && !c.clause_text.trim()) {
          out.push({ text: `« ${c.name} » : bénéficiaires non indiqués.`, action: "Indiquer la clause", run: go(() => openLifeClause(c.account_id)) });
        }
      }
    }
    return out;
  });

  const counts = $derived.by(() => {
    const b = preview;
    if (!b) return "";
    const accounts = b.groups.reduce((n, g) => n + g.rows.length, 0);
    const parts = [
      accounts ? `${accounts} compte${accounts > 1 ? "s" : ""} et placement${accounts > 1 ? "s" : ""}` : "",
      b.properties.length ? `${b.properties.length} bien${b.properties.length > 1 ? "s" : ""} immobilier${b.properties.length > 1 ? "s" : ""}` : "",
      b.debts.length ? `${b.debts.length} crédit${b.debts.length > 1 ? "s" : ""} ou dette${b.debts.length > 1 ? "s" : ""}` : "aucune dette",
    ].filter(Boolean);
    return parts.join(", ");
  });

  async function create() {
    busy = true;
    error = "";
    try {
      file = await bilanApi.export(scope, { audience, sections: { ...sections } });
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }
</script>

<div class="backdrop" use:backdrop={onClose}>
  <div class="card modal" aria-labelledby="bilan-title">
    <header class="head">
      <div>
        <h2 id="bilan-title">Bilan patrimonial en PDF</h2>
        <p class="muted small">Ce que tu possèdes, ce que tu dois et d'où vient chaque chiffre, en un document clair à remettre à un professionnel. Il est créé sur {yourDevice} : rien n'est envoyé.</p>
      </div>
      <button class="btn ghost" onclick={onClose} aria-label="Fermer">✕</button>
    </header>

    <div class="body">
    <fieldset class="block">
      <legend>Pour qui ?</legend>
      <div class="audiences" role="radiogroup" aria-label="Destinataire du bilan">
        {#each AUDIENCES as a}
          <button type="button" class="aud" class:on={audience === a.value} role="radio" aria-checked={audience === a.value} onclick={() => pick(a.value)}>
            <b>{a.label}</b>
            <span class="muted small">{a.hint}</span>
          </button>
        {/each}
      </div>
    </fieldset>

    <fieldset class="block">
      <legend>Rubriques</legend>
      <p class="muted small">Toujours présents : la synthèse, la répartition, l'actif (immobilier, comptes, placements), le passif (crédits) et les sources.</p>
      <div class="sections">
        {#each SECTIONS as s}
          <label class="sec">
            <input type="checkbox" bind:checked={sections[s.key]} onchange={() => (file = null)} />
            <span><b>{s.label}</b><br /><span class="muted small">{s.hint}</span></span>
          </label>
        {/each}
      </div>
    </fieldset>

    {#if preview}
      <section class="summary">
        <div>
          <div class="muted small">{preview.scope_label} · situation au {date(preview.as_of)}</div>
          <div class="nums">
            <span><span class="muted small">Patrimoine net</span><b class="num">{money0(preview.totals.net_cents)}</b></span>
            <span><span class="muted small">Actif brut</span><b class="num">{money0(preview.totals.gross_cents)}</b></span>
            <span><span class="muted small">Passif</span><b class="num">{money0(preview.totals.debt_cents)}</b></span>
          </div>
          <p class="muted small">{counts}. {Math.round(preview.verified_share * 100)} % de l'actif est lu chez tes établissements (synchronisation, relevés, cours) ; le reste est indiqué comme déclaré ou estimé. Pour un autre périmètre (une seule personne, un type de patrimoine), change le filtre en haut de l'écran.</p>
        </div>
        {#if checks.length}
          <div class="checks">
            <h3>À vérifier avant de l'envoyer</h3>
            <ul>
              {#each checks.slice(0, 6) as c}
                <li>{c.text} <button class="bridge" onclick={c.run}>{c.action}</button></li>
              {/each}
            </ul>
            {#if checks.length > 6}<p class="muted small">Et {checks.length - 6} autre{checks.length - 6 > 1 ? "s" : ""}.</p>{/if}
          </div>
        {/if}
      </section>
    {/if}

    {#if error}<p class="err" role="alert">{error}</p>{/if}

    {#if file}
      <div class="done" role="status">
        <p><b>✓ Fichier créé</b> <span class="muted small">({fileSize(file.bytes)})</span><br /><span class="small path">{file.path}</span></p>
        <div class="actions">
          <button class="btn primary" onclick={() => file && bilanApi.open(file.path).catch((e) => (error = String(e)))}>Ouvrir le PDF</button>
          <button class="btn" onclick={() => file && revealItemInDir(file.path).catch(() => {})}>Afficher le fichier</button>
        </div>
        <p class="muted small">Ce fichier n'est pas chiffré : transmets-le par une messagerie sécurisée ou en main propre, et supprime-le quand il n'est plus utile.</p>
      </div>
    {/if}
    </div>

    <footer class="foot">
      <button class="btn ghost" onclick={onClose}>Fermer</button>
      <button class="btn primary" disabled={busy || !preview} onclick={create}>{busy ? "Création…" : file ? "Recréer le PDF" : "Créer le PDF"}</button>
    </footer>
  </div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.5); display: grid; place-items: center; z-index: 20; }
  .modal { width: min(760px, 100%); max-width: 96vw; max-height: 92vh; overflow: hidden; box-shadow: var(--shadow); display: flex; flex-direction: column; gap: 12px; }
  .body { overflow: auto; overscroll-behavior: contain; display: flex; flex-direction: column; gap: 14px; min-height: 0; padding-right: 4px; }
  .head { display: flex; justify-content: space-between; gap: 12px; align-items: flex-start; }
  .head h2 { margin: 0 0 4px; }
  .head p { margin: 0; }
  .block { border: 0; padding: 0; margin: 0; display: flex; flex-direction: column; gap: 8px; }
  legend { font-weight: 600; margin-bottom: 6px; }
  .block p { margin: 0; }
  .audiences { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }
  .aud { text-align: left; display: flex; flex-direction: column; gap: 3px; padding: 10px 12px; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--surface-2); color: var(--text-primary); cursor: pointer; font: inherit; }
  .aud.on { border-color: var(--accent); background: var(--accent-soft); }
  .sections { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px 16px; }
  .sec { display: flex; gap: 8px; align-items: flex-start; cursor: pointer; }
  .sec input { margin-top: 3px; }
  .summary { background: var(--surface-2); border-radius: var(--radius-sm); padding: 12px 14px; display: flex; flex-direction: column; gap: 10px; }
  .summary p { margin: 6px 0 0; }
  .nums { display: flex; gap: 24px; flex-wrap: wrap; margin-top: 6px; }
  .nums > span { display: flex; flex-direction: column; }
  .nums b { font-size: 18px; }
  .checks h3 { font-size: 14px; margin: 0 0 4px; color: var(--warn); }
  .checks ul { margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 4px; font-size: 13px; }
  .done { border: 1px solid var(--good); border-radius: var(--radius-sm); padding: 10px 14px; }
  .done p { margin: 0 0 8px; }
  .path { word-break: break-all; }
  .actions { display: flex; gap: 8px; margin-bottom: 8px; }
  .err { color: var(--bad); margin: 0; }
  .foot { display: flex; justify-content: flex-end; gap: 8px; border-top: 1px solid var(--border); padding-top: 12px; flex: none; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .audiences, .sections { grid-template-columns: minmax(0, 1fr); }
  }
</style>
