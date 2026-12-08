// Greyed-out backdrop of an input window: clicking it closes the window, but
// only if the click starts AND ends on the backdrop (selecting text then
// releasing outside no longer closes anything), and never when something has been entered:
// the window then shakes briefly as a reminder of "Annuler" or "Enregistrer".
// Same rule for Escape. The window is also a real dialog: role
// "dialog", focus placed inside on opening, Tab cycling inside, and
// focus returned to the original element on closing.

const FOCUSABLE = "a[href], button:not([disabled]), input:not([disabled]):not([type='hidden']), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex='-1'])";

/** State of a form's fields, to know whether the user has entered anything. */
export function snapshot(root: HTMLElement): string {
  return [...root.querySelectorAll<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>("input, select, textarea")]
    .map((el) => (el instanceof HTMLInputElement && (el.type === "checkbox" || el.type === "radio") ? String(el.checked) : el.value))
    .join("\u0001");
}

export function backdrop(node: HTMLElement, onClose: () => void) {
  let close = onClose;
  let downOnSelf = false;
  let initial: string | null = null;
  const opener = document.activeElement as HTMLElement | null;
  const box = node.firstElementChild as HTMLElement | null;
  if (box && !box.hasAttribute("role")) {
    box.setAttribute("role", "dialog");
    box.setAttribute("aria-modal", "true");
  }
  const focusables = () => [...node.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => el.offsetParent !== null || el === document.activeElement);
  const timer = setTimeout(() => {
    initial = snapshot(node);
    if (!node.contains(document.activeElement)) {
      const first = node.querySelector<HTMLElement>("input:not([type='hidden']):not([disabled]), select, textarea") ?? focusables()[0];
      first?.focus({ preventScroll: true });
    }
  }, 0);
  const nudge = () => {
    box?.classList.remove("nudge");
    void box?.offsetWidth;
    box?.classList.add("nudge");
  };
  const dirty = () => initial !== null && snapshot(node) !== initial;
  const key = (e: KeyboardEvent) => {
    if (e.key === "Escape" && !e.defaultPrevented) {
      // A dropdown or help popup open inside the window closes first.
      if ((e.target as HTMLElement | null)?.closest("[aria-expanded='true']")) return;
      e.preventDefault();
      e.stopPropagation();
      if (dirty()) nudge();
      else close();
    } else if (e.key === "Tab") {
      const list = focusables();
      if (!list.length) return;
      const first = list[0];
      const last = list[list.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    }
  };
  const down = (e: PointerEvent) => (downOnSelf = e.target === node);
  const click = (e: MouseEvent) => {
    const fromSelf = downOnSelf;
    downOnSelf = false;
    if (e.target !== node || !fromSelf) return;
    if (dirty()) {
      nudge();
      return;
    }
    close();
  };
  node.addEventListener("pointerdown", down);
  node.addEventListener("click", click);
  node.addEventListener("keydown", key);
  return {
    update(next: () => void) {
      close = next;
    },
    destroy() {
      clearTimeout(timer);
      node.removeEventListener("pointerdown", down);
      node.removeEventListener("click", click);
      node.removeEventListener("keydown", key);
      if (opener && document.contains(opener) && !document.activeElement?.closest("[role='dialog']")) opener.focus({ preventScroll: true });
    },
  };
}
