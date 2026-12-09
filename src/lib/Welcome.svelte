<script lang="ts">
  import DateField from "./DateField.svelte";
  // First launch: who you are, what applies to you, your household, then your assets.
  // A single card, four steps; the household is edited later in Famille › Mon foyer,
  // "Ce qui te concerne" in Réglages › Préférences.
  import { onMount } from "svelte";
  import { api, errorMessage, type AccountKind, type Relation, type Union } from "./api";
  import { loadPersons, people } from "./scope.svelte";
  import { checkBirthDate } from "./checks";
  import { today, focusOnMount } from "./format";
  import Help from "./Help.svelte";
  import { DraftKeeper } from "./drafts.svelte";
  import SavedBadge from "./SavedBadge.svelte";
  import UsagePicker from "./UsagePicker.svelte";
  import { USAGE_HELP } from "./help";
  import { saveUsages, usages, uses, type Usage } from "./usages.svelte";

  let {
    onAddAccount,
    onAddProperty,
    onImport,
    onConnect,
  }: {
    onAddAccount: (kind?: AccountKind) => void;
    onAddProperty: () => void;
    onImport: () => void;
    onConnect: () => void;
  } = $props();

  let step = $state(1);
  let name = $state("");
  let birth = $state("");
  let error = $state("");
  type Member = { name: string; relation: Relation; birth: string; couple: Union | null };
  let members = $state<Member[]>([]);
  const UNIONS: Record<Union, string> = {
    marie_communaute: "Mariés (sans contrat)",
    marie_separation: "Mariés (séparation de biens)",
    pacse: "Pacsés",
    concubin: "En concubinage",
  };
  let busy = $state(false);
  let picked = $state<Usage[]>([]);
  const STEPS = ["Toi", "Ce qui te concerne", "Ton foyer", "Ton patrimoine"];

  // The current step and the household being entered are kept as a draft in the vault:
  // we resume at the same place, even after closing Thunes.
  const keeper = new DraftKeeper<{ step: number; members: Member[]; picked?: Usage[]; v?: number }>({
    kind: "welcome",
    title: () => "Premiers pas dans Thunes",
    summary: () => `Étape ${step} sur 4 : ${STEPS[step - 1].toLowerCase()}`,
    data: () => ({ step, members, picked, v: 2 }),
    empty: (d) => d.step <= 1 && !d.members.some((m) => m.name.trim()),
  });
  onMount(async () => {
    if (!people.list.length) await loadPersons();
    const me = people.list.find((p) => p.relation === "moi");
    if (me && me.name !== "Moi") name = me.name;
    if (me?.birth_date) birth = me.birth_date;
    if (usages.list) picked = [...usages.list];
    const d = await keeper.load();
    if (d) {
      // Draft from before the "Ce qui te concerne" step (3 steps): shift by one.
      const s = d.data.v === 2 ? d.data.step : d.data.step > 1 ? d.data.step + 1 : d.data.step;
      if (s >= 1 && s <= 4) step = s;
      members = d.data.members ?? [];
      if (d.data.picked) picked = d.data.picked;
    }
  });
  function goStep(n: number) {
    step = n;
  }

  const birthChecks = $derived(checkBirthDate(birth, today()));

  async function saveMe(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    if (birthChecks.some((c) => c.level === "block")) return;
    busy = true;
    try {
      const me = people.list.find((p) => p.relation === "moi");
      const input = { name: name.trim() || "Moi", relation: "moi" as Relation, birth_date: birth || null, color: me?.color ?? null, in_household: true, archived: false, death_date: me?.death_date ?? null };
      if (me) await api.updatePerson(me.id, input);
      else await api.createPerson(input);
      await loadPersons();
      goStep(2);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = false;
    }
  }

  async function saveUsagesStep() {
    error = "";
    busy = true;
    try {
      await saveUsages(picked);
      // The household is prepared from the answers: one spouse row, one child row.
      const has = (r: Relation) => people.list.some((p) => p.relation === r) || members.some((m) => m.relation === r);
      if (picked.includes("couple") && !has("conjoint")) add("conjoint");
      if (picked.includes("enfants") && !has("enfant") && !has("petit_enfant")) add(picked.includes("retraite") ? "petit_enfant" : "enfant");
      goStep(3);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = false;
    }
  }

  function add(relation: Relation) {
    members.push({ name: "", relation, birth: "", couple: null });
  }
  async function saveHousehold() {
    error = "";
    busy = true;
    try {
      for (const m of members.filter((m) => m.name.trim())) {
        await api.createPerson({
          name: m.name.trim(),
          relation: m.relation,
          birth_date: m.birth || null,
          color: null,
          in_household: m.relation === "conjoint" || m.relation === "enfant",
          archived: false,
          death_date: null,
        });
        if (m.relation === "conjoint" && m.couple) await api.setCoupleUnion(m.couple);
      }
      members = [];
      await loadPersons();
      goStep(4);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = false;
    }
  }
  const others = $derived(people.list.filter((p) => p.relation !== "moi"));
  const REL: Partial<Record<Relation, string>> = { conjoint: "Conjoint(e)", enfant: "Enfant", petit_enfant: "Petit-enfant", parent: "Parent", autre: "Autre" };
</script>

<div class="card welcome">
  <h2>Bienvenue{name.trim() && step > 1 ? `, ${name.trim()}` : ""}</h2>
  <ol class="steps" aria-label="Étapes">
    {#each STEPS as label, i}
      <li class:done={step > i + 1} class:current={step === i + 1}>
        <button onclick={() => goStep(i + 1)} disabled={i + 1 > step} aria-current={step === i + 1 ? "step" : undefined}><span>{i + 1}</span>{label}</button>
      </li>
    {/each}
  </ol>

  {#if step === 1}
    <form class="stack" onsubmit={saveMe}>
      <p class="muted">Deux informations pour des calculs justes. Elles restent dans ton coffre chiffré.</p>
      <div class="row">
        <label class="field"><span>Ton prénom</span>
          <input class="input" bind:value={name} placeholder="Ex. Claire" use:focusOnMount /></label>
        <label class="field"><span>Ta date de naissance <Help entry={{ source: "demembrement", text: "Elle sert à estimer l'âge de ton indépendance financière, ta retraite, et la valeur d'un usufruit (qui dépend de l'âge de l'usufruitier).", example: "Usufruitier de 74 ans : l'usufruit vaut 30 % du bien, la nue-propriété 70 %." }} /></span>
          <DateField max={today()} bind:value={birth} />
          {#each birthChecks as c}<small class={c.level === "block" ? "field-error" : "field-warn"}>{c.message}</small>{/each}
        </label>
      </div>
      <div class="actions"><button class="btn primary" disabled={busy}>Continuer</button></div>
    </form>
  {:else if step === 2}
    <div class="stack">
      <p class="muted">Coche ce qui te concerne : Thunes n'affichera que les pages utiles. Comptes, livrets, budget et projets sont pour tout le monde.
        <Help entry={USAGE_HELP} /></p>
      <UsagePicker bind:value={picked} />
      <div class="actions">
        <span class="muted small grow">Tu pourras changer d'avis dans Réglages › Préférences.</span>
        <button class="btn primary" disabled={busy} onclick={saveUsagesStep}>Continuer</button>
      </div>
    </div>
  {:else if step === 3}
    <div class="stack">
      <p class="muted">
        Avec qui partages-tu tes comptes ou ton patrimoine ? Ajoute ton conjoint pour un compte joint, tes enfants pour leurs livrets
        ou une donation. Tu peux passer cette étape si tu vis seul(e).
      </p>
      {#if others.length}
        <p class="small">Déjà ajoutés : {others.map((p) => p.name).join(", ")}.</p>
      {/if}
      {#each members as m, i}
        <div class="member">
          <span class="rel">{REL[m.relation]}</span>
          <input class="input" bind:value={m.name} placeholder="Prénom" aria-label="Prénom" />
          <DateField max={today()} bind:value={m.birth} aria-label="Date de naissance" title="Date de naissance (facultatif)" />
          {#if m.relation === "conjoint"}
            <select class="input" bind:value={m.couple} aria-label="Situation du couple" title="Compte pour les donations et la succession">
              <option value={null}>Mariés, pacsés… ?</option>
              {#each Object.entries(UNIONS) as [k, l]}<option value={k}>{l}</option>{/each}
            </select>
          {/if}
          <button class="btn ghost tiny" aria-label="Retirer" onclick={() => members.splice(i, 1)}>✕</button>
        </div>
      {/each}
      <div class="chips">
        <button class="btn" onclick={() => add("conjoint")}>+ Conjoint(e)</button>
        <button class="btn" onclick={() => add("enfant")}>+ Enfant</button>
        <button class="btn ghost" onclick={() => add("petit_enfant")}>+ Petit-enfant</button>
        <button class="btn ghost" onclick={() => add("parent")}>+ Parent</button>
        <button class="btn ghost" onclick={() => add("autre")}>+ Autre</button>
      </div>
      <div class="actions">
        {#if members.some((m) => m.name.trim())}<SavedBadge keeper={keeper as DraftKeeper<unknown>} what="ton foyer" />{/if}
        {#if !members.some((m) => m.name.trim())}<button class="btn ghost" onclick={() => { members = []; goStep(4); }}>Passer</button>{/if}
        <button class="btn primary" disabled={busy} onclick={saveHousehold}>Continuer</button>
      </div>
    </div>
  {:else}
    <div class="stack">
      <p class="muted">Ajoute ce que tu possèdes, dans l'ordre que tu veux. Pour chaque compte, le solde du jour suffit pour commencer.</p>
      <div class="tiles">
        <button class="tile" onclick={() => onAddAccount("compte_courant")}>
          <b>Un compte ou un livret</b><small>Compte courant, Livret A, LDDS, LEP, PEL…</small>
        </button>
        {#if uses("placements") || uses("crypto") || uses("salarie")}
          <button class="tile" onclick={() => onAddAccount(uses("placements") || uses("salarie") ? "assurance_vie" : "crypto")}>
            <b>Un placement</b><small>Assurance vie, PEA, compte-titres, PER, épargne salariale, crypto</small>
          </button>
        {/if}
        {#if uses("immobilier") || uses("location")}
          <button class="tile" onclick={onAddProperty}>
            <b>Un bien immobilier</b><small>Résidence, locatif, bien reçu ou donné en nue-propriété</small>
          </button>
        {/if}
        <button class="tile" onclick={() => onAddAccount("credit")}>
          <b>Un crédit</b><small>Prêt auto, conso, étudiant (un crédit immobilier se saisit avec son bien)</small>
        </button>
        <button class="tile reco" onclick={onImport}>
          <b>Importer mes relevés <em>recommandé</em></b><small>CSV, OFX ou PDF de ta banque : comptes et opérations d'un coup</small>
        </button>
        <button class="tile" onclick={onConnect}>
          <b>Connexion automatique <em class="adv">avancé</em></b><small>Coinbase en 2 minutes ; une banque demande ~20 min de configuration</small>
        </button>
      </div>
    </div>
  {/if}
  {#if error}<p class="error">{error}</p>{/if}
</div>

<style>
  .welcome { display: flex; flex-direction: column; gap: 16px; max-width: 760px; }
  h2 { font-size: 20px; }
  .steps { display: flex; gap: 8px; list-style: none; padding: 0; margin: 0; }
  .steps button { display: flex; align-items: center; gap: 8px; border: 1px solid var(--border); background: var(--surface-2); color: var(--text-secondary); padding: 6px 12px; border-radius: 999px; cursor: pointer; font: inherit; font-size: 13px; }
  .steps span { width: 20px; height: 20px; border-radius: 50%; display: grid; place-items: center; background: var(--surface-3); font-size: 12px; }
  .steps .current button { color: var(--text-primary); border-color: var(--accent); }
  .steps .current span, .steps .done span { background: var(--accent-fill); color: #fff; }
  .stack { display: flex; flex-direction: column; gap: 12px; }
  .row { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .actions { display: flex; justify-content: flex-end; align-items: center; gap: 8px; }
  .grow { flex: 1; }
  .member { display: grid; grid-template-columns: 110px 1fr 170px auto auto; gap: 8px; align-items: center; }
  .member > :last-child { grid-column: -2; }
  .steps button:disabled { cursor: default; opacity: 0.6; }
  .rel { color: var(--text-secondary); font-size: 13px; }
  .chips { display: flex; gap: 8px; flex-wrap: wrap; }
  .tiny { padding: 2px 8px; }
  .small { font-size: 12.5px; margin: 0; }
  p { margin: 0; line-height: 1.5; }
  .tiles { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(220px, 100%), 1fr)); gap: 10px; }
  .tile { display: flex; flex-direction: column; gap: 4px; text-align: left; padding: 14px; border-radius: var(--radius-sm); border: 1px solid var(--border); background: var(--surface-2); cursor: pointer; font: inherit; color: inherit; }
  .tile:hover { border-color: var(--accent); background: var(--surface-3); }
  .tile small { color: var(--text-secondary); line-height: 1.4; }
  .tile em { font-style: normal; font-size: 12px; color: var(--good); margin-left: 4px; }
  .tile em.adv { color: var(--text-muted); }
  .tile.reco { border-color: color-mix(in srgb, var(--good) 45%, var(--border)); }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .row { grid-template-columns: 1fr; }
    .member { grid-template-columns: 1fr 1fr; }
  }
</style>
