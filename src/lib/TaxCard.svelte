<script lang="ts">
  // "Mon impôt" (Revenus et impôt › Salaire): the single source of the tax bracket.
  // The entered avis d'impôt (tax notice) is authoritative; without it, Thunes estimates from the payslips
  // and the budget's income. The bracket is then used for the PER, projections and
  // the progressive-scale option for crypto.
  import { api, errorMessage, type NoticeReading, type TaxEstimate, type TaxNotice } from "./api";
  import { dropzone } from "./drop.svelte";
  import Help from "./Help.svelte";
  import SourceLink from "./SourceLink.svelte";
  import UnionNotice from "./UnionNotice.svelte";
  import { GLOSSARY, TAX_HELP } from "./help";
  import { amountField, date as fmtDate, money0, parseAmount, parseDecimal, shareOf } from "./format";
  import { go, nav } from "./nav.svelte";

  let { tax, declarationGain = 0, onChanged = () => {} }: { tax: TaxEstimate | null; declarationGain?: number; onChanged?: () => void } = $props();

  let editing = $state(false);
  let error = $state("");
  let saving = $state(false);
  let f = $state({ year: "", taxable: "", rfr: "", parts: "", rate: "", room: "", reductions: "", credits: "", alone: false, extra: "" });

  // Notice read from a file (PDF or photo): shown above the form until saved.
  let reading = $state<NoticeReading | null>(null);
  let readingBusy = $state(false);
  let fileInput = $state<HTMLInputElement | null>(null);
  const NOTICE_FILES = [".pdf", ".jpg", ".jpeg", ".png", ".tif", ".tiff", ".webp"];

  // Overseas, the tax is lower than what Thunes computes: said next to the figure.
  let overseas = $state(false);
  $effect(() => {
    void tax;
    api.financeProfile().then((p) => (overseas = (p?.territory ?? "metropole") !== "metropole")).catch(() => {});
  });

  const num = parseDecimal;
  const cents = (s: string) => (s.trim() ? parseAmount(s) : null);

  // Arriving via "J'ai reçu mon avis d'impôt": the entry form opens by itself.
  $effect(() => {
    if (nav.intent === "tax_notice") {
      nav.intent = null;
      open();
    }
  });

  // Notice dropped elsewhere (bulk import, payslip zone): read here.
  $effect(() => {
    const file = nav.taxNoticeFile;
    if (!file) return;
    nav.taxNoticeFile = null;
    readFile(file);
  });

  async function readFile(file: File | undefined) {
    if (!file || readingBusy) return;
    if (fileInput) fileInput.value = "";
    error = "";
    readingBusy = true;
    try {
      const r = await api.taxNoticeRead(Array.from(new Uint8Array(await file.arrayBuffer())));
      await open();
      const n = r.notice;
      // What the notice gives replaces the form; the rest stays as it was.
      if (n.year != null) f.year = String(n.year);
      if (n.taxable_cents != null) f.taxable = amountField(n.taxable_cents);
      if (n.rfr_cents != null) f.rfr = amountField(n.rfr_cents);
      if (n.parts != null) f.parts = String(n.parts).replace(".", ",");
      if (n.withholding_rate != null) f.rate = String(Math.round(n.withholding_rate * 1000) / 10).replace(".", ",");
      if (n.per_room_cents != null) f.room = amountField(n.per_room_cents);
      if (n.reductions_cents != null) f.reductions = amountField(n.reductions_cents);
      if (n.credits_cents != null) f.credits = amountField(n.credits_cents);
      reading = r;
    } catch (e) {
      error = `${file.name} : ${errorMessage(e)}`;
    } finally {
      readingBusy = false;
    }
  }

  /** Origin of a form field after reading a notice: certified by the code, read in the text, or not found. */
  function origin(key: string): { label: string; title: string; certified: boolean } | null {
    if (!reading) return null;
    if (reading.certified.includes(key)) return { label: "certifié", title: "Garanti par le code 2D-Doc signé par les impôts", certified: true };
    const line = reading.evidence[key];
    return line ? { label: "lu sur l'avis", title: line, certified: false } : null;
  }

  async function open() {
    error = "";
    try {
      const n = await api.taxNotice();
      f = {
        year: n.year ? String(n.year) : String(new Date().getFullYear() - 1),
        taxable: n.taxable_cents != null ? amountField(n.taxable_cents) : "",
        rfr: n.rfr_cents != null ? amountField(n.rfr_cents) : "",
        parts: n.parts != null ? String(n.parts).replace(".", ",") : "",
        rate: n.withholding_rate != null ? String(Math.round(n.withholding_rate * 1000) / 10).replace(".", ",") : "",
        room: n.per_room_cents != null ? amountField(n.per_room_cents) : "",
        reductions: n.reductions_cents != null ? amountField(n.reductions_cents) : "",
        credits: n.credits_cents != null ? amountField(n.credits_cents) : "",
        alone: n.lives_alone ?? false,
        extra: n.extra_part ?? "",
      };
      editing = true;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  // More parts than the family explains: the reason decides the cap of the saving.
  const moreParts = $derived.by(() => {
    const p = num(f.parts);
    return p !== null && !!tax && p - tax.computed_parts >= 0.25;
  });

  // Checks are never blocking: we flag, the user decides.
  const warnings = $derived.by(() => {
    const out: string[] = [];
    const parts = num(f.parts);
    if (parts !== null && tax && !(moreParts && f.extra) && Math.abs(parts - tax.computed_parts) >= 0.25)
      out.push(`${String(parts).replace(".", ",")} parts sur l'avis, Thunes en compte ${String(tax.computed_parts).replace(".", ",")} d'après ton foyer : un enfant en garde alternée, une personne invalide ? Sinon, vérifie les personnes du foyer.`);
    if (parts !== null && (parts < 1 || (parts * 4) % 1 !== 0)) out.push("Le nombre de parts va de 1 à 10, par quarts de part (1 ; 1,5 ; 2,25…).");
    const t = cents(f.taxable);
    if (t !== null && tax && !tax.from_notice && tax.taxable_cents > 0) {
      const r = t / tax.taxable_cents;
      if (r < 0.7 || r > 1.4)
        out.push(`Revenu imposable très différent de l'estimation tirée de tes bulletins (${money0(tax.taxable_cents)}) : l'avis porte-t-il bien sur le foyer entier et sur la bonne année ?`);
    }
    const rate = num(f.rate);
    if (rate !== null && (rate < 0 || rate > 45)) out.push("Le taux de prélèvement est compris entre 0 et 45 %.");
    if (rate !== null && rate > 0 && rate < 1) out.push(`Taux de ${f.rate} % : tu voulais écrire ${String(rate * 100).replace(".", ",")} % ?`);
    const red = cents(f.reductions);
    if (red !== null && tax && red > tax.tax_cents && tax.tax_cents > 0)
      out.push(`Réductions plus élevées que ton impôt (${money0(tax.tax_cents)}) : la part en trop est perdue, et un versement PER ne te ferait rien gagner.`);
    const y = num(f.year);
    if (y !== null && y < new Date().getFullYear() - 2) out.push("Cet avis date de plus de deux ans : saisis le dernier reçu pour des chiffres à jour.");
    return out;
  });

  async function save() {
    const notice: TaxNotice = {
      year: num(f.year),
      taxable_cents: cents(f.taxable),
      rfr_cents: cents(f.rfr),
      parts: num(f.parts),
      withholding_rate: num(f.rate) !== null ? num(f.rate)! / 100 : null,
      per_room_cents: cents(f.room),
      lives_alone: f.alone || null,
      reductions_cents: cents(f.reductions),
      credits_cents: cents(f.credits),
      extra_part: moreParts && f.extra ? (f.extra as TaxNotice["extra_part"]) : null,
    };
    const bad = ([["taxable", "revenu imposable"], ["rfr", "revenu fiscal de référence"], ["room", "plafond épargne retraite"], ["reductions", "réductions d'impôt"], ["credits", "crédits d'impôt"]] as const)
      .filter(([k]) => f[k].trim() && cents(f[k]) === null)
      .map(([, l]) => l);
    if (bad.length) {
      error = `Montant illisible : ${bad.join(", ")}. Écris par exemple 54 000 ou 54000,50.`;
      return;
    }
    saving = true;
    try {
      await api.setTaxNotice(notice);
      editing = false;
      reading = null;
      error = "";
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      saving = false;
    }
  }
  async function clear() {
    await api.setTaxNotice({ year: null, taxable_cents: null, rfr_cents: null, parts: null, withholding_rate: null, per_room_cents: null, lives_alone: null, reductions_cents: null, credits_cents: null, extra_part: null });
    editing = false;
    onChanged();
  }
  const parts = (p: number) => `${String(p).replace(".", ",")} part${p > 1 ? "s" : ""}`;
</script>

{#snippet tag(key: string)}
  {@const o = origin(key)}
  {#if o}<span class="tag" class:certified={o.certified} title={o.title}>{o.label}</span> {/if}
{/snippet}

<div class="card tax" use:dropzone={{ accept: NOTICE_FILES, multiple: false, label: "ton avis d'impôt (PDF ou photo)", disabled: readingBusy, onFiles: (fs) => readFile(fs[0]) }}>
  <div class="card-head">
    <h3>Mon impôt</h3>
    <span class="badge" class:ok={tax?.from_notice}>{tax?.from_notice ? "d'après ton avis" : "estimé"}</span>
  </div>
  {#if tax && !tax.from_notice}
    <UnionNotice version={tax.tax_cents} consequence="En concubinage, chacun fait sa propre déclaration : l'impôt réel peut être plus élevé." />
  {/if}
  {#if tax}
    <div class="figures">
      <div><span class="muted small">Impôt sur le revenu</span><b>{money0(tax.tax_cents)}</b><span class="muted small">par an{tax.average_rate !== null ? ` · ${shareOf(tax.average_rate)} en moyenne` : ""}</span></div>
      <div><span class="muted small">Tranche <Help topic="glossary.tmi" /></span><b>{shareOf(tax.marginal_rate)}</b>
        {#if Math.abs(tax.effective_rate - tax.marginal_rate) >= 0.01}<span class="muted small">1 000 € de plus coûtent {money0(Math.round(tax.effective_rate * 100000))} <Help entry={GLOSSARY.tmi_reelle} /></span>{/if}</div>
      <div><span class="muted small">Foyer fiscal</span><b>{parts(tax.parts)}</b>
        <button class="bridge" onclick={() => go("famille", "foyer")}>{tax.from_notice ? "Mon foyer" : "calculées d'après ton foyer"}</button></div>
    </div>
    {#if tax.high_income_note}<p class="field-warn small">{(tax.high_income_cents ?? 0) > 0 ? `S'y ajoutent ${money0(tax.high_income_cents ?? 0)} de` : "S'y ajoute la"} {tax.high_income_note} <SourceLink id="high_income" /></p>{/if}
    {#if tax.parts_note}<p class="field-warn small">{tax.parts_note}</p>{/if}
    {#if overseas}<p class="field-warn small">Tu habites outre-mer : la réduction d'impôt qui s'y applique n'est pas déduite. Ton impôt réel est plus bas, l'économie d'un versement PER aussi. <SourceLink id="income_tax_calculation" /></p>{/if}
    {#if declarationGain > 0}
      <p class="small">Avec ta déclaration : jusqu'à <b>{money0(declarationGain)}</b> de moins. <button class="bridge" onclick={() => document.getElementById("declaration")?.scrollIntoView({ behavior: "smooth", block: "start" })}>Voir les cases</button></p>
    {/if}
    <!-- The calculation, on demand (audit v19, R5). -->
    <details class="more"><summary>Comment c'est calculé</summary><p class="muted small">
      Revenu imposable {money0(tax.taxable_cents)}.
      {#if tax.qf_capped}Le quotient familial est plafonné : tes enfants réduisent l'impôt de {money0(tax.qf_half_part_cap_cents)} par demi-part au plus, donc ta tranche reste {shareOf(tax.marginal_rate)}.{/if}
      {#if tax.decote_cents > 0}Une décote de {money0(tax.decote_cents)} s'applique (petits impôts).{/if}
      {#if tax.reductions_cents > 0}Après tes réductions d'impôt ({money0(tax.reductions_cents)}), il reste {money0(tax.net_tax_cents)} à payer{tax.net_tax_cents === 0 && tax.tax_cents > tax.reductions_cents ? " (moins de 61 €, non réclamés)" : ""}.{/if}
      {#if tax.from_notice}Calcul au barème des revenus {tax.income_year}, l'année de ton avis.{/if}
      {#if tax.credits_cents > 0}Tes crédits d'impôt ({money0(tax.credits_cents)}) te sont remboursés ou déduits en plus.{/if}
      {#if !tax.from_notice}Estimation{tax.rules_note ? "" : ` au barème des revenus ${tax.income_year}`} d'après tes salaires (abattement de 10 % par personne) et les revenus de ton budget, {tax.reductions_cents || tax.credits_cents ? "avec les réductions et crédits d'impôt saisis" : "sans réductions ni crédits d'impôt"}. Ton avis d'impôt fait foi : dépose son PDF ici pour des conseils exacts.{/if}
      Non calculés : l'année d'un mariage, d'un pacs, d'une séparation ou d'un décès, et les règles propres à l'outre-mer. <SourceLink id="income_tax_scale" />
    </p></details>
    {#if tax.rules_note}<p class="field-warn small">{tax.rules_note} <SourceLink id="income_tax_scale" /></p>{/if}
  {:else}
    <p class="muted small">Thunes ne connaît pas encore tes revenus. Saisis ton dernier avis d'impôt (ou tes bulletins de paie) : ta tranche sert à chiffrer le PER, l'intéressement, les projections et l'impôt sur tes cryptos.</p>
  {/if}

  <input type="file" accept={NOTICE_FILES.join(",")} hidden bind:this={fileInput} onchange={(e) => readFile((e.target as HTMLInputElement).files?.[0])} />
  {#if !editing}
    <div class="actions">
      <button class="btn primary" disabled={readingBusy} onclick={() => fileInput?.click()}>{readingBusy ? "Lecture de l'avis…" : "Lire mon avis (PDF ou photo)"}</button>
      <button class="btn ghost" onclick={open}>{tax?.from_notice ? "Modifier à la main" : "Saisir à la main"}</button>
      <Help entry={TAX_HELP.read_notice} />
    </div>
  {:else}
    {#if reading}
      <div class="reading" class:ok={reading.code?.seal === "valid"} class:bad={reading.code?.seal === "invalid"}>
        {#if reading.code?.seal === "valid"}
          <p><b>Avis authentique</b> : le code 2D-Doc est signé par les impôts{reading.code.signed_on ? ` le ${fmtDate(reading.code.signed_on)}` : ""}. L'année, le revenu fiscal de référence et le nombre de parts sont certifiés ; les autres chiffres sont lus dans le texte de l'avis. <Help entry={TAX_HELP.read_notice} /></p>
        {:else if reading.code}
          <p><b>Code 2D-Doc non vérifié</b> : vérifie chaque chiffre avant d'enregistrer.</p>
        {:else}
          <p>Pas de code 2D-Doc lisible{reading.ocr ? " (lecture d'une photo ou d'un scan)" : ""} : chiffres lus dans le texte de l'avis, vérifie-les avant d'enregistrer.</p>
        {/if}
        {#if reading.declarants.length}<p class="muted small">Avis de {reading.declarants.join(" et ")}.</p>{/if}
        {#if reading.tax_cents != null || reading.marginal_rate != null}
          <p class="muted small">
            {#if reading.tax_cents != null}Impôt sur le revenu net de l'avis : {money0(reading.tax_cents)}.{/if}
            {#if reading.marginal_rate != null}Tranche indiquée sur l'avis : {shareOf(reading.marginal_rate)}.{/if}
          </p>
        {/if}
        {#each reading.notes as n}<p class="field-warn">{n}</p>{/each}
      </div>
    {/if}
    <form class="notice" onsubmit={(e) => { e.preventDefault(); save(); }}>
      <label class="field"><span>Revenus de l'année {@render tag("year")}<Help entry={TAX_HELP.year} /></span>
        <input class="input" inputmode="numeric" bind:value={f.year} placeholder={String(new Date().getFullYear() - 1)} /></label>
      <label class="field"><span>Revenu net imposable {@render tag("taxable")}<Help entry={TAX_HELP.taxable} /></span>
        <input class="input" inputmode="decimal" bind:value={f.taxable} placeholder="ex. 54 000" /></label>
      <label class="field"><span>Nombre de parts {@render tag("parts")}<Help entry={TAX_HELP.parts} /></span>
        <input class="input" inputmode="decimal" bind:value={f.parts} placeholder={tax ? String(tax.computed_parts).replace(".", ",") : "ex. 2,5"} /></label>
      <label class="field"><span>Taux de prélèvement à la source (%) {@render tag("withholding")}<Help entry={TAX_HELP.withholding} /></span>
        <input class="input" inputmode="decimal" bind:value={f.rate} placeholder="ex. 7,5" /></label>
      <label class="field"><span>Plafond épargne retraite disponible {@render tag("per_room")}<Help entry={TAX_HELP.per_room} /></span>
        <input class="input" inputmode="decimal" bind:value={f.room} placeholder="ex. 8 610" /></label>
      <label class="field"><span>Revenu fiscal de référence {@render tag("rfr")}<Help entry={TAX_HELP.rfr} /></span>
        <input class="input" inputmode="decimal" bind:value={f.rfr} placeholder="ex. 55 200" /></label>
      <label class="field"><span>Réductions d'impôt (dons, Pinel…) {@render tag("reductions")}<Help entry={TAX_HELP.reductions} /></span>
        <input class="input" inputmode="decimal" bind:value={f.reductions} placeholder="ex. 660" /></label>
      <label class="field"><span>Crédits d'impôt (emploi à domicile, garde…) {@render tag("credits")}<Help entry={TAX_HELP.credits} /></span>
        <input class="input" inputmode="decimal" bind:value={f.credits} placeholder="ex. 2 000" /></label>
      {#if tax && !tax.couple}
        <label class="check"><input type="checkbox" bind:checked={f.alone} /><span>Je vis seul(e) avec mes enfants (case T) <Help entry={TAX_HELP.lives_alone} /></span></label>
      {/if}
      {#if moreParts}
        <label class="field"><span>D'où vient la part en plus ? <Help entry={TAX_HELP.extra_part} /></span>
          <select class="input" bind:value={f.extra}>
            <option value="">Je ne sais pas</option>
            <option value="raised_alone">J'ai élevé seul(e) un enfant (case L)</option>
            <option value="disabled_or_veteran">Invalidité ou ancien combattant</option>
          </select></label>
      {/if}
      {#each warnings as w}<p class="field-warn">{w}</p>{/each}
      <p class="muted small">Tous les champs sont facultatifs : un champ vide garde l'estimation.</p>
      <div class="actions">
        <button class="btn primary" disabled={saving}>Enregistrer</button>
        <button type="button" class="btn ghost" onclick={() => { editing = false; reading = null; }}>Annuler</button>
        {#if !reading}<button type="button" class="btn ghost" disabled={readingBusy} onclick={() => fileInput?.click()}>{readingBusy ? "Lecture…" : "Lire mon avis (PDF ou photo)"}</button>{/if}
        {#if tax?.from_notice}<button type="button" class="btn ghost" onclick={clear}>Revenir à l'estimation</button>{/if}
      </div>
    </form>
  {/if}
  {#if error}<p class="error">{error}</p>{/if}
</div>

<style>
  .card-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .badge { font-size: 12px; padding: 2px 8px; border-radius: 999px; background: var(--surface-2); color: var(--text-secondary); }
  .badge.ok { color: var(--pos, var(--text-primary)); }
  .figures { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(150px, 100%), 1fr)); gap: 12px; margin: 8px 0; }
  .figures > div { display: flex; flex-direction: column; gap: 2px; }
  .figures b { font-size: 20px; }
  .notice { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(220px, 100%), 1fr)); gap: 10px; margin-top: 10px; }
  .notice .check, .notice .field-warn, .notice .muted, .notice .actions { grid-column: 1 / -1; }
  .actions { display: flex; gap: 8px; flex-wrap: wrap; margin-top: 10px; }
  .field { display: flex; flex-direction: column; gap: 4px; }
  .small { font-size: 13px; }
  .reading { margin-top: 10px; padding: 10px 12px; border-radius: 8px; background: var(--surface-2); display: flex; flex-direction: column; gap: 4px; }
  .reading p { margin: 0; }
  .reading.ok { border-left: 3px solid var(--pos, var(--text-primary)); }
  .reading.bad { border-left: 3px solid var(--neg, var(--text-primary)); }
  .tag { font-size: 11px; padding: 0 6px; border-radius: 999px; background: var(--surface-2); color: var(--text-secondary); }
  .tag.certified { color: var(--pos, var(--text-primary)); font-weight: 600; }
</style>
