<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import {
    api,
    errorMessage,
    type Account,
    type Commune,
    type MarketImport,
    type MarketProgress,
    type Acquisition,
    type Property,
    type PropertyType,
    type Usage,
  } from "./api";
  import OwnersEditor from "./OwnersEditor.svelte";
  import { loadPersons, ownersToRows, people, rowsToOwners, type OwnerRow } from "./scope.svelte";
  import { PROPERTY_TYPE_LABELS, USAGE_LABELS, departementOf, parseEuros, today } from "./format";

  let {
    account = null,
    property = null,
    onSaved,
    onClose,
  }: {
    account?: Account | null;
    property?: Property | null;
    onSaved: (accountId: number) => void;
    onClose: () => void;
  } = $props();

  const initial = untrack(() => ({ account, property }));
  const p0 = initial.property;
  const editing = initial.account !== null;
  const euros = (c: number | undefined | null) => (c ? (c / 100).toString().replace(".", ",") : "");

  let name = $state(initial.account?.name ?? "");
  let archived = $state(initial.account?.archived ?? false);
  let propertyType = $state<PropertyType>(p0?.property_type ?? "appartement");
  let usage = $state<Usage>(p0?.usage ?? "residence_principale");
  let address = $state(p0?.address ?? "");
  let departement = $state(p0?.commune_code ? departementOf(p0.commune_code) : "");
  let communeCode = $state(p0?.commune_code ?? "");
  let surface = $state(p0?.surface_m2 ? String(p0.surface_m2).replace(".", ",") : "");
  let acquisition = $state<Acquisition>(p0?.acquisition ?? "achat");
  const received = $derived(acquisition !== "achat");
  let purchaseDate = $state(p0?.purchase_date ?? today());
  let price = $state(euros(p0?.purchase_price_cents));
  let notary = $state(euros(p0?.notary_fees_cents));
  let agency = $state(euros(p0?.agency_fees_cents));
  let works = $state(euros(p0?.works_cents));
  let owners = $state<OwnerRow[]>([]);
  let hasLoan = $state(!!p0?.loan);
  let loanAmount = $state(euros(p0?.loan?.amount_cents));
  let loanRate = $state(p0?.loan ? String(p0.loan.rate_pct).replace(".", ",") : "");
  let loanYears = $state(p0?.loan ? String(p0.loan.months / 12).replace(".", ",") : "20");
  let loanStart = $state(p0?.loan?.start_date ?? "");

  let imports = $state<MarketImport[]>([]);
  let communes = $state<Commune[]>([]);
  let downloading = $state<MarketProgress | null>(null);
  let error = $state("");
  let busy = $state(false);

  const hasIndex = $derived(propertyType === "appartement" || propertyType === "maison");
  const depNorm = $derived(departement.trim().toUpperCase().padStart(2, "0"));
  const imported = $derived(imports.find((i) => i.departement === depNorm));

  onMount(() => {
    api.marketImports().then((v) => (imports = v));
    (async () => {
      if (!people.list.length) await loadPersons();
      if (editing) owners = ownersToRows(await api.accountOwners(initial.account!.id));
      else {
        const me = people.list.find((p) => p.relation === "moi");
        owners = me ? [{ person_id: me.id, pct: "100", right: "pleine_propriete" }] : [];
      }
    })();
    const un = listen<MarketProgress>("market-progress", (e) => (downloading = e.payload));
    return () => {
      un.then((f) => f());
    };
  });

  $effect(() => {
    if (imported) api.marketCommunes(imported.departement).then((c) => (communes = c));
    else communes = [];
  });

  async function download() {
    error = "";
    downloading = { departement: depNorm, year: 0, step: 0, steps: 1 };
    try {
      await api.importMarketPrices(depNorm);
      imports = await api.marketImports();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      downloading = null;
    }
  }

  const num = (s: string) => {
    const v = parseFloat(s.replace(/\s/g, "").replace(",", "."));
    return Number.isFinite(v) ? v : null;
  };
  const cents = (s: string) => (s.trim() ? parseEuros(s) : 0);

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    const priceC = parseEuros(price);
    const fees = [cents(notary), cents(agency), cents(works)];
    const ownerList = rowsToOwners(owners);
    if (typeof ownerList === "string") return void (error = ownerList);
    // part détenue par les personnes suivies (la nue-propriété compte, l'usufruit non)
    const shareV = ownerList.filter((o) => o.right !== "usufruit").reduce((s, o) => s + o.share_bp, 0) / 100 || 100;
    if (priceC === null || priceC <= 0)
      return void (error = received ? "Valeur du bien dans l'acte invalide." : "Prix d'achat invalide.");
    if (fees.some((f) => f === null)) return void (error = "Un des frais est invalide.");
    let loan = null;
    if (hasLoan) {
      const amount = parseEuros(loanAmount);
      const rate = num(loanRate || "0");
      const years = num(loanYears);
      if (amount === null || amount <= 0) return void (error = "Montant du crédit invalide.");
      if (rate === null) return void (error = "Taux du crédit invalide.");
      if (years === null || years <= 0) return void (error = "Durée du crédit invalide.");
      loan = { amount_cents: amount, rate_pct: rate, months: Math.round(years * 12), start_date: loanStart || purchaseDate };
    }
    const commune = communes.find((c) => c.code === communeCode);
    const property: Property = {
      account_id: initial.account?.id ?? 0,
      property_type: propertyType,
      usage,
      address,
      commune_code: communeCode,
      commune_name: commune?.name ?? p0?.commune_name ?? "",
      surface_m2: surface.trim() ? num(surface) : null,
      purchase_date: purchaseDate,
      purchase_price_cents: priceC,
      notary_fees_cents: fees[0]!,
      agency_fees_cents: fees[1]!,
      works_cents: fees[2]!,
      share_pct: shareV,
      loan,
      acquisition,
    };
    busy = true;
    try {
      const saved = editing
        ? await api.updateProperty(initial.account!.id, name, initial.account!.institution, archived, property)
        : await api.createProperty(name, "", property);
      await api.setAccountOwners(saved.account_id, ownerList);
      onSaved(saved.account_id);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = false;
    }
  }

  // Estimation des frais de notaire dans l'ancien (~7,5 %) pour aider à la saisie.
  function suggestNotary() {
    if (received) return;
    const c = parseEuros(price);
    if (c) notary = euros(Math.round(c * 0.075));
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && onClose()}>
  <form class="card modal" onsubmit={submit}>
    <h2>{editing ? "Modifier le bien" : "Nouveau bien immobilier"}</h2>

    <div class="grid">
      <label class="field wide">
        <span>Nom</span>
        <!-- svelte-ignore a11y_autofocus -->
        <input class="input" bind:value={name} placeholder="Ex. Appartement Rennes" autofocus />
      </label>
      <label class="field">
        <span>Type de bien</span>
        <select class="input" bind:value={propertyType}>
          {#each Object.entries(PROPERTY_TYPE_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
        </select>
      </label>
      <label class="field">
        <span>Usage</span>
        <select class="input" bind:value={usage}>
          {#each Object.entries(USAGE_LABELS) as [k, l]}<option value={k}>{l}</option>{/each}
        </select>
      </label>
    </div>

    <fieldset>
      <legend>Localisation</legend>
      <div class="grid">
        <label class="field">
          <span>Département</span>
          <input class="input" bind:value={departement} placeholder="Ex. 35" maxlength="3" />
        </label>
        <label class="field">
          <span>Commune</span>
          {#if imported}
            <select class="input" bind:value={communeCode}>
              <option value="">—</option>
              {#each communes as c (c.code)}<option value={c.code}>{c.name}</option>{/each}
            </select>
          {:else}
            <button
              type="button"
              class="btn"
              disabled={!departement.trim() || !!downloading}
              onclick={download}
              title="Télécharge les ventes officielles (DVF) du département depuis data.gouv.fr"
            >
              {#if downloading}
                Téléchargement {downloading.step}/{downloading.steps}…
              {:else}
                Télécharger les prix du marché
              {/if}
            </button>
          {/if}
        </label>
        <label class="field wide">
          <span>Adresse (facultatif)</span>
          <input class="input" bind:value={address} />
        </label>
      </div>
      {#if !imported && hasIndex}
        <p class="hint">
          Pour suivre l'évolution des prix de ta commune, l'app télécharge une fois les ventes réelles de ton
          département (données publiques DVF, 1 à 2 minutes). Seul le numéro du département est envoyé.
        </p>
      {/if}
    </fieldset>

    <fieldset>
      <legend>Acquisition</legend>
      <div class="seg" role="radiogroup" aria-label="Mode d'acquisition">
        {#each [["achat", "Achat"], ["donation", "Donation"], ["succession", "Succession"]] as [k, l]}
          <button type="button" role="radio" aria-checked={acquisition === k} class:on={acquisition === k}
            onclick={() => (acquisition = k as Acquisition)}>{l}</button>
        {/each}
      </div>
      <div class="grid three">
        <label class="field">
          <span>{received ? "Date de l'acte" : "Date d'achat"}</span>
          <input class="input" type="date" bind:value={purchaseDate} max={today()} />
        </label>
        <label class="field">
          <span>{received ? "Valeur dans l'acte (bien entier)" : "Prix d'achat (bien entier)"}</span>
          <input class="input num" bind:value={price} placeholder="0 €" inputmode="decimal" onblur={() => !notary && suggestNotary()} />
        </label>
        <label class="field">
          <span>Surface (m²)</span>
          <input class="input num" bind:value={surface} placeholder={hasIndex ? "Ex. 45" : "facultatif"} inputmode="decimal" />
        </label>
        <label class="field">
          <span>{received ? "Droits et frais d'acte payés" : "Frais de notaire"}</span>
          <input class="input num" bind:value={notary} placeholder="0 €" inputmode="decimal" />
        </label>
        {#if !received}
          <label class="field">
            <span>Frais d'agence</span>
            <input class="input num" bind:value={agency} placeholder="0 €" inputmode="decimal" />
          </label>
        {/if}
        <label class="field">
          <span>Travaux</span>
          <input class="input num" bind:value={works} placeholder="0 €" inputmode="decimal" />
        </label>
      </div>
      {#if received}
        <p class="hint">
          Indique la valeur du bien entier en pleine propriété retenue dans l'acte, même si tu n'as reçu que la
          nue-propriété : c'est ton prix d'acquisition si tu revends après l'extinction de l'usufruit. Seuls les
          frais réellement payés comptent (pas de forfait de 7,5 % pour un bien reçu). La donation elle-même
          (abattements, droits) s'enregistre dans Transmission.
        </p>
      {/if}
    </fieldset>

    <fieldset>
      <legend>Propriétaires</legend>
      {#if owners.length}<OwnersEditor bind:rows={owners} />{/if}
      <p class="hint">
        Achat à deux : 50 % chacun. Part de SCI ou indivision avec un tiers : seulement ta part (le reste n'est
        pas suivi). Donation avec réserve d'usufruit : usufruit pour le donateur, nue-propriété répartie entre les
        enfants.
      </p>
    </fieldset>

    <fieldset>
      <legend>
        <label class="check"><input type="checkbox" bind:checked={hasLoan} /> Crédit immobilier</label>
      </legend>
      {#if hasLoan}
        <div class="grid four">
          <label class="field">
            <span>Montant emprunté</span>
            <input class="input num" bind:value={loanAmount} placeholder="0 €" inputmode="decimal" />
          </label>
          <label class="field">
            <span>Taux (%)</span>
            <input class="input num" bind:value={loanRate} placeholder="Ex. 3,2" inputmode="decimal" />
          </label>
          <label class="field">
            <span>Durée (ans)</span>
            <input class="input num" bind:value={loanYears} inputmode="decimal" />
          </label>
          <label class="field">
            <span>Début</span>
            <input class="input" type="date" bind:value={loanStart} placeholder={purchaseDate} />
          </label>
        </div>
        <p class="hint">Saisis le crédit total du bien : il est partagé selon les quote-parts. Début vide = date d'achat.</p>
      {/if}
    </fieldset>

    {#if editing}
      <label class="check"><input type="checkbox" bind:checked={archived} /> Bien vendu (archivé)</label>
    {/if}

    {#if error}<p class="error">{error}</p>{/if}

    <div class="actions">
      <button type="button" class="btn ghost" onclick={onClose}>Annuler</button>
      <button class="btn primary" disabled={busy || !name.trim() || !price.trim()}>
        {editing ? "Enregistrer" : "Ajouter le bien"}
      </button>
    </div>
  </form>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgb(0 0 0 / 0.5);
    display: flex;
    justify-content: center;
    z-index: 20;
    overflow-y: auto;
    padding: 24px 0;
  }
  .modal { width: 640px; margin: auto 0; display: flex; flex-direction: column; gap: 14px; box-shadow: var(--shadow); }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .grid.three { grid-template-columns: repeat(3, 1fr); }
  .grid.four { grid-template-columns: repeat(4, 1fr); }
  .wide { grid-column: 1 / -1; }
  fieldset { border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 12px 14px 14px; margin: 0; }
  legend { padding: 0 6px; color: var(--text-secondary); font-size: 12px; }
  .check { display: flex; gap: 8px; align-items: center; color: var(--text-secondary); }
  .seg { display: inline-flex; background: var(--surface-2); border-radius: var(--radius-sm); padding: 3px; gap: 2px; margin-bottom: 12px; }
  .seg button {
    border: none; background: transparent; padding: 5px 12px; border-radius: 6px; cursor: pointer;
    color: var(--text-secondary); font-size: 13px;
  }
  .seg button.on { background: var(--surface-3); color: var(--text-primary); }
  .hint { color: var(--text-muted); font-size: 12px; margin: 10px 0 0; line-height: 1.5; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
  p { margin: 0; }
</style>
