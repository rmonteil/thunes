<script lang="ts">
  // Particular bequests of a will (legs particuliers): a sum of money, or all or part
  // of an account or asset, left to one person. The estate engine takes them out of
  // the succession before the heirs share the rest.
  import { api, errorMessage, type Account, type Bequest } from "./api";
  import Avatar from "./Avatar.svelte";
  import Help from "./Help.svelte";
  import Seg from "./Seg.svelte";
  import { ESTATE_HELP } from "./help";
  import { money0, parseDecimal, parseEuros } from "./format";
  import { people, personById } from "./scope.svelte";

  let { onChange }: { onChange?: () => void } = $props();

  let bequests = $state<Bequest[]>([]);
  let accounts = $state<Account[]>([]);
  let error = $state("");
  /** Bequest being entered: amount and percentage as typed. */
  let form = $state<{ b: Bequest; kind: "money" | "account"; amount: string; pct: string } | null>(null);

  const testators = $derived(
    people.list.filter((p) => !p.archived && !p.death_date && (p.relation === "moi" || p.relation === "conjoint")),
  );
  const beneficiaries = $derived(people.list.filter((p) => !p.archived && !p.death_date && p.id !== form?.b.testator_id));
  const name = (id: number) => personById(id)?.name ?? "?";
  const accountName = (id: number | null) => accounts.find((a) => a.id === id)?.name ?? "compte supprimé";

  async function load() {
    try {
      [bequests, accounts] = await Promise.all([api.listBequests(), api.listAccounts()]);
      accounts = accounts.filter((a) => !a.archived);
    } catch (e) {
      error = errorMessage(e);
    }
  }
  $effect(() => {
    load();
  });

  function add() {
    const testator = testators[0];
    if (!testator) return;
    const to = people.list.find((p) => !p.archived && !p.death_date && p.id !== testator.id);
    form = {
      b: { id: 0, testator_id: testator.id, beneficiary_id: to?.id ?? 0, account_id: null, share_bp: 10_000, amount_cents: null, note: "" },
      kind: "money",
      amount: "",
      pct: "100",
    };
    error = "";
  }

  function edit(b: Bequest) {
    form = {
      b: { ...b },
      kind: b.account_id === null ? "money" : "account",
      amount: b.amount_cents ? String(b.amount_cents / 100).replace(".", ",") : "",
      pct: String(b.share_bp / 100).replace(".", ","),
    };
    error = "";
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!form) return;
    const b = { ...form.b };
    if (form.kind === "money") {
      const c = parseEuros(form.amount);
      if (c === null || c <= 0) return void (error = "Indique la somme léguée.");
      b.account_id = null;
      b.amount_cents = c;
    } else {
      const pct = parseDecimal(form.pct);
      if (!b.account_id) return void (error = "Choisis le compte ou le bien légué.");
      if (pct === null || pct <= 0 || pct > 100) return void (error = "La part léguée va de 1 à 100 %.");
      b.share_bp = Math.round(pct * 100);
      b.amount_cents = null;
    }
    try {
      await api.saveBequest(b);
      form = null;
      await load();
      onChange?.();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  async function remove() {
    if (!form?.b.id) return;
    try {
      await api.deleteBequest(form.b.id);
      form = null;
      await load();
      onChange?.();
    } catch (err) {
      error = errorMessage(err);
    }
  }
</script>

<section class="card" aria-labelledby="bq-title">
  <h3 id="bq-title">Legs particuliers d'un testament <Help entry={ESTATE_HELP.bequests} /></h3>
  {#if bequests.length}
    <ul class="list">
      {#each bequests as b (b.id)}
        <li>
          <button class="row" onclick={() => edit(b)}>
            <Avatar person={personById(b.beneficiary_id)} size={22} />
            <span>
              {name(b.testator_id)} lègue à <b>{name(b.beneficiary_id)}</b> :
              {b.account_id !== null
                ? `${b.share_bp === 10_000 ? "" : `${(b.share_bp / 100).toLocaleString("fr-FR")} % de `}${accountName(b.account_id)}`
                : money0(b.amount_cents ?? 0)}
            </span>
          </button>
        </li>
      {/each}
    </ul>
  {:else if !form}
    <p class="muted small">Aucun legs. <Help entry={{ text: "Un testament peut léguer un bien précis ou une somme à quelqu'un : un ami, un filleul, un enfant en plus de sa part. Ajoute-les ici, la succession ci-dessus en tient compte." }} /></p>
  {/if}

  {#if form}
    <form class="form" onsubmit={save}>
      <div class="grid">
        <label class="field"><span>Qui lègue</span>
          <select class="input" bind:value={form.b.testator_id}>
            {#each testators as p}<option value={p.id}>{p.name}</option>{/each}
          </select>
        </label>
        <label class="field"><span>À qui</span>
          <select class="input" bind:value={form.b.beneficiary_id}>
            {#each beneficiaries as p}<option value={p.id}>{p.name}</option>{/each}
          </select>
        </label>
      </div>
      <Seg label="Ce qui est légué" bind:value={form.kind}
        options={[{ value: "money", label: "Une somme d'argent" }, { value: "account", label: "Un compte ou un bien" }]} />
      {#if form.kind === "money"}
        <label class="field"><span>Somme léguée</span>
          <input class="input num" bind:value={form.amount} placeholder="0 €" inputmode="decimal" />
        </label>
      {:else}
        <div class="grid">
          <label class="field"><span>Compte ou bien</span>
            <select class="input" bind:value={form.b.account_id}>
              <option value={null}>—</option>
              {#each accounts as a}<option value={a.id}>{a.name}</option>{/each}
            </select>
          </label>
          <label class="field"><span>Part léguée (de sa part à lui)</span>
            <input class="input num" bind:value={form.pct} inputmode="decimal" placeholder="100 %" />
          </label>
        </div>
      {/if}
      <label class="field"><span>Note</span>
        <input class="input" bind:value={form.b.note} placeholder="Ex. testament olographe du 3 mars 2024" />
      </label>
      {#if error}<p class="error small">{error}</p>{/if}
      <div class="actions">
        {#if form.b.id}<button type="button" class="btn ghost danger" onclick={remove}>Supprimer</button>{/if}
        <span class="spacer"></span>
        <button type="button" class="btn ghost" onclick={() => (form = null)}>Annuler</button>
        <button class="btn primary">Enregistrer</button>
      </div>
    </form>
  {:else if testators.length}
    <p><button class="btn small" onclick={add}>+ Ajouter un legs</button></p>
  {/if}
  {#if error && !form}<p class="error small">{error}</p>{/if}
</section>

<style>
  section { display: flex; flex-direction: column; gap: 10px; margin-bottom: 12px; }
  h3 { margin: 0; font-size: 15px; display: flex; align-items: center; gap: 6px; }
  p { margin: 0; }
  .list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  .row { display: flex; align-items: center; gap: 8px; width: 100%; text-align: left; border: none; background: none; padding: 6px 4px; border-radius: 6px; cursor: pointer; color: inherit; font: inherit; }
  .row:hover { background: var(--surface-2); }
  .form { display: flex; flex-direction: column; gap: 10px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(180px, 100%), 1fr)); gap: 10px; }
  .field { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-secondary); }
  .actions { display: flex; gap: 8px; align-items: center; }
  .spacer { flex: 1; }
  .small { font-size: 12px; }
</style>
