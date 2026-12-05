// Fond grisé d'une fenêtre de saisie : un clic dessus ferme la fenêtre, mais
// seulement si le clic commence ET finit sur le fond (sélectionner du texte puis
// relâcher à côté ne ferme plus rien), et jamais quand quelque chose a été saisi :
// la fenêtre bouge alors un instant pour rappeler « Annuler » ou « Enregistrer ».
// Même règle pour Échap. La fenêtre est aussi une vraie boîte de dialogue : rôle
// « dialog », focus placé dedans à l'ouverture, Tab qui tourne à l'intérieur, et
// focus rendu à l'élément d'origine à la fermeture.

const FOCUSABLE = "a[href], button:not([disabled]), input:not([disabled]):not([type='hidden']), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex='-1'])";

/** État des champs d'un formulaire, pour savoir si l'utilisateur a saisi quelque chose. */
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
      // Une liste déroulante ou une aide ouverte dans la fenêtre se ferme d'abord.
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
