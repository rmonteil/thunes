// Menu adapté au foyer : les pages qui ne servent pas sont masquées, sauf si
// l'utilisateur demande à tout voir (Réglages › Apparence et menu).
const KEY = "thunes.menu.all";

function load(): boolean {
  try {
    return localStorage.getItem(KEY) === "1";
  } catch {
    return false;
  }
}

export const menu = $state<{ showAll: boolean }>({ showAll: load() });

export function setShowAll(v: boolean) {
  menu.showAll = v;
  try {
    localStorage.setItem(KEY, v ? "1" : "0");
  } catch {
    /* stockage indisponible */
  }
}
