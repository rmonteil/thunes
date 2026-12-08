<script lang="ts">
  import { refreshWork } from "./drafts.svelte";
  // Budget › Opérations : boîte « À revoir ». Les nouvelles opérations (synchro,
  // import) se valident d'un clic ou se reclassent ; après deux reclassements
  // identiques, une règle est proposée. Les règles se gèrent dans le panneau
  // « Règles de classement » de la même page (RulesPanel) : ici, on ne fait que les proposer.
  import { api, errorMessage, type Account, type CategoryRule, type OperationsReview, type RuleSuggestion, type Scope } from "./api";
  import Help from "./Help.svelte";
  import { REVIEW_HELP } from "./help";
  import { MATCH_KINDS, groupsFor, keyLabel } from "./financeLabels";
  import { date, money } from "./format";
  import { nav } from "./nav.svelte";

  let {
    scope = null,
    accounts,
    version = 0,
    hideKey = null,
    onChanged,
    onCustomize,
    onRuleCreated,
  }: {
    scope?: Scope | null;
    accounts: Account[];
    version?: number;
    /** Proposition déjà montrée à côté de la liste : pas deux fois. */
    hideKey?: string | null;
    onChanged: () => void;
    onCustomize: (rule: CategoryRule) => void;
    onRuleCreated: (message: string) => void;
  } = $props();

  const SHOWN = 8;
  let data = $state<OperationsReview | null>(null);
  let error = $state("");
  let all = $state(false);
  let busy = $state(false);
  let root = $state<HTMLElement | null>(null);

  async function load() {
    try {
      data = await api.operationsReview(scope ? ($state.snapshot(scope) as Scope) : null);
      error = "";
    } catch (e) {
      error = errorMessage(e);
    }
  }
  $effect(() => {
    void [version, JSON.stringify(scope)];
    load();
  });
  // Ouverte depuis « À reprendre » : on l'amène à l'écran.
  $effect(() => {
    if (nav.resume === "ops-review" && root) {
      nav.resume = null;
      root.scrollIntoView({ behavior: "smooth", block: "start" });
    }
  });

  const accountName = (id: number) => accounts.find((a) => a.id === id)?.name ?? "";
  const kindText = (k: string | undefined) => MATCH_KINDS.find((m) => m.value === (k ?? "contient"))?.label ?? "";
  const suggestions = $derived((data?.suggestions ?? []).filter((s) => s.key !== hideKey));
  const rows = $derived(all ? (data?.operations ?? []) : (data?.operations ?? []).slice(0, SHOWN));
  const proposed = $derived((data?.operations ?? []).filter((o) => o.category_key !== "inconnu"));

  async function run(f: () => Promise<unknown>) {
    busy = true;
    try {
      await f();
      await load();
      onChanged();
      refreshWork();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
  const confirm = (ids: number[]) => run(() => api.markOperationsReviewed(ids));
  const classify = (id: number, key: string) => run(() => (key ? api.setOperationsCategory([id], key) : api.markOperationsReviewed([id])));

  async function accept(s: RuleSuggestion) {
    await run(async () => {
      // Les opérations classées à la main suivent désormais la règle (même catégorie).
      await api.saveCategoryRule(s.rule, null, true);
      onRuleCreated(`✓ Règle créée : « ${s.rule.pattern} » → ${keyLabel(s.category_key)}, ${s.matching} opération${s.matching > 1 ? "s" : ""} concernée${s.matching > 1 ? "s" : ""}. Retrouve-la dans « Règles de classement », en haut de cette page.`);
    });
  }
  const dismiss = (s: RuleSuggestion) => run(() => api.dismissRuleSuggestion(s.key));
</script>

{#if error}<p class="error">{error}</p>{/if}
{#if data && (data.total > 0 || suggestions.length > 0)}
  <section class="card review" bind:this={root} aria-label="À revoir">
    <div class="head">
      <h3>À revoir <Help entry={REVIEW_HELP.review} /></h3>
      {#if data.total}
        <span class="muted small">{data.total} nouvelle{data.total > 1 ? "s" : ""} opération{data.total > 1 ? "s" : ""}{data.unknown ? `, dont ${data.unknown} à classer` : ""}</span>
      {/if}
      <span class="spacer"></span>
      {#if proposed.length > 1}
        <button class="btn small-btn" disabled={busy} onclick={() => confirm(proposed.map((o) => o.id))}
          title="Garde la catégorie proposée pour chacune (les opérations « À classer » restent dans la liste)">Valider les {proposed.length} catégories proposées</button>
      {/if}
    </div>

    {#each suggestions as s (s.key)}
      <div class="suggest">
        <span>Tu as classé {s.count} fois « <b>{s.examples[0]}</b> »{s.count > 1 && s.examples.length > 1 ? " et semblables" : ""} en <b>{keyLabel(s.category_key)}</b>.
          Toujours classer ainsi les {s.rule.sens === "credit" ? "entrées" : "sorties"} dont le libellé {kindText(s.rule.kind)} « {s.rule.pattern} » ?
          <span class="muted small">({s.matching} opération{s.matching > 1 ? "s" : ""} aujourd'hui, et les prochaines)</span>
          <Help entry={REVIEW_HELP.suggestion} /></span>
        <span class="actions">
          <button class="btn primary small-btn" disabled={busy} onclick={() => accept(s)}>Créer la règle</button>
          <button class="btn ghost small-btn" disabled={busy} onclick={() => onCustomize(s.rule)}>Personnaliser…</button>
          <button class="btn ghost small-btn" disabled={busy} onclick={() => dismiss(s)}>Non merci</button>
        </span>
      </div>
    {/each}

    {#if rows.length}
      <table>
        <tbody>
          {#each rows as o (o.id)}
            <tr>
              <td class="nowrap muted">{date(o.date)}</td>
              <td class="acc muted">{accountName(o.account_id)}</td>
              <td class="label" title={o.label}>{o.label}{#if o.counterparty && !o.label.toUpperCase().includes(o.counterparty.toUpperCase())}<span class="muted small"> · {o.counterparty}</span>{/if}</td>
              <td>
                <select class="input cat" class:unknown={o.category_key === "inconnu"} disabled={busy} aria-label="Catégorie"
                  value={o.category_key === "inconnu" ? "" : o.category_key}
                  onchange={(e) => classify(o.id, (e.target as HTMLSelectElement).value)}>
                  {#if o.category_key === "inconnu"}<option value="">À classer…</option>{/if}
                  {#each groupsFor(o.amount_cents) as g}<optgroup label={g.label}>{#each g.choices as c}<option value={c.value}>{c.label}</option>{/each}</optgroup>{/each}
                </select>
              </td>
              <td class="num strong" class:pos={o.amount_cents > 0}>{money(o.amount_cents)}</td>
              <td class="ok-cell">
                <button class="btn ghost small-btn" disabled={busy} onclick={() => confirm([o.id])}
                  title={o.category_key === "inconnu" ? "Laisser sans catégorie" : "La catégorie est bonne"}>{o.category_key === "inconnu" ? "Ignorer" : "✓ OK"}</button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
      {#if data.operations.length > SHOWN}
        <button class="link small" onclick={() => (all = !all)}>{all ? "Réduire" : `Voir les ${data.operations.length - SHOWN} autres`}</button>
      {/if}
    {/if}
  </section>
{/if}

<style>
  .review { background: var(--surface-1); border: 1px solid var(--accent); border-radius: var(--radius); padding: 14px 18px; display: flex; flex-direction: column; gap: 10px; scroll-margin-top: 12px; }
  .head { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  h3 { font-size: 14px; font-weight: 600; margin: 0; }
  .spacer { flex: 1; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  .error { color: var(--bad); margin: 0; }
  .pos { color: var(--good); }
  .suggest { background: color-mix(in srgb, var(--accent) 10%, transparent); border-radius: var(--radius-sm); padding: 8px 12px; display: flex; gap: 10px; align-items: center; justify-content: space-between; flex-wrap: wrap; font-size: 13px; }
  .actions { display: inline-flex; gap: 6px; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  td { padding: 4px 8px; border-bottom: 1px solid var(--border); vertical-align: middle; }
  tr:last-child td { border-bottom: none; }
  .num { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .nowrap { white-space: nowrap; }
  .strong { font-weight: 600; }
  .label { max-width: 420px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .acc { max-width: 130px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .cat { padding: 3px 6px; font-size: 12px; max-width: 190px; }
  .cat.unknown { border-color: var(--series-4); }
  .ok-cell { text-align: right; width: 1%; white-space: nowrap; }
  .small-btn { padding: 4px 10px; font-size: 12px; }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; align-self: flex-start; }
</style>
