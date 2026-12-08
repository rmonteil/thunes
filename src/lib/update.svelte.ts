// Mise à jour intégrée : une nouvelle version est signalée discrètement en
// haut de l'écran ; rien n'est téléchargé ni installé sans le clic
// « Mettre à jour et redémarrer » (commandes `update_check` / `update_install`).
import { listen } from "@tauri-apps/api/event";
import { api, errorMessage, type UpdateAvailable } from "./api";

export const update = $state({
  available: null as UpdateAvailable | null,
  /** « Plus tard » : on ne le redit pas avant le prochain lancement. */
  dismissed: false,
  checking: false,
  installing: false,
  downloaded: 0,
  total: null as number | null,
  error: "",
  /** Résultat du dernier contrôle demandé à la main (Préférences). */
  note: "",
});

let started = false;

/** Contrôle silencieux, une fois par lancement, après l'ouverture du coffre. */
export function checkAtStartup() {
  if (started || !("__TAURI_INTERNALS__" in window)) return;
  started = true;
  // Laisse l'écran d'accueil se charger d'abord : le contrôle ne doit rien ralentir.
  setTimeout(() => void check(false), 8000);
}

export async function check(manual: boolean) {
  update.checking = true;
  update.error = "";
  if (manual) update.note = "";
  try {
    const r = await api.updateCheck(manual);
    update.available = r.available;
    if (manual) {
      update.dismissed = false;
      update.note = r.available ? "" : `Tu as la dernière version (${r.current}).`;
    }
  } catch (e) {
    if (manual) update.error = errorMessage(e);
  } finally {
    update.checking = false;
  }
}

export async function install() {
  if (update.installing) return;
  update.installing = true;
  update.error = "";
  update.downloaded = 0;
  update.total = null;
  const stop = await listen<{ downloaded: number; total: number | null }>("update-progress", (e) => {
    update.downloaded = e.payload.downloaded;
    update.total = e.payload.total;
  });
  try {
    // Thunes redémarre tout seul une fois la nouvelle version installée.
    await api.updateInstall();
  } catch (e) {
    update.error = errorMessage(e);
  } finally {
    stop();
    update.installing = false;
  }
}
