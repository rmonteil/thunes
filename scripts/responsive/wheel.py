#!/usr/bin/env python3
"""Mouse wheel check of every page of the real app (Linux, WebKitGTK).

Sends real wheel events (xdotool) with the pointer over the content and rolls
each page from top to bottom, then opens and closes the « + Ajouter » window and
rolls again. Scrolling from script or from the keyboard can work while the wheel
is dead (0.105.4 to 0.108.0), so audit.py does not see it. Exits with 1 when a
page stops before its end. Same setup as audit.py, plus `apt install xdotool`.
"""
import argparse, os, subprocess, sys, time

from audit import NAV, PAGES, Driver


def xdo(*args):
    return subprocess.run(["xdotool", *map(str, args)], check=True, capture_output=True, text=True).stdout


def position(d):
    return d.js("const e = document.scrollingElement; return [Math.round(scrollY), e.scrollHeight - e.clientHeight]")


def roll(d, x, y):
    """Rolls from the top; returns (reached the end, position, end)."""
    d.js("scrollTo(0, 0)")
    xdo("mousemove", x, y)
    last, still = 0, 0
    for _ in range(80):
        top, end = position(d)
        if top >= end - 1:
            return True, top, end
        xdo("click", "--repeat", 8, "--delay", 8, 5)
        time.sleep(0.15)
        top, end = position(d)
        still = still + 1 if top <= last else 0
        if still >= 4:
            return False, top, end
        last = top
    return False, top, end


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--app", default="target/debug/thunes")
    ap.add_argument("--driver", default="http://127.0.0.1:4444")
    ap.add_argument("--password", default="demo1234")
    ap.add_argument("--widths", default="1280,800,500")
    ap.add_argument("--height", type=int, default=700)
    a = ap.parse_args()
    d = Driver(a.driver, os.path.abspath(a.app))
    time.sleep(4)
    d.size(1280, a.height)
    field = d.s("POST", "/element", {"using": "css selector", "value": "input[type=password]"})
    d.s("POST", f"/element/{list(field.values())[0]}/value", {"text": a.password})
    d.js('[...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Déverrouiller").click()')
    time.sleep(5)
    failed = 0
    for w in [int(x) for x in a.widths.split(",")]:
        for sec, sub in PAGES + [("Budget", "Bilan du mois")]:
            again = (sec, sub) == ("Budget", "Bilan du mois")
            d.size(1280, a.height); time.sleep(0.2)
            d.js(NAV, sec, sub); time.sleep(0.9)
            d.size(w, a.height); time.sleep(0.4)
            wid = xdo("search", "--onlyvisible", "--name", "^Thunes$").split()[-1]
            geo = dict(l.split("=") for l in xdo("getwindowgeometry", "--shell", wid).split() if "=" in l)
            iw, ih = d.js("return [innerWidth, innerHeight]")
            x = int(geo["X"]) + int(geo["WIDTH"]) - iw + int(iw * 0.6)
            y = int(geo["Y"]) + int(geo["HEIGHT"]) - ih + ih // 2
            ok, top, end = roll(d, x, y)
            note = ""
            if ok and again:  # a window opened then closed must not leave the page stuck
                xdo("key", "ctrl+n"); time.sleep(0.4)
                opened = d.js("return !!document.querySelector('.veil [role=dialog], .veil')")
                xdo("key", "Escape"); time.sleep(0.4)
                ok, top, end = roll(d, x, y)
                note = f" (window opened: {opened}, then closed)"
                ok = ok and opened
            failed += not ok
            print(f"{'ok  ' if ok else 'FAIL'} {w} {sec} › {sub or ''} {top}/{end}{note}", flush=True)
    d.call("DELETE", f"/session/{d.sid}")
    print(f"{failed} page(s) do not scroll to the end" if failed else "the wheel scrolls every page")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
