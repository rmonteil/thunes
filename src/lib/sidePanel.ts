// Side sheet (account, property…): it stays non-modal, so the page behind
// remains usable, but a click beside it closes it, as in most apps. Rules:
// - the press must start AND end outside the sheet (selecting text and
//   releasing outside closes nothing);
// - a click inside another layer (form window, menu, palette, help bubble,
//   toast…) or on an element marked `data-keep-sheet` is not "beside";
// - a click on another row of the page closes the sheet on release, then
//   that row's own click opens its sheet: switching sheets takes one click;
// - something typed in the sheet and not saved: the sheet shakes instead
//   of closing (drafts of multi-step entries are kept in the vault anyway;
//   a field marked `data-keep-draft` never holds the sheet open).
// The same guard serves Escape through `sheetCanClose`.

/** Layers above the page: a click inside them is never "beside" the sheet. */
const OPEN_LAYERS = "[role='dialog'], [aria-modal='true'], .backdrop, .veil, .drawer-veil, .palette, [role='listbox']";
const LAYERS = `${OPEN_LAYERS}, .toast, [role='tooltip'], [data-keep-sheet]`;

const TEXT_TYPES = new Set(["text", "search", "email", "tel", "url", "number", "password", ""]);
type Field = HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement;
function isField(el: EventTarget | null): el is Field {
  if (el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement) return true;
  return el instanceof HTMLInputElement && TEXT_TYPES.has(el.type);
}

const open = new Set<{ node: HTMLElement; dirty: () => boolean; nudge: () => void }>();

/** Escape (handled by the main page): false, and the sheet shakes, when something typed is unsaved. */
export function sheetCanClose(): boolean {
  for (const s of open) {
    if (s.dirty()) {
      s.nudge();
      return false;
    }
  }
  return true;
}

type Opts = (() => void) | { onClose: () => void; /** Only acts while this is true (e.g. narrow window). */ active?: () => boolean };
const parse = (o: Opts) => (typeof o === "function" ? { onClose: o, active: () => true } : { onClose: o.onClose, active: o.active ?? (() => true) });

export function sidePanel(node: HTMLElement, opts: Opts) {
  let { onClose: close, active } = parse(opts);
  /** Value of each field when the user first went into it. */
  const baseline = new Map<Field, string>();
  let downOutside = false;
  let armed = false;
  // The click that opened the sheet must not close it.
  const arm = setTimeout(() => (armed = true), 0);

  const dirty = () => {
    for (const [el, v] of baseline) if (el.isConnected && !el.disabled && el.value !== v) return true;
    return false;
  };
  const nudge = () => {
    node.classList.remove("nudge");
    void node.offsetWidth;
    node.classList.add("nudge");
  };
  const entry = { node, dirty: () => active() && dirty(), nudge };
  open.add(entry);

  const outside = (t: EventTarget | null) => {
    if (!(t instanceof Element) || !t.isConnected) return false;
    if (node.contains(t)) return false;
    if (t.closest(LAYERS)) return false;
    // A layer is open (form window, help bubble, calendar…): this click closes
    // that layer first, not the sheet.
    if (document.querySelector(OPEN_LAYERS)) return false;
    return true;
  };
  const focusin = (e: FocusEvent) => {
    // `data-keep-draft`: what is typed there is kept anyway (assistant question).
    if (isField(e.target) && !e.target.closest("[data-keep-draft]") && !baseline.has(e.target)) baseline.set(e.target, e.target.value);
  };
  // Saving (a primary button, a form submitted) makes what was typed "saved".
  const rebase = () => setTimeout(() => { for (const el of baseline.keys()) baseline.set(el, el.value); }, 0);
  const clickInside = (e: MouseEvent) => {
    if ((e.target as Element | null)?.closest?.("button.primary, button[type='submit']")) rebase();
  };
  const down = (e: PointerEvent) => {
    downOutside = armed && e.button === 0 && active() && outside(e.target);
  };
  const up = (e: PointerEvent) => {
    const was = downOutside;
    downOutside = false;
    if (!was || e.button !== 0 || !outside(e.target)) return;
    if (dirty()) nudge();
    else close();
  };
  node.addEventListener("focusin", focusin);
  node.addEventListener("submit", rebase);
  node.addEventListener("click", clickInside);
  document.addEventListener("pointerdown", down, true);
  document.addEventListener("pointerup", up, true);
  return {
    update(next: Opts) {
      ({ onClose: close, active } = parse(next));
    },
    destroy() {
      clearTimeout(arm);
      open.delete(entry);
      node.removeEventListener("focusin", focusin);
      node.removeEventListener("submit", rebase);
      node.removeEventListener("click", clickInside);
      document.removeEventListener("pointerdown", down, true);
      document.removeEventListener("pointerup", up, true);
    },
  };
}
