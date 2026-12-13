#!/usr/bin/env python3
"""How much text each page shows by default (audit-v19-ux-allegement).

Opens every page of the real app (same setup as scripts/responsive) at one
width, and counts the words a person sees without clicking anything: text in
closed <details>, hidden elements, help bubbles and the menu is not counted.
Writes one line per page, a JSON file, and optional screenshots of the whole
page (the window is made as tall as the page).
    python3 scripts/ux/text_audit.py --app target/debug/thunes --json /tmp/words.json --shots /tmp/ux
"""
import argparse, json, os, sys, time
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "responsive"))
from audit import Driver, PAGES, NAV  # noqa: E402

COUNT = r"""
const main = document.querySelector('main');
const seen = (el) => { for (let e = el; e && e !== main; e = e.parentElement) {
  const st = getComputedStyle(e); if (st.display === 'none' || st.visibility === 'hidden') return false;
  if (e.tagName === 'DETAILS' && !e.open && el !== e && !e.querySelector(':scope > summary')?.contains(el)) return false; }
  return true; };
let words = 0, paras = 0, buttons = 0, inputs = 0, lines = [];
const walker = document.createTreeWalker(main, NodeFilter.SHOW_TEXT);
for (let n = walker.nextNode(); n; n = walker.nextNode()) {
  const t = n.textContent.replace(/\s+/g, ' ').trim(); if (!t || !seen(n.parentElement)) continue;
  if (n.parentElement.closest('svg, canvas, .help-pop, [role=tooltip]')) continue;
  const w = t.split(' ').filter((x) => /[\p{L}\d]/u.test(x)).length; words += w; lines.push(t); }
for (const p of main.querySelectorAll('p')) if (seen(p) && p.innerText.trim().split(/\s+/).length >= 12) paras++;
for (const b of main.querySelectorAll('button, a')) if (seen(b) && b.offsetParent) buttons++;
for (const i of main.querySelectorAll('input, select, textarea')) if (seen(i) && i.offsetParent) inputs++;
return { words, paras, buttons, inputs, height: main.scrollHeight, text: lines.join('\n') };
"""

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--app", default="target/debug/thunes")
    ap.add_argument("--driver", default="http://127.0.0.1:4444")
    ap.add_argument("--password", default="demo1234")
    ap.add_argument("--width", type=int, default=1366)
    ap.add_argument("--json")
    ap.add_argument("--shots")
    a = ap.parse_args()
    d = Driver(a.driver, os.path.abspath(a.app))
    time.sleep(5)
    d.size(a.width, 900)
    field = d.s("POST", "/element", {"using": "css selector", "value": "input[type=password]"})
    d.s("POST", f"/element/{list(field.values())[0]}/value", {"text": a.password})
    d.js('[...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Déverrouiller").click()')
    time.sleep(6)
    out, total = {}, 0
    for sec, sub in PAGES:
        d.size(1366, 900); time.sleep(0.3)
        d.js(NAV, sec, sub); time.sleep(2.5)
        d.size(a.width, 900); time.sleep(0.8)
        m = d.js(COUNT)
        key = f"{sec} › {sub}" if sub else sec
        out[key] = m; total += m["words"]
        print(f"{m['words']:5d} mots  {m['paras']:3d} paragraphes  {m['buttons']:3d} boutons  {m['height']:5d}px  {key}", flush=True)
        if a.shots:
            os.makedirs(a.shots, exist_ok=True)
            h = min(m["height"] + 160, 1590)
            d.size(a.width, h); time.sleep(0.8)
            d.shot(os.path.join(a.shots, f"{len(out):02d}-{key.replace(' › ', '-').replace(' ', '_')}.png"))
    print(f"{total:5d} mots au total sur {len(out)} pages")
    if a.json:
        json.dump(out, open(a.json, "w"), ensure_ascii=False, indent=1)

if __name__ == "__main__":
    main()
