// Action `use:cardsPhone` on a <table>: when the block that holds it is narrow
// (under CARDS_BELOW px: a phone, a tablet, a side sheet) each row becomes a
// small card where every figure carries its column title, instead of a wide
// table to scroll sideways or a first column squeezed to one word (app.css,
// `.as-cards`). The titles are copied from the <thead> into a `data-label`
// attribute of each cell, again whenever the rows change.
export const CARDS_BELOW = 600;
const MIN_FIRST = 110;

/** Whether a cell's text runs over more than one line. */
function wraps(cell: HTMLElement): boolean {
  const range = document.createRange();
  range.selectNodeContents(cell);
  const tops = new Set<number>();
  for (const r of Array.from(range.getClientRects())) if (r.height > 0) tops.add(Math.round(r.top));
  return tops.size > 1;
}

export function cardsPhone(table: HTMLTableElement) {
  table.classList.add("cards-phone");
  // The width of the block, not of the screen: a table in a 420 px sheet on a
  // large screen is as narrow as on a phone.
  const box = table.parentElement;
  // Cards when the block is narrow, or when the table, laid out normally, would
  // overflow it or squeeze its first column (names) under MIN_FIRST px.
  const fit = () => {
    if (!box || box.clientWidth === 0) return;
    let cards = box.clientWidth < CARDS_BELOW;
    if (!cards) {
      table.classList.remove("as-cards");
      const first = table.tBodies[0]?.rows[0]?.cells[0];
      // A narrow first column is only « squeezed » when its text wraps: a short
      // year (« 2026 ») in a 60 px column is fine (audit v19, C11).
      cards = table.offsetWidth > box.clientWidth + 1 || (!!first && first.offsetWidth > 0 && first.offsetWidth < MIN_FIRST && wraps(first));
    }
    table.classList.toggle("as-cards", cards);
  };
  // Only a change of width matters; the height changes with the layout chosen
  // (which would loop: "ResizeObserver loop completed with undelivered notifications").
  let width = -1;
  const ro = typeof ResizeObserver === "function" && box
    ? new ResizeObserver(() => {
        if (box.clientWidth === width) return;
        width = box.clientWidth;
        requestAnimationFrame(fit);
      })
    : null;
  ro?.observe(box!);
  fit();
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
  const mo = new MutationObserver(() => { label(); fit(); });
  mo.observe(table, { childList: true, subtree: true });
  return { destroy: () => { mo.disconnect(); ro?.disconnect(); } };
}
