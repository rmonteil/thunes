/**
 * Table unique des sources officielles citées par l'app. Chaque chiffre, taux,
 * barème ou plafond d'une aide (`help.ts`) renvoie ici par son identifiant, et
 * la bulle d'aide affiche un lien qui s'ouvre dans le navigateur du système.
 *
 * Règle : une source n'entre ici qu'après avoir été relue sur le site officiel
 * (impots.gouv.fr, service-public.gouv.fr, BOFiP, urssaf.fr, agirc-arrco.fr…) et
 * comparée au chiffre de l'app. Rapport : thunes/audits/verification-sources-officielles.md.
 */
export interface OfficialSource {
  /** Ce que la page établit, en quelques mots. */
  label: string;
  /** Site affiché à côté du lien (l'utilisateur voit qui parle). */
  site: string;
  url: string;
}

/** Date de la dernière relecture de toute la table. */
export const SOURCES_CHECKED_ON = "07/12/2026";

const SP = "service-public.gouv.fr";
const SPE = "entreprendre.service-public.gouv.fr";
const IMPOTS = "impots.gouv.fr";
const BOFIP = "bofip.impots.gouv.fr";
const sp = (id: string) => `https://www.service-public.gouv.fr/particuliers/vosdroits/${id}`;
const spe = (id: string) => `https://entreprendre.service-public.gouv.fr/vosdroits/${id}`;

export const SOURCES = {
  // Assistant : conditions des fournisseurs d'IA (documentation officielle de l'éditeur, relue le 08/12/2026)
  claude_code_offres: { label: "Claude Code : abonnements qui y donnent accès", site: "code.claude.com", url: "https://code.claude.com/docs/en/setup" },
  claude_donnees: { label: "Claude Code : utilisation des données et durée de conservation", site: "code.claude.com", url: "https://code.claude.com/docs/en/data-usage" },
  codex_offres: { label: "Codex : formules ChatGPT qui l'incluent", site: "help.openai.com", url: "https://help.openai.com/en/articles/11369540-codex" },
  openai_donnees: { label: "ChatGPT et Codex : réglage d'entraînement des modèles", site: "help.openai.com", url: "https://help.openai.com/en/articles/7730893-data-controls-faq" },
  // Épargne réglementée
  livret_a: { label: "Livret A : plafond et taux", site: SP, url: sp("F2365") },
  ldds: { label: "LDDS : plafond et taux", site: SP, url: sp("F2368") },
  lep: { label: "LEP : plafond, taux, anciens taux, revenus à ne pas dépasser", site: SP, url: sp("F2367") },
  livret_jeune: { label: "Livret jeune : plafond", site: SP, url: sp("F2904") },
  pel: { label: "PEL : plafond, taux selon la date d'ouverture, fiscalité", site: SP, url: sp("F16140") },
  cel: { label: "CEL : plafond, taux, fiscalité", site: SP, url: sp("F16136") },
  fgdr: { label: "Garantie des dépôts : 100 000 € par banque", site: "garantiedesdepots.fr", url: "https://www.garantiedesdepots.fr/fr" },
  // Bourse
  pea: { label: "PEA : plafonds, retraits avant et après 5 ans", site: SP, url: sp("F2385") },
  pea_impot: { label: "Imposition des gains d'un PEA", site: SP, url: sp("F22449") },
  revenus_mobiliers: { label: "Flat tax (12,8 %) et prélèvements sociaux des placements", site: IMPOTS, url: "https://www.impots.gouv.fr/particulier/les-revenus-mobiliers" },
  // Assurance vie et retraite
  assurance_vie: { label: "Assurance vie : impôt sur les retraits et au décès", site: SP, url: sp("F22414") },
  per: { label: "PER : plafond de déduction, sortie", site: SP, url: sp("F34982") },
  retraite_age: { label: "Âge de départ et trimestres pour le taux plein", site: SP, url: sp("F35063") },
  agirc_arrco: {
    label: "Valeur du point Agirc-Arrco",
    site: "agirc-arrco.fr",
    url: "https://reglementation.agirc-arrco.fr/home/baremes/listes-area/baremes-1/valeur-de-service-du-point-agirc-arrco.html",
  },
  pass: { label: "Plafond de la Sécurité sociale (PASS)", site: "urssaf.fr", url: "https://www.urssaf.fr/accueil/outils-documentation/taux-baremes/plafonds-securite-sociale.html" },
  // Transmission
  donation_droits: { label: "Abattements et barème des droits de donation", site: SP, url: sp("F14203") },
  donation_exonerations: { label: "Dons d'argent exonérés (don familial, logement)", site: SP, url: sp("F10203") },
  succession_droits: { label: "Abattements et barème des droits de succession", site: SP, url: sp("F35794") },
  succession_calcul: { label: "Succession : résidence principale (−20 %), dettes, frais funéraires", site: SP, url: sp("F14198") },
  deces_banque: { label: "Décès : frais d'obsèques payés par la banque, frais bancaires plafonnés", site: SP, url: "https://www.service-public.gouv.fr/particuliers/actualites/A14406" },
  demembrement: {
    label: "Valeur de l'usufruit et de la nue-propriété selon l'âge (art. 669 du CGI)",
    site: BOFIP,
    url: "https://bofip.impots.gouv.fr/bofip/2323-PGP.html/identifiant=BOI-ENR-DMTG-10-40-10-50-20131223",
  },
  // Immobilier
  ifi: { label: "Barème et décote de l'IFI", site: SP, url: sp("F138") },
  plus_value_immo: { label: "Plus-value immobilière : abattements, 19 % et 17,2 %", site: SP, url: sp("F10864") },
  notaire: { label: "Frais de notaire", site: SP, url: sp("F17701") },
  ptz: { label: "Prêt à taux zéro", site: SP, url: sp("F10871") },
  metaux: {
    label: "Taxe forfaitaire sur les métaux précieux (11 % + 0,5 %)",
    site: BOFIP,
    url: "https://bofip.impots.gouv.fr/bofip/4151-PGP.html/identifiant=BOI-RPPM-PVBMC-20-10-20181231",
  },
  // Impôt sur le revenu
  brochure_ir: {
    label: "Brochure pratique de l'impôt sur le revenu 2026 (barème, décote, quotient, cases)",
    site: IMPOTS,
    url: "https://www.impots.gouv.fr/sites/default/files/media/3_Documentation/brochures/ir/ir_2026/accueil.htm",
  },
  crypto: {
    label: "Plus-values sur actifs numériques (brochure IR 2026, chapitre plus-values)",
    site: IMPOTS,
    url: "https://www.impots.gouv.fr/www2/fichiers/documentation/brochure/ir_2026/pdf_som/09-plus_values_137a156.pdf",
  },
  // Indépendants
  micro_cotisations: { label: "Cotisations du micro-entrepreneur", site: SPE, url: spe("F36232") },
  micro_seuils: { label: "Seuils du régime micro", site: SPE, url: spe("F32353") },
  tva_franchise: { label: "Franchise en base de TVA", site: SPE, url: spe("F21746") },
  cfp: { label: "Contribution à la formation professionnelle", site: SPE, url: spe("F23459") },
  micro_declaration: { label: "Micro-entrepreneur : déclarer son chiffre d'affaires chaque mois ou trimestre, avant la fin du mois suivant", site: SPE, url: spe("F23257") },
  // Impôts locaux
  taxe_fonciere_dates: {
    label: "Taxe foncière 2026 : paiement au plus tard le 15 octobre, le 20 octobre en ligne (prélèvement à partir du 26 octobre)",
    site: SP,
    url: "https://www.service-public.gouv.fr/particuliers/actualites/A15144",
  },
  mensualisation: {
    label: "Mensualiser la taxe foncière : adhésion avant le 15 décembre, prélèvements dès le 15 janvier",
    site: IMPOTS,
    url: "https://www.impots.gouv.fr/particulier/questions/je-veux-me-mensualiser-pour-la-taxe-dhabitation-ou-la-taxe-fonciere-dois-je",
  },
  // Crédit
  hcsf: {
    label: "Taux d'effort de 35 % au plus et durée de 25 ans (décision D-HCSF-2021-7, réponse du ministre publiée au JO du 9 janvier 2024)",
    site: "assemblee-nationale.fr",
    url: "https://www.assemblee-nationale.fr/dyn/16/questions/QANR5L16QE13486",
  },
  // Comptes en devises
  bce_taux: {
    label: "Taux de change de référence de l'euro (publiés chaque jour ouvré vers 16 h)",
    site: "ecb.europa.eu",
    url: "https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/index.fr.html",
  },
} satisfies Record<string, OfficialSource>;

export type SourceId = keyof typeof SOURCES;

/** Sources d'une aide, dans l'ordre, sans doublon. */
export function sourcesOf(ids: SourceId | SourceId[] | undefined): (OfficialSource & { id: SourceId })[] {
  if (!ids) return [];
  const list = Array.isArray(ids) ? ids : [ids];
  return [...new Set(list)].map((id) => ({ id, ...SOURCES[id] }));
}
