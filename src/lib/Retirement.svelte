<script lang="ts">
  import { cardsPhone } from "./cardsPhone";
  import DateField from "./DateField.svelte";
  // Objectifs › Ma retraite: the mandatory pension of each adult in the household.
  // What is already accrued (relevé de carrière / career statement, payslips), what will be, and the
  // pension depending on retirement age. It is the single source for pensions: the savings
  // plan (financial independence) and the projections reuse it.
  import { onMount } from "svelte";
  import Tabs from "./Tabs.svelte";
  import Help from "./Help.svelte";
  import SavedBadge from "./SavedBadge.svelte";
  import {
    api,
    errorMessage,
    type PersonRetirement,
    type RetirementClaim,
    type RetirementEstimate,
    type RetirementOverview,
    type RetirementRecord,
    type RetirementStatus,
    type Scope,
    type StatementDraft,
  } from "./api";
  import { dropzone } from "./drop.svelte";
  import { DraftKeeper, takeResume } from "./drafts.svelte";
  import { hostImport, imports, runImport } from "./imports.svelte";
  import { amountField, date, money0, parseAmount, shareOf } from "./format";
  import { RETIREMENT_HELP as H } from "./help";
  import { go, nav, openBudgetEditor, openPerson, openPayslipForm } from "./nav.svelte";

  let { scope, version = 0 }: { scope: Scope; version?: number } = $props();

  let ov = $state<RetirementOverview | null>(null);
  let error = $state("");
  let selected = $state<number | null>(null);
  let rec = $state<RetirementRecord | null>(null);
  let est = $state<RetirementEstimate | null>(null);
  let saving = $state<"idle" | "saving" | "saved">("idle");
  let editOpen = $state(false);

  const FILES = [".pdf", ".jpg", ".jpeg", ".png", ".tif", ".tiff", ".webp"];
  let fileInput: HTMLInputElement | undefined = $state();
  let reading = $state(false);
  let readError = $state("");
  let imported = $state<{ file: string; draft: StatementDraft } | null>(null);

  const current = $derived(ov?.persons.find((p) => p.person.id === selected) ?? null);
  // Regulated liberal professions: points-based schemes, entered, never computed.
  const liberal = $derived(rec?.status === "profession_liberale");

  const keeper = new DraftKeeper<{ file: string; draft: StatementDraft } | null>({
    kind: () => `retirement-import:${selected ?? 0}`,
    title: () => `Relevé de carrière${current && (ov?.persons.length ?? 0) > 1 ? ` de ${current.person.name}` : ""} à vérifier`,
    summary: () => (imported ? `${imported.file} : ${imported.draft.found} valeurs lues` : ""),
    data: () => imported,
    empty: (d) => d === null,
  });

  async function load() {
    try {
      const s = JSON.parse(JSON.stringify(scope)) as Scope;
      ov = await api.retirementOverview(s);
      error = "";
      if (!ov.persons.some((p) => p.person.id === selected)) {
        selected = (ov.persons.find((p) => p.person.relation === "moi") ?? ov.persons[0])?.person.id ?? null;
      }
      pick();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function pick() {
    const p = ov?.persons.find((x) => x.person.id === selected);
    rec = p ? (JSON.parse(JSON.stringify(p.record)) as RetirementRecord) : null;
    est = p?.estimate ?? null;
  }

  onMount(async () => {
    await load();
    const resume = takeResume("retirement-import");
    if (resume) {
      const id = Number(resume.split(":")[1]);
      if (ov?.persons.some((p) => p.person.id === id)) {
        selected = id;
        pick();
      }
    }
    const d = await keeper.load();
    if (d?.data) imported = d.data;
    if (nav.intent === "retirement_import") {
      nav.intent = null;
      fileInput?.click();
    }
  });

  let seen = 0;
  $effect(() => {
    void version;
    void JSON.stringify(scope);
    if (seen++ > 0) load();
  });

  // Saved as you type, then the estimate is recomputed.
  let timer: ReturnType<typeof setTimeout> | undefined;
  function changed() {
    if (!rec) return;
    saving = "saving";
    clearTimeout(timer);
    const snapshot = JSON.parse(JSON.stringify(rec)) as RetirementRecord;
    timer = setTimeout(async () => {
      try {
        await api.saveRetirementRecord(snapshot);
        est = await api.retirementPreview(snapshot);
        const p = ov?.persons.find((x) => x.person.id === snapshot.person_id);
        if (p) {
          p.record = snapshot;
          p.estimate = est;
        }
        saving = "saved";
        error = "";
      } catch (e) {
        error = errorMessage(e);
        saving = "idle";
      }
    }, 350);
  }

  // ------------------------------------------------------------ statement import

  // Reading (OCR included) happens off-screen: you can change pages, the statement read
  // is kept as a draft and found again here.
  const job = $derived(imports.jobs.find((j) => j.kind.startsWith("retirement-import:")));
  $effect(() => {
    reading = job?.phase === "lecture";
  });
  hostImport((k) => k.startsWith("retirement-import:"), {
    ready: (j) => {
      readError = j.errors[0] ?? "";
      const r = j.result as { file: string; draft: StatementDraft } | undefined;
      if (!r) return;
      const id = Number(j.kind.split(":")[1]);
      if (id !== selected && ov?.persons.some((p) => p.person.id === id)) {
        selected = id;
        pick();
      }
      if (id === selected) {
        imported = r;
        keeper.start();
      }
    },
  });
  async function readFiles(files: FileList | File[] | null) {
    const f = files?.[0];
    if (!f || !rec || reading) return;
    readError = "";
    if (fileInput) fileInput.value = "";
    const kind = `retirement-import:${selected ?? 0}`;
    const who = current && (ov?.persons.length ?? 0) > 1 ? ` de ${current.person.name}` : "";
    runImport<File, { file: string; draft: StatementDraft }>({
      kind,
      label: "Relevé de carrière",
      items: [f],
      read: async (f) => [{ file: f.name, draft: await api.retirementRead(Array.from(new Uint8Array(await f.arrayBuffer()))) }],
      finish: async ([r]) => {
        if (!r) return { note: "" };
        await api.saveDraft({ kind, title: `Relevé de carrière${who} à vérifier`, summary: `${r.file} : ${r.draft.found} valeurs lues`, updated_at: "", data: r });
        return { note: `${r.draft.found} valeurs lues, à vérifier`, result: r };
      },
    });
  }

  function acceptImport() {
    if (!imported || !rec) return;
    const r = imported.draft.record;
    if (r.statement_date) rec.statement_date = r.statement_date;
    if (r.quarters !== null) rec.quarters = r.quarters;
    if (r.agirc_arrco_points !== null) rec.agirc_arrco_points = r.agirc_arrco_points;
    if (r.incomes.length) rec.incomes = r.incomes;
    for (const o of r.official) {
      rec.official = [...rec.official.filter((x) => x.age_months !== o.age_months), o];
    }
    changed();
    imported = null;
    keeper.finish();
  }

  function closeImport() {
    imported = null;
    keeper.finish();
  }

  const birthMismatch = $derived(
    imported?.draft.birth_date && current?.person.birth_date && imported.draft.birth_date !== current.person.birth_date,
  );

  // ------------------------------------------------------------ display

  const ageLabel = (m: number) => {
    const y = Math.floor(m / 12);
    const r = m % 12;
    return r ? `${y} ans et ${r} mois` : `${y} ans`;
  };
  const CONFIDENCE: Record<string, string> = {
    officielle: "d'après ton estimation officielle",
    releve: "d'après ton relevé de carrière",
    approximative: "ordre de grandeur",
  };
  const SOURCE: Record<string, string> = {
    saisi: "ta saisie",
    bulletins: "tes bulletins de paie (12 derniers mois)",
    budget: "ton budget (salaire net × 1,28)",
    traitement: "ton traitement indiciaire",
    aucun: "aucun",
    inconnu: "inconnu",
  };
  const STATUS: { value: RetirementStatus; label: string }[] = [
    { value: "salarie", label: "Salarié du privé" },
    { value: "fonctionnaire", label: "Fonctionnaire" },
    { value: "independant", label: "Artisan, commerçant, micro-entrepreneur" },
    { value: "profession_liberale", label: "Profession libérale réglementée (Cipav, CNAVPL)" },
    { value: "sans_activite", label: "Sans activité" },
    { value: "retraite", label: "Déjà retraité" },
  ];

  function claimNote(c: RetirementClaim) {
    if (c.decote_quarters) return `décote de ${c.decote_quarters} trimestre${c.decote_quarters > 1 ? "s" : ""}`;
    if (c.surcote_quarters) return `surcote de ${c.surcote_quarters} trimestre${c.surcote_quarters > 1 ? "s" : ""}`;
    return "taux plein";
  }

  function chooseAge(age: number) {
    if (!rec || !est) return;
    rec.claim_age_months = age === est.full_rate_age_months ? null : age;
    changed();
  }

  // Numeric fields: the input is read on commit (Enter or leaving the field).
  function setInt(key: "quarters" | "career_start_year" | "children" | "child_quarters" | "contributed_quarters" | "scheme_quarters", v: string) {
    if (!rec) return;
    const n = v.trim() === "" ? null : Number.parseInt(v.replace(/\s/g, ""), 10);
    rec[key] = n === null || Number.isNaN(n) ? null : n;
    changed();
  }
  function setPoints(v: string) {
    if (!rec) return;
    const c = v.trim() === "" ? null : parseAmount(v);
    rec.agirc_arrco_points = c === null ? null : c / 100;
    changed();
  }
  function setMoney(key: "annual_income_cents" | "civil_servant_monthly_cents", v: string) {
    if (!rec) return;
    rec[key] = v.trim() === "" ? null : parseAmount(v);
    changed();
  }
  function setAge(key: "stop_age_months", v: string) {
    if (!rec) return;
    const n = Number.parseInt(v, 10);
    rec[key] = v.trim() === "" || Number.isNaN(n) ? null : Math.round(n * 12);
    changed();
  }
  function addOther() {
    if (!rec) return;
    rec.other = [...rec.other, { label: "", monthly_gross_cents: 0 }];
  }
  function addOfficial() {
    if (!rec) return;
    rec.official = [...rec.official, { age_months: (est?.legal_age_months ?? 64 * 12), monthly_cents: 0, gross: true }];
  }

  // ------------------------------------------------------------ retiree

  // "Touches-tu déjà ta retraite ?" (are you already drawing your pension?): asked from age 62 when nothing is entered,
  // so as not to talk about estimates and career statements to a retiree.
  function answerRetired(yes: boolean) {
    if (!rec || !current) return;
    if (yes) rec.status = "retraite";
    rec.status_confirmed = true;
    current.ask_retired = false;
    changed();
  }

  // A retiree's pension lives in the budget ("Pension, retraite" line):
  // entering it here records it there, for tax, disposable income and the plan.
  let pensionInput: HTMLInputElement | undefined = $state();
  let pensionSaving = $state(false);
  async function savePension(cents: number | null) {
    if (!rec || cents === null || pensionSaving) return;
    pensionSaving = true;
    try {
      // The chosen situation must be saved before reloading.
      clearTimeout(timer);
      await api.saveRetirementRecord(JSON.parse(JSON.stringify(rec)) as RetirementRecord);
      await api.setBudgetPension(rec.person_id, cents);
      await load();
      error = "";
    } catch (e) {
      error = errorMessage(e);
    } finally {
      pensionSaving = false;
    }
  }

  const missingAction = (field: string) => {
    if (field === "current_pension") return { label: "Indiquer ma pension", run: () => pensionInput?.focus() };
    if (field === "statement") return { label: "Importer mon relevé", run: () => fileInput?.click() };
    if (field === "income" && current && current.payslip_years.length === 0)
      return { label: "Ajouter un bulletin de paie", run: () => openPayslipForm() };
    return { label: "Compléter", run: () => (editOpen = true) };
  };
</script>

<div class="wrap" use:dropzone={{ accept: FILES, label: "ton relevé de carrière (PDF, scan ou photo)", disabled: reading || !rec, onFiles: readFiles }}>
  <input bind:this={fileInput} type="file" accept={FILES.join(",")} hidden onchange={(e) => readFiles(e.currentTarget.files)} />
  {#if error}<p class="error">{error}</p>{/if}

  {#if ov && ov.persons.length === 0}
    <div class="card">
      <h3>Ta retraite obligatoire</h3>
      <p class="muted">Aucun adulte dans ce périmètre. Ajoute ta date de naissance sur ta fiche pour estimer ta retraite.</p>
      <button class="btn" onclick={() => go("famille", "foyer")}>Ouvrir mon foyer</button>
    </div>
  {/if}

  {#if ov && ov.persons.length > 1}
    <Tabs label="Personne" tabs={ov.persons.map((p) => ({ value: String(p.person.id), label: p.person.name }))}
      value={String(selected)} onchange={(v) => { selected = Number(v); pick(); }} />
  {/if}

  {#if current && rec}
    {#if !current.person.birth_date}
      <div class="card">
        <h3>Il manque la date de naissance{current.person.relation === "moi" ? "" : ` de ${current.person.name}`}</h3>
        <p class="muted">L'âge légal de départ et le nombre de trimestres exigés dépendent de l'année de naissance.</p>
        <button class="btn primary" onclick={() => openPerson(current.person.id)}>Indiquer la date de naissance</button>
      </div>
    {:else if est}
      {#if current.ask_retired}
        <section class="card ask">
          <h3>{current.person.relation === "moi" ? "Touches-tu déjà ta retraite ?" : `${current.person.name} touche-t-il ou elle déjà sa retraite ?`}</h3>
          <p class="muted">Thunes affichera alors la pension versée, lue dans ton budget, au lieu d'une estimation.
            {#if current.budget_pension_cents}Ton budget compte déjà une pension de {money0(current.budget_pension_cents)} par mois.{/if}</p>
          <div class="row">
            <button class="btn primary" onclick={() => answerRetired(true)}>Oui, {current.person.relation === "moi" ? "je suis retraité" : "déjà retraité"}</button>
            <button class="btn ghost" onclick={() => answerRetired(false)}>Pas encore</button>
          </div>
        </section>
      {/if}
      <!-- Estimated pension -->
      <section class="card hero">
        <div class="hero-head">
          <div>
            <span class="muted">{est.already_retired ? (current.person.relation === "moi" ? "Ta pension" : `Pension de ${current.person.name}`) : `${liberal ? "Pensions saisies, à" : "Pension estimée à"} ${ageLabel(est.chosen.age_months)}`} <Help entry={est.already_retired ? H.current_pension : H.net} /></span>
            {#if est.already_retired && est.pension_source === "inconnue"}
              <label class="pension-entry">
                <input class="input" inputmode="decimal" placeholder="ex. 1 970" bind:this={pensionInput} disabled={pensionSaving}
                  aria-label="Pension nette versée par mois, tous régimes"
                  onchange={(e) => savePension(parseAmount(e.currentTarget.value))} />
                <span class="muted">€ nets versés par mois, tous régimes</span>
              </label>
              <span class="muted small">Le montant ira dans ton budget (ligne « Pension, retraite ») : il comptera dans ton impôt, ton reste à vivre et ton plan, sans le retaper.</span>
            {:else if liberal && est.chosen.net_cents === 0}
              <b class="big">à saisir</b>
            {:else}
              <b class="big num">{money0(est.chosen.net_cents)} <span class="unit">nets / mois</span></b>
            {/if}
            {#if !est.already_retired}
              <span class="muted small">à partir du {date(est.chosen.date)} · en euros d'aujourd'hui, avant impôt sur le revenu · {liberal ? "montants saisis, non calculés par Thunes" : CONFIDENCE[est.confidence]}</span>
              <span class="muted small">Non comptés : départ anticipé, réversion, cumul emploi-retraite <Help entry={H.not_computed} /></span>
            {:else if est.pension_source === "budget"}
              <span class="muted small">d'après ton budget · <button class="bridge" onclick={() => openBudgetEditor()}>modifier</button></span>
            {:else if est.pension_source === "saisie"}
              <span class="muted small">saisie ici, absente de ton budget, donc de ton reste à vivre ·
                <button class="bridge" disabled={pensionSaving} onclick={() => savePension(rec!.current_pension_cents)}>L'ajouter à mon budget</button></span>
            {/if}
          </div>
          {#if !est.already_retired}
          <div class="hero-actions">
            <button class="btn primary" onclick={() => fileInput?.click()} disabled={reading}
              title="PDF d'info-retraite, scan ou photo : lu par Thunes, rien ne part sur Internet">
              {reading ? "Lecture…" : rec.quarters !== null ? "Importer un relevé plus récent" : "Importer mon relevé de carrière"}</button>
            <span class="muted small">ou glisse-le ici <Help entry={H.statement} /></span>
          </div>
          {/if}
        </div>
        {#if !est.already_retired}
          <div class="split">
            {#if !liberal}<div><span class="muted small">Régime de base</span><b class="num">{money0(est.chosen.base_gross_cents)}</b><span class="muted small">brut{est.chosen.minimum ? ", minimum légal" : ""}</span></div>{/if}
            {#if est.chosen.complementary_gross_cents}<div><span class="muted small">Agirc-Arrco</span><b class="num">{money0(est.chosen.complementary_gross_cents)}</b><span class="muted small">brut</span></div>{/if}
            {#if est.chosen.other_gross_cents}<div><span class="muted small">Autres régimes</span><b class="num">{money0(est.chosen.other_gross_cents)}</b><span class="muted small">brut</span></div>{/if}
            {#if est.replacement_rate !== null}
              <div><span class="muted small">Taux de remplacement <Help entry={H.replacement} /></span><b class="num">{shareOf(est.replacement_rate)}</b><span class="muted small">de ton salaire net actuel</span></div>
            {/if}
          </div>
        {/if}
        <p class="muted small">Comptée dans ton <button class="bridge" onclick={() => go("objectifs", "plan")}>indépendance financière</button>
          et repérée sur la courbe des <button class="bridge" onclick={() => go("objectifs", "projections")}>projections</button>.</p>
      </section>

      {#if readError}<p class="field-warn">{readError}</p>{/if}

      <!-- Review of an imported statement -->
      {#if imported}
        {@const d = imported.draft}
        <section class="card verify">
          <div class="card-head">
            <h3>Vérifie ce que Thunes a lu dans « {imported.file} »</h3>
            <SavedBadge keeper={keeper as DraftKeeper<unknown>} what="cette vérification" onDiscard={closeImport} />
          </div>
          {#if d.found === 0}
            <p class="field-warn">Rien de reconnu dans ce document. Est-ce bien le relevé de carrière d'info-retraite ? Tu peux aussi saisir les valeurs à la main ci-dessous.</p>
          {/if}
          {#if birthMismatch}
            <p class="field-warn">Date de naissance du relevé : {date(d.birth_date!)}, différente de la fiche de {current.person.name} ({date(current.person.birth_date!)}).
              Ce relevé est-il le bon ? <button class="bridge" onclick={() => openPerson(current.person.id)}>Corriger la fiche</button></p>
          {/if}
          <table>
            <tbody>
              {#if d.record.statement_date}<tr><td>Date du relevé</td><td class="num">{date(d.record.statement_date)}</td><td class="ev">{d.evidence.statement_date ?? ""}</td></tr>{/if}
              {#if d.record.quarters !== null}<tr><td>Trimestres validés</td><td class="num">{d.record.quarters}</td><td class="ev">{d.evidence.quarters ?? "somme des années"}</td></tr>{/if}
              {#if d.record.agirc_arrco_points !== null}<tr><td>Points Agirc-Arrco</td><td class="num">{d.record.agirc_arrco_points.toLocaleString("fr-FR")}</td><td class="ev">{d.evidence.agirc_arrco_points ?? ""}</td></tr>{/if}
              {#if d.record.incomes.length}
                <tr><td>Revenus année par année</td><td class="num">{d.record.incomes.length} années</td>
                  <td class="ev">{d.record.incomes[0].year} à {d.record.incomes[d.record.incomes.length - 1].year} · total {money0(d.record.incomes.reduce((a, y) => a + y.income_cents, 0))}</td></tr>
              {/if}
              {#each d.record.official as o}
                <tr><td>Estimation à {ageLabel(o.age_months)}</td><td class="num">{money0(o.monthly_cents)} {o.gross ? "brut" : "net"}</td><td class="ev">{d.evidence[`estimation ${o.age_months}`] ?? ""}</td></tr>
              {/each}
            </tbody>
          </table>
          {#if d.record.incomes.length}
            <details>
              <summary class="small">Voir les années</summary>
              <table class="years" use:cardsPhone>
                <thead><tr><th>Année</th><th class="right">Revenu</th><th class="right">Trimestres</th><th>Ligne lue</th></tr></thead>
                <tbody>
                  {#each d.record.incomes as y}
                    <tr><td>{y.year}</td><td class="right num">{money0(y.income_cents)}</td><td class="right num">{y.quarters ?? "—"}</td><td class="ev">{d.evidence[`année ${y.year}`] ?? ""}</td></tr>
                  {/each}
                </tbody>
              </table>
            </details>
          {/if}
          {#each d.notes as n}<p class="muted small">{n}</p>{/each}
          <div class="row">
            <button class="btn primary" onclick={acceptImport} disabled={d.found === 0}>Enregistrer ces valeurs</button>
            <button class="btn ghost" onclick={() => (imported = null)}>Fermer</button>
          </div>
        </section>
      {/if}

      <!-- What's missing -->
      {#if est.missing.length}
        <section class="card missing">
          <h3>Pour une estimation plus juste</h3>
          {#each est.missing as m}
            {@const a = missingAction(m.field)}
            <div class="miss"><span>{m.label}</span><button class="bridge" onclick={a.run}>{a.label}</button></div>
          {/each}
        </section>
      {/if}

      {#if !est.already_retired}
        <!-- By retirement age -->
        <section class="card">
          <div class="card-head">
            <h3>Selon l'âge de départ <Help entry={H.claim_age} /></h3>
            <span class="muted small">âge légal {ageLabel(est.legal_age_months)} · {est.required_quarters} trimestres exigés · taux plein automatique à 67 ans</span>
          </div>
          <table class="claims">
            <thead><tr><th></th><th>Âge</th><th>Date</th><th class="right">Trimestres</th><th>Taux</th><th class="right">Net / mois</th></tr></thead>
            <tbody>
              {#each est.claims as c (c.age_months)}
                <tr class:chosen={c.age_months === est.chosen.age_months}>
                  <td><input type="radio" name="claim-{rec.person_id}" checked={c.age_months === est.chosen.age_months} onchange={() => chooseAge(c.age_months)}
                    aria-label="Partir à {ageLabel(c.age_months)}" /></td>
                  <td>{ageLabel(c.age_months)}{#if c.age_months === est.legal_age_months}<span class="tag">âge légal</span>{/if}{#if c.age_months === est.full_rate_age_months && c.age_months !== est.legal_age_months}<span class="tag good">taux plein</span>{/if}</td>
                  <td class="muted">{date(c.date)}</td>
                  <td class="right num">{c.quarters}</td>
                  <td class:bad={c.decote_quarters > 0} class:good={c.surcote_quarters > 0}>{claimNote(c)}</td>
                  <td class="right num"><b>{money0(c.net_cents)}</b>{#if c.official}<span class="tag">officiel</span>{/if}</td>
                </tr>
              {/each}
            </tbody>
          </table>
          {#if liberal}<p class="muted small">Les montants saisis restent les mêmes à tout âge : la décote et la surcote des régimes en points ne sont pas calculées.</p>{/if}
          <p class="muted small">Coche un autre âge pour que ton plan et tes projections le suivent. <Help entry={{ text: "Par défaut, Thunes retient le premier âge du taux plein." }} /></p>
        </section>

        <!-- Career -->
        <section class="card">
          <h3>Ta carrière</h3>
          <div class="career">
            <div>
              <span class="muted small">Trimestres validés <Help entry={H.quarters} /></span>
              <b class="num">{est.quarters_now} / {est.required_quarters}</b>
              <div class="progress"><i style:width="{Math.min(100, (est.quarters_now / est.required_quarters) * 100)}%"></i></div>
              <span class="muted small">d'après {est.quarters_source === "relevé" ? "ton relevé" : est.quarters_source === "bulletins" ? "tes bulletins de paie" : "une carrière supposée continue"}{est.quarters_source === "relevé" && current.payslip_years.length ? ", complété par tes bulletins" : ""}</span>
            </div>
            {#if est.agirc_arrco_points_now !== null}
              <div>
                <span class="muted small">Points Agirc-Arrco <Help entry={H.points} /></span>
                <b class="num">{Math.round(est.agirc_arrco_points_now).toLocaleString("fr-FR")}</b>
                <span class="muted small">soit {money0((est.agirc_arrco_points_now * (ov?.point_value ?? 1.4587) * 100) / 12)} brut par mois acquis</span>
              </div>
            {/if}
            {#if rec.status !== "fonctionnaire" && rec.status !== "profession_liberale"}
              <div>
                <span class="muted small">Salaire annuel moyen <Help entry={H.average} /></span>
                <b class="num">{money0(est.average_income_cents)}</b>
                <span class="muted small">{est.years_counted} meilleures années, plafonnées, euros d'aujourd'hui</span>
              </div>
            {/if}
            <div>
              <span class="muted small">Revenu retenu d'ici le départ</span>
              <b class="num">{est.future_income_cents !== null ? `${money0(est.future_income_cents)} / an` : "—"}</b>
              <span class="muted small">brut, d'après {SOURCE[est.future_income_source]}{est.stop_age_months < est.chosen.age_months ? `, jusqu'à ${ageLabel(est.stop_age_months)}` : ""}</span>
            </div>
          </div>
          {#each est.notes as n}<p class="muted small note">{n}</p>{/each}
        </section>
      {/if}

      <!-- Entered data -->
      <section class="card">
        <button class="disclosure" aria-expanded={editOpen} onclick={() => (editOpen = !editOpen)}>
          <h3>{editOpen ? "▾" : "▸"} Compléter ou corriger</h3>
          <span class="muted small">{saving === "saving" ? "Enregistrement…" : saving === "saved" ? "Enregistré" : rec.status === "retraite" ? "situation" : "situation, relevé, âge d'arrêt, autres régimes"}</span>
        </button>
        {#if editOpen}
          <div class="form">
            <label class="field">Situation <Help entry={H.status} />
              <select class="input" bind:value={rec.status} onchange={() => { rec!.status_confirmed = true; if (current) current.ask_retired = false; changed(); }}>
                {#each STATUS as s}<option value={s.value}>{s.label}</option>{/each}
              </select>
            </label>
            {#if rec.status === "retraite"}
              <p class="field muted">Pension nette versée par mois <Help entry={H.current_pension} />
                <span>{current.budget_pension_cents ? `${money0(current.budget_pension_cents)}, d'après ton budget` : "à indiquer en haut de la page"}
                  {#if current.budget_pension_cents}· <button class="bridge" onclick={() => openBudgetEditor()}>modifier</button>{/if}</span></p>
            {:else}
              <label class="field">Date du relevé <Help entry={H.statement_date} />
                <DateField value={rec.statement_date} onchange={(v) => { rec!.statement_date = v || null; changed(); }} /></label>
              <label class="field">Trimestres validés (tous régimes) <Help entry={H.quarters} />
                <input class="input" inputmode="numeric" value={rec.quarters ?? ""} placeholder="ex. 96" onchange={(e) => setInt("quarters", e.currentTarget.value)} /></label>
              {#if rec.status === "salarie" || rec.agirc_arrco_points !== null}
                <label class="field">Points Agirc-Arrco <Help entry={H.points} />
                  <input class="input" inputmode="decimal" value={rec.agirc_arrco_points !== null ? rec.agirc_arrco_points.toLocaleString("fr-FR") : ""} placeholder="ex. 4 812,5"
                    onchange={(e) => setPoints(e.currentTarget.value)} /></label>
              {/if}
              {#if rec.quarters === null && rec.incomes.length === 0}
                <label class="field">Année du premier emploi <Help entry={H.career_start} />
                  <input class="input" inputmode="numeric" value={rec.career_start_year ?? ""} placeholder="ex. 2013" onchange={(e) => setInt("career_start_year", e.currentTarget.value)} /></label>
              {/if}
              {#if rec.status === "fonctionnaire"}
                <label class="field">Traitement indiciaire brut mensuel <Help entry={H.civil_servant} />
                  <input class="input" inputmode="decimal" value={rec.civil_servant_monthly_cents !== null ? amountField(rec.civil_servant_monthly_cents) : ""} placeholder="ex. 2 470"
                    onchange={(e) => setMoney("civil_servant_monthly_cents", e.currentTarget.value)} /></label>
              {/if}
              {#if rec.status !== "sans_activite"}
                <label class="field">Revenu annuel brut actuel <Help entry={H.annual_income} />
                  <input class="input" inputmode="decimal" value={rec.annual_income_cents !== null ? amountField(rec.annual_income_cents) : ""}
                    placeholder={est.future_income_source === "bulletins" || est.future_income_source === "budget" ? `${amountField(est.future_income_cents ?? 0)} (${SOURCE[est.future_income_source]})` : "ex. 44 600"}
                    onchange={(e) => setMoney("annual_income_cents", e.currentTarget.value)} /></label>
                <label class="field">Arrêt de l'activité à (âge) <Help entry={H.stop_age} />
                  <input class="input" inputmode="numeric" value={rec.stop_age_months !== null ? Math.round(rec.stop_age_months / 12) : ""} placeholder="jusqu'au départ"
                    onchange={(e) => setAge("stop_age_months", e.currentTarget.value)} /></label>
              {/if}
              <label class="field">Enfants eus ou élevés <Help entry={H.children} />
                <input class="input" inputmode="numeric" value={rec.children ?? ""} placeholder="ceux du foyer" onchange={(e) => setInt("children", e.currentTarget.value)} /></label>
            {/if}
          </div>
          {#if rec.status !== "retraite" && rec.status !== "profession_liberale"}
            <details class="more" open={rec.child_quarters != null || rec.contributed_quarters != null || rec.scheme_quarters != null}>
              <summary>Cas particuliers : enfants, chômage, plusieurs régimes</summary>
              <div class="form">
                <label class="field">Dont trimestres pour enfants <Help entry={H.child_quarters} />
                  <input class="input" inputmode="numeric" value={rec.child_quarters ?? ""} placeholder="ex. 8" onchange={(e) => setInt("child_quarters", e.currentTarget.value)} /></label>
                {#if rec.status !== "fonctionnaire"}
                  <label class="field">Dont trimestres cotisés <Help entry={H.contributed_quarters} />
                    <input class="input" inputmode="numeric" value={rec.contributed_quarters ?? ""} placeholder="ex. 88" onchange={(e) => setInt("contributed_quarters", e.currentTarget.value)} /></label>
                {/if}
                <label class="field">Dont trimestres dans ton régime actuel <Help entry={H.scheme_quarters} />
                  <input class="input" inputmode="numeric" value={rec.scheme_quarters ?? ""} placeholder="tous" onchange={(e) => setInt("scheme_quarters", e.currentTarget.value)} /></label>
              </div>
            </details>
          {/if}
          {#if rec.status !== "retraite"}
            <div class="sub">
              <h4>Autres régimes <Help entry={H.other} /></h4>
              {#each rec.other as o, i}
                <div class="line">
                  <input class="input" placeholder="ex. Complémentaire des indépendants" bind:value={o.label} onchange={changed} />
                  <input class="input amount" inputmode="decimal" value={o.monthly_gross_cents ? amountField(o.monthly_gross_cents) : ""} placeholder="€ brut / mois"
                    onchange={(e) => { o.monthly_gross_cents = parseAmount(e.currentTarget.value) ?? 0; changed(); }} />
                  <button class="btn ghost" aria-label="Retirer" onclick={() => { rec!.other = rec!.other.filter((_, j) => j !== i); changed(); }}>Retirer</button>
                </div>
              {/each}
              <button class="bridge" onclick={addOther}>+ Ajouter un régime</button>
            </div>
            <div class="sub">
              <h4>Estimations officielles <Help entry={H.official} /></h4>
              {#each rec.official as o, i}
                <div class="line">
                  <span class="muted small">à</span>
                  <input class="input age" inputmode="numeric" value={Math.floor(o.age_months / 12)} aria-label="Âge (ans)"
                    onchange={(e) => { o.age_months = (Number.parseInt(e.currentTarget.value, 10) || 64) * 12 + (o.age_months % 12); changed(); }} />
                  <span class="muted small">ans et</span>
                  <input class="input age" inputmode="numeric" value={o.age_months % 12} aria-label="Mois"
                    onchange={(e) => { o.age_months = Math.floor(o.age_months / 12) * 12 + Math.min(11, Number.parseInt(e.currentTarget.value, 10) || 0); changed(); }} />
                  <span class="muted small">mois :</span>
                  <input class="input amount" inputmode="decimal" value={o.monthly_cents ? amountField(o.monthly_cents) : ""} placeholder="€ / mois"
                    onchange={(e) => { o.monthly_cents = parseAmount(e.currentTarget.value) ?? 0; changed(); }} />
                  <select class="input" bind:value={o.gross} onchange={changed}><option value={true}>brut</option><option value={false}>net</option></select>
                  <button class="btn ghost" onclick={() => { rec!.official = rec!.official.filter((_, j) => j !== i); changed(); }}>Retirer</button>
                </div>
              {/each}
              <button class="bridge" onclick={addOfficial}>+ Ajouter une estimation</button>
            </div>
            {#if rec.incomes.length}
              <p class="muted small">{rec.incomes.length} années de revenus reprises du relevé ({rec.incomes[0].year} à {rec.incomes[rec.incomes.length - 1].year}).
                <button class="bridge" onclick={() => { rec!.incomes = []; changed(); }}>Les retirer</button></p>
            {/if}
          {/if}
        {/if}
      </section>
    {/if}
  {/if}
  {#if ov && !est?.already_retired}
    <details class="more foot"><summary>Règles retenues</summary><p class="muted small">Règles en vigueur au {ov.rules_as_of} : âges et durées après la suspension de la réforme par la loi de financement de la Sécurité sociale pour 2026,
      point Agirc-Arrco à {ov.point_value.toLocaleString("fr-FR")} €. CSG, CRDS et Casa : {shareOf(est?.chosen.social_rate ?? 0)}, d'après la pension estimée de ton foyer.
      Estimation indicative ; seule ta caisse fait foi
      (<button class="bridge" onclick={() => fileInput?.click()}>relevé info-retraite</button>).</p></details>
  {/if}
</div>

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .card { display: flex; flex-direction: column; gap: 10px; }
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; flex-wrap: wrap; }
  h3 { font-size: 15px; margin: 0; }
  h4 { font-size: 13px; margin: 0 0 6px; }
  p { margin: 0; }
  .hero-head { display: flex; justify-content: space-between; gap: 16px; flex-wrap: wrap; align-items: flex-start; }
  .hero-head > div:first-child { display: flex; flex-direction: column; gap: 4px; }
  .hero-actions { display: flex; flex-direction: column; align-items: flex-end; gap: 4px; }
  .big { font-size: 30px; }
  .unit { font-size: 15px; font-weight: 500; color: var(--text-secondary); }
  .split, .career { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(170px, 100%), 1fr)); gap: 14px; }
  .split div, .career > div { display: flex; flex-direction: column; gap: 2px; }
  .split b, .career b { font-size: 17px; }
  .progress { height: 6px; background: var(--surface-3); border-radius: 3px; overflow: hidden; margin: 4px 0; }
  .progress i { display: block; height: 100%; background: var(--accent); }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { text-align: left; font-weight: 500; color: var(--text-secondary); padding: 6px 8px; border-bottom: 1px solid var(--border); }
  td { padding: 7px 8px; border-bottom: 1px solid var(--border); }
  tr:last-child td { border-bottom: none; }
  .claims tr.chosen td { background: var(--surface-2); }
  .right { text-align: right; }
  .num { font-variant-numeric: tabular-nums; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .error { color: var(--bad); }
  td.bad { color: var(--bad); }
  td.good { color: var(--good); }
  .tag { margin-left: 6px; font-size: 12px; padding: 1px 6px; border-radius: 8px; background: var(--surface-3); color: var(--text-secondary); }
  .tag.good { color: var(--good); }
  .ev { color: var(--text-secondary); font-size: 12px; font-family: ui-monospace, monospace; word-break: break-word; }
  .years { margin-top: 6px; }
  .row { display: flex; gap: 8px; flex-wrap: wrap; }
  .miss { display: flex; justify-content: space-between; gap: 12px; align-items: baseline; font-size: 13px; }
  .note { line-height: 1.5; }
  .disclosure { all: unset; cursor: pointer; display: flex; justify-content: space-between; align-items: baseline; gap: 12px; }
  .disclosure:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .form { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(240px, 100%), 1fr)); gap: 12px; }
  .field { display: flex; flex-direction: column; gap: 4px; font-size: 13px; }
  .sub { border-top: 1px solid var(--border); padding-top: 10px; }
  .line { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; margin-bottom: 6px; }
  .line .input { flex: 1; min-width: 120px; }
  .line .amount { max-width: 140px; }
  .line .age { max-width: 60px; min-width: 50px; flex: 0; }
  .foot { line-height: 1.5; }
  .ask { border: 1px solid var(--accent); }
  .pension-entry { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .pension-entry .input { max-width: 140px; font-size: 20px; }
  /* Phone: age, then pension on the first line; date, quarters and rate under it. */
  @media (max-width: 640px) {
    .claims thead { display: none; }
    .claims, .claims tbody { display: block; }
    .claims tr { display: flex; flex-wrap: wrap; align-items: baseline; column-gap: 10px; padding: 8px 4px; border-bottom: 1px solid var(--border); }
    .claims tr.chosen { background: var(--surface-2); }
    .claims tr.chosen td { background: none; }
    .claims td { display: block; padding: 0; border: none; }
    .claims td:nth-child(1) { order: 1; align-self: center; }
    .claims td:nth-child(2) { order: 2; flex: 1 1 calc(100% - 140px); font-weight: 550; }
    .claims td:nth-child(6) { order: 3; }
    .claims td:nth-child(3), .claims td:nth-child(4), .claims td:nth-child(5) { order: 4; font-size: 12px; }
    .claims td:nth-child(4) { color: var(--text-secondary); }
    .claims td:nth-child(3) { margin-left: 26px; }
    .claims td:nth-child(4)::after { content: " trimestres"; }
  }
</style>
