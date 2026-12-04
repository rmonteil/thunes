<script lang="ts">
  // « Pour bien démarrer » : les quelques étapes qui rendent les chiffres fiables,
  // affichées tant qu'elles ne sont pas faites (ou masquées par l'utilisateur).
  import { onMount } from "svelte";
  import { api, type Indicators } from "./api";
  import { go, openBudgetEditor, openImport } from "./nav.svelte";

  let {
    accountCount,
    propertyCount,
    ind,
    onAddAccount,
    onAddProperty,
  }: {
    accountCount: number;
    propertyCount: number;
    ind: Indicators | null;
    onAddAccount: () => void;
    onAddProperty: () => void;
  } = $props();

  const KEY = "thunes.start";
  let prefs = $state<{ hidden?: boolean; noProperty?: boolean }>({});
  try {
    prefs = JSON.parse(localStorage.getItem(KEY) ?? "{}");
  } catch {
    /* stockage indisponible */
  }
  function remember(patch: typeof prefs) {
    prefs = { ...prefs, ...patch };
    try {
      localStorage.setItem(KEY, JSON.stringify(prefs));
    } catch {
      /* idem */
    }
  }

  let lastBackup = $state<string | null | undefined>(undefined);
  onMount(() => {
    api.lastBackup().then((d) => (lastBackup = d)).catch(() => (lastBackup = null));
  });

  type Step = { label: string; why: string; done: boolean; action: string; run: () => void; skip?: () => void };
  const steps = $derived<Step[]>([
    {
      label: "Ajouter tous tes comptes",
      why: "Livrets, assurance vie, PEA, épargne salariale, crédits : le patrimoine n'est juste que s'il est complet.",
      done: accountCount >= 3,
      action: "Ajouter un compte",
      run: onAddAccount,
    },
    {
      label: "Ajouter ton logement",
      why: "Souvent la plus grosse part du patrimoine, avec son crédit.",
      done: propertyCount > 0 || !!prefs.noProperty,
      action: "Ajouter un bien",
      run: onAddProperty,
      skip: () => remember({ noProperty: true }),
    },
    {
      label: "Renseigner ton budget",
      why: "Revenus et grandes dépenses du mois : taux d'épargne, épargne de précaution et objectifs en dépendent.",
      done: !!ind && ind.expenses.source !== "aucune",
      action: "Ouvrir mon budget",
      run: openBudgetEditor,
    },
    {
      label: "Importer un relevé bancaire",
      why: "Tes vraies dépenses, classées automatiquement. Un PDF ou un CSV de ta banque suffit.",
      done: !!ind && (ind.expenses.source === "operations" || ind.savings.source === "operations"),
      action: "Importer",
      run: openImport,
    },
    {
      label: "Créer une sauvegarde",
      why: "Une copie chiffrée, à garder sur une clé USB ou ton cloud.",
      done: !!lastBackup,
      action: "Sauvegarder",
      run: () => go("reglages", "securite"),
    },
  ]);
  const doneCount = $derived(steps.filter((s) => s.done).length);
  const visible = $derived(!prefs.hidden && lastBackup !== undefined && doneCount < steps.length);
</script>

{#if visible}
  <section class="card start" aria-labelledby="start-title">
    <div class="head">
      <h3 id="start-title">Pour bien démarrer <span class="muted small">{doneCount}/{steps.length}</span></h3>
      <button class="btn ghost small" onclick={() => remember({ hidden: true })}>Masquer</button>
    </div>
    <div class="bar" aria-hidden="true"><i style:width="{(doneCount / steps.length) * 100}%"></i></div>
    <ol>
      {#each steps as s}
        <li class:done={s.done}>
          <span class="tick" aria-hidden="true">{s.done ? "✓" : ""}</span>
          <div>
            <b>{s.label}</b>{#if s.done}<span class="sr-only"> (fait)</span>{/if}
            {#if !s.done}<div class="muted small">{s.why}</div>{/if}
          </div>
          {#if !s.done}
            <span class="acts">
              {#if s.skip}<button class="btn ghost small" onclick={s.skip}>Je n'en ai pas</button>{/if}
              <button class="btn small" onclick={s.run}>{s.action}</button>
            </span>
          {/if}
        </li>
      {/each}
    </ol>
  </section>
{/if}

<style>
  .start { display: flex; flex-direction: column; gap: 10px; }
  .head { display: flex; justify-content: space-between; align-items: center; }
  h3 { margin: 0; font-size: 15px; }
  .bar { height: 4px; background: var(--surface-3); border-radius: 2px; overflow: hidden; }
  .bar i { display: block; height: 100%; background: var(--accent); }
  ol { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  li { display: grid; grid-template-columns: 22px 1fr auto; gap: 10px; align-items: center; }
  li.done b { color: var(--text-secondary); font-weight: 500; }
  .tick { width: 20px; height: 20px; border-radius: 50%; border: 1px solid var(--border); display: grid; place-items: center; font-size: 12px; }
  li.done .tick { background: var(--accent-fill); border-color: transparent; color: #fff; }
  .acts { display: flex; gap: 6px; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); }
</style>
