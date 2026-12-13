<script lang="ts">
  // End-of-import summary for bulk imports (payslips, invoices): what is already
  // saved, what still needs checking, the duplicates set aside and the
  // unreadable files. Only incomplete documents go through review.
  import type { AutoSaved } from "./api";
  import { backdrop } from "./backdrop";
  import { money } from "./format";

  let {
    noun,
    saved,
    toCheck,
    duplicates,
    unreadable,
    keyLabel,
    onCheck,
    onIncludeSaved,
    onComplete,
    onClose,
  }: {
    /** "bulletin" (payslip) or "facture" (invoice). */
    noun: { one: string; many: string; feminine?: boolean };
    saved: AutoSaved[];
    toCheck: number;
    duplicates: number;
    /** Files that could not be read, with the reason. */
    unreadable: string[];
    keyLabel: (s: AutoSaved) => string;
    onCheck: () => void;
    onIncludeSaved: () => void;
    /** Opens a saved document to fill in an optional detail. */
    onComplete?: (s: AutoSaved) => void;
    onClose: () => void;
  } = $props();

  const e = $derived(noun.feminine ? "e" : "");
  const count = (n: number) => `${n} ${n > 1 ? noun.many : noun.one}`;
  const withDetails = $derived(saved.filter((s) => s.missing.length));
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" use:backdrop={onClose}>
  <aside class="drawer" aria-label="Récapitulatif de l'import">
    <header>
      <h2>Import terminé</h2>
      <button class="btn ghost" onclick={onClose} aria-label="Fermer">✕</button>
    </header>

    <ul class="tiles">
      <li class:good={saved.length}><b>{saved.length}</b><span>enregistré{e}{saved.length > 1 ? "s" : ""}</span></li>
      <li class:warn={toCheck}><b>{toCheck}</b><span>à vérifier</span></li>
      <li><b>{duplicates}</b><span>déjà enregistré{e}{duplicates > 1 ? "s" : ""}</span></li>
      <li class:bad={unreadable.length}><b>{unreadable.length}</b><span>illisible{unreadable.length > 1 ? "s" : ""}</span></li>
    </ul>

    {#if toCheck}
      <section class="card attention">
        <p><b>{count(toCheck)} à vérifier</b> : il manque un montant indispensable ou un chiffre ne colle pas. Tu compares avec le document, la ligne lue est indiquée sous chaque montant.</p>
        <div><button class="btn primary" onclick={onCheck}>Vérifier {toCheck > 1 ? `les ${toCheck}` : noun.feminine ? "la facture" : "le bulletin"}</button></div>
      </section>
    {/if}

    {#if saved.length}
      <section>
        <h3>Enregistré{e}{saved.length > 1 ? "s" : ""} directement</h3>
        <p class="muted small">Tous les montants indispensables ont été lus et sont cohérents entre eux. Tu peux en corriger un à tout moment depuis la liste.</p>
        <ul class="rows">
          {#each saved as s (s.id)}
            <li>
              <span class="who"><b>{keyLabel(s)}</b>{#if s.party}<span class="muted"> · {s.party}</span>{/if}</span>
              <span class="num">{money(s.amount_cents)}</span>
              {#if s.missing.length && onComplete}
                <button class="bridge small" onclick={() => onComplete?.(s)} title="Facultatif : à compléter quand tu veux">Ajouter {s.missing.join(" et ")}</button>
              {/if}
            </li>
          {/each}
        </ul>
        {#if withDetails.length}
          <p class="muted small">{withDetails.length > 1 ? `${withDetails.length} ${noun.many} n'ont pas` : `1 ${noun.one} n'a pas`} tous les détails facultatifs. Rien ne presse : c'est rappelé dans « À faire », rubrique « À compléter ».</p>
        {/if}
      </section>
    {/if}

    {#if duplicates}
      <section>
        <h3>Déjà enregistré{e}{duplicates > 1 ? "s" : ""}</h3>
        <p class="muted small">{count(duplicates)} {duplicates > 1 ? "existaient" : "existait"} déjà : laissé{e}{duplicates > 1 ? "s" : ""} de côté pour ne pas écraser tes corrections.
          <button class="bridge" onclick={onIncludeSaved}>Les vérifier quand même</button></p>
      </section>
    {/if}

    {#if unreadable.length}
      <section>
        <h3>Illisible{unreadable.length > 1 ? "s" : ""}</h3>
        <ul class="errors">{#each unreadable as u}<li class="field-warn">{u}</li>{/each}</ul>
        <p class="muted small">Essaie un PDF d'origine plutôt qu'un scan, ou saisis {noun.feminine ? "la" : "le"} à la main.</p>
      </section>
    {/if}

    <div class="drawer-actions">
      {#if toCheck}<button class="btn primary" onclick={onCheck}>Vérifier maintenant</button>{/if}
      <button class="btn" onclick={onClose}>{toCheck ? "Plus tard" : "Fermer"}</button>
    </div>
    {#if toCheck}<p class="muted small">Plus tard : {toCheck > 1 ? "ils restent" : "il reste"} dans « À faire », rubrique « À reprendre », même après avoir quitté Thunes.</p>{/if}
  </aside>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); z-index: 20; display: flex; justify-content: flex-end; }
  .drawer { width: min(560px, 96vw); height: 100%; overflow-y: auto; background: var(--bg); padding: 24px; display: flex; flex-direction: column; gap: 16px; box-shadow: var(--shadow); animation: slide 160ms ease-out; }
  .drawer header { display: flex; justify-content: space-between; align-items: center; }
  .drawer h2 { font-size: 18px; margin: 0; }
  h3 { font-size: 14px; margin: 0 0 4px; }
  @keyframes slide { from { transform: translateX(24px); opacity: 0; } }
  .tiles { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 8px; }
  .tiles li { display: flex; flex-direction: column; align-items: center; gap: 2px; padding: 10px 6px; border-radius: 10px; background: var(--surface-2); font-size: 12px; color: var(--text-secondary); text-align: center; }
  .tiles b { font-size: 22px; color: var(--text-primary); }
  .tiles .good b { color: var(--good); }
  .tiles .warn b { color: var(--accent); }
  .tiles .bad b { color: var(--bad); }
  .attention { border-color: var(--accent); display: flex; flex-direction: column; gap: 10px; }
  .attention p { margin: 0; font-size: 13px; }
  .rows { list-style: none; margin: 8px 0 0; padding: 0; display: flex; flex-direction: column; }
  .rows li { display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 12px; padding: 6px 0; border-bottom: 1px solid var(--border); font-size: 13px; }
  .rows .who { flex: 1; min-width: 0; }
  .rows .bridge { flex-basis: 100%; text-align: left; font-size: 12px; }
  .errors { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  .drawer-actions { display: flex; gap: 8px; flex-wrap: wrap; }
  p { margin: 0; }
  .small { font-size: 12px; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .tiles { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  }
</style>
