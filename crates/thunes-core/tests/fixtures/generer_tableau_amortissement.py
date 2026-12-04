"""Génère tableau-amortissement.pdf : tableau d'amortissement fictif d'une
banque (prêt de 220 000 € à 3,40 % sur 25 ans, différé partiel de 3 mois,
assurance 0,30 % du capital initial pour deux assurés à 100 %).

    python3 generer_tableau_amortissement.py
"""
from datetime import date
from decimal import Decimal, ROUND_HALF_UP

from reportlab.lib.pagesizes import A4
from reportlab.pdfgen import canvas


def cents(x):
    return int(Decimal(x).quantize(Decimal("1"), rounding=ROUND_HALF_UP))


def fr(c):
    s = f"{abs(c) // 100:,}".replace(",", " ")
    return f"{'-' if c < 0 else ''}{s},{abs(c) % 100:02d}"


def add_months(d, k):
    m = d.month - 1 + k
    return date(d.year + m // 12, m % 12 + 1, min(d.day, 28))


amount, rate, months, deferral = 22000000, 3.40, 300, 3
r = rate / 1200
insurance = cents(amount * 0.30 / 1200 * 2)
start = date(2025, 3, 5)
rows, bal, pay = [], amount, None
for k in range(1, months + 1):
    interest = cents(bal * r)
    if k <= deferral:
        principal = 0
    else:
        if pay is None:
            n = months - k + 1
            pay = cents(bal * r / (1 - (1 + r) ** -n))
        principal = bal if k == months else min(pay - interest, bal)
    bal -= principal
    rows.append((k, add_months(start, k), principal + interest + insurance, principal, interest, insurance, bal))

c = canvas.Canvas("tableau-amortissement.pdf", pagesize=A4)
cols = [40, 80, 170, 260, 340, 420, 500]
heads = ["N°", "Date", "Échéance", "Capital amorti", "Intérêts", "Assurance", "Capital restant dû"]


def header(y):
    c.setFont("Helvetica-Bold", 8)
    for x, h in zip(cols, heads):
        c.drawString(x, y, h)
    return y - 14


y = 800
c.setFont("Helvetica-Bold", 12)
c.drawString(40, y, "Banque Exemple - Tableau d'amortissement prévisionnel")
c.setFont("Helvetica", 9)
c.drawString(40, y - 16, "Prêt immobilier n° 0012345 - Montant 220 000,00 EUR - Taux 3,40 % - Durée 300 mois")
y = header(y - 40)
for row in rows:
    if y < 50:
        c.showPage()
        y = header(800)
    c.setFont("Helvetica", 8)
    k, d, *vals = row
    c.drawString(cols[0], y, str(k))
    c.drawString(cols[1], y, d.strftime("%d/%m/%Y"))
    for x, v in zip(cols[2:], vals):
        c.drawRightString(x + 60, y, fr(v))
    y -= 11
c.setFont("Helvetica-Bold", 8)
c.drawString(cols[0], y - 4, "TOTAL")
c.drawRightString(cols[3] + 60, y - 4, fr(sum(r[3] for r in rows)))
c.drawRightString(cols[4] + 60, y - 4, fr(sum(r[4] for r in rows)))
c.save()
