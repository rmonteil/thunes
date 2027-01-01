/**
 * Single table of the official sources cited by the app. Every figure, rate,
 * scale or cap in a help entry (`help.ts`) points here by its identifier, and
 * the help bubble shows a link that opens in the system browser.
 *
 * Rule: a source is only added here after being re-read on the official website
 * (impots.gouv.fr, service-public.gouv.fr, BOFiP, urssaf.fr, agirc-arrco.fr…) and
 * compared with the app's figure. Report: thunes/audits/verification-sources-officielles.md.
 */
export interface OfficialSource {
  /** What the page establishes, in a few words. */
  label: string;
  /** Site displayed next to the link (the user sees who is speaking). */
  site: string;
  url: string;
  /** Date of the last review of this page, when later than that of the whole table. */
  checked?: string;
}

/** Date of the last review of the whole table. */
export const SOURCES_CHECKED_ON = "12/12/2026";

const JAN = "01/01/2027";
const SP = "service-public.gouv.fr";
const SPE = "entreprendre.service-public.gouv.fr";
const IMPOTS = "impots.gouv.fr";
const BOFIP = "bofip.impots.gouv.fr";
const sp = (id: string) => `https://www.service-public.gouv.fr/particuliers/vosdroits/${id}`;
const spe = (id: string) => `https://entreprendre.service-public.gouv.fr/vosdroits/${id}`;

export const SOURCES = {
  // Assistant: AI providers' terms (vendor's official documentation, reviewed on 08/12/2026)
  claude_code_plans: { label: "Claude Code : abonnements qui y donnent accès", site: "code.claude.com", url: "https://code.claude.com/docs/en/setup" },
  claude_data_usage: { label: "Claude Code : utilisation des données et durée de conservation", site: "code.claude.com", url: "https://code.claude.com/docs/en/data-usage" },
  claude_code_models: { label: "Claude Code : modèles au choix (sonnet, opus, haiku)", site: "code.claude.com", url: "https://code.claude.com/docs/en/model-config" },
  codex_models: { label: "Codex : modèles au choix", site: "learn.chatgpt.com", url: "https://learn.chatgpt.com/docs/models" },
  codex_plans: { label: "Codex : formules ChatGPT qui l'incluent", site: "help.openai.com", url: "https://help.openai.com/en/articles/11369540-codex" },
  openai_data_controls: { label: "ChatGPT et Codex : réglage d'entraînement des modèles", site: "help.openai.com", url: "https://help.openai.com/en/articles/7730893-data-controls-faq" },
  // Regulated savings
  livret_a: { label: "Livret A : plafond et taux", site: SP, url: sp("F2365") },
  ldds: { label: "LDDS : plafond et taux", site: SP, url: sp("F2368") },
  lep: { label: "LEP : plafond, taux, anciens taux, revenus à ne pas dépasser", site: SP, url: sp("F2367"), checked: "01/01/2027" },
  livret_jeune: { label: "Livret jeune : plafond", site: SP, url: sp("F2904") },
  pel: { label: "PEL : plafond, taux selon la date d'ouverture, fiscalité", site: SP, url: sp("F16140"), checked: "01/01/2027" },
  cel: { label: "CEL : plafond, taux, fiscalité", site: SP, url: sp("F16136") },
  fgdr: { label: "Garantie des dépôts : 100 000 € par banque", site: "garantiedesdepots.fr", url: "https://www.garantiedesdepots.fr/fr", checked: "01/01/2027" },
  fgdr_accounts: {
    label: "Garantie des dépôts : par personne et par banque, compte joint partagé, livrets garantis par l'État à part",
    site: "garantiedesdepots.fr",
    url: "https://www.garantiedesdepots.fr/fr/connaitre-mes-garanties/je-detiens-des-comptes-et-des-livrets-bancaires-quelles-sont-mes-garanties",
    checked: "01/01/2027",
  },
  fgdr_securities: {
    label: "Garantie des titres : 70 000 € par personne et par établissement",
    site: "garantiedesdepots.fr",
    url: "https://www.garantiedesdepots.fr/fr/connaitre-mes-garanties/je-possede-des-titres",
    checked: "01/01/2027",
  },
  employee_savings: { label: "Plan d'épargne entreprise (PEE) : abondement, blocage, cas de déblocage", site: SP, url: sp("F2142"), checked: "01/01/2027" },
  profit_sharing: { label: "Intéressement et participation : exonération et déblocage", site: SP, url: sp("F2140"), checked: "01/01/2027" },
  securities_sale: { label: "Vente de titres : flat tax ou barème, moins-values reportables, renonciation à l'option", site: SP, url: sp("F21618"), checked: "01/01/2027" },
  // Stock market
  pea: { label: "PEA : plafonds, retraits avant et après 5 ans", site: SP, url: sp("F2385"), checked: "01/01/2027" },
  pea_tax: { label: "Imposition des gains d'un PEA", site: SP, url: sp("F22449") },
  investment_income: { label: "Flat tax (12,8 %) et prélèvements sociaux des placements", site: IMPOTS, url: "https://www.impots.gouv.fr/particulier/les-revenus-mobiliers" },
  // Life insurance and retirement
  madelin_insurance: {
    label: "Contrats Madelin de prévoyance, santé et perte d'emploi : limites de déduction (BOI-BIC-CHG-40-50-40-20)",
    site: BOFIP,
    url: "https://bofip.impots.gouv.fr/bofip/6566-PGP.html",
  },
  securities_gains: {
    label: "Plus-values sur titres vendus : prix de vente net des frais, prix d'achat frais compris, moins-values reportables 10 ans",
    site: IMPOTS,
    url: "https://www.impots.gouv.fr/particulier/les-cessions-mobilieres",
  },
  av_before_1998: {
    label: "Assurance vie au décès : primes versées avant le 13/10/1998, contrats souscrits avant ou après le 20/11/1991",
    site: IMPOTS,
    url: "https://www.impots.gouv.fr/international-particulier/questions/je-suis-beneficiaire-dune-assurance-vie-comment-sont-imposees",
  },
  assurance_vie: { label: "Assurance vie : impôt sur les retraits et au décès", site: SP, url: sp("F22414"), checked: "01/01/2027" },
  death_cover_tax: {
    label: "Capital décès d'assurance : contrats de groupe d'une activité professionnelle hors prélèvement 990 I (§ 150), contrats non rachetables taxés sur la prime annuelle (§ 180), BOI-TCAS-AUT-60",
    site: BOFIP,
    url: "https://bofip.impots.gouv.fr/bofip/1335-PGP.html/identifiant=BOI-TCAS-AUT-60-20230330",
  },
  per: { label: "PER : plafond de déduction, sortie", site: SP, url: sp("F34982"), checked: JAN },
  retirement_age: { label: "Âge de départ et trimestres pour le taux plein", site: SP, url: sp("F35063"), checked: JAN },
  pension_csg: { label: "CSG des retraites selon le revenu fiscal de référence", site: SP, url: sp("F2971"), checked: JAN },
  basic_pension: { label: "Calcul de la retraite de base, minimum contributif", site: SP, url: sp("F21552"), checked: JAN },
  quarter_income: { label: "Revenu qui valide un trimestre", site: SP, url: sp("F1761"), checked: JAN },
  pension_children: { label: "Enfants et retraite : trimestres, surcote parentale, majoration", site: SP, url: sp("F16336"), checked: JAN },
  parental_surcote: {
    label: "Surcote parentale, moyenne sur 24 ou 23 années",
    site: "lassuranceretraite.fr",
    url: "https://www.lassuranceretraite.fr/portail-info/home/actif/vie-personnelle-retraite/parentalite-droits-retraite.html",
    checked: JAN,
  },
  civil_pension: { label: "Retraite des fonctionnaires : calcul, minimum garanti", site: SP, url: sp("F13300"), checked: JAN },
  agirc_arrco: {
    label: "Valeur du point Agirc-Arrco",
    site: "agirc-arrco.fr",
    url: "https://reglementation.agirc-arrco.fr/home/baremes/listes-area/baremes-1/valeur-de-service-du-point-agirc-arrco.html",
  },
  pass: { label: "Plafond de la Sécurité sociale (PASS)", site: "urssaf.fr", url: "https://www.urssaf.fr/accueil/outils-documentation/taux-baremes/plafonds-securite-sociale.html" },
  // Estate transfer
  gift_tax: { label: "Abattements et barème des droits de donation", site: SP, url: sp("F14203"), checked: "01/01/2027" },
  gift_exemptions: { label: "Dons d'argent exonérés (don familial, logement)", site: SP, url: sp("F10203"), checked: "01/01/2027" },
  inheritance_tax: { label: "Abattements et barème des droits de succession", site: SP, url: sp("F35794"), checked: "01/01/2027" },
  heirs_with_children: { label: "Qui hérite quand le défunt a des enfants (conjoint : usufruit ou 1/4, PACS)", site: SP, url: sp("F1270"), checked: "01/01/2027" },
  heirs_without_children: { label: "Qui hérite quand le défunt n'a pas d'enfant (conjoint, parents, frères et sœurs)", site: SP, url: sp("F1632"), checked: "01/01/2027" },
  heirs_orders: { label: "Les 4 ordres d'héritiers, la représentation et le partage entre côté paternel et maternel", site: SP, url: sp("F2529"), checked: "01/01/2027" },
  inheritance_allowances: { label: "Abattements de succession par lien de parenté, héritage par représentation", site: SP, url: sp("F14198"), checked: "01/01/2027" },
  last_survivor_gift: { label: "Donation au dernier vivant : les options du conjoint", site: SP, url: sp("F2767") },
  marriage_contract: { label: "Régimes matrimoniaux : communauté, séparation, participation, communauté universelle", site: SP, url: sp("F948") },
  survivor_housing: { label: "Droits du conjoint ou du partenaire de PACS sur le logement après un décès", site: SP, url: sp("F1725") },
  inheritance_calculation: { label: "Succession : résidence principale (−20 %), dettes, frais funéraires", site: SP, url: sp("F14198"), checked: "01/01/2027" },
  death_bank_fees: { label: "Décès : frais d'obsèques payés par la banque, frais bancaires plafonnés", site: SP, url: "https://www.service-public.gouv.fr/particuliers/actualites/A14406" },
  demembrement: {
    label: "Valeur de l'usufruit et de la nue-propriété selon l'âge (art. 669 du CGI)",
    site: BOFIP,
    url: "https://bofip.impots.gouv.fr/bofip/2323-PGP.html/identifiant=BOI-ENR-DMTG-10-40-10-50-20131223",
  },
  // Real estate
  cash_gifts_2027: {
    label: "Dons d'argent de 2027 : 70 000 € exonérés puis 6 % (loi de finances pour 2027, article 9 du texte adopté)",
    site: "senat.fr",
    url: "https://www.senat.fr/leg/pjl26-283.html",
    checked: "01/01/2027",
  },
  cash_gifts_2027_report: {
    label: "Dons d'argent de 2027 : le taux de 6 % déroge au barème, exemple de 100 000 € taxés 6 000 € sans abattement (rapport général du Sénat n° 156, tome II, article 4)",
    site: "senat.fr",
    url: "https://www.senat.fr/rap/l26-156-21/l26-156-212.html",
    checked: "01/01/2027",
  },
  fiscal_recall: { label: "Rappel fiscal des donations de moins de 15 ans dans une succession", site: SP, url: sp("F32272"), checked: "01/01/2027" },
  ifi_who: { label: "IFI : qui déclare un bien en usufruit ou en nue-propriété", site: SP, url: sp("F563"), checked: "01/01/2027" },
  ifi: { label: "Barème et décote de l'IFI", site: SP, url: sp("F138"), checked: "01/01/2027" },
  property_capital_gains: { label: "Plus-value immobilière : abattements, 19 % et 17,2 %", site: SP, url: sp("F10864"), checked: JAN },
  property_deficit: { label: "Déficit foncier", site: SP, url: sp("F1991"), checked: JAN },
  notaire: { label: "Frais de notaire", site: SP, url: sp("F17701") },
  ptz: { label: "Prêt à taux zéro", site: SP, url: sp("F10871"), checked: JAN },
  metaux: {
    label: "Taxe forfaitaire sur les métaux précieux (11 % + 0,5 %)",
    site: BOFIP,
    url: "https://bofip.impots.gouv.fr/bofip/4151-PGP.html/identifiant=BOI-RPPM-PVBMC-20-10-20181231",
  },
  // Income tax
  twoddoc: { label: "2D-Doc : code signé des documents officiels, norme de l'ANTS", site: "ants.gouv.fr", url: "https://ants.gouv.fr/nos-missions/les-solutions-numeriques/2d-doc" },
  tax_notice_2ddoc: { label: "Avis d'impôt : le code 2D-Doc garantit qu'il n'a pas été modifié", site: IMPOTS, url: "https://www.impots.gouv.fr/sites/default/files/media/1_metier/1_particulier/EV/8_gerer_pas/depliant_presentation_svair.pdf" },
  income_tax_brochure: {
    label: "Brochure pratique de l'impôt sur le revenu 2026 (barème, décote, quotient, cases)",
    site: IMPOTS,
    url: "https://www.impots.gouv.fr/sites/default/files/media/3_Documentation/brochures/ir/ir_2026/accueil.htm",
  },
  income_tax_scale: { label: "Barème de l'impôt sur les revenus 2026", site: SP, url: sp("F1419"), checked: JAN },
  income_tax_calculation: { label: "Calcul de l'impôt : décote, abattements, règles propres à l'outre-mer", site: SP, url: sp("F34328"), checked: JAN },
  pension_allowance: { label: "Retraites : abattement de 10 %, limité à 1 000 € par foyer", site: SP, url: sp("F415"), checked: JAN },
  high_income: { label: "Contributions sur les hauts revenus (CEHR, CDHR)", site: SP, url: sp("F31130"), checked: JAN },
  tax_breaks_cap: { label: "Plafond global des avantages fiscaux", site: SP, url: sp("F31179"), checked: JAN },
  adult_child: { label: "Enfant majeur : rattachement ou pension déduite, aides au logement", site: SP, url: sp("F3085"), checked: JAN },
  adult_child_pension: { label: "Pension versée à un enfant majeur : montants déductibles", site: SP, url: sp("F2"), checked: JAN },
  school_fees: { label: "Frais de scolarité : réduction d'impôt supprimée", site: SP, url: sp("F9"), checked: JAN },
  crypto: {
    label: "Plus-values sur actifs numériques (brochure IR 2026, chapitre plus-values)",
    site: IMPOTS,
    url: "https://www.impots.gouv.fr/www2/fichiers/documentation/brochure/ir_2026/pdf_som/09-plus_values_137a156.pdf",
  },
  // Self-employed
  micro_contributions: { label: "Cotisations du micro-entrepreneur", site: SPE, url: spe("F36232"), checked: JAN },
  micro_thresholds: { label: "Seuils du régime micro", site: SPE, url: spe("F32353"), checked: JAN },
  vat_exemption: { label: "Franchise en base de TVA", site: SPE, url: spe("F21746"), checked: JAN },
  cfp: { label: "Contribution à la formation professionnelle", site: SPE, url: spe("F23459"), checked: JAN },
  acre: { label: "ACRE : qui y a droit, taux réduit, durée, demande sous 60 jours", site: SPE, url: spe("F11677"), checked: JAN },
  micro_liberatoire: { label: "Versement libératoire : plafond de revenu fiscal de référence, option à la création", site: SPE, url: spe("F23267"), checked: JAN },
  cfe_micro: { label: "CFE du micro-entrepreneur : exonération la 1re année, déclaration 1447-C-SD", site: SPE, url: spe("F23999"), checked: JAN },
  micro_declaration: { label: "Micro-entrepreneur : déclarer son chiffre d'affaires chaque mois ou trimestre, avant la fin du mois suivant", site: SPE, url: spe("F23257"), checked: JAN },
  // Local taxes
  property_tax_dates: {
    label: "Taxe foncière 2026 : paiement au plus tard le 15 octobre, le 20 octobre en ligne (prélèvement à partir du 26 octobre)",
    site: SP,
    url: "https://www.service-public.gouv.fr/particuliers/actualites/A15144",
  },
  property_tax_monthly_payment: {
    label: "Mensualiser la taxe foncière : adhésion avant le 15 décembre, prélèvements dès le 15 janvier",
    site: IMPOTS,
    url: "https://www.impots.gouv.fr/particulier/questions/je-veux-me-mensualiser-pour-la-taxe-dhabitation-ou-la-taxe-fonciere-dois-je",
  },
  // Credit
  will: { label: "Faire un testament : réserve héréditaire, quotité disponible et legs", site: SP, url: sp("F770") },
  civil_recall: {
    label: "Rapport civil des donations (art. 843 du Code civil) : les donations en avancement d'hoirie sont ajoutées à la succession pour calculer les parts, puis déduites de ce qui est taxé (réponse du ministre, JO du 1er août 2006)",
    site: "assemblee-nationale.fr",
    url: "https://www.assemblee-nationale.fr/dyn/12/questions/QANR5L12QE90194",
  },
  hcsf: {
    label: "Taux d'effort de 35 % au plus et durée de 25 ans (décision D-HCSF-2021-7, réponse du ministre publiée au JO du 9 janvier 2024)",
    site: "assemblee-nationale.fr",
    url: "https://www.assemblee-nationale.fr/dyn/16/questions/QANR5L16QE13486",
  },
  hcsf_cost: {
    label: "Les mensualités comptées dans les 35 % incluent tout le coût du crédit, assurance emprunteur comprise (coût total au sens de l'article L. 311-1 du Code de la consommation ; réponse du ministre, 16e législature, question 7364)",
    site: "assemblee-nationale.fr",
    url: "https://www.assemblee-nationale.fr/dyn/16/questions/QANR5L16QE7364",
  },
  ira: {
    label: "Indemnités de remboursement anticipé d'un crédit immobilier : au plus 6 mois d'intérêts sur la somme remboursée, sans dépasser 3 % du capital restant dû",
    site: SP,
    url: sp("F1669"),
    checked: JAN,
  },
  // Insee statistics
  insee_wealth: {
    label: "Patrimoine brut médian des ménages selon l'âge, début 2024 (Insee, enquête Histoire de vie et Patrimoine)",
    site: "insee.fr",
    url: "https://www.insee.fr/fr/statistiques/8894780",
  },
  insee_salary: {
    label: "Salaire net médian du secteur privé en équivalent temps plein (Insee, série 010752342 : 26 855 € par an en 2025)",
    site: "insee.fr",
    url: "https://www.insee.fr/fr/statistiques/serie/010752342",
  },
  // Foreign currency accounts
  ecb_rates: {
    label: "Taux de change de référence de l'euro (publiés chaque jour ouvré vers 16 h)",
    site: "ecb.europa.eu",
    url: "https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/index.fr.html",
  },
} satisfies Record<string, OfficialSource>;

export type SourceId = keyof typeof SOURCES;

/** Date of the oldest review among sources: what « vérifiée le » can promise. */
export function checkedOn(sources: OfficialSource[]): string {
  const key = (d: string) => d.split("/").reverse().join("");
  return sources.map((s) => s.checked ?? SOURCES_CHECKED_ON).sort((a, b) => key(a).localeCompare(key(b)))[0] ?? SOURCES_CHECKED_ON;
}

/** Sources of a help entry, in order, without duplicates. */
export function sourcesOf(ids: SourceId | SourceId[] | undefined): (OfficialSource & { id: SourceId })[] {
  if (!ids) return [];
  const list = Array.isArray(ids) ? ids : [ids];
  return [...new Set(list)].map((id) => ({ id, ...(SOURCES[id] as OfficialSource) }));
}
