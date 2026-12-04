// Fond grisé d'une fenêtre de saisie : un clic dessus ferme la fenêtre, mais
// seulement si le clic commence ET finit sur le fond (sélectionner du texte puis
// relâcher à côté ne ferme plus rien), et jamais quand quelque chose a été saisi :
// la fenêtre bouge alors un instant pour rappeler « Annuler » ou « Enregistrer ».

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
  const timer = setTimeout(() => (initial = snapshot(node)), 0);
  const down = (e: PointerEvent) => (downOnSelf = e.target === node);
  const click = (e: MouseEvent) => {
    const fromSelf = downOnSelf;
    downOnSelf = false;
    if (e.target !== node || !fromSelf) return;
    if (initial !== null && snapshot(node) !== initial) {
      const box = node.firstElementChild as HTMLElement | null;
      box?.classList.remove("nudge");
      void box?.offsetWidth;
      box?.classList.add("nudge");
      return;
    }
    close();
  };
  node.addEventListener("pointerdown", down);
  node.addEventListener("click", click);
  return {
    update(next: () => void) {
      close = next;
    },
    destroy() {
      clearTimeout(timer);
      node.removeEventListener("pointerdown", down);
      node.removeEventListener("click", click);
    },
  };
}
