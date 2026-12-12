<script lang="ts">
  // The « + » button: starts from what just happened (« j'ai reçu ma paie »),
  // not from the screen where it is filed. Each choice opens the right form in the right place.
  import { onMount, tick } from "svelte";
  import type { Account } from "./api";
  import { INVESTMENT_KINDS, KIND_LABELS } from "./format";
  import { uses, type Usage } from "./usages.svelte";
  import { go, importFiles, openAccount, openGift, openImport, openFreelance, openNewPerson, openPayslipForm, openProjectForm, openProvisionForm, openTaxNotice } from "./nav.svelte";
  import { shortcut } from "./platform";

  type Action = "add-account" | "add-property";
  let { onClose, onAction, accounts = [] }: { onClose: () => void; onAction: (a: Action) => void; accounts?: Account[] } = $props();

  /** Investments that receive deposits (PEA, life insurance, PER…); neither properties nor crypto (tracked per platform). */
  const investments = $derived(
    accounts.filter((a) => !a.archived && INVESTMENT_KINDS.includes(a.kind) && a.kind !== "immobilier" && a.kind !== "crypto"),
  );
  /** Second step: « Sur quel placement ? ». */
  let choosing = $state(false);
  let choices = $state<HTMLElement | undefined>();
  async function deposit() {
    if (investments.length === 1) return depositOn(investments[0]);
    choosing = true;
    await tick();
    choices?.querySelector<HTMLButtonElement>("button")?.focus();
  }
  function depositOn(a: Account) {
    onClose();
    go("patrimoine", "comptes");
    openAccount(a.id, "deposit");
  }

  interface Event { id: string; label: string; hint: string; where: string; keywords: string; run: () => void; usage?: Usage[] }
  const EVENTS: Event[] = [
    { id: "paie", label: "J'ai reçu ma paie", hint: "Ajoute le bulletin, en PDF ou en photo", where: "Revenus et impôt › Salaire",
      keywords: "salaire bulletin fiche de paie", run: () => openPayslipForm(), usage: ["salarie"] },
    { id: "facture", label: "J'ai fait ou encaissé une facture", hint: "Indépendant ou micro-entrepreneur : Thunes calcule l'URSSAF et ce qu'il te reste", where: "Revenus et impôt › Factures",
      keywords: "facture indépendant micro-entreprise auto-entrepreneur urssaf client", run: () => openFreelance("invoice"), usage: ["independant"] },
    { id: "releve", label: "J'ai reçu un relevé de compte", hint: "Thunes lit les opérations et te les montre avant d'enregistrer", where: "Importer des relevés",
      keywords: "relevé banque pdf csv ofx export coinbase binance historique", run: () => openImport() },
    { id: "compte", label: "J'ai ouvert un compte ou un placement", hint: "Livret, PEA, assurance vie, PER, crypto…", where: "Patrimoine › Mes comptes",
      keywords: "livret pea cto assurance vie per crypto épargne salariale nouveau compte", run: () => { go("patrimoine", "comptes"); onAction("add-account"); } },
    { id: "versement", label: "J'ai versé de l'argent sur un placement", hint: "Choisis le placement : Thunes met le total versé à jour tout seul", where: "Fiche du placement",
      keywords: "versement valeur mise à jour total versé pea assurance vie per", run: () => {} },
    { id: "bien", label: "J'achète un bien ou je prends un crédit", hint: "Le bien, son prêt et l'assurance emprunteur", where: "Patrimoine › Immobilier et crédits",
      keywords: "maison appartement immobilier prêt emprunt crédit", run: () => { go("patrimoine", "immobilier"); onAction("add-property"); }, usage: ["immobilier", "location"] },
    { id: "projet", label: "Je prépare un projet", hint: "Voyage, voiture, apport, travaux : montant, date et effort par mois", where: "Objectifs › Mon plan d'épargne",
      keywords: "projet voyage voiture vacances apport achat travaux études mettre de côté économiser objectif", run: () => openProjectForm() },
    { id: "provision", label: "J'ai une dépense qui revient", hint: "Taxe foncière, assurance, impôt : Thunes met de côté chaque mois ce qu'il faut", where: "Objectifs › Mon plan d'épargne",
      keywords: "provision enveloppe taxe foncière habitation assurance auto annuelle trimestrielle échéance dépense annuelle mettre de côté lisser", run: () => openProvisionForm() },
    { id: "impot", label: "J'ai reçu mon avis d'impôt", hint: "Dépose son PDF : Thunes le lit et vérifie qu'il est authentique. Ta tranche devient exacte partout", where: "Revenus et impôt › Mon impôt",
      keywords: "avis impôt tmi revenu fiscal pdf 2d-doc plafond per parts", run: () => openTaxNotice() },
    { id: "donation", label: "J'ai fait ou reçu une donation", hint: "Argent, bien, nue-propriété", where: "Famille › Transmission › Donations",
      keywords: "donner don nue-propriété usufruit", run: () => openGift(null), usage: ["enfants"] },
    { id: "heritage", label: "J'ai hérité", hint: "Ajoute ce que tu as reçu : compte, placement ou bien immobilier", where: "Patrimoine › Mes comptes",
      keywords: "héritage succession décès hériter legs", run: () => { go("patrimoine", "comptes"); onAction("add-account"); } },
    { id: "famille", label: "Ma famille change", hint: "Mariage, pacs, naissance, décès", where: "Famille › Mon foyer",
      keywords: "mariage pacs naissance enfant conjoint décès personne", run: () => openNewPerson() },
    { id: "connexion", label: "Je veux une mise à jour automatique", hint: "Coinbase, Binance, ou ta banque (configuration avancée)", where: "Réglages › Sources et connexions",
      keywords: "connexion synchronisation api banque automatique", run: () => go("reglages", "sources") },
  ];

  let query = $state("");
  let input = $state<HTMLInputElement>();
  let picker = $state<HTMLInputElement>();
  const norm = (s: string) => s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
  const shown = $derived.by(() => {
    const words = norm(query.trim()).split(/\s+/).filter(Boolean);
    // Without a search: only what applies to you. The search finds everything.
    if (!words.length) return EVENTS.filter((e) => !e.usage || e.usage.some(uses));
    return EVENTS.filter((e) => {
      const hay = norm(`${e.label} ${e.hint} ${e.where} ${e.keywords}`);
      return words.every((w) => hay.includes(w));
    });
  });

  function pick(e: Event) {
    if (e.id === "versement" && investments.length) return void deposit();
    onClose();
    if (e.id === "versement") {
      // No investment: offer to add one.
      go("patrimoine", "comptes");
      onAction("add-account");
      return;
    }
    e.run();
  }
  function files(list: FileList | null) {
    if (!list?.length) return;
    onClose();
    importFiles([...list]);
  }
  onMount(() => input?.focus());
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") { e.preventDefault(); if (choosing) choosing = false; else onClose(); } }} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="veil" onclick={(e) => e.target === e.currentTarget && onClose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="add-title">
    <button class="btn ghost close" onclick={onClose} aria-label="Fermer" title="Fermer (Échap)">✕</button>
    {#if choosing}
    <div>
      <h2 id="add-title">Sur quel placement ?</h2>
      <p class="muted small">Thunes ouvre sa fiche sur « J'ai fait un versement » : tu n'as qu'à saisir le montant et la date.</p>
    </div>
    <div class="grid" bind:this={choices}>
      {#each investments as a (a.id)}
        <button class="event" onclick={() => depositOn(a)}>
          <strong>{a.name}</strong><span class="muted small">{KIND_LABELS[a.kind]}{a.institution ? ` · ${a.institution}` : ""}</span>
        </button>
      {/each}
    </div>
    <div><button class="btn" onclick={() => (choosing = false)}>‹ Retour</button></div>
    {:else}
    <div>
      <h2 id="add-title">Qu'est-ce qui s'est passé ?</h2>
      <p class="muted small">Choisis ce qui t'arrive : Thunes ouvre le bon formulaire, au bon endroit.</p>
    </div>
    <input bind:this={input} class="input" type="search" bind:value={query} placeholder="Par exemple : naissance, PEA, avis d'impôt…"
      aria-label="Chercher" onkeydown={(e) => { if (e.key === "Enter" && shown.length) pick(shown[0]); }} />
    <div class="grid">
      {#each shown as e (e.id)}
        <button class="event" onclick={() => pick(e)}>
          <strong>{e.label}</strong>
          <span class="muted small">{e.hint}</span>
          <span class="where small">→ {e.where}</span>
        </button>
      {/each}
      {#if !shown.length}<p class="muted">Rien ne correspond. Essaie un autre mot, ou cherche partout avec {shortcut("Ctrl+K")}.</p>{/if}
    </div>
    <button class="drop" onclick={() => picker?.click()}>
      <strong>Ou dépose un fichier n'importe où dans la fenêtre</strong>
      <span class="small">Relevé, bulletin de paie, tableau d'amortissement, export crypto : Thunes reconnaît son type. Clique pour en choisir un.</span>
    </button>
    <input bind:this={picker} type="file" multiple hidden onchange={(e) => files(e.currentTarget.files)} />
    {/if}
  </div>
</div>

<style>
  .veil { position: fixed; inset: 0; background: rgb(0 0 0 / 0.38); z-index: 30; display: flex; justify-content: center; align-items: flex-start; padding-top: 8vh; }
  .dialog {
    width: min(760px, 94vw); max-height: 84vh; overflow-y: auto; background: var(--surface-1); border-radius: 16px;
    box-shadow: var(--shadow); padding: 24px; display: flex; flex-direction: column; gap: 14px; box-sizing: border-box;
  }
  .dialog { position: relative; }
  .close { position: absolute; top: 14px; right: 14px; padding: 4px 10px; }
  h2 { margin: 0; font-size: 20px; padding-right: 40px; }
  p { margin: 4px 0 0; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(300px, 100%), 1fr)); gap: 10px; }
  .event {
    display: flex; flex-direction: column; gap: 3px; text-align: left; font: inherit; color: inherit; cursor: pointer;
    border: 1px solid var(--border); background: var(--surface-1); border-radius: 10px; padding: 11px 14px;
  }
  .event:hover, .event:focus-visible { border-color: var(--accent); background: var(--surface-2); }
  .where { color: var(--link); }
  .drop {
    display: flex; flex-direction: column; gap: 2px; text-align: left; font: inherit; cursor: pointer;
    border: 1.5px dashed var(--accent); background: var(--accent-soft); color: var(--text-primary); border-radius: 10px; padding: 12px 14px;
  }
  .small { font-size: 12.5px; }
  .muted { color: var(--text-secondary); }
</style>
