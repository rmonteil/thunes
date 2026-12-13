<script lang="ts">
  // Opening screen: choose the vault to open (one profile per vault),
  // create one, try the demo, restore a backup. Only one
  // vault open at a time.
  import { dropzone } from "./drop.svelte";
  import { api, errorMessage, type PickedCopy, type VaultInfo, type VaultStatus } from "./api";
  import { mobile, thisDevice } from "./platform";
  import { appVersion, loadVersion } from "./version.svelte";
  import Help from "./Help.svelte";
  import { DEVICE_SYNC_HELP, VAULTS_HELP } from "./help";

  loadVersion();

  let { status, onUnlocked }: { status: VaultStatus; onUnlocked: (id: string | null) => void } = $props();

  /** "synced": a copy written by another device (Google Drive…), opened here. */
  type Mode = "open" | "create" | "restore" | "manage" | "synced";
  // svelte-ignore state_referenced_locally
  let mode = $state<Mode>(status.exists ? "open" : "create");
  // svelte-ignore state_referenced_locally
  let chosen = $state<string | null>(status.vault?.id ?? status.vaults[0]?.id ?? null);
  const vault = $derived(status.vaults.find((v) => v.id === chosen) ?? null);
  const several = $derived(status.vaults.length > 1);
  const hasDemo = $derived(status.vaults.some((v) => v.demo));
  /** Only the demo on this computer: the next vault is the real one, the first. */
  const onlyDemo = $derived(status.vaults.length > 0 && status.vaults.every((v) => v.demo));
  const firstReal = $derived(!status.exists || onlyDemo);

  // svelte-ignore state_referenced_locally
  let name = $state(status.exists ? "" : "Mon coffre");
  let password = $state("");
  let reveal = $state(false);
  let capsLock = $state(false);
  const onKey = (e: KeyboardEvent) => (capsLock = e.getModifierState?.("CapsLock") ?? false);
  let confirm = $state("");
  let busy = $state("");
  let error = $state("");
  let pwInput: HTMLInputElement | undefined = $state();

  // Restoring a .thunes backup: it becomes a new vault.
  let restoreFile = $state<File | null>(null);
  let fileInput: HTMLInputElement | undefined = $state();
  const strength = $derived(
    password.length === 0 ? "" : password.length < 8 ? "trop court" : password.length < 12 && !/[^a-zA-Z]/.test(password) ? "moyen" : "solide",
  );

  /** « thunes-sauvegarde-perso-2026-12-01.thunes » → « Sauvegarde du 01/12/2026 ». */
  function nameFromBackup(file: string): string {
    const stem = file.replace(/\.thunes$/i, "");
    const m = stem.match(/(\d{4})-(\d{2})-(\d{2})$/);
    const base = m ? `Sauvegarde du ${m[3]}/${m[2]}/${m[1]}` : stem.slice(0, 40);
    const taken = (n: string) => status.vaults.some((v) => v.name.toLowerCase() === n.toLowerCase());
    if (!taken(base)) return base;
    let i = 2;
    while (taken(`${base} ${i}`)) i++;
    return `${base} ${i}`;
  }

  // Copy chosen with the system picker: synced (« depuis un autre appareil »),
  // or a one-off backup restore on a phone (no file input there).
  let copy = $state<PickedCopy | null>(null);
  let linkCopy = $state(true);

  async function pickCopy(link: boolean) {
    error = "";
    try {
      const picked = await api.deviceSyncPickExisting();
      if (!picked) return;
      copy = picked;
      linkCopy = link;
      password = "";
      name = link ? freeName(firstReal ? "Mon coffre" : "Coffre synchronisé") : nameFromBackup(picked.label);
      mode = "synced";
    } catch (err) {
      error = errorMessage(err);
    }
  }

  function freeName(base: string): string {
    const taken = (n: string) => status.vaults.some((v) => v.name.toLowerCase() === n.toLowerCase());
    if (!taken(base)) return base;
    let i = 2;
    while (taken(`${base} ${i}`)) i++;
    return `${base} ${i}`;
  }

  /** Restoring a backup: the system picker on a phone, a file input elsewhere. */
  function restore() {
    if (mobile) pickCopy(false);
    else fileInput?.click();
  }

  function pickRestore(f: File | null | undefined) {
    if (!f) return;
    restoreFile = f;
    name = nameFromBackup(f.name);
    error = "";
    password = "";
    mode = "restore";
  }

  function go(m: Mode) {
    mode = m;
    error = "";
    password = confirm = "";
    if (m === "create") name = firstReal ? "Mon coffre" : "";
    if (m !== "restore") restoreFile = null;
    if (m !== "synced") copy = null;
  }

  function choose(id: string) {
    chosen = id;
    error = "";
    password = "";
    queueMicrotask(() => pwInput?.focus());
  }

  function opened(id: string | null) {
    password = confirm = "";
    onUnlocked(id);
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    if (mode === "create" && password !== confirm) {
      error = "Les deux mots de passe ne correspondent pas.";
      return;
    }
    busy = mode === "open" ? "Déchiffrement…" : mode === "restore" || mode === "synced" ? "Ouverture de la copie…" : "Création du coffre…";
    try {
      if (mode === "synced" && copy) {
        await api.openSyncedVault(copy, name, password, linkCopy);
        opened(null);
      } else if (mode === "restore" && restoreFile) {
        await api.restoreBackup(new Uint8Array(await restoreFile.arrayBuffer()), password, name);
        opened(null);
      } else if (mode === "create") {
        await api.createVault(name, password);
        opened(null);
      } else if (vault) {
        await api.unlock(vault.id, password);
        opened(vault.id);
      }
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = "";
    }
  }

  async function tryDemo() {
    error = "";
    busy = "Préparation de la démonstration…";
    try {
      await api.createDemoVault();
      opened(null);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = "";
    }
  }

  function openedOn(v: VaultInfo): string {
    const d = v.last_opened ?? v.created;
    if (!d) return "";
    const [y, m, day] = d.slice(0, 10).split("-");
    return `${v.last_opened ? "ouvert" : "créé"} le ${day}/${m}/${y}`;
  }

  // Management: rename, reminders while the vault is closed, delete.
  let editing = $state<string | null>(null);
  let newName = $state("");
  let deleting = $state<string | null>(null);
  let deleteConfirm = $state("");
  let manageMsg = $state("");

  async function reload() {
    status = await api.vaultStatus();
    if (!status.vaults.some((v) => v.id === chosen)) chosen = status.vault?.id ?? status.vaults[0]?.id ?? null;
  }

  async function rename(v: VaultInfo) {
    error = "";
    try {
      await api.renameVault(v.id, newName);
      editing = null;
      manageMsg = `✓ Renommé en « ${newName.trim()} ».`;
      await reload();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  async function toggleReminders(v: VaultInfo) {
    error = "";
    try {
      await api.setVaultReminders(v.id, !v.locked_reminders);
      await reload();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  async function remove(v: VaultInfo) {
    error = "";
    try {
      await api.deleteVault(v.id, deleteConfirm);
      deleting = null;
      deleteConfirm = "";
      manageMsg = `✓ Coffre « ${v.name} » supprimé.`;
      await reload();
      if (!status.exists) go("create");
    } catch (err) {
      error = errorMessage(err);
    }
  }
</script>

<div class="wrap">
  <form class="card box" onsubmit={submit}
    use:dropzone={{ accept: [".thunes"], label: "une sauvegarde Thunes (.thunes)", onFiles: (f) => pickRestore(f[0]) }}>
    <img class="logo" src="/logo.svg" alt="Thunes" />
    <h1>Thunes</h1>

    {#if mode === "manage"}
      <p class="lead">Gérer les coffres <Help entry={VAULTS_HELP} /></p>
      <ul class="manage">
        {#each status.vaults as v (v.id)}
          <li>
            {#if editing === v.id}
              <div class="rename">
                <!-- svelte-ignore a11y_autofocus -->
                <input class="input" bind:value={newName} maxlength="40" autofocus aria-label="Nouveau nom du coffre"
                  onkeydown={(e) => { if (e.key === "Enter") { e.preventDefault(); rename(v); } if (e.key === "Escape") editing = null; }} />
                <button type="button" class="btn primary" disabled={!newName.trim()} onclick={() => rename(v)}>OK</button>
                <button type="button" class="btn ghost" onclick={() => (editing = null)}>Annuler</button>
              </div>
            {:else}
              <div class="mrow">
                <span class="vname">{v.name}{#if v.demo}<span class="tag">démo</span>{/if}</span>
                <span class="mactions">
                  <button type="button" class="linkish" onclick={() => { editing = v.id; newName = v.name; deleting = null; manageMsg = ""; }}>Renommer</button>
                  <button type="button" class="linkish danger" onclick={() => { deleting = v.id; deleteConfirm = ""; editing = null; manageMsg = ""; }}>Supprimer</button>
                </span>
              </div>
              <label class="check small">
                <input type="checkbox" checked={v.locked_reminders} onchange={() => toggleReminders(v)} />
                <span>Me prévenir d'un rappel même quand ce coffre est fermé</span>
              </label>
              {#if deleting === v.id}
                <div class="danger-box" role="group" aria-label="Supprimer le coffre {v.name}">
                  <p class="small">Toutes les données de ce coffre seront effacées de {thisDevice}, <b>sans retour possible</b>
                    (une sauvegarde .thunes faite avant reste utilisable). Pour confirmer, tape son nom : <b>{v.name}</b></p>
                  <input class="input" bind:value={deleteConfirm} aria-label="Nom du coffre à supprimer" />
                  <div class="row">
                    <button type="button" class="btn danger" disabled={deleteConfirm.trim().toLowerCase() !== v.name.toLowerCase()}
                      onclick={() => remove(v)}>Supprimer définitivement</button>
                    <button type="button" class="btn ghost" onclick={() => (deleting = null)}>Annuler</button>
                  </div>
                </div>
              {/if}
            {/if}
          </li>
        {/each}
      </ul>
      <p class="small muted">Les rappels « coffre fermé » disent seulement qu'un rappel attend, avec le nom du coffre : le détail s'affiche une fois le coffre ouvert.</p>
      {#if manageMsg}<p class="small ok">{manageMsg}</p>{/if}
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      <button type="button" class="btn" onclick={() => go("open")}>Terminé</button>
    {:else}
      {#if mode === "open" && vault}
        {#if several}
          <p class="lead">Quel coffre ouvrir ? <Help entry={VAULTS_HELP} /></p>
          <div class="vaults" role="radiogroup" aria-label="Coffres de {thisDevice}">
            {#each status.vaults as v (v.id)}
              <button type="button" class="vault" class:active={v.id === chosen} role="radio" aria-checked={v.id === chosen}
                onclick={() => choose(v.id)}>
                <span class="vname">{v.name}{#if v.demo}<span class="tag">démo</span>{/if}</span>
                <small class="muted">{openedOn(v)}</small>
              </button>
            {/each}
          </div>
        {:else}
          <p class="muted">Saisis ton mot de passe pour déverrouiller <b>{vault.name}</b>.</p>
        {/if}
        {#if vault.demo}
          <p class="small demo">Coffre de démonstration : foyer fictif, mot de passe <b>{status.demo_password}</b>.
            <button type="button" class="linkish" onclick={() => { password = status.demo_password; }}>Le remplir</button></p>
        {/if}
      {:else if mode === "synced" && copy}
        {#if linkCopy}
          <p class="lead">Ouvrir mon coffre depuis un autre appareil <Help entry={DEVICE_SYNC_HELP} /></p>
          <p class="muted small">Fichier choisi : <b>{copy.label}</b>. Saisis le mot de passe de ce coffre. Il sera gardé sur
            {mobile ? "ce téléphone" : "cet ordinateur"} et restera synchronisé avec ce fichier : chaque appareil reprend la dernière version.</p>
        {:else}
          <p class="muted">Restauration de <b>{copy.label}</b> dans un nouveau coffre : saisis le mot de passe utilisé au moment de la
            sauvegarde. {#if status.exists}Tes coffres actuels ne sont pas touchés.{/if}</p>
        {/if}
        <label class="field">
          <span>Nom du coffre sur {mobile ? "ce téléphone" : "cet ordinateur"}</span>
          <input class="input" bind:value={name} maxlength="40" />
        </label>
      {:else if mode === "restore" && restoreFile}
        <p class="muted">Restauration de <b>{restoreFile.name}</b> dans un nouveau coffre : saisis le mot de passe utilisé au moment de la
          sauvegarde. {#if status.exists}Tes coffres actuels ne sont pas touchés.{/if}</p>
        <label class="field">
          <span>Nom du coffre <Help entry={VAULTS_HELP} /></span>
          <input class="input" bind:value={name} maxlength="40" />
        </label>
      {:else if mode === "create"}
        {#if status.exists && !onlyDemo}
          <p class="lead">Nouveau coffre <Help entry={VAULTS_HELP} /></p>
          <p class="muted small">Un coffre vide, séparé des autres, avec son propre mot de passe. Pratique pour un proche dont tu gères les
            comptes, ou pour tester un autre profil. <strong>Son mot de passe ne se récupère pas</strong> : note-le en lieu sûr.</p>
        {:else}
          <!-- On a phone, Thunes is usually already in use on a computer: the synced copy
               comes first. On a computer it is the rare case: a link below. -->
          {#if !status.exists && mobile}
            <div class="other-device">
              <p><b>Tu utilises déjà Thunes sur un autre appareil ?</b></p>
              <p class="small muted">Ouvre ici la copie synchronisée de ton coffre (Google Drive, Dropbox…), enregistrée depuis
                Réglages › Sécurité sur ton autre appareil.</p>
              <button type="button" class="btn" disabled={!!busy} onclick={() => pickCopy(true)}>Ouvrir mon coffre depuis un autre appareil</button>
            </div>
            <p class="lead">Ou commence avec un nouveau coffre</p>
          {/if}
          {#if onlyDemo}<p class="lead">Ton coffre, pour tes vraies données <Help entry={VAULTS_HELP} /></p>{/if}
          <p class="muted">
            Choisis un mot de passe maître. Il chiffre toutes tes données sur {mobile ? "ce téléphone" : "cet ordinateur"}.
            <strong>Il n'existe aucun moyen de le récupérer</strong> : note-le en lieu sûr.
          </p>
        {/if}
        <label class="field">
          <span>Nom du coffre {#if !status.exists}<Help entry={VAULTS_HELP} />{/if}</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input class="input" bind:value={name} maxlength="40" placeholder="Ex. : Moi, Maman, Essai" autofocus={status.exists} />
        </label>
      {/if}

      <div class="field">
        <label for="vault-pw">Mot de passe{mode === "restore" || (mode === "synced" && !linkCopy) ? " de la sauvegarde" : mode === "synced" ? " du coffre" : ""}</label>
        <!-- svelte-ignore a11y_autofocus -->
        <span class="pw">
          <input id="vault-pw" bind:this={pwInput} class="input" type={reveal ? "text" : "password"} bind:value={password}
            autofocus={mode === "open" || (mode === "create" && !status.exists)}
            autocomplete={mode === "create" ? "new-password" : "current-password"}
            aria-invalid={error ? "true" : undefined} aria-describedby={error ? "vault-err" : undefined}
            onkeydown={onKey} onkeyup={onKey} />
          <button type="button" class="eye" onclick={() => (reveal = !reveal)}
            aria-label={reveal ? "Masquer le mot de passe" : "Afficher le mot de passe"} aria-pressed={reveal}>{reveal ? "🙈" : "👁"}</button>
        </span>
      </div>
      {#if capsLock}<p class="warn small">⇪ Verrouillage majuscules activé</p>{/if}
      {#if mode === "create"}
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

      <button class="btn primary submit" disabled={!!busy || password.length === 0 || (mode !== "open" && !name.trim())}>
        {busy || (mode === "restore" || (mode === "synced" && !linkCopy) ? "Restaurer" : mode === "synced" ? "Ouvrir" : mode === "create" ? (firstReal ? "Créer mon coffre" : "Créer ce coffre") : "Déverrouiller")}
      </button>

      <div class="links">
        {#if mode === "open"}
          {#if onlyDemo}
            <button type="button" class="btn real" onclick={() => go("create")}>Commencer avec mes vraies données</button>
          {:else}
            <button type="button" class="linkish" onclick={() => go("create")}>+ Nouveau coffre</button>
          {/if}
          {#if !hasDemo}<button type="button" class="linkish" disabled={!!busy} onclick={tryDemo}>Essayer avec un coffre de démonstration</button>{/if}
          <button type="button" class="linkish" onclick={() => pickCopy(true)}>Ouvrir un coffre depuis un autre appareil (Google Drive…)</button>
          <button type="button" class="linkish" onclick={restore}>Mot de passe oublié ou nouvel appareil ? Restaurer une sauvegarde</button>
          <button type="button" class="linkish" onclick={() => { go("manage"); manageMsg = ""; }}>Renommer ou supprimer un coffre</button>
        {:else if mode === "create" && !status.exists}
          <button type="button" class="linkish" disabled={!!busy} onclick={tryDemo}>Essayer d'abord avec un coffre de démonstration</button>
          {#if !mobile}<button type="button" class="linkish" disabled={!!busy} onclick={() => pickCopy(true)}>Ouvrir mon coffre depuis un autre appareil</button>{/if}
          <button type="button" class="linkish" onclick={restore}>J'ai déjà une sauvegarde Thunes : la restaurer</button>
        {:else}
          <button type="button" class="btn ghost" onclick={() => go(status.exists ? "open" : "create")}>
            {mode === "restore" || (mode === "synced" && !linkCopy) ? "Annuler la restauration" : "Annuler"}</button>
        {/if}
      </div>
    {/if}
    <input bind:this={fileInput} hidden type="file" accept=".thunes" onchange={(e) => pickRestore(e.currentTarget.files?.[0])} />
    <p class="hint muted">Données stockées {mobile ? "sur ce téléphone" : "en local"}, chiffrées en AES-256.</p>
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
    /* Height of the body (100 %), not a viewport unit: on Android the dvh/vh
       of the WebView can exceed the visible area, which made the page scroll
       (0.106.0, Robin's phone). Width: the body's, never a viewport unit. */
    min-height: 100%;
    width: 100%;
    box-sizing: border-box;
    padding: 12px;
    overflow-x: clip;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    place-items: center;
    background: radial-gradient(1200px 600px at 50% -10%, color-mix(in srgb, var(--accent) 18%, transparent), transparent);
  }
  .box {
    width: min(400px, 100%);
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 32px;
    box-shadow: var(--shadow);
    overflow-wrap: anywhere;
  }
  /* Phone: the card takes the width, with less padding. */
  @media (max-width: 480px) {
    .wrap { padding: 8px; }
    .box { padding: 20px 16px; gap: 12px; }
  }
  .logo { width: 56px; height: 56px; display: block; }
  p { margin: 0; line-height: 1.5; }
  .lead { font-weight: 600; display: flex; align-items: center; gap: 6px; }
  .submit { justify-content: center; padding: 10px; margin-top: 4px; }
  .hint { font-size: 12px; text-align: center; }
  .ok { color: var(--good); }
  .version { font-size: 12px; text-align: center; margin-top: -8px; }
  .links { display: flex; flex-direction: column; gap: 8px; align-items: center; }
  .links .real { align-self: stretch; justify-content: center; text-align: center; }
  .linkish { border: 0; background: none; color: var(--link); cursor: pointer; font: inherit; font-size: 12.5px; padding: 0; text-align: center; }
  .linkish:hover { text-decoration: underline; }
  .linkish:disabled { opacity: 0.5; cursor: default; }
  .linkish.danger { color: var(--bad); }
  .vaults { display: flex; flex-direction: column; gap: 6px; max-height: 260px; overflow-y: auto; }
  .vault {
    display: flex; justify-content: space-between; align-items: center; gap: 10px; text-align: left;
    border: 1px solid var(--border); background: var(--surface-1); border-radius: 10px; padding: 10px 12px;
    cursor: pointer; font: inherit; color: inherit;
  }
  .vault:hover { background: var(--surface-3); }
  .vault.active { border-color: var(--accent-fill); box-shadow: 0 0 0 1px var(--accent-fill) inset; }
  .vname { font-weight: 500; display: inline-flex; align-items: center; gap: 6px; overflow: hidden; text-overflow: ellipsis; }
  .tag { font-size: 11px; font-weight: 500; padding: 1px 6px; border-radius: 999px; background: var(--surface-3); color: var(--text-secondary); }
  .demo { background: var(--surface-2, var(--surface-3)); padding: 8px 10px; border-radius: 8px; }
  .manage { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 12px; }
  .manage li { border: 1px solid var(--border); border-radius: 10px; padding: 10px 12px; display: flex; flex-direction: column; gap: 8px; }
  .mrow { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .mactions { display: flex; gap: 12px; }
  .rename, .row { display: flex; gap: 6px; align-items: center; }
  .rename .input { flex: 1; }
  .check { display: flex; gap: 8px; align-items: flex-start; cursor: pointer; }
  .check input { margin-top: 2px; }
  .other-device { display: flex; flex-direction: column; gap: 6px; border: 1px solid var(--border); border-radius: 10px; padding: 12px; background: var(--surface-2, var(--surface-3)); }
  .other-device .btn { align-self: flex-start; }
  .danger-box { display: flex; flex-direction: column; gap: 8px; border-top: 1px dashed var(--border); padding-top: 8px; }
</style>
