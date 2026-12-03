<script lang="ts">
  import { api, errorMessage } from "./api";

  let { exists, onUnlocked }: { exists: boolean; onUnlocked: () => void } = $props();

  let password = $state("");
  let confirm = $state("");
  let busy = $state(false);
  let error = $state("");

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    if (!exists && password !== confirm) {
      error = "Les deux mots de passe ne correspondent pas.";
      return;
    }
    busy = true;
    try {
      await api.unlock(password, !exists);
      password = confirm = "";
      onUnlocked();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = false;
    }
  }
</script>

<div class="wrap">
  <form class="card box" onsubmit={submit}>
    <div class="logo">€</div>
    <h1>Thunes</h1>
    {#if exists}
      <p class="muted">Saisis ton mot de passe pour déverrouiller tes données.</p>
    {:else}
      <p class="muted">
        Choisis un mot de passe maître. Il chiffre toutes tes données sur cet ordinateur.
        <strong>Il n'existe aucun moyen de le récupérer</strong> : note-le en lieu sûr.
      </p>
    {/if}

    <label class="field">
      <span>Mot de passe</span>
      <!-- svelte-ignore a11y_autofocus -->
      <input class="input" type="password" bind:value={password} autofocus autocomplete="current-password" />
    </label>
    {#if !exists}
      <label class="field">
        <span>Confirmation</span>
        <input class="input" type="password" bind:value={confirm} autocomplete="new-password" />
      </label>
    {/if}

    {#if error}<p class="error">{error}</p>{/if}

    <button class="btn primary submit" disabled={busy || password.length === 0}>
      {busy ? "Déchiffrement…" : exists ? "Déverrouiller" : "Créer mon coffre"}
    </button>
    <p class="hint muted">Données stockées uniquement en local, chiffrées en AES-256.</p>
  </form>
</div>

<style>
  .wrap {
    min-height: 100vh;
    display: grid;
    place-items: center;
    background: radial-gradient(1200px 600px at 50% -10%, color-mix(in srgb, var(--accent) 18%, transparent), transparent);
  }
  .box {
    width: 380px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 32px;
    box-shadow: var(--shadow);
  }
  .logo {
    width: 44px;
    height: 44px;
    border-radius: 12px;
    display: grid;
    place-items: center;
    font-size: 22px;
    font-weight: 700;
    color: #fff;
    background: linear-gradient(135deg, var(--series-1), var(--series-3));
  }
  p { margin: 0; line-height: 1.5; }
  .submit { justify-content: center; padding: 10px; margin-top: 4px; }
  .hint { font-size: 12px; text-align: center; }
</style>
