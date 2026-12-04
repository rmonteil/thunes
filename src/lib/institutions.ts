import type { AccountKind } from "./api";

/**
 * Établissements connus : autocomplétion, type de compte proposé et frais habituels.
 * Les frais sont des ordres de grandeur (fin 2026) à confirmer sur le relevé annuel :
 * ils servent seulement à pré-remplir, jamais en silence.
 */
export interface Institution {
  name: string;
  /** Autres orthographes reconnues à la saisie (minuscules, sans accents). */
  aliases?: string[];
  /** Types de comptes que l'établissement propose, le plus courant d'abord. */
  kinds: AccountKind[];
  /** Frais annuels habituels par type (fraction : 0.0075 = 0,75 %/an), avec leur explication. */
  fees?: Partial<Record<AccountKind, { rate: number; note: string }>>;
  /** Où trouver le « total versé » chez cet établissement. */
  investedWhere?: string;
}

const BANK: AccountKind[] = ["compte_courant", "livret_a", "ldds", "lep", "livret_jeune", "pel", "cel", "pea", "cto", "assurance_vie", "per", "credit"];

export const INSTITUTIONS: Institution[] = [
  {
    name: "BoursoBank",
    aliases: ["boursorama", "bourso"],
    kinds: ["compte_courant", "livret_a", "ldds", "pea", "cto", "assurance_vie", "per", "pea_pme", "credit"],
    fees: {
      pea: { rate: 0.002, note: "Pas de droits de garde chez BoursoBank, mais les fonds et ETF que tu détiens ont leurs propres frais (souvent 0,1 à 0,4 %/an) : 0,2 % est une estimation prudente. Mets 0 si tu ne détiens que des actions en direct." },
      cto: { rate: 0.002, note: "Pas de droits de garde chez BoursoBank, mais les fonds et ETF que tu détiens ont leurs propres frais (souvent 0,1 à 0,4 %/an) : 0,2 % est une estimation prudente. Mets 0 si tu ne détiens que des actions en direct." },
      pea_pme: { rate: 0, note: "Pas de droits de garde chez BoursoBank : seuls les frais de courtage à chaque ordre." },
      assurance_vie: { rate: 0.0075, note: "Bourso Vie : environ 0,75 %/an de frais de gestion (fonds euros et unités de compte), plus les frais propres à chaque unité de compte (0,1 à 0,4 % pour un ETF, 1 à 2 % pour un fonds actif)." },
      per: { rate: 0.005, note: "PER BoursoBank : environ 0,5 %/an de frais de gestion, plus les frais des supports." },
    },
    investedWhere: "Dans l'appli BoursoBank, ouvre le contrat ou le PEA : le montant des versements figure dans le détail du compte et sur le relevé annuel (« cumul des versements »).",
  },
  { name: "La Banque Postale", aliases: ["banque postale", "lbp", "la poste"], kinds: BANK, investedWhere: "Sur le relevé annuel de ton contrat ou de ton PEA, ligne « cumul des versements »." },
  {
    name: "Yomoni",
    kinds: ["assurance_vie", "per", "pea", "cto"],
    fees: {
      assurance_vie: { rate: 0.016, note: "Yomoni annonce environ 1,6 %/an tout compris (gestion + assureur + ETF)." },
      per: { rate: 0.016, note: "Yomoni annonce environ 1,6 %/an tout compris (gestion + assureur + ETF)." },
      pea: { rate: 0.016, note: "Yomoni annonce environ 1,6 %/an tout compris (gestion + ETF)." },
    },
    investedWhere: "Dans l'espace Yomoni, page « Activités » : additionne les versements, ou reprends le « Total versé » du relevé annuel.",
  },
  { name: "Coinbase", kinds: ["crypto"], investedWhere: "Coinbase n'affiche pas ce total. Importe ton historique de transactions (Profil › Relevés) : Thunes calcule le prix de revient de tout ton portefeuille crypto." },
  { name: "Binance", kinds: ["crypto"], investedWhere: "Binance n'affiche pas ce total. Importe l'historique des transactions (Commandes › Historique des transactions › Générer tous les relevés) : Thunes calcule le prix de revient." },
  { name: "Kraken", kinds: ["crypto"] },
  { name: "Bitpanda", kinds: ["crypto"] },
  { name: "Crédit Agricole", aliases: ["ca", "credit agricole"], kinds: BANK },
  { name: "BNP Paribas", aliases: ["bnp"], kinds: BANK },
  { name: "Société Générale", aliases: ["sg", "societe generale"], kinds: BANK },
  { name: "Caisse d'Épargne", aliases: ["caisse d'epargne", "cdepargne", "ce"], kinds: BANK },
  { name: "Banque Populaire", aliases: ["bp"], kinds: BANK },
  { name: "Crédit Mutuel", aliases: ["credit mutuel", "cm"], kinds: BANK },
  { name: "CIC", kinds: BANK },
  { name: "LCL", aliases: ["credit lyonnais"], kinds: BANK },
  { name: "Hello bank!", aliases: ["hello bank"], kinds: BANK },
  { name: "Fortuneo", kinds: ["compte_courant", "livret_a", "ldds", "pea", "cto", "assurance_vie", "per"] },
  { name: "Monabanq", kinds: ["compte_courant", "livret_a", "ldds", "assurance_vie"] },
  { name: "Revolut", kinds: ["compte_courant", "autre_livret", "cto", "crypto"] },
  { name: "N26", kinds: ["compte_courant"] },
  { name: "Qonto", aliases: ["compte pro"], kinds: ["compte_courant"] },
  { name: "Shine", kinds: ["compte_courant"] },
  { name: "Trade Republic", kinds: ["cto", "pea", "compte_courant", "crypto"] },
  { name: "Degiro", kinds: ["cto"] },
  { name: "Interactive Brokers", aliases: ["ibkr"], kinds: ["cto"] },
  { name: "Saxo", kinds: ["cto", "pea"] },
  { name: "Linxea", kinds: ["assurance_vie", "per", "scpi"] },
  { name: "Lucya Cardif", aliases: ["cardif"], kinds: ["assurance_vie"] },
  { name: "Nalo", kinds: ["assurance_vie", "per"] },
  { name: "Ramify", kinds: ["assurance_vie", "per", "pea"] },
  { name: "Goodvest", kinds: ["assurance_vie", "per"] },
  { name: "Placement-direct", aliases: ["placement direct"], kinds: ["assurance_vie", "per"] },
  { name: "AXA", kinds: ["assurance_vie", "per"] },
  { name: "Generali", kinds: ["assurance_vie", "per"] },
  { name: "Swiss Life", kinds: ["assurance_vie", "per"] },
  { name: "Allianz", kinds: ["assurance_vie", "per"] },
  { name: "MAIF", kinds: ["assurance_vie", "per"] },
  { name: "MACIF", kinds: ["assurance_vie", "per"] },
  { name: "Amundi Épargne Salariale", aliases: ["amundi", "amundi ee"], kinds: ["epargne_salariale", "per"], investedWhere: "Sur amundi-ee.com, rubrique « Mon épargne » : le relevé annuel indique les versements, l'intéressement et l'abondement." },
  { name: "Natixis Interépargne", aliases: ["natixis", "interepargne"], kinds: ["epargne_salariale", "per"] },
  { name: "Esalia (Société Générale)", aliases: ["esalia"], kinds: ["epargne_salariale", "per"] },
  { name: "Epsens", kinds: ["epargne_salariale", "per"] },
  { name: "Corum", kinds: ["scpi"] },
  { name: "Primonial", kinds: ["scpi", "assurance_vie"] },
  { name: "Louvre Banque Privée (or)", aliases: ["or", "lingot"], kinds: ["metaux"] },
];

/** Normalise pour comparer (« Boursorama » ≈ « boursorama »). */
export function norm(s: string): string {
  return s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase().trim();
}

const UNIQUE = [...new Map(INSTITUTIONS.map((i) => [i.name, i])).values()];

/** Établissement connu correspondant au texte saisi (nom exact ou alias). */
export function findInstitution(text: string): Institution | null {
  const t = norm(text);
  if (!t) return null;
  return UNIQUE.find((i) => norm(i.name) === t || i.aliases?.some((a) => a === t)) ?? null;
}

/**
 * Suggestions d'autocomplétion : d'abord les établissements déjà utilisés dans le coffre,
 * puis les établissements connus qui proposent ce type de compte, puis les autres.
 */
export function institutionSuggestions(used: string[], kind?: AccountKind): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  const push = (n: string) => {
    const k = norm(n);
    if (n.trim() && !seen.has(k)) {
      seen.add(k);
      out.push(n);
    }
  };
  used.forEach(push);
  if (kind) UNIQUE.filter((i) => i.kinds.includes(kind)).forEach((i) => push(i.name));
  UNIQUE.forEach((i) => push(i.name));
  return out;
}

/** Frais habituels connus pour ce couple établissement / type, s'il y en a. */
export function typicalFee(institution: string, kind: AccountKind): { rate: number; note: string } | null {
  return findInstitution(institution)?.fees?.[kind] ?? null;
}
