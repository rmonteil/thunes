<script lang="ts">
  // Une seule fois, pour un coffre rempli avant « Ce qui te concerne » : la question
  // du premier lancement, pré-cochée d'après les comptes et les revenus déjà là.
  import type { Account, Person } from "./api";
  import Help from "./Help.svelte";
  import { USAGE_HELP } from "./help";
  import UsagePicker from "./UsagePicker.svelte";
  import { detectUsages, saveUsages, type Usage } from "./usages.svelte";

  let { accounts, persons, incomeKinds = [] }: { accounts: Account[]; persons: Person[]; incomeKinds?: string[] } = $props();
  let picked = $state<Usage[]>([]);
  /** Tant que rien n'est coché à la main, on suit les données (les revenus arrivent après les comptes). */
  let touched = false;
  $effect(() => {
    const detected = detectUsages(accounts, persons, incomeKinds);
    if (!touched) picked = detected;
  });
  let busy = $state(false);
  async function save(list: Usage[]) {
    busy = true;
    try {
      await saveUsages(list);
    } finally {
      busy = false;
    }
  }
</script>

<section class="card ask">
  <div class="head">
    <h3>Adapte Thunes à ce qui te concerne <Help entry={USAGE_HELP} /></h3>
    <span class="muted small">Pré-coché d'après tes comptes. Le menu et les écrans n'afficheront que ce qui te sert.</span>
  </div>
  <UsagePicker bind:value={picked} onchange={() => (touched = true)} />
  <div class="actions">
    <span class="muted small grow">Modifiable à tout moment dans Réglages › Préférences.</span>
    <button class="btn ghost" disabled={busy} onclick={() => save(detectUsages(accounts, persons, incomeKinds))}>Plus tard</button>
    <button class="btn primary" disabled={busy} onclick={() => save(picked)}>Valider</button>
  </div>
</section>

<style>
  .ask { display: flex; flex-direction: column; gap: 12px; border-color: color-mix(in srgb, var(--accent) 45%, var(--border)); }
  .head { display: flex; flex-direction: column; gap: 2px; }
  h3 { margin: 0; font-size: 15px; }
  .actions { display: flex; gap: 8px; align-items: center; }
  .grow { flex: 1; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
</style>
