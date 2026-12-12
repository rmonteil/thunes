<script lang="ts">
  import DateField from "./DateField.svelte";
  // Quick add of a person from the filter bar, without leaving the screen.
  // The minimum (first name, relation, birth); the rest is completed in their record.
  import { api, errorMessage, type NewPerson, type Relation } from "./api";
  import { openPerson } from "./nav.svelte";
  import { ageOf, loadPersons, people, RELATION_GROUPS, RELATION_HINTS, RELATION_LABELS } from "./scope.svelte";

  /** The usual relationships as chips; the extended family in a list next to them. */
  const MAIN: Relation[] = ["conjoint", "enfant", "parent", "frere_soeur", "petit_enfant", "autre"];
  const MORE = RELATION_GROUPS.flatMap((g) => g.relations).filter((r) => !MAIN.includes(r));

  let { onAdded }: { onAdded: () => void } = $props();

  let open = $state(false);
  let name = $state("");
  let relation = $state<Relation>("enfant");
  let birth = $state("");
  let household = $state(true);
  let touchedHousehold = $state(false);
  let saving = $state(false);
  let error = $state("");
  let added = $state<{ id: number; name: string } | null>(null);
  let nameInput: HTMLInputElement | undefined = $state();
  // Cursor in the first name on opening and after each add (to chain entries).
  $effect(() => {
    if (open && nameInput && !saving) nameInput.focus();
  });

  const today = () => new Date().toISOString().slice(0, 10);
  /** Lives under your roof, by default: spouse and children. */
  const defaultHousehold = (r: Relation) => r === "conjoint" || r === "enfant";
  $effect(() => {
    if (!touchedHousehold) household = defaultHousehold(relation);
  });

  const active = $derived(people.list.filter((p) => !p.archived));
  const twin = $derived(
    name.trim() ? active.find((p) => p.name.trim().toLowerCase() === name.trim().toLowerCase()) : undefined,
  );
  const spouse = $derived(active.find((p) => p.relation === "conjoint" && !p.death_date));
  const age = $derived(ageOf(birth || null));
  const warnings = $derived(
    [
      twin ? `${twin.name} existe déjà (${RELATION_LABELS[twin.relation].toLowerCase()}).` : "",
      relation === "conjoint" && spouse ? `${spouse.name} est déjà renseigné(e) comme conjoint(e).` : "",
      birth && birth > today() ? "La date de naissance est dans le futur." : "",
      relation === "enfant" && age !== null && age >= 18 && household
        ? `À ${age} ans, cet enfant vit-il encore au foyer ? Décoche sinon.`
        : "",
      relation === "parent" && age !== null && age < 30 ? "Un parent de moins de 30 ans ? Vérifie la date." : "",
    ].filter(Boolean),
  );

  function show() {
    open = true;
    added = null;
    error = "";
  }
  function reset() {
    name = "";
    relation = "enfant";
    birth = "";
    touchedHousehold = false;
    error = "";
  }
  function close() {
    open = false;
    reset();
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!name.trim() || saving) return;
    saving = true;
    error = "";
    try {
      const input: NewPerson = {
        name: name.trim(),
        relation,
        birth_date: birth || null,
        color: null,
        in_household: household,
        archived: false,
        death_date: null,
      };
      const p = await api.createPerson(input);
      await loadPersons();
      onAdded();
      added = { id: p.id, name: p.name };
      reset();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      saving = false;
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      close();
    }
  }
</script>

<div class="quick">
  <button class="plus" onclick={() => (open ? close() : show())} aria-expanded={open} aria-haspopup="dialog"
    title="Ajouter une personne (conjoint, enfant, parent…)" aria-label="Ajouter une personne">+</button>
  {#if open}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="veil" onclick={close}></div>
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_element_to_interactive_role -->
    <form class="pop card" role="dialog" aria-label="Ajouter une personne" onsubmit={save} onkeydown={onKey}>
      <h3>Ajouter une personne</h3>
      {#if added}
        <p class="ok small" role="status">
          ✓ {added.name} est ajouté(e) aux filtres.
          <button type="button" class="bridge" onclick={() => { const id = added!.id; close(); openPerson(id); }}>Compléter sa fiche</button>
        </p>
      {/if}
      <label class="field"><span>Prénom</span>
        <input class="input" bind:this={nameInput} bind:value={name} placeholder="Son prénom" maxlength="40" />
      </label>
      <div class="rels" role="radiogroup" aria-label="Lien avec toi">
        {#each MAIN as k}
          <button type="button" class="chip" class:on={relation === k} role="radio" aria-checked={relation === k}
            onclick={() => (relation = k)}>{RELATION_LABELS[k]}</button>
        {/each}
        <select class="input more" aria-label="Autre lien de famille" class:on={MORE.includes(relation)}
          value={MORE.includes(relation) ? relation : ""} onchange={(e) => { const v = e.currentTarget.value; if (v) relation = v as Relation; }}>
          <option value="">Grand-parent, oncle, cousin…</option>
          {#each MORE as k}<option value={k}>{RELATION_LABELS[k]}</option>{/each}
        </select>
      </div>
      {#if RELATION_HINTS[relation]}<p class="muted small">{RELATION_HINTS[relation]}</p>{/if}
      <label class="field"><span>Date de naissance <em class="muted">facultatif</em></span>
        <DateField bind:value={birth} max={today()} />
      </label>
      <p class="muted small">Elle sert à valoriser un usufruit et à vérifier les conditions des dons d'argent.</p>
      <label class="check">
        <input type="checkbox" bind:checked={household} onchange={() => (touchedHousehold = true)} />
        Fait partie du foyer (comptée dans « Foyer »)
      </label>
      {#each warnings as w}<p class="field-warn">{w}</p>{/each}
      {#if error}<p class="error">{error}</p>{/if}
      <div class="actions">
        <button type="button" class="btn ghost" onclick={close}>Fermer</button>
        <button class="btn primary" disabled={!name.trim() || saving}>{saving ? "Ajout…" : "Ajouter"}</button>
      </div>
    </form>
  {/if}
</div>

<style>
  .quick { position: relative; }
  .plus {
    width: 30px;
    height: 30px;
    border-radius: 999px;
    border: 1px dashed var(--border);
    background: var(--surface-1);
    color: var(--text-secondary);
    font-size: 18px;
    line-height: 1;
    cursor: pointer;
  }
  .plus:hover, .plus[aria-expanded="true"] { color: var(--text-primary); border-color: var(--accent); background: var(--surface-2); }
  .veil { position: fixed; inset: 0; z-index: 19; }
  .pop {
    position: absolute;
    top: 38px;
    left: 0;
    z-index: 20;
    width: 340px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px;
    box-shadow: var(--shadow);
  }
  h3 { margin: 0; font-size: 15px; }
  .rels { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip {
    border: 1px solid var(--border);
    background: var(--surface-1);
    color: var(--text-secondary);
    border-radius: 999px;
    padding: 3px 10px;
    font-size: 12px;
    cursor: pointer;
  }
  .chip.on { border-color: var(--accent); color: var(--text-primary); background: var(--surface-3); }
  .more { width: auto; padding: 2px 8px; font-size: 12px; border-radius: 999px; }
  .more.on { border-color: var(--accent); }
  .check { display: flex; gap: 8px; align-items: center; color: var(--text-secondary); font-size: 13px; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
  .ok { color: var(--good); margin: 0; }
  .bridge { background: none; border: none; padding: 0; color: var(--accent); cursor: pointer; font: inherit; text-decoration: underline; }
  p { margin: 0; }
</style>
