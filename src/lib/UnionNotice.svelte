<script lang="ts">
  // Bandeau « statut du couple non précisé » : tant que le conjoint du foyer n'a
  // pas de statut (marié, pacsé, concubin), Thunes calcule comme si le couple
  // était marié. Un seul composant pour l'impôt, la succession et l'assurance vie.
  import { api, type Union } from "./api";
  import { openPerson } from "./nav.svelte";
  import { people } from "./scope.svelte";

  let {
    consequence = "",
    union = undefined,
    version = 0,
  }: {
    /** Ce que le statut change sur cet écran (une phrase). */
    consequence?: string;
    /** Statut connu de l'écran parent ; sinon lu dans le coffre. */
    union?: Union | null;
    version?: number;
  } = $props();

  let loaded = $state<Union | null | undefined>(undefined);
  $effect(() => {
    void version;
    if (union !== undefined) return;
    api.coupleUnion().then((u) => (loaded = u)).catch(() => (loaded = undefined));
  });
  const current = $derived(union !== undefined ? union : loaded);
  const spouse = $derived(people.list.find((p) => !p.archived && p.relation === "conjoint" && p.in_household && !p.death_date));
</script>

{#if spouse && current === null}
  <div class="union-notice" role="alert">
    <div>
      <b>Calcul fait comme si vous étiez mariés.</b>
      Ton statut avec {spouse.name} (marié, pacsé ou en concubinage) n'est pas précisé.
      {consequence || "En concubinage, ton conjoint n'hériterait de rien sans testament et vous ne feriez pas de déclaration commune."}
    </div>
    <button class="btn primary small" onclick={() => openPerson(spouse.id)}>Préciser</button>
  </div>
{/if}

<style>
  .union-notice {
    display: flex; gap: 12px; align-items: center; justify-content: space-between; padding: 10px 12px;
    border-radius: var(--radius-sm); border: 1px solid var(--warn); background: color-mix(in srgb, var(--warn) 10%, transparent);
    font-size: 13px; line-height: 1.45;
  }
</style>
