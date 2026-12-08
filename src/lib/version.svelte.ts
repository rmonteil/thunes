// Thunes version number, read at runtime from the Tauri configuration
// (src-tauri/tauri.conf.json, "version" field): no hard-coded value here,
// the displayed number is always that of the installed package.
import { getVersion } from "@tauri-apps/api/app";

export const appVersion = $state({ value: "" });

let started = false;
export function loadVersion() {
  if (started) return;
  started = true;
  getVersion()
    .then((v) => (appVersion.value = v))
    .catch(() => {
      // Outside Tauri (tests, browser preview): we simply display nothing.
      started = false;
    });
}
