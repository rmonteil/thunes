"""Génère des relevés PDF fictifs pour les tests (python3 generer_releves.py).

Mises en page inspirées des relevés de banques françaises, données inventées.
"""
from reportlab.lib.pagesizes import A4
from reportlab.pdfgen import canvas

W, H = A4


def euros(c):
    s = f"{abs(c) / 100:,.2f}".replace(",", " ").replace(".", ",")
    return s


def table(c, y, rows, cols, size=9):
    """rows : (date, libellé (liste de lignes), valeur, montant) ; montant < 0 = débit."""
    for date, label, value, amount in rows:
        if y < 80:
            c.showPage()
            c.setFont("Helvetica", size)
            y = H - 60
            header(c, y, cols)
            y -= 16
        c.drawString(cols["date"], y, date)
        for i, l in enumerate(label):
            c.drawString(cols["label"], y - i * 11, l)
        if value and "valeur" in cols:
            c.drawString(cols["valeur"], y, value)
        x = cols["debit_r"] if amount < 0 else cols["credit_r"]
        c.drawRightString(x, y, euros(amount))
        y -= 11 * len(label) + 4
    return y


def header(c, y, cols):
    c.setFont("Helvetica-Bold", 9)
    c.drawString(cols["date"], y, cols.get("date_title", "Date"))
    c.drawString(cols["label"], y, cols.get("label_title", "Libellé"))
    if "valeur" in cols:
        c.drawString(cols["valeur"], y, "Valeur")
    c.drawRightString(cols["debit_r"], y, cols.get("debit_title", "Débit"))
    c.drawRightString(cols["credit_r"], y, cols.get("credit_title", "Crédit"))
    c.setFont("Helvetica", 9)


def boursobank():
    c = canvas.Canvas("releve-boursobank-2026-10.pdf", pagesize=A4)
    c.setFont("Helvetica-Bold", 12)
    c.drawString(40, H - 40, "BoursoBank")
    c.setFont("Helvetica", 9)
    c.drawString(40, H - 56, "RELEVÉ DE COMPTE du 01/10/2026 au 31/10/2026")
    c.drawString(40, H - 68, "Compte bancaire n° 00040123456")
    cols = {"date": 40, "label": 100, "valeur": 330, "debit_r": 460, "credit_r": 540, "date_title": "Date opération"}
    y = H - 100
    header(c, y, cols)
    y -= 16
    c.drawString(100, y, "SOLDE AU : 30/09/2026")
    c.drawRightString(540, y, "1 234,56")
    y -= 15
    rows = [
        ("01/10/2026", ["PRLV SEPA EDF", "ECH/011026 ID EMETTEUR/FR12ZZZ"], "01/10/2026", -6250),
        ("02/10/2026", ["CARTE 01/10/26 CARREFOUR CITY", "CB*1234"], "02/10/2026", -2317),
        ("03/10/2026", ["VIR SEPA ACME SAS SALAIRE OCTOBRE"], "03/10/2026", 285000),
        ("05/10/2026", ["CARTE 04/10/26 SNCF INTERNET"], "05/10/2026", -4900),
        ("05/10/2026", ["CARTE 04/10/26 SNCF INTERNET"], "05/10/2026", -4900),
        ("06/10/2026", ["PRLV SEPA FREE MOBILE"], "06/10/2026", -1599),
    ]
    rows += [(f"{d:02d}/10/2026", [f"CARTE {d - 1:02d}/10/26 BOULANGERIE DU MARCHE"], f"{d:02d}/10/2026", -380 - d) for d in range(7, 31)]
    rows += [
        ("30/10/2026", ["VIR PERMANENT VERS LIVRET BOURSO+"], "30/10/2026", -30000),
        ("31/10/2026", ["REMBOURSEMENT CPAM PARIS"], "31/10/2026", 2300),
    ]
    y = table(c, y, rows, cols)
    debit = sum(-a for *_, a in rows if a < 0)
    credit = sum(a for *_, a in rows if a > 0)
    c.drawString(100, y - 4, "Total des opérations")
    c.drawRightString(460, y - 4, euros(debit))
    c.drawRightString(540, y - 4, euros(credit))
    new = 123456 - debit + credit
    c.drawString(100, y - 18, "Nouveau solde au 31/10/2026")
    c.drawRightString(540, y - 18, euros(new))
    c.save()
    print("boursobank", len(rows), "ops, nouveau solde", new)


def banque_postale():
    c = canvas.Canvas("releve-banque-postale-2026-12.pdf", pagesize=A4)
    c.setFont("Helvetica-Bold", 12)
    c.drawString(40, H - 40, "La Banque Postale")
    c.setFont("Helvetica", 9)
    c.drawString(40, H - 56, "Relevé de vos comptes au 05/01/2027")
    cols = {"date": 40, "label": 90, "debit_r": 450, "credit_r": 540, "label_title": "Opérations",
            "debit_title": "Débit (€)", "credit_title": "Crédit (€)"}
    y = H - 90
    accounts = [
        ("Compte Courant Postal n° 12 345 67A 020", 50000, [
            ("28/12", ["ACHAT CB LECLERC 27.12.26"], -8450),
            ("29/12", ["VIREMENT DE MME MARTIN CLAIRE", "CADEAU NOEL"], 10000),
            ("02/01", ["PRELEVEMENT DE ORANGE SA"], -3999),
            ("03/01", ["CHEQUE N° 1234567"], -12000),
        ]),
        ("Livret A n° 98 765 43B 030", 1000000, [
            ("31/12", ["INTERETS 2026"], 15000),
        ]),
    ]
    for title, opening, rows in accounts:
        c.setFont("Helvetica-Bold", 10)
        c.drawString(40, y, title)
        y -= 16
        header(c, y, cols)
        y -= 14
        c.drawString(90, y, "Ancien solde au 27/12/2026")
        c.drawRightString(540, y, euros(opening))
        y -= 14
        y = table(c, y, [(d, l, None, a) for d, l, a in rows], cols)
        debit = sum(-a for *_, a in rows if a < 0)
        credit = sum(a for *_, a in rows if a > 0)
        c.drawString(90, y - 2, "Total des opérations")
        c.drawRightString(450, y - 2, euros(debit))
        c.drawRightString(540, y - 2, euros(credit))
        c.drawString(90, y - 16, "Nouveau solde au 05/01/2027")
        c.drawRightString(540, y - 16, euros(opening - debit + credit))
        y -= 50
    c.save()
    print("banque postale ok")


if __name__ == "__main__":
    boursobank()
    banque_postale()
