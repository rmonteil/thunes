// Computer operating system (Linux, macOS, Windows), for texts that depend
// on it: shortcuts (Ctrl or ⌘), updates, notifications, terminal.
// Read once from the built-in browser's user agent (WebKitGTK, WKWebView, WebView2).

export type Os = "linux" | "macos" | "windows";

export function detectOs(ua: string): Os {
  if (/Macintosh|Mac OS X/.test(ua)) return "macos";
  if (/Windows/.test(ua)) return "windows";
  return "linux";
}

export const os: Os = detectOs(typeof navigator === "undefined" ? "" : navigator.userAgent);

/** Shortcut modifier key: ⌘ on Mac, Ctrl elsewhere (both work everywhere). */
export const mod = os === "macos" ? "⌘" : "Ctrl";

/** "Ctrl+K" or "⌘K". */
export function shortcut(keys: string): string {
  return os === "macos" ? `⌘${keys.replace(/^Ctrl\+/, "").replace(/Maj\+/g, "⇧")}` : keys;
}

/** OS name, used in "les paramètres de …" ("the settings of …"). */
export const osName = os === "macos" ? "macOS" : os === "windows" ? "Windows" : "Ubuntu";

/** What happens while an update is being installed. */
export const updateInstallNote =
  os === "linux"
    ? "Ubuntu va te demander ton mot de passe de session pour installer la nouvelle version, puis Thunes redémarre (il faudra rouvrir ton coffre)."
    : os === "windows"
      ? "Windows installe la nouvelle version (une fenêtre d'installation s'ouvre quelques secondes), puis Thunes redémarre (il faudra rouvrir ton coffre)."
      : "macOS remplace l'app par la nouvelle version, puis Thunes redémarre (il faudra rouvrir ton coffre).";

export const updateInstallingNote =
  os === "linux" ? "Installation… valide avec ton mot de passe dans la fenêtre d'Ubuntu." : "Installation…";

/** How to open a terminal on this OS. */
export const terminalHint =
  os === "macos"
    ? "sur Mac : ⌘ Espace, tape « Terminal », Entrée"
    : os === "windows"
      ? "sous Windows : clic droit sur Démarrer › Terminal"
      : "sous Ubuntu : Ctrl+Alt+T";
