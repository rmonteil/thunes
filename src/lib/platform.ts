// Système de l'ordinateur (Linux, macOS, Windows), pour les textes qui en
// dépendent : raccourcis (Ctrl ou ⌘), mise à jour, notifications, terminal.
// Lu une fois dans l'identité du navigateur intégré (WebKitGTK, WKWebView, WebView2).

export type Os = "linux" | "macos" | "windows";

export function detectOs(ua: string): Os {
  if (/Macintosh|Mac OS X/.test(ua)) return "macos";
  if (/Windows/.test(ua)) return "windows";
  return "linux";
}

export const os: Os = detectOs(typeof navigator === "undefined" ? "" : navigator.userAgent);

/** Touche des raccourcis : ⌘ sur Mac, Ctrl ailleurs (les deux marchent partout). */
export const mod = os === "macos" ? "⌘" : "Ctrl";

/** « Ctrl+K » ou « ⌘K ». */
export function shortcut(keys: string): string {
  return os === "macos" ? `⌘${keys.replace(/^Ctrl\+/, "").replace(/Maj\+/g, "⇧")}` : keys;
}

/** Nom du système, dans « les paramètres de … ». */
export const osName = os === "macos" ? "macOS" : os === "windows" ? "Windows" : "Ubuntu";

/** Ce qui se passe pendant l'installation d'une mise à jour. */
export const updateInstallNote =
  os === "linux"
    ? "Ubuntu va te demander ton mot de passe de session pour installer la nouvelle version, puis Thunes redémarre (il faudra rouvrir ton coffre)."
    : os === "windows"
      ? "Windows installe la nouvelle version (une fenêtre d'installation s'ouvre quelques secondes), puis Thunes redémarre (il faudra rouvrir ton coffre)."
      : "macOS remplace l'app par la nouvelle version, puis Thunes redémarre (il faudra rouvrir ton coffre).";

export const updateInstallingNote =
  os === "linux" ? "Installation… valide avec ton mot de passe dans la fenêtre d'Ubuntu." : "Installation…";

/** Ouvrir un terminal sur ce système. */
export const terminalHint =
  os === "macos"
    ? "sur Mac : ⌘ Espace, tape « Terminal », Entrée"
    : os === "windows"
      ? "sous Windows : clic droit sur Démarrer › Terminal"
      : "sous Ubuntu : Ctrl+Alt+T";
