"""Génère des relevés PDF fictifs pour les tests (python3 generer_releves.py).

Mises en page inspirées de relevés BoursoBank et La Banque Postale (en-têtes
sur plusieurs lignes, montants alignés à droite qui débordent de l'en-tête,
libellés sur plusieurs lignes, sauts de page, montant d'un solde écrit dans
une autre police et décalé de sa ligne, relevé multi-comptes).
Toutes les données (noms, numéros, montants) sont inventées.
"""
from reportlab.lib.pagesizes import A4
from reportlab.pdfgen import canvas

W, H = A4


def fr(c, dot=False):
    s = f"{abs(c) / 100:,.2f}".replace(",", " ").replace(".", ",")
    return s.replace(" ", ".") if dot else s


def boursobank():
    c = canvas.Canvas("releve-boursobank.pdf", pagesize=A4)
    rows = [
        ("02/11/2026", ["VIR INST DE DUPONT A OU MARTIN B"], "01/11/2026", 3014),
        ("02/11/2026", ["PRLV SEPA PayPal Europe S.a.r.l. et Cie", "1000000000001/PAYPAL", "RUM TEST0000RUM"], "02/11/2026", -999),
        ("03/11/2026", ["VIR SEPA EXEMPLE SAS", "PAIE102026", "Rèf REF0000000000TEST"], "03/11/2026", 336238),
        ("04/11/2026", ["VIR INST MARTIN BERNARD", "Virement depuis BoursoBank"], "04/11/2026", -239029),
        ("06/11/2026", ["*FRAIS BOURSO PROTECT MONO + OPT 11/2026"], "06/11/2026", -250),
    ] + [(f"{d:02d}/11/2026", [f"CARTE {d - 1:02d}/11/26 BOULANGERIE CB*0000"], f"{d:02d}/11/2026", -300 - d) for d in range(9, 29)] + [
        ("30/11/2026", ["CHQ. N.1000001"], "30/11/2026", -18876),
        ("30/11/2026", ["CARTE 28/11/26 SUPERETTE", "CB*0000"], "30/11/2026", -2089),
    ]
    opening = 17368

    def page_header(page):
        c.setFont("Helvetica", 7)
        c.drawString(40, H - 150, "Date      N° de RIB                    Devise Période")
        c.drawString(40, H - 160, f"01/12/2026 12345 00001 00012345678 99 EUR du 31/10/2026 au 30/11/2026      1.000,00 €   0,000000 %   {page}/2")
        c.drawString(40, H - 180, "B.I.C. TESTFRPPXXX       I.B.A.N. FR76 1234 5000 0100 0123 4567 899")
        c.setFont("Helvetica-Bold", 8)
        c.drawString(46, H - 405, "Date")
        c.setFont("Helvetica-Bold", 10)
        c.drawString(95, H - 415, "Libellé")
        c.drawString(381, H - 415, "Valeur")
        c.drawString(442, H - 415, "Débit")
        c.drawString(506, H - 415, "Crédit")
        c.setFont("Helvetica-Bold", 8)
        c.drawString(46, H - 425, "opération")
        c.setFont("Helvetica", 8)

    c.setFont("Helvetica", 9)
    c.drawString(420, H - 40, "Extrait de votre compte en EUR")
    c.drawString(420, H - 52, "BOURSOBANK")
    page = 1
    page_header(page)
    c.drawString(327, H - 437, "SOLDE AU : 30/10/2026")
    c.drawRightString(546, H - 437, fr(opening, True))
    y = H - 482
    for date, label, value, amount in rows:
        if y < 120:
            c.setFont("Helvetica", 6)
            c.drawString(60, 60, "A réception d'un extrait de compte vous disposez d'un délai de quatre mois.")
            c.showPage()
            page += 1
            page_header(page)
            y = H - 445
        c.drawString(46, y, date)
        for i, l in enumerate(label):
            c.drawString(95 if i == 0 else 110, y - i * 11, l)
        c.drawString(376, y, value)
        c.drawRightString(480 if amount < 0 else 546, y, fr(amount, True))
        y -= 11 * len(label) + 1
    new = opening + sum(a for *_, a in rows)
    c.drawString(205, y - 20, "Nouveau solde en EUR :")
    c.drawRightString(546, y - 20, fr(new, True))
    c.drawRightString(480, y - 28, "2,50")
    c.drawRightString(546, y - 28, "0,00")
    c.drawString(145, y - 34, "Montant frais bancaires* :")
    c.save()
    return len(rows), opening, new


def banque_postale():
    c = canvas.Canvas("releve-banque-postale.pdf", pagesize=A4)
    rows = [
        ("27/10", ["ACHAT CB PARKING 26.10.26", "CARTE NUMERO 000"], -1070),
        ("29/10", ["VIREMENT INSTANTANE A", "JEAN DUPONT Participation weekend"], -30000),
        ("30/10", ["ACHAT CB HELLOFRESH FRA 30.10.26", "EUR 61,99 CARTE NO 000"], -6199),
        ("03/11", ["ACHAT CB GARAGE EXEMPLE 02.11.26", "CARTE NUMERO 000"], -100191),
        ("05/11", ["VIREMENT DE CAF DU VAL D OISE", "ALLOC TEST REFERENCE : 0000000000000001"], 15225),
        ("05/11", ["VIREMENT INSTANTANE DE", "BERNARD MARTIN Virement depuis BoursoBank"], 239029),
        ("05/11", ["PRELEVEMENT DE TOTALENERGIES ELECTR", "ICITE ET GAZ FRA REF : 0000000000-0000",
                   "te et Gaz France-Reference client 0 00000000", "MANDAT : TEST000000000"], -7300),
        ("05/11", ["PRELEVEMENT DE ECHEANCE PRET", "REF : 000000000000 IDENT : FR00TST000000"], -124841),
        ("09/11", ["CREDIT CARTE BANCAIRE", "AMAZON PAYMENTS 07.11.26 CARTE NUMERO 000"], 795),
    ] + [(f"{d:02d}/11", [f"ACHAT CB AUCHAN {d - 1:02d}.11.26", "CARTE NUMERO 000"], -1000 - d) for d in range(10, 26)]
    opening = 227179

    def table_header(y):
        c.setFont("Helvetica-Bold", 8)
        c.drawString(53, y, "Date")
        c.drawString(90, y, "Opération")
        c.drawString(438, y, "Débit (€)")
        c.drawString(506, y, "Crédit (€)")
        c.setFont("Helvetica", 9)

    c.setFont("Helvetica", 9)
    c.drawString(40, H - 40, "Relevé de votre CCP - n° 1")
    c.drawString(380, H - 40, "Relevé édité le 27 novembre 2026")
    c.drawString(40, H - 60, "> www.labanquepostale.fr")
    c.drawString(45, H - 120, "Situation de votre CCP n° 00 000 00 X 000")
    c.drawString(48, H - 132, "IBAN : FR76 9999 9000 0100 0000 0X00 011 | BIC : TESTFRPPXXX")
    new = opening + sum(a for *_, a in rows)
    c.drawString(48, H - 150, "Votre nouveau solde au 26/11/2026")
    c.drawRightString(560, H - 150, f"+ {fr(new)} €")
    c.drawString(45, H - 180, "Vos opérations")
    table_header(H - 193)
    # Le montant de l'ancien solde est plus gros et un peu plus haut que son libellé.
    c.setFont("Helvetica", 11)
    c.drawRightString(540, H - 207, fr(opening))
    c.drawString(266, H - 212, "Ancien solde au 26/10/2026")
    c.setFont("Helvetica", 9)
    y = H - 229
    page = 1
    for date, label, amount in rows:
        if y < 110:
            c.drawString(500, 60, f"Page {page}/3")
            c.showPage()
            page += 1
            c.setFont("Helvetica", 9)
            c.drawString(380, H - 40, "Relevé n° 1 | 27/11/2026")
            c.drawString(40, H - 70, "Vos opérations Compte Courant Postal n° 00 000 00 X 000 (suite)")
            table_header(H - 85)
            y = H - 100
        c.drawString(53, y, date)
        for i, l in enumerate(label):
            c.drawString(90, y - i * 10, l)
        c.drawRightString(468 if amount < 0 else 539, y, fr(amount))
        y -= 10 * len(label) + 2
    debit = sum(-a for *_, a in rows if a < 0)
    credit = sum(a for *_, a in rows if a > 0)
    c.drawString(330, y - 6, "Total des opérations")
    c.drawRightString(468, y - 6, fr(debit))
    c.drawRightString(539, y - 6, fr(credit))
    c.drawString(266, y - 20, "Nouveau solde au 26/11/2026")
    c.drawRightString(539, y - 20, fr(new))
    c.drawString(500, 60, f"Page {page}/3")
    c.save()
    return len(rows), opening, new, debit, credit


def multi_comptes():
    """Deux comptes dans un même relevé, à cheval sur deux années."""
    c = canvas.Canvas("releve-multi-comptes.pdf", pagesize=A4)
    c.setFont("Helvetica-Bold", 12)
    c.drawString(40, H - 40, "La Banque Postale")
    c.setFont("Helvetica", 9)
    c.drawString(40, H - 56, "Relevé de vos comptes au 05/01/2027")
    y = H - 90
    accounts = [
        ("Compte Courant Postal n° 00 111 11 A 000", 50000, [
            ("28/12", ["ACHAT CB SUPERMARCHE 27.12.26"], -8450),
            ("29/12", ["VIREMENT DE MME EXEMPLE CLAIRE", "CADEAU NOEL"], 10000),
            ("02/01", ["PRELEVEMENT DE OPERATEUR TEL"], -3999),
            ("03/01", ["CHEQUE N° 0000001"], -12000),
        ]),
        ("Livret A n° 00 222 22 B 000", 1000000, [("31/12", ["INTERETS 2026"], 15000)]),
    ]
    for title, opening, rows in accounts:
        c.setFont("Helvetica-Bold", 10)
        c.drawString(40, y, title)
        y -= 16
        c.setFont("Helvetica-Bold", 9)
        c.drawString(40, y, "Date")
        c.drawString(90, y, "Opérations")
        c.drawRightString(450, y, "Débit (€)")
        c.drawRightString(540, y, "Crédit (€)")
        c.setFont("Helvetica", 9)
        y -= 14
        c.drawString(90, y, "Ancien solde au 27/12/2026")
        c.drawRightString(540, y, fr(opening))
        y -= 14
        for date, label, amount in rows:
            c.drawString(40, y, date)
            for i, l in enumerate(label):
                c.drawString(90, y - i * 11, l)
            c.drawRightString(450 if amount < 0 else 540, y, fr(amount))
            y -= 11 * len(label) + 4
        debit = sum(-a for *_, a in rows if a < 0)
        credit = sum(a for *_, a in rows if a > 0)
        c.drawString(90, y - 2, "Total des opérations")
        c.drawRightString(450, y - 2, fr(debit))
        c.drawRightString(540, y - 2, fr(credit))
        c.drawString(90, y - 16, "Nouveau solde au 05/01/2027")
        c.drawRightString(540, y - 16, fr(opening - debit + credit))
        y -= 50
    c.save()


if __name__ == "__main__":
    print("boursobank", boursobank())
    print("banque postale", banque_postale())
    multi_comptes()
