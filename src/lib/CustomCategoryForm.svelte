<script lang="ts">
  // Création ou modification d'une catégorie personnalisée : un nom et la
  // catégorie de Thunes qui l'englobe (comme les groupes de Monarch ou Copilot).
  import { api, errorMessage, type CustomCategory } from "./api";
  import Help from "./Help.svelte";
  import { CUSTOM_CAT_HELP } from "./help";
  import { RULE_GROUPS, ruleValue } from "./financeLabels";
  import { refreshCustomCats } from "./customCategories.svelte";

  let {
    initial = null,
    parentKey = "depense:autre",
    onSaved,
    onClose,
  }: {
    initial?: CustomCategory | null;
    /** Catégorie proposée pour une nouvelle catégorie. */
    parentKey?: string;
    onSaved: (c: CustomCategory) => void;
    onClose: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let name = $state(initial?.name ?? "");
  // svelte-ignore state_referenced_locally
  let parent = $state(initial ? ruleValue(initial.parent) : parentKey);
  let busy = $state(false);
  let error = $state("");
  /** Seules une dépense ou un revenu peuvent englober une catégorie à soi. */
  const groups = RULE_GROUPS.slice(0, 2);

  async function save(e: Event) {
    e.preventDefault();
    if (!name.trim()) return;
    busy = true;
    error = "";
    try {
      const c = await api.saveCustomCategory(initial?.id ?? null, name, parent);
      await refreshCustomCats();
      onSaved(c);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = false;
    }
  }
</script>

<form class="cc" onsubmit={save} aria-label={initial ? "Modifier la catégorie" : "Nouvelle catégorie"}>
  <label class="field">
    <span>Nom <Help entry={CUSTOM_CAT_HELP.name} /></span>
    <!-- svelte-ignore a11y_autofocus -->
    <input class="input" bind:value={name} maxlength="40" placeholder="ex. Cantine" autofocus
      onkeydown={(e) => e.key === "Escape" && onClose()} />
  </label>
  <label class="field">
    <span>Rangée dans <Help entry={CUSTOM_CAT_HELP.parent} /></span>
    <select class="input" bind:value={parent}>
      {#each groups as g}<optgroup label={g.label}>{#each g.choices as c}<option value={c.value}>{c.label}</option>{/each}</optgroup>{/each}
    </select>
  </label>
  <div class="actions">
    <button type="button" class="btn ghost small-btn" onclick={onClose}>Annuler</button>
    <button class="btn small-btn" disabled={busy || !name.trim()}>{busy ? "Enregistrement…" : initial ? "Enregistrer" : "Créer"}</button>
  </div>
  {#if error}<p class="error">{error}</p>{/if}
</form>

<style>
  .cc { display: flex; gap: 10px; align-items: flex-end; flex-wrap: wrap; padding: 10px 12px; margin: 4px 0;
    border-left: 3px solid var(--accent); background: var(--surface-2); border-radius: var(--radius-sm); white-space: normal; }
  .field { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-secondary); }
  .field span { display: inline-flex; gap: 4px; align-items: center; }
  .field input { width: 200px; }
  .field select { width: 240px; }
  .actions { display: flex; gap: 6px; }
  .small-btn { padding: 4px 10px; font-size: 12px; }
  .error { color: var(--bad); margin: 0; font-size: 13px; width: 100%; }
</style>
