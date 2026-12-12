// Operating system (Linux, macOS, Windows, Android), for texts that depend
// on it: shortcuts (Ctrl or ⌘), updates, notifications, terminal.
// Read once from the built-in browser's user agent (WebKitGTK, WKWebView,
// WebView2, Android System WebView).

export type Os = "linux" | "macos" | "windows" | "android";

export function detectOs(ua: string): Os {
  // Android's user agent also says "Linux": checked first.
  if (/Android/.test(ua)) return "android";
  if (/Macintosh|Mac OS X/.test(ua)) return "macos";
  if (/Windows/.test(ua)) return "windows";
  return "linux";
}

export const os: Os = detectOs(typeof navigator === "undefined" ? "" : navigator.userAgent);

/** Phone: no keyboard shortcuts, no system tray, no terminal. */
export const mobile = os === "android";

/** Where the data lives: "ce téléphone" or "cet ordinateur". */
export const thisDevice = mobile ? "ce téléphone" : "cet ordinateur";
/** "ton téléphone" or "ton ordinateur". */
export const yourDevice = mobile ? "ton téléphone" : "ton ordinateur";

/** Shortcut modifier key: ⌘ on Mac, Ctrl elsewhere (both work everywhere). */
export const mod = os === "macos" ? "⌘" : "Ctrl";

/** On a phone, where to tap instead of the keyboard shortcut. */
const TOUCH: Record<string, string> = {
  "Ctrl+K": "« Rechercher » dans le menu",
  "Ctrl+Maj+M": "l'œil en haut",
  "Ctrl+J": "le bouton Assistant",
  "Ctrl+N": "le bouton +",
  "Ctrl+I": "le bouton +",
};

/** "Ctrl+K" or "⌘K" (on a phone, the button to tap). */
export function shortcut(keys: string): string {
  if (mobile) return TOUCH[keys] ?? keys;
  return os === "macos" ? `⌘${keys.replace(/^Ctrl\+/, "").replace(/Maj\+/g, "⇧")}` : keys;
}

/** OS name, used in "les paramètres de …" ("the settings of …"). */
export const osName = os === "macos" ? "macOS" : os === "windows" ? "Windows" : os === "android" ? "Android" : "Ubuntu";

/** What happens while an update is being installed. */
export const updateInstallNote =
  os === "android"
    ? "La page de la nouvelle version s'ouvre : touche le fichier .apk pour le télécharger puis l'ouvrir, et Android te demande de confirmer l'installation."
    : os === "linux"
    ? "Ubuntu va te demander ton mot de passe de session pour installer la nouvelle version, puis Thunes redémarre (il faudra rouvrir ton coffre)."
    : os === "windows"
      ? "Windows installe la nouvelle version (une fenêtre d'installation s'ouvre quelques secondes), puis Thunes redémarre (il faudra rouvrir ton coffre)."
      : "macOS remplace l'app par la nouvelle version, puis Thunes redémarre (il faudra rouvrir ton coffre).";

/** Button that starts the update. */
export const updateButton = os === "android" ? "Télécharger la nouvelle version" : "Mettre à jour et redémarrer";

export const updateInstallingNote =
  os === "linux" ? "Installation… valide avec ton mot de passe dans la fenêtre d'Ubuntu." : "Installation…";

/** How to open a terminal on this OS. */
export const terminalHint =
  os === "android"
    ? "sur un ordinateur"
    : os === "macos"
    ? "sur Mac : ⌘ Espace, tape « Terminal », Entrée"
    : os === "windows"
      ? "sous Windows : clic droit sur Démarrer › Terminal"
      : "sous Ubuntu : Ctrl+Alt+T";
