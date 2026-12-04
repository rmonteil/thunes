// Numéro de version de Thunes, lu à l'exécution dans la configuration Tauri
// (src-tauri/tauri.conf.json, champ « version ») : aucune valeur en dur ici,
// le numéro affiché est toujours celui du paquet installé.
import { getVersion } from "@tauri-apps/api/app";

export const appVersion = $state({ value: "" });

let started = false;
export function loadVersion() {
  if (started) return;
  started = true;
  getVersion()
    .then((v) => (appVersion.value = v))
    .catch(() => {
      // Hors de Tauri (tests, aperçu navigateur) : on n'affiche simplement rien.
      started = false;
    });
}
