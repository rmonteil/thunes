// Glisser-déposer de fichiers, partout où l'on importe quelque chose.
//
// Dans l'app (Tauri, WebKitGTK sous Ubuntu), l'événement HTML5 `drop` n'apporte pas
// les fichiers : la fenêtre ne reçoit que leurs chemins, par `onDragDropEvent`.
// On repère donc la zone sous le pointeur, on la met en surbrillance pendant le survol,
// puis on lit les fichiers côté Rust (seuls les chemins déposés sont lisibles).
// Dans un navigateur (tests, développement), le `drop` HTML5 classique prend le relais.

export interface DropZoneOptions {
  /** Extensions acceptées, en minuscules (« .pdf »). Vide = tout. */
  accept?: string[];
  /** Plusieurs fichiers d'un coup (sinon seul le premier est pris). */
  multiple?: boolean;
  /** Ce que la zone attend, pour les messages (« des bulletins PDF »). */
  label?: string;
  disabled?: boolean;
  onFiles: (files: File[]) => void;
}

export const drop = $state<{
  /** Des fichiers sont en train d'être glissés au-dessus de la fenêtre. */
  dragging: boolean;
  /** Libellé de la zone survolée (null : aucune, le dépôt ira à l'import). */
  target: string | null;
  /** Message après un dépôt refusé ou illisible. */
  message: string;
}>({ dragging: false, target: null, message: "" });

const zones = new Map<HTMLElement, DropZoneOptions>();
let hovered: HTMLElement | null = null;
let fallback: ((files: File[]) => void) | null = null;
let messageTimer: ReturnType<typeof setTimeout> | undefined;

/** Où vont les fichiers déposés hors de toute zone (l'import, une fois le coffre ouvert). */
export function setDropFallback(fn: ((files: File[]) => void) | null) {
  fallback = fn;
}

function say(msg: string) {
  drop.message = msg;
  clearTimeout(messageTimer);
  messageTimer = setTimeout(() => (drop.message = ""), 6000);
}

const ext = (name: string) => {
  const i = name.lastIndexOf(".");
  return i < 0 ? "" : name.slice(i).toLowerCase();
};
const baseName = (path: string) => path.split(/[\\/]/).pop() || path;
const visible = (el: HTMLElement) => el.isConnected && el.getClientRects().length > 0;

export function accepts(opts: DropZoneOptions, name: string) {
  return !opts.accept?.length || opts.accept.includes(ext(name));
}

/** Garde les noms acceptés par la zone, et explique ceux qu'elle refuse. */
export function filterNames(opts: DropZoneOptions, names: string[]): string[] {
  let ok = names.filter((n) => accepts(opts, n));
  const refused = names.filter((n) => !accepts(opts, n));
  if (!opts.multiple && ok.length > 1) {
    say(`Un seul fichier à la fois ici : ${ok[0]} est pris, les autres sont ignorés.`);
    ok = ok.slice(0, 1);
  } else if (refused.length) {
    const want = opts.label ?? (opts.accept ?? []).map((a) => a.slice(1).toUpperCase()).join(", ");
    say(`${refused.join(", ")} : format non accepté ici${want ? ` (attendu : ${want})` : ""}.`);
  }
  return ok;
}

function setHover(el: HTMLElement | null) {
  if (hovered === el) return;
  hovered?.classList.remove("drop-over");
  hovered = el;
  el?.classList.add("drop-over");
  drop.target = el ? (zones.get(el)?.label ?? "") : null;
}

function setDragging(on: boolean) {
  drop.dragging = on;
  document.documentElement.classList.toggle("files-dragging", on);
  if (!on) setHover(null);
}

/** La zone à la position donnée (pixels CSS), ou null. */
function zoneAt(x: number, y: number): HTMLElement | null {
  const el = document.elementFromPoint(x, y);
  const z = el?.closest<HTMLElement>("[data-dropzone]") ?? null;
  return z && zones.has(z) && !zones.get(z)!.disabled ? z : null;
}

/** Tauri donne des pixels physiques ; selon la plateforme, on essaie aussi tels quels. */
function zoneAtPhysical(p: { x: number; y: number } | undefined): HTMLElement | null {
  if (!p) return null;
  const r = window.devicePixelRatio || 1;
  return zoneAt(p.x / r, p.y / r) ?? (r !== 1 ? zoneAt(p.x, p.y) : null);
}

/** Hors de toute zone : la seule zone visible si elle accepte ces fichiers, sinon l'import. */
function defaultZone(names: string[]): HTMLElement | null {
  const open = [...zones.entries()].filter(([el, o]) => !o.disabled && visible(el));
  if (open.length !== 1) return null;
  const [el, o] = open[0];
  return names.every((n) => accepts(o, n)) || !fallback ? el : null;
}

async function deliverPaths(zone: HTMLElement | null, paths: string[]) {
  const opts = zone ? zones.get(zone) : null;
  const names = paths.map(baseName);
  const keep = opts ? filterNames(opts, names) : names;
  if (!keep.length) return;
  if (!opts && !fallback) {
    say("Ouvre d'abord ton coffre pour importer des documents.");
    return;
  }
  const { invoke } = await import("@tauri-apps/api/core");
  const files: File[] = [];
  for (const p of paths) {
    const name = baseName(p);
    if (!keep.includes(name)) continue;
    try {
      const raw = await invoke<ArrayBuffer | Uint8Array | number[]>("read_dropped_file", { path: p });
      files.push(new File([toBytes(raw)], name));
    } catch (e) {
      say(typeof e === "string" ? e : `${name} : lecture impossible.`);
    }
  }
  if (!files.length) return;
  if (opts) opts.onFiles(files);
  else fallback?.(files);
}

/** Octets bruts : ArrayBuffer par le canal IPC rapide, tableau de nombres par le canal de secours. */
export function toBytes(raw: ArrayBuffer | ArrayBufferView | number[]): Uint8Array<ArrayBuffer> {
  if (Object.prototype.toString.call(raw) === "[object ArrayBuffer]") return new Uint8Array(raw as ArrayBuffer);
  if (ArrayBuffer.isView(raw)) return new Uint8Array(raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.byteLength) as ArrayBuffer);
  return Uint8Array.from(raw as number[]);
}

let listening = false;

/** À appeler une fois, au démarrage de l'app : écoute les dépôts de la fenêtre Tauri. */
export async function listenWindowDrops(): Promise<() => void> {
  if (listening || !("__TAURI_INTERNALS__" in window)) return () => {};
  listening = true;
  const { getCurrentWebview } = await import("@tauri-apps/api/webview");
  const un = await getCurrentWebview().onDragDropEvent((ev) => {
    const p = ev.payload;
    if (p.type === "enter" || p.type === "over") {
      setDragging(true);
      setHover(zoneAtPhysical(p.position));
    } else if (p.type === "leave") {
      setDragging(false);
    } else if (p.type === "drop") {
      const zone = zoneAtPhysical(p.position) ?? defaultZone(p.paths.map(baseName));
      setDragging(false);
      deliverPaths(zone, p.paths);
    }
  });
  return () => {
    listening = false;
    un();
  };
}

const hasFiles = (e: DragEvent) => !!e.dataTransfer && Array.from(e.dataTransfer.types).includes("Files");

/** `use:dropzone={{ accept: [".pdf"], multiple: true, onFiles }}` : rend un élément « déposable ». */
export function dropzone(node: HTMLElement, options: DropZoneOptions) {
  zones.set(node, options);
  node.dataset.dropzone = "";
  if (options.label) node.dataset.dropLabel = options.label;

  // Repli HTML5 (navigateur) : sans effet dans l'app, où Tauri capte le dépôt.
  const over = (e: DragEvent) => {
    if (!hasFiles(e) || zones.get(node)?.disabled) return;
    e.preventDefault();
    setHover(node);
  };
  const leave = (e: DragEvent) => {
    if (!node.contains(e.relatedTarget as Node | null) && hovered === node) setHover(null);
  };
  const dropped = (e: DragEvent) => {
    if (!hasFiles(e)) return;
    e.preventDefault();
    e.stopPropagation();
    setHover(null);
    const opts = zones.get(node);
    if (!opts || opts.disabled) return;
    const all = Array.from(e.dataTransfer?.files ?? []);
    const keep = filterNames(opts, all.map((f) => f.name));
    const files = all.filter((f) => keep.includes(f.name));
    if (files.length) opts.onFiles(files);
  };
  node.addEventListener("dragover", over);
  node.addEventListener("dragleave", leave);
  node.addEventListener("drop", dropped);

  return {
    update(o: DropZoneOptions) {
      zones.set(node, o);
      if (o.label) node.dataset.dropLabel = o.label;
    },
    destroy() {
      zones.delete(node);
      if (hovered === node) setHover(null);
      node.removeEventListener("dragover", over);
      node.removeEventListener("dragleave", leave);
      node.removeEventListener("drop", dropped);
    },
  };
}

/** Pour les tests : simule un dépôt de la fenêtre (chemins déjà lus). */
export function _testDeliver(zone: HTMLElement | null, files: File[]) {
  const opts = zone ? zones.get(zone) : null;
  const keep = opts ? filterNames(opts, files.map((f) => f.name)) : files.map((f) => f.name);
  const ok = files.filter((f) => keep.includes(f.name));
  if (!ok.length) return;
  if (opts) opts.onFiles(ok);
  else fallback?.(ok);
}
export { defaultZone as _defaultZone };
