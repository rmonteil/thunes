<script lang="ts">
  import { backdrop } from "./backdrop";
  import Seg from "./Seg.svelte";
  // Éditeur d'une règle de catégorisation, dans un tiroir : texte cherché
  // (contient, commence par, finit par, est exactement, mot entier), conditions
  // facultatives (sens, montant, compte, exception) et aperçu en direct des
  // opérations trouvées avant d'enregistrer.
  import {
    api,
    errorMessage,
    type Account,
    type CategoryRule,
    type MatchKind,
    type RulePreview,
    type RuleSens,
  } from "./api";
  import Autocomplete from "./Autocomplete.svelte";
  import Help from "./Help.svelte";
  import { onMount } from "svelte";
  import { DraftKeeper } from "./drafts.svelte";
  import SavedBadge from "./SavedBadge.svelte";
  import { RULE_HELP as H } from "./help";
  import { MATCH_KINDS, describeRule, keyLabel, keyToCategory, keyToCustom, patternSuggestions, refValue, ruleGroups } from "./financeLabels";
  import { amountField, date, decimalField, money, parseAmount, parseDecimal } from "./format";

  let {
    accounts,
    initial,
    index = null,
    onClose,
    onSaved,
    onDelete = null,
  }: {
    accounts: Account[];
    /** Règle à modifier, ou pré-remplissage d'une nouvelle règle. */
    initial: Partial<CategoryRule>;
    /** Indice de la règle modifiée ; null pour une nouvelle règle. */
    index?: number | null;
    onClose: () => void;
    onSaved: (reclassified: number) => void;
    onDelete?: (() => void) | null;
  } = $props();
  let confirmDelete = $state(false);

  type AmountMode = "tout" | "exact" | "entre";

  // Valeurs de départ figées à l'ouverture du tiroir.
  // svelte-ignore state_referenced_locally
  const init = $state.snapshot(initial) as Partial<CategoryRule>;
  let pattern = $state(init.pattern ?? "");
  let kind = $state<MatchKind>(init.kind ?? "contient");
  let except = $state(init.except ?? "");
  let sens = $state<RuleSens | "">(init.sens ?? "");
  let amountMode = $state<AmountMode>(
    init.min_cents == null && init.max_cents == null ? "tout" : init.min_cents === init.max_cents ? "exact" : "entre",
  );
  let minText = $state(init.min_cents != null ? amountField(init.min_cents) : "");
  let maxText = $state(init.max_cents != null ? amountField(init.max_cents) : "");
  let accountId = $state<number | "">(init.account_id ?? "");
  let category = $state(init.category ? refValue(init.category, init.custom) : "");
  let reclassify = $state(false);
  /** Parts découpées avant le reste : « 20 % en Shopping », « 5 € en Loisirs ». */
  type ShareLine = { value: string; unit: "pct" | "eur"; key: string };
  let shares = $state<ShareLine[]>(
    (init.shares ?? []).map((x) =>
      x.amount_cents != null
        ? { value: amountField(x.amount_cents), unit: "eur" as const, key: refValue(x.category, x.custom) }
        : { value: decimalField(x.percent ?? 0), unit: "pct" as const, key: refValue(x.category, x.custom) },
    ),
  );
  let more = $state(!!(init.except || init.sens || init.min_cents != null || init.max_cents != null || init.account_id != null));

  let preview = $state<RulePreview | null>(null);
  let error = $state("");
  let saving = $state(false);

  const accountName = (id: number) => accounts.find((a) => a.id === id)?.name ?? "Compte supprimé";
  /** Comptes qui ont des opérations : courants et livrets. */
  const opAccounts = $derived(accounts.filter((a) => !a.archived && ["compte_courant", "livret_a", "ldds", "lep", "livret_jeune", "autre_livret", "pel", "cel"].includes(a.kind)));

  const minCents = $derived(amountMode === "tout" ? null : parseAmount(minText));
  const maxCents = $derived(amountMode === "tout" ? null : amountMode === "exact" ? minCents : parseAmount(maxText));
  const amountError = $derived.by(() => {
    if (amountMode === "tout") return "";
    if (!minText.trim()) return amountMode === "exact" ? "Indique le montant." : "";
    if (minCents === null || (amountMode === "entre" && maxCents === null)) return "Montant illisible : écris par exemple 13,49.";
    if (amountMode === "entre" && minCents !== null && maxCents !== null && maxText.trim() && minCents > maxCents) return "Le minimum dépasse le maximum.";
    return "";
  });

  const shareError = $derived.by(() => {
    let pct = 0;
    for (const x of shares) {
      if (!x.key) return "Choisis une catégorie pour chaque part.";
      const v = x.unit === "pct" ? parseDecimal(x.value) : parseAmount(x.value);
      if (v === null || v <= 0) return x.unit === "pct" ? "Pourcentage illisible : écris par exemple 20." : "Montant illisible : écris par exemple 5,90.";
      if (x.unit === "pct") pct += v;
    }
    return pct > 100 ? "Les pourcentages dépassent 100 %." : "";
  });
  const ruleShares = $derived(
    shares.map((x) =>
      x.unit === "pct"
        ? { category: keyToCategory(x.key), custom: keyToCustom(x.key), percent: parseDecimal(x.value) ?? 0, amount_cents: null }
        : { category: keyToCategory(x.key), custom: keyToCustom(x.key), percent: null, amount_cents: parseAmount(x.value) ?? 0 },
    ),
  );
  const sharesText = $derived(
    shares.map((x) => `${x.unit === "pct" ? `${x.value.trim()} %` : `${x.value.trim()} €`} en ${keyLabel(x.key)}`).join(", "),
  );

  /** Règle telle qu'elle serait enregistrée (null si incomplète). */
  const rule = $derived.by((): CategoryRule | null => {
    if (!category || amountError || shareError) return null;
    const p = pattern.trim();
    const min = amountMode === "tout" || !minText.trim() ? null : minCents;
    const max = amountMode === "tout" ? null : amountMode === "exact" ? min : maxText.trim() ? maxCents : null;
    const acc = accountId === "" ? null : Number(accountId);
    if (!p && min === null && max === null && acc === null) return null;
    return {
      pattern: p,
      kind,
      except: except.trim() || null,
      sens: sens || null,
      min_cents: min,
      max_cents: max,
      account_id: acc,
      category: keyToCategory(category),
      custom: keyToCustom(category),
      shares: ruleShares,
    };
  });

  const missing = $derived(
    !pattern.trim() && amountMode === "tout" && accountId === ""
      ? "Indique un texte à chercher (ou, dans « Plus de conditions », un montant ou un compte)."
      : !category
        ? "Choisis la catégorie à donner."
        : shareError,
  );

  /** Conseils non bloquants. */
  const warnings = $derived.by(() => {
    const w: string[] = [];
    const p = pattern.trim();
    if (p && p.length < 3 && kind !== "egal") w.push("Texte très court : il risque de trouver beaucoup d'opérations sans rapport. Vérifie l'aperçu.");
    if (p && kind === "finit_par" && /\d{2}[/.]\d{2}$|\d{4,}$/.test(p))
      w.push("Ce texte finit par une date ou un numéro, qui change souvent d'une opération à l'autre.");
    if (p && kind === "egal" && /\d{2}[/.]\d{2}/.test(p))
      w.push("Le libellé contient une date : « est exactement » ne trouvera que cette opération. « Commence par » est souvent plus utile.");
    return w;
  });

  let seq = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const r = rule;
    const re = reclassify;
    clearTimeout(timer);
    if (!r) {
      preview = null;
      return;
    }
    const n = ++seq;
    timer = setTimeout(async () => {
      try {
        const p = await api.previewCategoryRule(r, index, re);
        if (n === seq) {
          preview = p;
          error = "";
        }
      } catch (e) {
        if (n === seq) error = errorMessage(e);
      }
    }, 200);
  });

  // Brouillon de la règle (une nouvelle, ou la modification d'une règle précise).
  const fields = () => ({ pattern, kind, except, sens, amountMode, minText, maxText, accountId, category, reclassify, more, shares });
  type Fields = ReturnType<typeof fields>;
  // svelte-ignore state_referenced_locally
  const ruleIndex = index;
  const keeper = new DraftKeeper<{ init: Partial<CategoryRule>; f: Fields }>({
    kind: `rule:${ruleIndex ?? "new"}`,
    title: () => (ruleIndex === null ? "Nouvelle règle de catégorie" : "Modification d'une règle de catégorie") + (pattern.trim() ? ` « ${pattern.trim()} »` : ""),
    summary: () => (category ? `vers ${keyLabel(category)}` : "Catégorie pas encore choisie"),
    data: () => ({ init, f: fields() }),
  });
  let pristine: Fields | null = null;
  function restore(f: Fields) {
    ({ pattern, kind, except, sens, amountMode, minText, maxText, accountId, category, reclassify, more } = f);
    shares = f.shares ?? [];
  }
  /** Motifs tirés des libellés des opérations (non classées d'abord). */
  let suggestions = $state<ReturnType<typeof patternSuggestions>>([]);
  function pickPattern(label: string) {
    const s = suggestions.find((x) => x.label === label);
    if (s) kind = s.kind;
  }

  onMount(async () => {
    api.operationsOverview(null, { limit: 3000, sort: "date_desc" })
      .then((o) => (suggestions = patternSuggestions(o.operations)))
      .catch(() => {});
    pristine = $state.snapshot(fields()) as Fields;
    const d = await keeper.load();
    // Une règle existante : repris seulement si c'est bien la même règle.
    if (d && (ruleIndex === null || JSON.stringify(d.data.init) === JSON.stringify(init))) restore(d.data.f);
  });
  async function startOver() {
    await keeper.discard();
    if (pristine) restore(structuredClone(pristine));
    keeper.start();
  }

  async function save() {
    if (!rule) return;
    saving = true;
    try {
      const n = await api.saveCategoryRule(rule, index, reclassify);
      await keeper.finish();
      onSaved(n);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      saving = false;
    }
  }

  function onKey(e: KeyboardEvent) {
    if (!e.defaultPrevented && e.key === "Escape") onClose();
  }
</script>

<svelte:window onkeydown={onKey} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" use:backdrop={onClose}>
  <aside class="drawer" aria-label={index === null ? "Nouvelle règle" : "Modifier la règle"}>
    <header>
      <h2>{index === null ? "Nouvelle règle" : "Modifier la règle"}</h2>
      <button class="btn ghost" onclick={onClose} aria-label="Fermer">✕</button>
    </header>

    <form class="form" onsubmit={(e) => { e.preventDefault(); save(); }}>
      <div class="field">
        <span>Quand le libellé <Help entry={H.pattern} /></span>
        <div class="row">
          <select class="input kind" bind:value={kind} aria-label="Comparaison">
            {#each MATCH_KINDS as m}<option value={m.value}>{m.label}</option>{/each}
          </select>
          <div class="grow"><Autocomplete bind:value={pattern} placeholder="CB CARREFOUR" label="Texte à chercher" autofocus={!init.pattern}
            options={suggestions} onpick={pickPattern} /></div>
        </div>
      </div>

      {#if shares.length}
        <fieldset class="more">
          <legend>Répartir chaque opération <Help entry={H.shares} /></legend>
          {#each shares as x, i (i)}
            <div class="row">
              <span class="money"><input class="input amount" bind:value={x.value} placeholder={x.unit === "pct" ? "20" : "5,00"} aria-label="Part {i + 1}" inputmode="decimal" /></span>
              <select class="input unit" bind:value={x.unit} aria-label="Unité de la part {i + 1}">
                <option value="pct">%</option>
                <option value="eur">€</option>
              </select>
              <span class="muted">en</span>
              <select class="input grow" bind:value={x.key} aria-label="Catégorie de la part {i + 1}">
                <option value="" disabled>Catégorie…</option>
                {#each ruleGroups() as g}<optgroup label={g.label}>{#each g.choices as c}<option value={c.value}>{c.label}</option>{/each}</optgroup>{/each}
              </select>
              <button type="button" class="btn ghost" aria-label="Retirer la part {i + 1}" onclick={() => shares.splice(i, 1)}>✕</button>
            </div>
          {/each}
          <button type="button" class="link" onclick={() => shares.push({ value: "", unit: "pct", key: "" })}>+ Une autre part</button>
        </fieldset>
      {/if}

      <label class="field">
        <span>{shares.length ? "Et le reste en" : "Alors classer en"} <Help entry={H.category} /></span>
        <select class="input" bind:value={category} aria-label="Catégorie">
          <option value="" disabled>Choisir une catégorie…</option>
          {#each ruleGroups() as g}<optgroup label={g.label}>{#each g.choices as c}<option value={c.value}>{c.label}</option>{/each}</optgroup>{/each}
        </select>
      </label>

      {#if !more}
        <button type="button" class="link" onclick={() => (more = true)}>+ Plus de conditions (sens, montant, compte, exception)</button>
      {:else}
        <fieldset class="more">
          <legend>Conditions en plus <span class="muted">(facultatives)</span></legend>
          <label class="field">
            <span>Sauf si le libellé contient <Help entry={H.except} /></span>
            <input class="input" bind:value={except} placeholder="PRIME" />
          </label>
          <div class="field">
            <span>Sens <Help entry={H.sens} /></span>
            <Seg label="Sens" options={[{ value: "", label: "Entrées et sorties" }, { value: "debit", label: "Sorties" }, { value: "credit", label: "Entrées" }]}
              value={sens} onchange={(v) => (sens = v as RuleSens | "")} />
          </div>
          <div class="field">
            <span>Montant <Help entry={H.amount} /></span>
            <div class="row">
              <select class="input kind" bind:value={amountMode} aria-label="Condition sur le montant">
                <option value="tout">n'importe lequel</option>
                <option value="exact">exactement</option>
                <option value="entre">entre</option>
              </select>
              {#if amountMode !== "tout"}
                <span class="money"><input class="input amount" bind:value={minText} placeholder={amountMode === "exact" ? "13,49" : "min"} aria-label={amountMode === "exact" ? "Montant" : "Montant minimum"} aria-invalid={!!amountError} /></span>
                {#if amountMode === "entre"}
                  <span class="muted">et</span>
                  <span class="money"><input class="input amount" bind:value={maxText} placeholder="max" aria-label="Montant maximum" aria-invalid={!!amountError} /></span>
                {/if}
                <span class="muted">€</span>
              {/if}
            </div>
            {#if amountError}<span class="field-error">{amountError}</span>{/if}
          </div>
          <label class="field">
            <span>Compte <Help entry={H.account} /></span>
            <select class="input" bind:value={accountId} aria-label="Compte">
              <option value="">Tous les comptes</option>
              {#each opAccounts as a}<option value={a.id}>{a.name}</option>{/each}
              {#if accountId !== "" && !opAccounts.some((a) => a.id === accountId)}<option value={accountId}>{accountName(Number(accountId))}</option>{/if}
            </select>
          </label>
        </fieldset>
      {/if}

      {#if !shares.length}
        <button type="button" class="link" onclick={() => shares.push({ value: "", unit: "pct", key: "" })}>+ Répartir sur plusieurs catégories (ex. 20 % en Shopping, le reste en Alimentation)</button>
      {/if}

      {#each warnings as w}<p class="warn">⚠ {w}</p>{/each}
      {#if error}<p class="field-error">{error}</p>{/if}

      <section class="preview" aria-live="polite">
        <h3>Aperçu <Help entry={H.priority} label="Quelle règle gagne ?" /></h3>
        {#if missing}
          <p class="muted">{missing}</p>
        {:else if rule && preview}
          <p class="summary">{describeRule(rule, accountName)} → {#if shares.length}{sharesText}, le reste en {/if}<b>{keyLabel(category)}</b></p>
          {#if preview.matched === 0}
            <p class="muted">Aucune opération ne correspond pour l'instant. La règle s'appliquera aux prochaines opérations importées ou synchronisées.</p>
          {:else}
            <p>
              <b>{preview.matched.toLocaleString("fr-FR")} opération{preview.matched > 1 ? "s" : ""}</b> trouvée{preview.matched > 1 ? "s" : ""}
              {#if preview.first && preview.last}du {date(preview.first)} au {date(preview.last)}{/if}
              ({money(preview.total_cents)}),
              dont <b>{preview.changed}</b> change{preview.changed > 1 ? "nt" : ""} de catégorie.
            </p>
            {#if preview.other_rule}
              <p class="muted small">{preview.other_rule} {preview.other_rule > 1 ? "restent" : "reste"} sur une autre de tes règles, plus précise, ou {preview.other_rule > 1 ? "sont des virements" : "est un virement"} entre tes comptes.</p>
            {/if}
            {#if preview.manual || reclassify}
              <label class="check">
                <input type="checkbox" bind:checked={reclassify} />
                {#if reclassify}Les opérations que tu avais classées à la main suivront aussi la règle.
                {:else}Reclasser aussi {preview.manual} opération{preview.manual > 1 ? "s" : ""} que tu avais classée{preview.manual > 1 ? "s" : ""} à la main{/if}
                <Help entry={H.reclassify} />
              </label>
            {/if}
            <table>
              <tbody>
                {#each preview.samples as o (o.id)}
                  <tr class:same={o.before_key === o.after_key}>
                    <td class="nowrap muted">{date(o.date)}</td>
                    <td class="label" title={o.label}>{o.label}{#if o.counterparty}<span class="muted"> · {o.counterparty}</span>{/if}</td>
                    <td class="cat">
                      {#if o.manual}<span class="muted" title="Classée à la main : la règle ne la change pas">{keyLabel(o.before_key)} ✋</span>
                      {:else if o.before_key === o.after_key}<span class="muted">{keyLabel(o.after_key)}</span>
                      {:else}<span class="muted strike">{o.before_key === "inconnu" ? "À classer" : keyLabel(o.before_key)}</span> → {keyLabel(o.after_key)}{/if}
                    </td>
                    <td class="num" class:pos={o.amount_cents > 0}>{money(o.amount_cents)}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
            {#if preview.matched > preview.samples.length}
              <p class="muted small">Et {preview.matched - preview.samples.length} plus ancienne{preview.matched - preview.samples.length > 1 ? "s" : ""}.</p>
            {/if}
          {/if}
        {:else}
          <p class="muted">Calcul…</p>
        {/if}
      </section>

      <footer>
        {#if onDelete}
          {#if confirmDelete}
            <button type="button" class="btn danger" onclick={onDelete}>Oui, supprimer la règle</button>
          {:else}
            <button type="button" class="btn ghost danger" onclick={() => (confirmDelete = true)}>Supprimer la règle</button>
          {/if}
        {/if}
        <SavedBadge keeper={keeper as DraftKeeper<unknown>} what="la règle" onDiscard={startOver} />
        <button type="button" class="btn ghost" onclick={onClose}>Fermer</button>
        <button class="btn primary" disabled={!rule || saving}>{index === null ? "Créer la règle" : "Enregistrer"}</button>
      </footer>
    </form>
  </aside>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); z-index: 20; display: flex; justify-content: flex-end; }
  .drawer { width: min(760px, 96vw); height: 100%; overflow-y: auto; background: var(--bg); padding: 24px; display: flex; flex-direction: column; gap: 16px; box-shadow: var(--shadow); animation: slide 160ms ease-out; }
  .drawer header { display: flex; justify-content: space-between; align-items: center; }
  .drawer h2 { font-size: 18px; margin: 0; }
  @keyframes slide { from { transform: translateX(24px); opacity: 0; } }
  .form { display: flex; flex-direction: column; gap: 14px; }
  .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .grow { flex: 1; min-width: 200px; }
  .kind { width: auto; flex: 0 0 auto; }
  .unit { width: auto; flex: 0 0 auto; }
  .amount { width: 110px; }
  .more { border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 12px 14px; display: flex; flex-direction: column; gap: 12px; margin: 0; }
  legend { font-size: 13px; padding: 0 4px; }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; font-size: 13px; text-align: left; align-self: flex-start; }
  .warn { color: var(--warn); font-size: 13px; margin: 0; }
  .preview { background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius); padding: 14px 16px; display: flex; flex-direction: column; gap: 8px; font-size: 13px; }
  .preview h3 { font-size: 14px; font-weight: 600; margin: 0; display: flex; gap: 6px; align-items: center; }
  .summary { margin: 0; }
  p { margin: 0; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  .check { display: flex; gap: 6px; align-items: center; }
  table { width: 100%; border-collapse: collapse; font-size: 12px; }
  td { padding: 4px 6px; border-bottom: 1px solid var(--border); vertical-align: middle; }
  tr.same td { opacity: 0.6; }
  .label { max-width: 300px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .cat { white-space: nowrap; }
  .strike { text-decoration: line-through; }
  .num { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .nowrap { white-space: nowrap; }
  .pos { color: var(--good); }
  footer { display: flex; gap: 8px; align-items: center; position: sticky; bottom: -24px; background: var(--bg); padding: 12px 0; }
</style>
