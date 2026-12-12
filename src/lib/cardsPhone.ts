// Action `use:cardsPhone` on a <table>: on a phone (app.css, ≤ 640 px) each row
// becomes a small card where every figure carries its column title, instead of
// a wide table to scroll sideways. The titles are copied from the <thead> into
// a `data-label` attribute of each cell, again whenever the rows change.
export function cardsPhone(table: HTMLTableElement) {
  table.classList.add("cards-phone");
  const label = () => {
    const heads = table.tHead?.rows[0]?.cells;
    if (!heads) return;
    const titles: string[] = [];
    for (const th of Array.from(heads)) {
      const t = (th.textContent ?? "").replace(/\s+/g, " ").replace(/\s*\?$/, "").trim();
      for (let i = 0; i < th.colSpan; i++) titles.push(t);
    }
    for (const body of Array.from(table.tBodies)) {
      for (const row of Array.from(body.rows)) {
        let col = 0;
        for (const cell of Array.from(row.cells)) {
          const t = titles[col] ?? "";
          if (cell.dataset.label !== t) cell.dataset.label = t;
          col += cell.colSpan;
        }
      }
    }
  };
  label();
  const mo = new MutationObserver(label);
  mo.observe(table, { childList: true, subtree: true });
  return { destroy: () => mo.disconnect() };
}
