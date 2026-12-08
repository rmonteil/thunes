<script lang="ts">
  // Budget › Opérations : panneau « Règles de classement ». LA liste des règles
  // de l'app (il n'y en a pas d'autre) : modifier, voir les opérations, supprimer,
  // et les libellés fréquents encore à classer. L'éditeur (RuleEditor) est ouvert
  // par la page, qui en garde un seul pour la liste, les lignes et les suggestions.
  import { api, errorMessage, type Account, type CategoryRule } from "./api";
  import Help from "./Help.svelte";
  import ResumeBanner from "./ResumeBanner.svelte";
  import { RULE_HELP } from "./help";
  import { describeRule, refLabel, suggestPattern } from "./financeLabels";
  import { money } from "./format";

  let {
    rules,
    unknown = [],
    accounts,
    editing = null,
    onEdit,
    onView,
    onDeleted,
    onResume,
    onClose,
  }: {
    rules: CategoryRule[];
    /** Libellés fréquents encore à classer (indicateurs déjà chargés par la page). */
    unknown?: { label: string; count: number; total_cents: number }[];
    accounts: Account[];
    /** Brouillon ouvert dans l'éditeur (« rule:new », « rule:3 ») : pas de bandeau pour lui. */
    editing?: string | null;
    /** Ouvre l'éditeur : index null = nouvelle règle (pré-remplie ou vide). */
    onEdit: (index: number | null, rule: Partial<CategoryRule>) => void;
    /** Filtre la liste des opérations sur le texte de la règle. */
    onView: (pattern: string) => void;
    onDeleted: (msg: string) => void;
    onResume: (kind: string) => void;
    onClose: () => void;
  } = $props();

  const accountName = (id: number) => accounts.find((a) => a.id === id)?.name ?? "Compte supprimé";

  let error = $state("");
  let filter = $state("");
  /** Règles affichées, avec leur place dans la liste (l'éditeur s'y réfère). */
  const shown = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    const all = rules.map((r, i) => ({ r, i, text: describeRule(r, accountName) }));
    if (!q) return all;
    return all.filter(({ r, text }) => `${text} ${refLabel(r.category, r.custom)}`.toLowerCase().includes(q));
  });


  /** Règle dont la suppression attend une confirmation (deuxième clic sur ✕). */
  let removing = $state<number | null>(null);
  let removingTimer: ReturnType<typeof setTimeout> | undefined;
  async function askDelete(i: number, r: CategoryRule) {
    if (removing !== i) {
      removing = i;
      clearTimeout(removingTimer);
      removingTimer = setTimeout(() => (removing = null), 5000);
      return;
    }
    removing = null;
    error = "";
    try {
      await api.deleteCategoryRule(i, r.pattern);
      await api.deleteDraft(`rule:${i}`);
      onDeleted(`✓ Règle « ${r.pattern || describeRule(r, accountName)} » supprimée. Ses opérations reprennent leur catégorie automatique.`);
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<section class="card rules" id="regles" aria-label="Règles de classement">
  <div class="head">
    <h3>Règles de classement <Help entry={RULE_HELP.what} /> <Help entry={RULE_HELP.priority} /></h3>
    <span class="spacer"></span>
    <button class="btn primary small-btn" onclick={() => onEdit(null, {})}>+ Nouvelle règle</button>
    <button class="btn ghost small-btn" onclick={onClose} aria-label="Fermer les règles de classement">Fermer</button>
  </div>
  <ResumeBanner kinds={["rule"]} hide={editing ? [editing] : []} {onResume} />
  {#if error}<p class="error">{error}</p>{/if}

  {#if rules.length}
    {#if rules.length > 8}
      <input class="input find" type="search" placeholder="Chercher une règle (libellé, catégorie…)" aria-label="Chercher une règle" bind:value={filter} />
    {/if}
    <div class="scroll">
      <table>
        <tbody>
          {#each shown as { r, i, text } (i + ":" + r.pattern)}
            <tr>
              <td class="what"><button class="linklike" title="Modifier la règle" onclick={() => onEdit(i, r)}>{text}</button></td>
              <td class="nowrap">→ {refLabel(r.category, r.custom)}{#if r.shares?.length} <span class="muted small">et {r.shares.length} autre{r.shares.length > 1 ? "s" : ""}</span>{/if}</td>
              <td class="right nowrap">
                <button class="btn ghost tiny" onclick={() => onEdit(i, r)}>Modifier</button>
                {#if r.pattern.trim()}<button class="btn ghost tiny" title="Montrer les opérations dont le libellé contient « {r.pattern} »" onclick={() => onView(r.pattern)}>Voir</button>{/if}
                {#if removing === i}
                  <button class="btn danger tiny" onclick={() => askDelete(i, r)}>Supprimer ?</button>
                {:else}
                  <button class="btn ghost tiny" aria-label="Supprimer la règle {text}" title="Supprimer la règle" onclick={() => askDelete(i, r)}>✕</button>
                {/if}
              </td>
            </tr>
          {:else}
            <tr><td class="muted">Aucune règle ne contient « {filter} ».</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
  {:else}
    <p class="muted small">
      Aucune règle pour l'instant. Crée-en une avec « + Nouvelle règle », ou survole une opération de la liste et clique sur
      « + règle » : le libellé est repris pour toi.
    </p>
  {/if}

  {#if unknown.length}
    <h4>Libellés fréquents à classer</h4>
    <p class="muted small">Une règle pour chacun classera aussi les prochains.</p>
    <table>
      <tbody>
        {#each unknown.slice(0, 6) as u (u.label)}
          <tr>
            <td class="what">{u.label}</td>
            <td class="muted small nowrap">{u.count} fois · {money(Math.abs(u.total_cents))}</td>
            <td class="right"><button class="btn ghost tiny" onclick={() => onEdit(null, suggestPattern(u.label))}>Créer une règle</button></td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
</section>

<style>
  .card { background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius); padding: 18px; display: flex; flex-direction: column; gap: 10px; min-width: 0; }
  .head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .head h3 { display: flex; gap: 6px; align-items: center; font-size: 14px; font-weight: 600; margin: 0; }
  h4 { font-size: 13px; font-weight: 600; margin: 6px 0 0; }
  p { margin: 0; }
  .spacer { flex: 1; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  .error { color: var(--bad); }
  .find { max-width: 340px; }
  .scroll { max-height: 360px; overflow: auto; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  td { padding: 5px 8px; border-bottom: 1px solid var(--border); vertical-align: middle; }
  .what { max-width: 520px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .right { text-align: right; }
  .nowrap { white-space: nowrap; }
  .small-btn { padding: 4px 10px; font-size: 12px; }
  .linklike { border: 0; background: none; padding: 0; font: inherit; color: inherit; cursor: pointer; text-align: left; }
  .linklike:hover { color: var(--accent); text-decoration: underline; }
</style>
