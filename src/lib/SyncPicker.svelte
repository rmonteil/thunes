<script lang="ts">
  // « Synchroniser » dialog: every connection and its bank accounts, all
  // checked by default; the user unchecks what to leave out this time, then
  // confirms. The background sync still updates everything.
  import { api, errorMessage, type SyncChoice, type SyncTarget } from "./api";
  import { backdrop } from "./backdrop";
  import { ago } from "./format";

  let { onConfirm, onClose, onManage }: {
    onConfirm: (choices: SyncChoice[]) => void;
    onClose: () => void;
    /** Opens Réglages › Sources (add or reconnect a bank). */
    onManage: () => void;
  } = $props();

  let targets = $state<SyncTarget[] | null>(null);
  let error = $state("");
  /** Unchecked connections, and unchecked accounts by connection. */
  let offLinks = $state<Set<number>>(new Set());
  let offAccounts = $state<Set<string>>(new Set());
  const key = (link: number, uid: string) => `${link}:${uid}`;

  api.syncTargets().then((t) => (targets = t)).catch((e) => (error = errorMessage(e)));

  function toggleLink(t: SyncTarget) {
    const next = new Set(offLinks);
    if (next.has(t.link_id)) {
      next.delete(t.link_id);
      // Checking a bank again checks all its accounts.
      const acc = new Set(offAccounts);
      for (const a of t.accounts) acc.delete(key(t.link_id, a.uid));
      offAccounts = acc;
    } else next.add(t.link_id);
    offLinks = next;
  }
  function toggleAccount(t: SyncTarget, uid: string) {
    const acc = new Set(offAccounts);
    const k = key(t.link_id, uid);
    if (acc.has(k)) acc.delete(k);
    else acc.add(k);
    offAccounts = acc;
    // A bank whose accounts are all unchecked is unchecked as a whole.
    const links = new Set(offLinks);
    if (t.accounts.length && t.accounts.every((a) => acc.has(key(t.link_id, a.uid)))) links.add(t.link_id);
    else links.delete(t.link_id);
    offLinks = links;
  }
  const choices = $derived(
    (targets ?? [])
      .filter((t) => !offLinks.has(t.link_id))
      .map((t) => ({ link_id: t.link_id, skip: t.accounts.filter((a) => offAccounts.has(key(t.link_id, a.uid))).map((a) => a.uid) })),
  );
  const allOn = $derived(offLinks.size === 0 && offAccounts.size === 0);
  function setAll(on: boolean) {
    offAccounts = new Set();
    offLinks = on ? new Set() : new Set((targets ?? []).map((t) => t.link_id));
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" use:backdrop={onClose}>
  <div class="card modal" aria-labelledby="sync-picker-title">
    <header class="head">
      <h2 id="sync-picker-title">Synchroniser</h2>
      <button class="btn ghost" onclick={onClose} aria-label="Fermer">✕</button>
    </header>
    {#if error}
      <p class="field-warn">{error}</p>
    {:else if targets === null}
      <p class="muted">Chargement…</p>
    {:else if targets.length === 0}
      <p>Aucune connexion à synchroniser.</p>
      <p><button class="btn primary" onclick={onManage}>Connecter une banque ou une plateforme</button></p>
    {:else}
      <div class="body">
      <p class="muted small">Tout est coché : décoche ce que tu ne veux pas mettre à jour cette fois-ci. La synchronisation automatique continue de tout mettre à jour.</p>
      <p class="small"><button class="bridge" onclick={() => setAll(!allOn)}>{allOn ? "Tout décocher" : "Tout cocher"}</button></p>
      <ul class="targets">
        {#each targets as t (t.link_id)}
          <li>
            <label class="link">
              <input type="checkbox" checked={!offLinks.has(t.link_id)} onchange={() => toggleLink(t)} />
              <b>{t.label}</b>
              <span class="muted small">{t.last_sync_at ? `mis à jour ${ago(t.last_sync_at)}` : "jamais synchronisé"}</span>
            </label>
            {#if t.accounts.length > 1}
              <ul class="accounts">
                {#each t.accounts as a (a.uid)}
                  <li>
                    <label>
                      <input type="checkbox" disabled={offLinks.has(t.link_id)} checked={!offLinks.has(t.link_id) && !offAccounts.has(key(t.link_id, a.uid))} onchange={() => toggleAccount(t, a.uid)} />
                      {a.name}
                    </label>
                  </li>
                {/each}
              </ul>
            {/if}
          </li>
        {/each}
      </ul>
      </div>
      <footer>
        <button class="btn ghost" onclick={onClose}>Annuler</button>
        <button class="btn primary" disabled={choices.length === 0} onclick={() => onConfirm(choices)}>
          {choices.length === 0 ? "Rien à synchroniser" : `Synchroniser ${choices.length > 1 ? `ces ${choices.length} connexions` : "cette connexion"}`}
        </button>
      </footer>
    {/if}
  </div>
</div>

<style>
  /* Scoped like every other window of the app (missing in 0.105.0: the
     dialog then showed unstyled at the bottom of the page). */
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.5); display: grid; place-items: center; z-index: 20; padding: 16px; }
  .modal { width: min(560px, 100%); max-height: 92vh; overflow: hidden; display: flex; flex-direction: column; gap: 12px; box-shadow: var(--shadow); }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  .head h2 { margin: 0; }
  .body { overflow: auto; overscroll-behavior: contain; min-height: 0; padding-right: 4px; }
  .body p { margin: 0 0 8px; }
  .targets { list-style: none; padding: 0; margin: 0.5rem 0 1rem; display: grid; gap: 0.6rem; }
  .targets > li { border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 0.6rem 0.8rem; }
  label { display: flex; gap: 0.5rem; align-items: center; flex-wrap: wrap; cursor: pointer; }
  .accounts { list-style: none; padding: 0.3rem 0 0 1.7rem; margin: 0; display: grid; gap: 0.25rem; }
  footer { flex-shrink: 0; display: flex; gap: 0.5rem; justify-content: flex-end; flex-wrap: wrap; }
</style>
