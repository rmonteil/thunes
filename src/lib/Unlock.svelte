<script lang="ts">
  import { dropzone } from "./drop.svelte";
  import { api, errorMessage } from "./api";
  import { appVersion, loadVersion } from "./version.svelte";

  loadVersion();

  let { exists, onUnlocked }: { exists: boolean; onUnlocked: () => void } = $props();

  let password = $state("");
  let reveal = $state(false);
  let capsLock = $state(false);
  const onKey = (e: KeyboardEvent) => (capsLock = e.getModifierState?.("CapsLock") ?? false);
  let confirm = $state("");
  let busy = $state(false);
  let error = $state("");

  // Restauration d'une sauvegarde .thunes (nouvel ordinateur, disque changé…).
  let restoreFile = $state<File | null>(null);
  let fileInput: HTMLInputElement | undefined = $state();
  const strength = $derived(
    password.length === 0 ? "" : password.length < 8 ? "trop court" : password.length < 12 && !/[^a-zA-Z]/.test(password) ? "moyen" : "solide",
  );

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    if (!exists && password !== confirm) {
      error = "Les deux mots de passe ne correspondent pas.";
      return;
    }
    busy = true;
    try {
      if (restoreFile) await api.restoreBackup(new Uint8Array(await restoreFile.arrayBuffer()), password);
      else await api.unlock(password, !exists);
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
  <form class="card box" onsubmit={submit}
    use:dropzone={{ accept: [".thunes"], label: "une sauvegarde Thunes (.thunes)", onFiles: (f) => { restoreFile = f[0]; error = ""; } }}>
    <img class="logo" src="/logo.svg" alt="Thunes" />
    <h1>Thunes</h1>
    {#if restoreFile}
      <p class="muted">Restauration de <b>{restoreFile.name}</b> : saisis le mot de passe utilisé au moment de la sauvegarde.
        {#if exists}Ton coffre actuel sera mis de côté, pas effacé.{/if}</p>
    {:else if exists}
      <p class="muted">Saisis ton mot de passe pour déverrouiller tes données.</p>
    {:else}
      <p class="muted">
        Choisis un mot de passe maître. Il chiffre toutes tes données sur cet ordinateur.
        <strong>Il n'existe aucun moyen de le récupérer</strong> : note-le en lieu sûr.
      </p>
    {/if}

    <div class="field">
      <label for="vault-pw">Mot de passe</label>
      <!-- svelte-ignore a11y_autofocus -->
      <span class="pw">
        <input id="vault-pw" class="input" type={reveal ? "text" : "password"} bind:value={password} autofocus
          autocomplete={exists && !restoreFile ? "current-password" : restoreFile ? "current-password" : "new-password"}
          aria-invalid={error ? "true" : undefined} aria-describedby={error ? "vault-err" : undefined}
          onkeydown={onKey} onkeyup={onKey} />
        <button type="button" class="eye" onclick={() => (reveal = !reveal)}
          aria-label={reveal ? "Masquer le mot de passe" : "Afficher le mot de passe"} aria-pressed={reveal}>{reveal ? "🙈" : "👁"}</button>
      </span>
    </div>
    {#if capsLock}<p class="warn small">⇪ Verrouillage majuscules activé</p>{/if}
    {#if !exists && !restoreFile}
      <p class="small muted">
        8 caractères minimum{strength ? ` · ${strength}` : ""}. Astuce : une phrase de 4 mots, comme « tarte-vélo-jaune-1984 », est plus sûre et
        plus facile à retenir.
      </p>
      <label class="field">
        <span>Confirmation</span>
        <input class="input" type={reveal ? "text" : "password"} bind:value={confirm} autocomplete="new-password"
          onkeydown={onKey} onkeyup={onKey} />
      </label>
      {#if confirm && confirm !== password}<p class="warn small">Les deux mots de passe diffèrent.</p>
      {:else if confirm && confirm === password}<p class="small ok">✓ Identiques</p>{/if}
    {/if}

    {#if error}<p class="error" id="vault-err" role="alert">{error}</p>{/if}

    <button class="btn primary submit" disabled={busy || password.length === 0}>
      {busy ? "Déchiffrement…" : restoreFile ? "Restaurer" : exists ? "Déverrouiller" : "Créer mon coffre"}
    </button>
    {#if restoreFile}
      <button type="button" class="btn ghost" onclick={() => (restoreFile = null)}>Annuler la restauration</button>
    {:else}
      <button type="button" class="linkish" onclick={() => fileInput?.click()}>
        {exists ? "Mot de passe oublié ou nouvel ordinateur ? Restaurer une sauvegarde" : "J'ai déjà une sauvegarde Thunes : la restaurer"}
      </button>
    {/if}
    <input bind:this={fileInput} hidden type="file" accept=".thunes" onchange={(e) => { restoreFile = e.currentTarget.files?.[0] ?? null; error = ""; }} />
    <p class="hint muted">Données stockées uniquement en local, chiffrées en AES-256.</p>
    {#if appVersion.value}<p class="version muted">Version {appVersion.value}</p>{/if}
  </form>
</div>

<style>
  .pw { position: relative; display: block; }
  .pw .input { padding-right: 42px; }
  .eye { position: absolute; right: 4px; top: 50%; transform: translateY(-50%); border: none; background: none; cursor: pointer; padding: 6px 8px; border-radius: 6px; }
  .eye:hover { background: var(--surface-3); }
  .small { font-size: 12px; margin: 0; }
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
  .logo { width: 56px; height: 56px; display: block; }
  p { margin: 0; line-height: 1.5; }
  .submit { justify-content: center; padding: 10px; margin-top: 4px; }
  .hint { font-size: 12px; text-align: center; }
  .ok { color: var(--good); }
  .version { font-size: 12px; text-align: center; margin-top: -8px; }
  .linkish { border: 0; background: none; color: var(--link); cursor: pointer; font: inherit; font-size: 12.5px; padding: 0; text-align: center; }
  .linkish:hover { text-decoration: underline; }
</style>
