#!/usr/bin/env python3
"""Multi-size check of every page of the real app (audit-v18-responsive R8).

Drives the debug app through tauri-driver (WebDriver), opens each page at each
width and runs measure.js. Exits with 1 when a page overflows the screen, shows
an element outside it, or squeezes a text into a narrow column.

Setup (Linux, see README.md): Xvfb + openbox, `cargo install tauri-driver`,
WebKitWebDriver (apt: webkit2gtk-driver), a demo vault, then:
    python3 scripts/responsive/audit.py --app target/debug/thunes --widths 360,412,768,1024,1366,1920 --shots /tmp/shots
"""
import argparse, base64, json, os, sys, time, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
PAGES = [("Accueil", None), ("Patrimoine", "Vue d'ensemble"), ("Patrimoine", "Mes comptes"), ("Patrimoine", "Immobilier et crédits"),
         ("Patrimoine", "Mes cryptos"), ("Budget", "Vue d'ensemble"), ("Budget", "Bilan du mois"), ("Budget", "Opérations"),
         ("Budget", "Opérations permanentes"), ("Budget", "Compte commun"), ("Revenus et impôt", "Mon impôt"), ("Revenus et impôt", "Salaire"),
         ("Revenus et impôt", "Factures"), ("Revenus et impôt", "Revenus du patrimoine"), ("Objectifs", "Mon plan d'épargne"),
         ("Objectifs", "Projections"), ("Objectifs", "Ma retraite"), ("Famille", "Mon foyer"), ("Famille", "Transmission"),
         ("Famille", "Dossier pour mes proches"), ("Réglages", "Sources et connexions"), ("Réglages", "Mes catégories"),
         ("Réglages", "Sauvegarde et sécurité"), ("Réglages", "Préférences")]
# Clicks a section then one of its pages in the full menu (window ≥ 1100 px).
NAV = """
const [sec, sub] = arguments;
const items = () => [...document.querySelectorAll('nav.side button')];
const find = (t) => items().find((b) => b.innerText.trim().split('\\n')[0].trim() === t);
const s = find(sec); if (s && (!sub || !find(sub))) s.click();
if (sub) { const all = items().filter((b) => b.innerText.trim().split('\\n')[0].trim() === sub); (all.find((x) => !s || (s.compareDocumentPosition(x) & 4)) ?? all[0])?.click(); }
return !!s;
"""


class Driver:
    def __init__(self, url, app):
        self.url = url
        r = self.call("POST", "/session", {"capabilities": {"alwaysMatch": {"tauri:options": {"application": app}}}})
        self.sid = r["sessionId"]

    def call(self, method, path, body=None):
        req = urllib.request.Request(self.url + path, method=method, data=json.dumps(body).encode() if body is not None else None,
                                     headers={"Content-Type": "application/json"})
        with urllib.request.urlopen(req) as res:
            return json.loads(res.read())["value"]

    def s(self, method, path, body=None):
        return self.call(method, f"/session/{self.sid}{path}", body)

    def js(self, code, *args):
        return self.s("POST", "/execute/sync", {"script": code, "args": list(args)})

    def size(self, w, h):
        self.s("POST", "/window/rect", {"width": w, "height": h, "x": 0, "y": 0})

    def shot(self, path):
        open(path, "wb").write(base64.b64decode(self.s("GET", "/screenshot")))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--app", default="target/debug/thunes")
    ap.add_argument("--driver", default="http://127.0.0.1:4444")
    ap.add_argument("--password", default="demo1234")
    ap.add_argument("--widths", default="360,412,768,1024,1366,1920")
    ap.add_argument("--height", type=int, default=900)
    ap.add_argument("--shots", help="folder for one screenshot per page and width")
    ap.add_argument("--json", help="write every measure to this file")
    a = ap.parse_args()
    measure = open(os.path.join(HERE, "measure.js")).read()
    d = Driver(a.driver, os.path.abspath(a.app))
    time.sleep(5)
    d.size(1366, a.height)
    field = d.s("POST", "/element", {"using": "css selector", "value": "input[type=password]"})
    d.s("POST", f"/element/{list(field.values())[0]}/value", {"text": a.password})
    d.js('[...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Déverrouiller").click()')
    time.sleep(6)
    results, failed = {}, 0
    for w in [int(x) for x in a.widths.split(",")]:
        for sec, sub in PAGES:
            d.size(1366, a.height); time.sleep(0.3)
            d.js(NAV, sec, sub); time.sleep(1.5)
            d.size(w, a.height); time.sleep(1.0)
            m = d.js(measure)
            name = f"{w} {sec} › {sub or ''}"
            results[name] = m
            bad = m["pageOverflow"] > 0 or m["offscreenN"] or m["squeezedN"]
            failed += bool(bad)
            print(("FAIL " if bad else "ok   ") + name, f"overflow={m['pageOverflow']} offscreen={m['offscreenN']} squeezed={m['squeezedN']} small-targets={m['smallTargetsN']}")
            for x in (m["offscreen"] + m["squeezed"])[:4] if bad else []:
                print("      ", x)
            if a.shots:
                os.makedirs(a.shots, exist_ok=True)
                d.shot(os.path.join(a.shots, f"{w}-{sec}-{sub or ''}.png".replace(" ", "_").replace("'", "")))
    if a.json:
        json.dump(results, open(a.json, "w"), ensure_ascii=False, indent=1)
    d.call("DELETE", f"/session/{d.sid}")
    print(f"{failed} page(s) to fix" if failed else "every page fits at every width")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
