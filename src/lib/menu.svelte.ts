// Menu tailored to the household: unused pages are hidden, unless
// the user asks to see everything (Réglages › Préférences, i.e. Settings › Preferences).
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
    /* storage unavailable */
  }
}
