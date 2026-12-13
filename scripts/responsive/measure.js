// Measures one screen of the running app (WebDriver "execute/sync" body).
// Returns: page overflow, elements outside the screen, text squeezed into a
// narrow column (more than 2 lines in less than 90 px), small touch targets
// (phone widths), blocks that scroll sideways, text cut with an ellipsis.
const W = innerWidth, out = { w: W, pageOverflow: document.documentElement.scrollWidth - W, offscreen: [], squeezed: [], small: 0, smallTargets: [], hscroll: [], clipped: [] };
const path = (e) => { const p = []; for (let x = e; x && x !== document.body && p.length < 4; x = x.parentElement) p.unshift(x.tagName.toLowerCase() + (x.className && typeof x.className === "string" ? "." + x.className.trim().split(/\s+/).filter(c=>!c.startsWith("svelte-")).slice(0,2).join(".") : "")); return p.join(">"); };
const txt = (e) => (e.innerText || e.textContent || "").trim().replace(/\s+/g, " ").slice(0, 50);
const scrollerOf = (e) => { for (let x = e.parentElement; x && x !== document.body; x = x.parentElement) { const s = getComputedStyle(x); if (/(auto|scroll|hidden)/.test(s.overflowX) && x.scrollWidth > x.clientWidth + 1) return x; } return null; };
const visible = (e) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(e).visibility !== "hidden"; };
const root = arguments[0] === "all" ? document.body : document.querySelector("main") || document.body;
for (const e of root.querySelectorAll("*")) {
  if (!visible(e)) continue;
  const r = e.getBoundingClientRect(), s = getComputedStyle(e);
  if ((r.right > W + 1 || r.left < -1) && !scrollerOf(e) && s.position !== "fixed") out.offscreen.push(path(e) + " «" + txt(e) + "» " + Math.round(r.left) + "-" + Math.round(r.right));
  const hasText = [...e.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim().length > 3);
  const lh = parseFloat(s.lineHeight) || parseFloat(s.fontSize) * 1.3;
  if (hasText && r.width < 90 && r.width > 12 && !e.closest("details:not([open]) > :not(summary)")) {
    for (const n of e.childNodes) {
      if (n.nodeType !== 3 || n.textContent.trim().length < 12) continue;
      const rg = document.createRange(); rg.selectNodeContents(n);
      const lines = new Set([...rg.getClientRects()].map((q) => Math.round(q.top))).size;
      if (lines > 2) { out.squeezed.push(path(e) + " «" + txt(e) + "» w=" + Math.round(r.width) + " lines=" + lines); break; }
    }
  }
  if (hasText && parseFloat(s.fontSize) < 12) out.small++;
  if (W <= 640 && e.matches("button, a[href], input:not([type=checkbox]):not([type=radio]), select, [role=button]") && r.height < 32 && txt(e).length) out.smallTargets.push(path(e) + " «" + txt(e) + "» h=" + Math.round(r.height));
  if (/(auto|scroll)/.test(s.overflowX) && e.scrollWidth > e.clientWidth + 4 && e.tagName !== "TEXTAREA" && !e.classList.contains("tabs")) out.hscroll.push(path(e) + " " + e.clientWidth + "/" + e.scrollWidth);
  if (s.textOverflow === "ellipsis" && e.scrollWidth > e.clientWidth + 1) out.clipped.push(path(e) + " «" + txt(e) + "»");
}
for (const k of ["offscreen", "squeezed", "smallTargets", "hscroll", "clipped"]) { out[k + "N"] = out[k].length; out[k] = [...new Set(out[k])].slice(0, 12); }
return out;
