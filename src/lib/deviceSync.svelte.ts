// Same vault on several devices: state of the open vault's synced copy,
// kept up to date by the engine ("device-sync" event), and what the user
// can do when another device wrote a newer version or a conflicting one.
import { listen } from "@tauri-apps/api/event";
import { api, errorMessage, type DeviceSyncView } from "./api";

export const deviceSync = $state({
  view: null as DeviceSyncView | null,
  busy: false,
  error: "",
});

let started = false;

/** Starts following the copy (once the vault is open). */
export async function startDeviceSync() {
  if (!("__TAURI_INTERNALS__" in window)) return;
  if (!started) {
    started = true;
    await listen<DeviceSyncView>("device-sync", (e) => (deviceSync.view = e.payload));
    // Phone: leaving the app (home button, other app) sends the last
    // changes right away, Android may stop Thunes without warning.
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "hidden" && deviceSync.view && deviceSync.view.phase !== "off") {
        api.deviceSyncNow().then((v) => (deviceSync.view = v)).catch(() => {});
      }
    });
  }
  deviceSync.view = await api.deviceSyncStatus().catch(() => null);
}

/**
 * Takes the other device's version (newer copy, or the user's choice in a
 * conflict). The screen reloads: every page shows the new figures.
 * `false`: the other version has another password, the vault was locked.
 */
export async function takeOther(conflict: boolean): Promise<void> {
  deviceSync.busy = true;
  deviceSync.error = "";
  try {
    const reopened = conflict ? await api.deviceSyncResolve("other") : await api.deviceSyncUpdate();
    if (reopened) location.reload();
  } catch (e) {
    deviceSync.error = errorMessage(e);
  } finally {
    deviceSync.busy = false;
  }
}

/** Conflict: this device's version continues (the other is kept as a separate vault). */
export async function keepThis(): Promise<void> {
  deviceSync.busy = true;
  deviceSync.error = "";
  try {
    await api.deviceSyncResolve("this");
    deviceSync.view = await api.deviceSyncStatus();
  } catch (e) {
    deviceSync.error = errorMessage(e);
  } finally {
    deviceSync.busy = false;
  }
}

/** "12/12 à 18:04" from the engine's "2026-12-12 18:04". */
export function syncedAt(s: string | null): string {
  if (!s) return "";
  const [d, t] = s.split(" ");
  const [, m, day] = d.split("-");
  return `${day}/${m} à ${t}`;
}
