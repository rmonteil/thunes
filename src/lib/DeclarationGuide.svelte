<script lang="ts">
  // « Ma déclaration » (Revenus et impôt › Mon impôt): the boxes of the income
  // tax return that apply to the household, computed by the
  // salary::declaration engine from the data already in Thunes. Each line says
  // what to report and where; the general rule is in the « ? » bubble, which comes
  // from the single DECLARATION_HELP catalog (help.ts).
  import { api, errorMessage, type DeclarationBucket, type DeclarationCorrection, type DeclarationGroup, type DeclarationGuide, type DeclarationItem, type DeclarationLink, type DeclarationOp, type Scope } from "./api";
  import Help from "./Help.svelte";
  import Seg from "./Seg.svelte";
  import { DECLARATION_HELP } from "./help";
  import { date as fmtDate, money, money0 } from "./format";
  import { go, openCrypto, openFreelance, openOperations, openRetirement, openTaxNotice } from "./nav.svelte";

  let { scope, version = 0, gain = $bindable(0) }: { scope: Scope; version?: number; gain?: number } = $props();

  /** Lines fed by transactions, in plain words (« Mettre dans… » menu). */
  const BUCKETS: { id: DeclarationBucket; label: string; income?: boolean }[] = [
    { id: "dons", label: "Dons" },
    { id: "emploi_domicile", label: "Emploi à domicile" },
    { id: "garde_enfant", label: "Garde d'enfant hors du domicile" },
    { id: "pension_alimentaire", label: "Pension alimentaire versée" },
    { id: "syndicat", label: "Cotisations syndicales" },
    { id: "pension_recue", label: "Pension alimentaire reçue", income: true },
  ];
  const bucketLabel = (b: DeclarationBucket | null) => BUCKETS.find((x) => x.id === b)?.label ?? "";
  let opsOpen = $state<Record<string, boolean>>({});
  let correctionsOpen = $state(false);
  let busyOp = $state<number | null>(null);
  let reload = $state(0);

  let guide = $state<DeclarationGuide | null>(null);
  let error = $state("");
  let open = $state<Record<string, boolean>>({});
  let reopened = $state<Record<string, boolean>>({});
  let nudged = $state<string | null>(null);
  const ORDER_KEY = "thunes.declaration.order";
  let order = $state<"priorite" | "declaration">((typeof localStorage !== "undefined" && localStorage.getItem(ORDER_KEY) === "declaration") ? "declaration" : "priorite");

  $effect(() => {
    void version;
    void reload;
    const s = JSON.parse(JSON.stringify(scope)) as Scope;
    api
      .declarationGuide(s)
      .then((g) => {
        guide = g;
        gain = g.total_gain_cents;
        error = "";
      })
      .catch((e) => (error = errorMessage(e)));
  });

  const GROUPS: { id: DeclarationGroup; title: string }[] = [
    { id: "oublier", title: "À ne pas oublier" },
    { id: "gagner", title: "Peut te faire gagner de l'argent" },
    { id: "verifier", title: "À vérifier" },
  ];

  /** Forms in plain words; the code stays in the tooltip. */
  const FORM_LABEL: Record<string, string> = {
    "2042": "Déclaration principale",
    "2042 C": "Annexe plus-values et revenus divers",
    "2042 C PRO": "Annexe indépendants",
    "2042 RICI": "Annexe réductions et crédits",
    "3916-bis": "Formulaire comptes crypto",
    "3916": "Formulaire comptes à l'étranger",
    "2086": "Formulaire ventes de cryptos",
    "2044": "Annexe loyers au réel",
  };

  /** Sections to tick first on impots.gouv.fr, otherwise the boxes don't appear. */
  const ANNEXES: Record<string, string> = {
    "2042 C PRO": "Revenus des indépendants (2042 C PRO)",
    "2042 RICI": "Réductions et crédits d'impôt (2042 RICI)",
    "2044": "Revenus fonciers (2044)",
    "3916": "Comptes à l'étranger (3916)",
    "3916-bis": "Comptes à l'étranger (3916-bis)",
    "2086": "Plus-values de cryptos (2086)",
    "2042 C": "Plus-values et gains divers (2042 C)",
  };

  const LINKS: Record<DeclarationLink, { label: string; run: () => void }> = {
    payslips: { label: "Mes bulletins", run: () => go("revenus", "salaire") },
    freelance: { label: "Mes factures", run: () => openFreelance() },
    plan: { label: "Voir mon plafond PER", run: () => scrollTo("per-card") },
    crypto_tax: { label: "Préparer le formulaire", run: () => openCrypto("impots") },
    accounts: { label: "Mes comptes", run: () => go("patrimoine", "comptes") },
    realty: { label: "Mes biens et crédits", run: () => go("patrimoine", "immobilier") },
    operations: { label: "Voir les opérations", run: () => openOperations({}) },
    family: { label: "Mon foyer", run: () => go("famille", "foyer") },
    tax_notice: { label: "Mon avis d'impôt", run: () => openTaxNotice() },
    passive: { label: "Revenus du patrimoine", run: () => go("revenus", "patrimoine") },
    retirement: { label: "Ma retraite", run: () => openRetirement() },
  };

  function scrollTo(id: string) {
    document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" });
  }

  const items = $derived(guide?.items ?? []);
  const todo = $derived(items.filter((i) => i.group !== "regarder"));
  const doneCount = $derived(todo.filter((i) => i.done).length);
  const secured = $derived(todo.filter((i) => i.done && !i.uncertain).reduce((s, i) => s + (i.gain_cents ?? 0), 0));
  const fines = $derived(items.reduce((s, i) => s + (i.fine_cents ?? 0), 0));
  const allDone = $derived(todo.length > 0 && doneCount === todo.length);
  const toLook = $derived(items.filter((i) => i.group === "regarder"));

  /** Within a group: to-do first, then what is done. */
  const byGroup = (g: DeclarationGroup) => items.filter((i) => i.group === g).sort((a, b) => Number(a.done) - Number(b.done));

  /** Order of the online return: number of the first box (1 salaries… 8 miscellaneous), separate forms at the end. */
  function rank(i: DeclarationItem): number {
    if (["3916", "3916-bis", "2086"].includes(i.form)) return 100;
    const c = i.cases[0]?.code ?? "";
    const n = Number(c[0]);
    return c && Number.isFinite(n) ? n * 10 : 0;
  }
  const inOrder = $derived(todo.slice().sort((a, b) => rank(a) - rank(b)));
  const annexes = $derived([...new Set(todo.map((i) => ANNEXES[i.form]).filter(Boolean))]);

  function setOrder(v: "priorite" | "declaration") {
    order = v;
    try {
      localStorage.setItem(ORDER_KEY, v);
    } catch {
      /* local storage unavailable: the choice holds for the session */
    }
  }

  /** Where to start: a fine to avoid, then the biggest gain, then the rest. */
  function start() {
    const left = todo.filter((i) => !i.done);
    const first = left.find((i) => i.fine_cents) ?? left.slice().sort((a, b) => (b.gain_cents ?? 0) - (a.gain_cents ?? 0))[0];
    if (!first) return;
    if (first.group === "verifier") reopened = { ...reopened, verifier: true };
    nudged = first.id;
    open = { ...open, [first.id]: true };
    requestAnimationFrame(() => document.getElementById(`decl-${first.id}`)?.scrollIntoView({ behavior: "smooth", block: "center" }));
  }

  async function toggle(item: DeclarationItem) {
    const done = !item.done;
    item.done = done;
    if (nudged === item.id) nudged = null;
    try {
      await api.declarationCheck(item.id, done);
      error = "";
    } catch (e) {
      item.done = !done;
      error = `Impossible d'enregistrer : ${errorMessage(e)}`;
    }
  }

  /** Removes a transaction from a line, puts it in another, or cancels the correction (null). */
  async function moveOp(op: DeclarationOp, bucket: DeclarationBucket | "aucune" | null) {
    busyOp = op.id;
    try {
      await api.declarationSetOp(op.id, bucket);
      error = "";
      reload++;
    } catch (e) {
      error = `Impossible d'enregistrer : ${errorMessage(e)}`;
    } finally {
      busyOp = null;
    }
  }

  /** Opens the transaction in the Opérations page, where its category can be changed. */
  function recategorize(op: DeclarationOp) {
    openOperations({ text: op.label, from: op.date, to: op.date });
  }

  const correctionText = (c: DeclarationCorrection) =>
    c.chosen
      ? `Mise dans « ${bucketLabel(c.chosen)} »${c.detected ? ` au lieu de « ${bucketLabel(c.detected)} »` : ""}`
      : `Retirée de « ${bucketLabel(c.detected) || "la déclaration"} »`;

  const gainText = (i: DeclarationItem) => {
    if (!i.gain_cents) return "";
    if (i.uncertain) return `≈ ${money0(i.gain_cents)} si ça te concerne`;
    if (i.gain_kind === "credit") return `≈ ${money0(i.gain_cents)} pour toi, même sans impôt`;
    return `≈ ${money0(i.gain_cents)} d'impôt en moins`;
  };
  const TICK_ONLY = ["8UU", "6QR", "2OP", "3CN"];
  const caseText = (c: { code: string; who: string; amount_cents: number | null }) =>
    c.amount_cents === null && TICK_ONLY.includes(c.code)
      ? `Case ${c.code} à cocher`
      : `${c.code}${c.who ? ` (${c.who})` : ""}${c.amount_cents !== null ? ` : ${money0(c.amount_cents)}` : ""}`;

  const month = new Date().getMonth() + 1;
  const calendar = $derived.by(() => {
    if (!guide) return "";
    if (month === 12) return `Avant le 31 décembre : un don ou un versement sur ton PER compte encore pour ${guide.year}.`;
    if (month <= 2) return "Tes attestations (emploi à domicile, dons, PER, banque) arrivent en février.";
    if (month === 3) return "La déclaration en ligne ouvre en avril.";
    if (month <= 6) return "Déclaration ouverte sur impots.gouv.fr : date limite fin mai ou début juin selon ton département.";
    return "";
  });
  const scoped = $derived(scope.persons.length > 0);
</script>

{#snippet row(item: DeclarationItem)}
  {@const checkable = item.group !== "regarder"}
  <li id={`decl-${item.id}`} class:done={item.done} class:nudge={nudged === item.id}>
    <div class="line1">
      {#if checkable}
        <label class="tick">
          <input type="checkbox" checked={item.done} onchange={() => toggle(item)} aria-describedby={`decl-a-${item.id}`} />
          <span class="title">{item.title}</span>
        </label>
      {:else}
        <span class="title">{item.title}</span>
      {/if}
      {#if DECLARATION_HELP[item.help]}<Help entry={DECLARATION_HELP[item.help]} />{/if}
      {#if item.done}<span class="small muted">Fait</span>{/if}
      <span class="right">
        {#if !item.done && item.gain_cents}<span class="gain num">{gainText(item)}</span>{/if}
        {#if !item.done && item.fine_cents}<span class="fine num">jusqu'à {money0(item.fine_cents)} d'amende si oublié</span>{/if}
      </span>
    </div>
    {#if !item.done}
      <div class="body">
        <!-- The sentence repeats the « case : montant » chips: shown with « Détails »,
             or when a chip has no amount (to tick, total to add up) (audit v19, R6). -->
        {#if !item.cases.length || item.cases.some((c) => c.amount_cents === null) || open[item.id]}<p id={`decl-a-${item.id}`} class="action">{item.action}</p>{/if}
        <div class="meta">
          {#each item.cases as c}<span class="chip num">{caseText(c)}</span>{/each}
          <span class="form" title={item.form}>{FORM_LABEL[item.form] ?? item.form}</span>
          {#if guide?.tax_known && !item.gain_cents && !item.uncertain && (item.help === "dons" || item.help === "scolarite")}<span class="small muted">Rien à gagner : tu ne paies pas d'impôt</span>{/if}
          <button class="link" aria-expanded={!!open[item.id]} onclick={() => (open = { ...open, [item.id]: !open[item.id] })}>{open[item.id] ? "Masquer" : "Détails"}</button>
          {#if item.ops.length}
            <button class="link" aria-expanded={!!opsOpen[item.id]} aria-controls={`decl-ops-${item.id}`} onclick={() => (opsOpen = { ...opsOpen, [item.id]: !opsOpen[item.id] })}>
              {opsOpen[item.id] ? "Masquer les opérations" : `Voir ${item.ops.length > 1 ? `les ${item.ops.length} opérations` : "l'opération"}`}
            </button>
          {/if}
        </div>
        {#if opsOpen[item.id] && item.ops.length}
          {@const income = BUCKETS.find((b) => b.id === item.id)?.income ?? false}
          <div class="ops" id={`decl-ops-${item.id}`}>
            <p class="small muted">Comptées dans cette ligne <Help entry={DECLARATION_HELP.operations} /> Une opération n'a rien à faire là ? Retire-la ou mets-la dans la bonne ligne.</p>
            <ul class="oplist">
              {#each item.ops as op (op.id + op.date + op.amount_cents)}
                <li class="op">
                  <span class="small muted num">{fmtDate(op.date)}</span>
                  <span class="oplabel" title={op.label}>{op.label}</span>
                  {#if op.by_user}<span class="small muted">ajoutée par toi</span>{/if}
                  <span class="num opamount">{money(op.amount_cents)}</span>
                  <span class="opacts">
                    {#if op.by_user}
                      <button class="link" disabled={busyOp === op.id} onclick={() => moveOp(op, null)}>Annuler</button>
                    {:else}
                      <button class="link" disabled={busyOp === op.id} onclick={() => moveOp(op, "aucune")}>Retirer de cette ligne</button>
                    {/if}
                    <select
                      class="small"
                      aria-label={`Mettre « ${op.label} » dans une autre ligne`}
                      disabled={busyOp === op.id}
                      onchange={(e) => {
                        const v = (e.currentTarget as HTMLSelectElement).value as DeclarationBucket;
                        if (v) moveOp(op, v);
                      }}
                    >
                      <option value="">Mettre dans…</option>
                      {#each BUCKETS.filter((b) => !!b.income === income && b.id !== item.id) as b}<option value={b.id}>{b.label}</option>{/each}
                    </select>
                    <button class="link" onclick={() => recategorize(op)}>Changer sa catégorie</button>
                  </span>
                </li>
              {/each}
            </ul>
          </div>
        {/if}
        {#if open[item.id]}
          <p class="small detail">{item.detail}</p>
          {#if item.link}<p><button class="bridge small" onclick={LINKS[item.link].run}>{LINKS[item.link].label}</button></p>{/if}
        {/if}
      </div>
    {/if}
  </li>
{/snippet}

{#if guide}
  <section class="card decl" aria-labelledby="decl-title" id="declaration">
    <div class="head">
      <div class="intro">
        <h3 id="decl-title">Ma déclaration {guide.filing_year} <span class="muted">(revenus {guide.year})</span> <Help entry={DECLARATION_HELP.guide} /></h3>
        {#if allDone}
          <p><b>C'est prêt.</b> Tu as tout reporté{guide.total_gain_cents ? ` : environ ${money0(guide.total_gain_cents)} d'impôt en moins` : ""}.</p>
        {:else if todo.length}
          <p><b>{todo.length} case{todo.length > 1 ? "s" : ""} à remplir au printemps {guide.filing_year}.</b> Coche-les au fur et à mesure.</p>
        {/if}
        {#if calendar || guide.partial_year}<p class="small muted">{calendar}{#if guide.partial_year} <span title="Thunes met les montants à jour jusqu'au 31 décembre.">Montants à ce jour.</span>{/if}</p>{/if}
        {#if scoped}<p class="small muted">Ta déclaration est commune à ton foyer fiscal : choisis « Foyer » en haut pour voir toutes les cases.</p>{/if}
      </div>
      {#if guide.tax_known && guide.total_gain_cents > 0}
        <div class="total">
          <span class="small muted">Jusqu'à <Help entry={DECLARATION_HELP.total} /></span>
          <b class="num">{money0(guide.total_gain_cents)}</b>
          <span class="small muted">d'impôt en moins{fines ? ` + ${money0(fines)} d'amende évitée` : ""}</span>
          {#if secured > 0 && !allDone}<span class="small secured num">{money0(secured)} déjà sécurisés</span>{/if}
        </div>
      {/if}
    </div>

    {#if !guide.tax_known}
      <p class="notice small">Pour chiffrer ce que chaque case te fait gagner, Thunes a besoin de ton impôt : <button class="bridge plain" onclick={() => openTaxNotice()}>saisis ton avis d'impôt</button> ou tes bulletins.</p>
    {/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}

    {#if todo.length}
      <div class="progress" role="progressbar" aria-label="Cases faites" aria-valuemin={0} aria-valuemax={todo.length} aria-valuenow={doneCount}>
        <span style={`width: ${(doneCount / todo.length) * 100}%`}></span>
      </div>
      <div class="tools">
        <span class="small muted">{doneCount} sur {todo.length} faite{doneCount > 1 ? "s" : ""}</span>
        {#if !allDone}<button class="btn ghost" onclick={start}>Par où commencer ?</button>{/if}
        <Seg small label="Ordre des cases" value={order} onchange={setOrder} options={[{ value: "priorite", label: "Par priorité" }, { value: "declaration", label: "Dans l'ordre de la déclaration" }]} />
      </div>
    {:else}
      <p class="small muted">Rien à signaler pour l'instant. Ajoute ce que tu as touché en {guide.year} pour que Thunes trouve tes cases :</p>
      <p class="acts">
        <button class="bridge small" onclick={() => go("revenus", "salaire")}>Mes bulletins</button>
        <button class="bridge small" onclick={() => go("revenus", "factures")}>Mes factures</button>
        <button class="bridge small" onclick={() => go("revenus", "patrimoine")}>Mes loyers et placements</button>
      </p>
    {/if}

    {#if order === "declaration" && todo.length}
      {#if annexes.length}
        <div class="annexes small">
          <b>Sur impots.gouv.fr, coche d'abord ces rubriques</b> (sinon leurs cases n'apparaissent pas) : {annexes.join(" ; ")}.
        </div>
      {/if}
      <ul>
        {#each inOrder as item (item.id)}{@render row(item)}{/each}
      </ul>
    {:else}
      {#each GROUPS as g}
        {@const list = byGroup(g.id)}
        {@const left = list.filter((i) => !i.done).length}
        {#if list.length}
          {@const foldable = left === 0 || g.id === "verifier"}
          {@const folded = foldable && !reopened[g.id]}
          <div class="group" data-group={g.id}>
            <h4>
              {#if left === 0}✓ {/if}{g.title}
              <span class="count">{left === 0 ? `tout est fait (${list.length})` : left}</span>
              <Help entry={DECLARATION_HELP[`groupe_${g.id}`]} />
              {#if foldable}
                <button class="link" aria-expanded={!folded} onclick={() => (reopened = { ...reopened, [g.id]: folded })}>{folded ? (left === 0 ? "Revoir" : "Afficher") : "Replier"}</button>
              {/if}
            </h4>
            {#if folded && left > 0}
              <p class="small muted">Déjà prérempli par les impôts : compare en quelques secondes avec ce que Thunes connaît.</p>
            {/if}
            {#if !folded}
              <ul>
                {#each list as item (item.id)}{@render row(item)}{/each}
              </ul>
            {/if}
          </div>
        {/if}
      {/each}
    {/if}

    {#if toLook.length}
      <div class="group" data-group="regarder">
        <h4>À regarder si ça te concerne <Help entry={DECLARATION_HELP.groupe_regarder} /></h4>
        <ul>
          {#each toLook as item (item.id)}{@render row(item)}{/each}
        </ul>
      </div>
    {/if}

    {#if guide.corrections.length}
      <div class="group corrections">
        <h4>
          Opérations corrigées <span class="count">{guide.corrections.length}</span>
          <Help entry={DECLARATION_HELP.corrections} />
          <button class="link" aria-expanded={correctionsOpen} onclick={() => (correctionsOpen = !correctionsOpen)}>{correctionsOpen ? "Replier" : "Afficher"}</button>
        </h4>
        {#if correctionsOpen}
          <ul class="oplist">
            {#each guide.corrections as c (c.op.id)}
              <li class="op">
                <span class="small muted num">{fmtDate(c.op.date)}</span>
                <span class="oplabel" title={c.op.label}>{c.op.label}</span>
                <span class="num opamount">{money(c.op.amount_cents)}</span>
                <span class="small muted">{correctionText(c)}</span>
                <span class="opacts">
                  <button class="link" disabled={busyOp === c.op.id} onclick={() => moveOp(c.op, null)}>Annuler</button>
                  <button class="link" onclick={() => recategorize(c.op)}>Changer sa catégorie</button>
                </span>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    {/if}

    {#if guide.nothing_to_declare.length}
      <p class="small muted">Rien à déclarer pour : {guide.nothing_to_declare.join(" ; ")}.</p>
    {/if}
    <p class="small muted">Estimations : la notice des impôts fait foi.</p>
  </section>
{:else if error}
  <p class="error" role="alert">{error}</p>
{/if}

<style>
  .decl { display: flex; flex-direction: column; gap: 12px; scroll-margin-top: 16px; }
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; flex-wrap: wrap; }
  .intro { display: flex; flex-direction: column; gap: 4px; }
  h3 { font-size: 15px; margin: 0 0 2px; }
  h4 { font-size: 14px; margin: 0; display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .count { font-size: 12px; padding: 0 8px; border-radius: 999px; background: var(--surface-2); color: var(--text-secondary); }
  .total { display: flex; flex-direction: column; align-items: flex-end; text-align: right; }
  .total b { font-size: 22px; color: var(--good); }
  .secured { color: var(--good); }
  .notice { padding: 8px 12px; border-radius: 8px; background: var(--surface-2); }
  .progress { height: 6px; border-radius: 999px; background: var(--surface-2); overflow: hidden; }
  .progress span { display: block; height: 100%; background: var(--good); transition: width 0.2s; }
  .tools { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
  .annexes { padding: 8px 12px; border-radius: 8px; border: 1px solid var(--border); background: var(--surface-2); }
  .group { display: flex; flex-direction: column; gap: 8px; padding-top: 10px; border-top: 1px solid var(--border); }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 12px; }
  li { display: flex; flex-direction: column; gap: 4px; border-radius: 8px; padding: 2px 4px; scroll-margin: 80px; }
  li.nudge { outline: 2px solid var(--good); outline-offset: 4px; }
  li.done .title { text-decoration: line-through; color: var(--text-secondary); font-weight: 500; }
  .line1 { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .tick { display: inline-flex; align-items: center; gap: 10px; cursor: pointer; }
  .tick input { width: 20px; height: 20px; cursor: pointer; accent-color: var(--good); margin: 0; }
  .tick input:focus-visible { outline: 2px solid var(--link); outline-offset: 2px; }
  .title { font-size: 14px; font-weight: 600; color: var(--text-primary); }
  .right { margin-left: auto; display: inline-flex; gap: 8px; flex-wrap: wrap; justify-content: flex-end; }
  .body { display: flex; flex-direction: column; gap: 4px; padding-left: 30px; }
  .action { font-size: 13px; }
  .meta { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .form { font-size: 12px; color: var(--text-secondary); }
  .gain { font-size: 13px; color: var(--good); font-weight: 600; }
  .fine { font-size: 13px; color: var(--warn); }
  .chip { font-size: 13px; padding: 1px 8px; border-radius: 6px; background: var(--surface-2); border: 1px solid var(--border); }
  .detail { color: var(--text-secondary); }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; font-size: 13px; }
  .acts { display: flex; gap: 12px; flex-wrap: wrap; }
  .ops { display: flex; flex-direction: column; gap: 6px; padding: 8px 10px; border-radius: 8px; background: var(--surface-2); }
  .oplist { gap: 6px; }
  .op { flex-direction: row; flex-wrap: wrap; align-items: center; gap: 8px; padding: 0; }
  .oplabel { font-size: 13px; flex: 1 1 180px; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .opamount { font-size: 13px; }
  .opacts { display: inline-flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .opacts select { font-size: 12px; padding: 2px 4px; }
  .link:disabled { opacity: 0.5; cursor: default; }
  p { margin: 0; }
  .small { font-size: 13px; }
  .muted { color: var(--text-secondary); }
  .num { font-variant-numeric: tabular-nums; }
  .error { color: var(--bad); }
  .bridge.plain { font-size: inherit; }
</style>
