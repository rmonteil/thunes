// Plan de l'application : chaque page a une seule place, un titre et la question
// à laquelle elle répond. Le menu, le fil d'Ariane, la palette (Ctrl+K) et
// l'accueil lisent tous ce catalogue : on ne décrit une page qu'ici.
import type { Tab, View } from "./nav.svelte";

export type IconName = "home" | "patrimoine" | "budget" | "objectifs" | "famille" | "reglages" | "import" | "lock" | "plus" | "back" | "sync" | "search";

export interface SubPage {
  tab: Tab;
  label: string;
  /** Une phrase, sous le titre : la question à laquelle la page répond. */
  question: string;
  /** Mots-clés en plus pour la palette. */
  keywords?: string;
  /** Quand masquer la page dans un foyer qui n'en a pas l'usage (piste « menu adapté »). */
  needs?: Need;
}

export interface Section {
  view: View;
  label: string;
  icon: IconName;
  question: string;
  subs: SubPage[];
}

/** Ce qu'un foyer doit avoir pour qu'une page lui serve. */
export type Need = "immobilier" | "crypto" | "joint" | "contrat" | "famille";

export const SECTIONS: Section[] = [
  {
    view: "accueil",
    label: "Accueil",
    icon: "home",
    question: "Où tu en es aujourd'hui, et ce qui attend une action de ta part.",
    subs: [],
  },
  {
    view: "patrimoine",
    label: "Patrimoine",
    icon: "patrimoine",
    question: "Ce que tu possèdes et ce que tu dois.",
    subs: [
      { tab: "vue", label: "Vue d'ensemble", question: "Combien vaut ton patrimoine, et comment il évolue.", keywords: "graphique évolution répartition" },
      { tab: "comptes", label: "Mes comptes", question: "Tous tes comptes et placements, avec leurs frais et leur rendement.", keywords: "placements frais rendement tri banques" },
      { tab: "immobilier", label: "Immobilier et crédits", question: "Tes biens, ce qu'ils valent et ce qu'il reste à rembourser.", keywords: "bien maison appartement prêt emprunt", needs: "immobilier" },
      { tab: "crypto", label: "Mes cryptos", question: "Combien valent tes cryptos, et ce que tu dois déclarer aux impôts.", keywords: "bitcoin coinbase binance 2086 3916", needs: "crypto" },
    ],
  },
  {
    view: "budget",
    label: "Budget",
    icon: "budget",
    question: "D'où vient ton argent et où il va.",
    subs: [
      { tab: "flux", label: "Vue d'ensemble", question: "Ce qui rentre, ce qui sort, et ce que tu épargnes chaque mois.", keywords: "revenus dépenses épargne budget prévu" },
      { tab: "operations", label: "Opérations", question: "Toutes tes opérations bancaires, à rechercher et à classer.", keywords: "transactions classer catégories" },
      { tab: "salaire", label: "Salaire, factures et impôts", question: "Ton salaire ou tes factures d'indépendant, ce qu'il te reste et ton impôt.", keywords: "salaire bulletin paie avis impôt tmi facture indépendant micro-entreprise auto-entrepreneur urssaf tva client" },
      { tab: "passifs", label: "Revenus passifs", question: "Ce que ton patrimoine te rapporte sans travailler : intérêts, loyers et dividendes.", keywords: "intérêts livret quinzaine loyers dividendes coupons rente fire indépendance" },
      { tab: "commun", label: "Compte commun", question: "Combien chacun doit verser sur le compte commun ce mois-ci.", keywords: "virement couple", needs: "joint" },
    ],
  },
  {
    view: "objectifs",
    label: "Objectifs",
    icon: "objectifs",
    question: "Ce que ton épargne te permettra demain.",
    subs: [
      { tab: "plan", label: "Mon plan d'épargne", question: "Tes projets, dans quel ordre épargner, et quand tu pourrais vivre de ton patrimoine.", keywords: "fire indépendance financière projet projets voyage voiture apport travaux mariage objectif épargne" },
      { tab: "projections", label: "Projections", question: "Ce que deviendrait ton patrimoine selon différents scénarios.", keywords: "scénarios simulation avenir" },
      { tab: "retraite", label: "Ma retraite", question: "Ce que tu toucheras de ta retraite obligatoire, et à quel âge.", keywords: "pension trimestres relevé de carrière info-retraite agirc arrco âge de départ taux plein" },
      { tab: "plafonds", label: "Plafonds et échéances", question: "Ce que tu peux encore verser, et quand tes placements deviennent avantageux.", keywords: "livret pea per 8 ans 5 ans" },
    ],
  },
  {
    view: "famille",
    label: "Famille",
    icon: "famille",
    question: "Ton foyer, et ce que tes proches recevront.",
    subs: [
      { tab: "foyer", label: "Mon foyer", question: "Les personnes de ton foyer et la part de chacun.", keywords: "personnes conjoint enfants titulaires" },
      { tab: "assurances", label: "Assurances vie", question: "Qui reçoit tes contrats d'assurance vie et de PER, et avec quels impôts.", keywords: "clause bénéficiaire décès", needs: "contrat" },
      { tab: "donations", label: "Donations", question: "Ce que tu peux donner sans droits, et les donations déjà faites.", keywords: "donner abattement transmission", needs: "famille" },
      { tab: "succession", label: "Succession", question: "Ce que chacun recevrait, et les droits à payer.", keywords: "héritage héritiers droits", needs: "famille" },
      { tab: "dossier", label: "Dossier pour mes proches", question: "Ce que tes proches doivent trouver si tu n'es plus là : comptes, contrats, contacts, consignes et documents.", keywords: "coffre documents papiers testament notaire décès obsèques contacts consignes urgence imprimer" },
    ],
  },
];

export const SETTINGS: Section = {
  view: "reglages",
  label: "Réglages",
  icon: "reglages",
  question: "Ce qu'on configure une fois.",
  subs: [
    { tab: "sources", label: "Sources et connexions", question: "Tes banques, Coinbase et Binance, et l'historique de chaque compte.", keywords: "banque connexion synchronisation" },
    { tab: "categories", label: "Règles de classement", question: "Les règles qui classent tes opérations automatiquement.", keywords: "catégories règles classement libellé" },
    { tab: "hypotheses", label: "Hypothèses", question: "Les taux utilisés par les calculs : inflation, rendements, retrait.", keywords: "inflation rendement taux" },
    { tab: "securite", label: "Sauvegarde et sécurité", question: "Une copie chiffrée de tes données, et ton mot de passe.", keywords: "backup mot de passe" },
    { tab: "rappels", label: "Rappels et arrière-plan", question: "Les échéances qu'on te rappelle, et la synchro quand la fenêtre est fermée.", keywords: "notification rappel barre système démarrage synchronisation automatique" },
    { tab: "apparence", label: "Apparence et menu", question: "Le thème, et les pages affichées dans le menu.", keywords: "thème sombre clair menu" },
  ],
};

export const IMPORT_PAGE = {
  label: "Importer des relevés",
  question: "Dépose tes relevés : Thunes les lit et te montre tout avant d'enregistrer.",
};

const ALL = [...SECTIONS, SETTINGS];

export function sectionOf(view: View): Section | null {
  return ALL.find((s) => s.view === view) ?? null;
}

export function subOf(view: View, tab: Tab | null): SubPage | null {
  return sectionOf(view)?.subs.find((s) => s.tab === tab) ?? null;
}

/** Titre, question et fil d'Ariane d'une page. */
export function pageInfo(view: View, tab: Tab | null): { title: string; question: string; crumbs: string[] } {
  if (view === "import") return { title: IMPORT_PAGE.label, question: IMPORT_PAGE.question, crumbs: [] };
  const s = sectionOf(view);
  const sub = subOf(view, tab);
  if (!s) return { title: "", question: "", crumbs: [] };
  if (!sub) return { title: s.label, question: s.question, crumbs: [] };
  return { title: sub.label, question: sub.question, crumbs: [s.label] };
}

/** Chemin d'une page tel que le menu l'affiche : « Famille › Mon foyer ». À utiliser dans les messages. */
export function pagePath(view: View, tab: Tab | null = null): string {
  const s = sectionOf(view);
  if (!s) return view === "import" ? IMPORT_PAGE.label : "";
  const sub = subOf(view, tab);
  return sub ? `${s.label} › ${sub.label}` : s.label;
}

// ---- Menu adapté au foyer ----

/** Ce que le foyer possède : sert à masquer les pages qui ne le concernent pas. */
export interface Household {
  immobilier: boolean;
  crypto: boolean;
  joint: boolean;
  contrat: boolean;
  famille: boolean;
}

/** Pages du menu ; la page affichée y reste toujours, même masquée (arrivée par Ctrl+K ou une passerelle). */
export function visibleSubs(section: Section, h: Household | null, showAll: boolean, current: Tab | null = null): SubPage[] {
  if (showAll || !h) return section.subs;
  return section.subs.filter((s) => !s.needs || h[s.needs] || s.tab === current);
}

/** Pages masquées (pour « Afficher les n pages masquées »). */
export function hiddenCount(h: Household | null, showAll: boolean): number {
  if (showAll || !h) return 0;
  return SECTIONS.reduce((n, s) => n + s.subs.length - visibleSubs(s, h, false).length, 0);
}
