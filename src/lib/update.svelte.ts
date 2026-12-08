// Built-in updater: a new version is discreetly announced at the
// top of the screen; nothing is downloaded or installed without clicking
// "Mettre à jour et redémarrer" (commands `update_check` / `update_install`).
import { listen } from "@tauri-apps/api/event";
import { api, errorMessage, type UpdateAvailable } from "./api";

export const update = $state({
  available: null as UpdateAvailable | null,
  /** "Plus tard" (later): not shown again until the next launch. */
  dismissed: false,
  checking: false,
  installing: false,
  downloaded: 0,
  total: null as number | null,
  error: "",
  /** Result of the last manually requested check (Preferences). */
  note: "",
});

let started = false;

/** Silent check, once per launch, after the vault is opened. */
export function checkAtStartup() {
  if (started || !("__TAURI_INTERNALS__" in window)) return;
  started = true;
  // Let the home screen load first: the check must not slow anything down.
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
    // Thunes restarts by itself once the new version is installed.
    await api.updateInstall();
  } catch (e) {
    update.error = errorMessage(e);
  } finally {
    stop();
    update.installing = false;
  }
}
