// App map: each page has a single place, a title and the question
// it answers. The menu, the breadcrumb, the palette (Ctrl+K) and
// the home screen all read this catalog: a page is described only here.
import type { Tab, View } from "./nav.svelte";

export type IconName = "home" | "patrimoine" | "budget" | "revenus" | "objectifs" | "famille" | "reglages" | "import" | "lock" | "plus" | "back" | "sync" | "search" | "eye" | "eye-off" | "assistant" | "menu" | "close" | "history" | "edit" | "trash" | "phone" | "computer";

export interface SubPage {
  tab: Tab;
  label: string;
  /** One sentence, under the title: the question the page answers. */
  question: string;
  /** Extra keywords for the palette. */
  keywords?: string;
  /** When to hide the page in a household that has no use for it ("menu adapté" / tailored menu track). */
  needs?: Need;
}

export interface Section {
  view: View;
  label: string;
  icon: IconName;
  question: string;
  subs: SubPage[];
}

/** What a household must have for a page to be useful to it. */
export type Need = "immobilier" | "crypto" | "joint" | "contrat" | "famille" | "transmission" | "salarie" | "independant";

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
      { tab: "comptes", label: "Mes comptes", question: "Tous tes comptes et placements, avec leurs frais, leur rendement et ce que tu peux encore y verser.", keywords: "placements frais rendement tri banques plafonds échéances livret pea 8 ans 5 ans" },
      { tab: "immobilier", label: "Immobilier et crédits", question: "Tes biens, ce qu'ils valent et ce qu'il reste à rembourser.", keywords: "bien maison appartement prêt emprunt", needs: "immobilier" },
      { tab: "crypto", label: "Mes cryptos", question: "Combien valent tes cryptos, et ce que tu dois déclarer aux impôts.", keywords: "bitcoin coinbase binance 2086 3916", needs: "crypto" },
    ],
  },
  {
    view: "budget",
    label: "Budget",
    icon: "budget",
    question: "Ce qui rentre, ce qui sort, et où va ton argent.",
    subs: [
      { tab: "flux", label: "Vue d'ensemble", question: "Ce qui rentre, ce qui sort, et ce que tu épargnes chaque mois.", keywords: "revenus dépenses épargne budget prévu solde prévu découvert" },
      { tab: "bilan", label: "Bilan du mois", question: "Ce qui a bougé le mois dernier : patrimoine, dépenses, revenus et épargne, et ce qui sort de l'habitude.", keywords: "récap récapitulatif mensuel résumé mois dernier dépenses inhabituelles comparaison mois précédent évolution" },
      { tab: "operations", label: "Opérations", question: "Toutes tes opérations bancaires, à rechercher et à classer.", keywords: "transactions classer catégories à revoir règles de classement règle automatique libellé" },
      { tab: "permanentes", label: "Opérations permanentes", question: "Ce qui revient à date fixe : loyer, salaire, abonnements, assurances, impôts.", keywords: "prélèvements virements permanents abonnements échéances échéancier mensuel trimestriel annuel taxe foncière assurance récurrent solde à venir" },
      { tab: "commun", label: "Compte commun", question: "Combien chacun doit verser sur le compte commun ce mois-ci.", keywords: "virement couple", needs: "joint" },
    ],
  },
  {
    view: "revenus",
    label: "Revenus et impôt",
    icon: "revenus",
    question: "Ce que tu gagnes, ce que ton patrimoine te rapporte, et ton impôt.",
    subs: [
      { tab: "impot", label: "Mon impôt", question: "Ta tranche d'imposition, ton avis d'impôt, ton plafond PER et les cases à ne pas oublier dans ta déclaration.", keywords: "impôt avis tmi tranche parts plafond per déduction prélèvement à la source déclaration de revenus cases 2042 oubli réduction crédit d'impôt frais réels dons emploi à domicile 3916" },
      { tab: "salaire", label: "Salaire", question: "Tes bulletins de paie, ce qu'il te reste chaque mois et ton épargne salariale.", keywords: "salaire bulletin paie net employeur intéressement participation abondement pee", needs: "salarie" },
      { tab: "factures", label: "Factures", question: "Tes factures d'indépendant, l'URSSAF et les seuils de la micro-entreprise.", keywords: "facture indépendant micro-entreprise auto-entrepreneur urssaf tva client chiffre d'affaires", needs: "independant" },
      { tab: "patrimoine", label: "Revenus du patrimoine", question: "Ce que ton patrimoine te rapporte sans travailler : intérêts, loyers et dividendes.", keywords: "revenus passifs intérêts livret quinzaine loyers dividendes coupons rente fire indépendance" },
    ],
  },
  {
    view: "objectifs",
    label: "Objectifs",
    icon: "objectifs",
    question: "Ce que ton épargne te permettra demain.",
    subs: [
      { tab: "plan", label: "Mon plan d'épargne", question: "Tes projets, dans quel ordre épargner, et quand tu pourrais vivre de ton patrimoine.", keywords: "mes projets enveloppes dépenses qui reviennent trajectoire fire indépendance financière projet projets voyage voiture apport travaux mariage objectif épargne précaution matelas taux de retrait règle des 4 % hypothèses dépenses visées" },
      { tab: "projections", label: "Projections", question: "Ce que deviendrait ton patrimoine selon différents scénarios.", keywords: "scénarios simulation avenir inflation rendement volatilité hypothèses comparer variante" },
      { tab: "retraite", label: "Ma retraite", question: "Ce que tu toucheras de ta retraite obligatoire et à quel âge, ou ta pension si tu la touches déjà.", keywords: "pension retraité trimestres relevé de carrière info-retraite agirc arrco âge de départ taux plein" },
    ],
  },
  {
    view: "famille",
    label: "Famille",
    icon: "famille",
    question: "Ton foyer, et ce que tes proches recevront.",
    subs: [
      { tab: "foyer", label: "Mon foyer", question: "Ton foyer et la part de chacun, puis tes proches hors foyer.", keywords: "personnes conjoint enfants titulaires proches parents hors foyer" },
      { tab: "transmission", label: "Transmission", question: "Ce que chacun recevrait, ce que tu peux donner sans droits, et qui reçoit tes assurances vie.", keywords: "succession héritage héritiers droits donation donner abattement assurance vie clause bénéficiaire décès", needs: "transmission" },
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
    { tab: "sources", label: "Sources et connexions", question: "Tes banques, Coinbase et Binance, et l'historique de chaque compte.", keywords: "banque connexion synchronisation établissement" },
    { tab: "categories", label: "Mes catégories", question: "Tes catégories à toi (cantine, ménage, club de foot…), rangées dans celles de Thunes.", keywords: "catégories personnalisées sous-catégorie créer" },
    { tab: "securite", label: "Sauvegarde et sécurité", question: "Une copie chiffrée de tes données, ton mot de passe, et tes autres appareils.", keywords: "backup mot de passe synchroniser appareils téléphone mobile android ordinateur google drive dropbox onedrive nextcloud syncthing" },
    { tab: "preferences", label: "Préférences", question: "Ce qui te concerne, l'affichage, les rappels et les mises à jour.", keywords: "ce qui me concerne usages onboarding assistant ia intelligence artificielle claude chatgpt thème sombre clair mode discret masquer montants menu taille du texte police zoom notification rappel barre système démarrage synchronisation automatique mise à jour nouvelle version" },
  ],
};

export const IMPORT_PAGE = {
  label: "Importer des relevés",
  question: "Dépose tes relevés : Thunes les lit et te montre tout avant d'enregistrer.",
};

/** Local, optional AI assistant: a separate page, like the import. */
export const ASSISTANT_PAGE = {
  label: "Assistant IA",
  question: "Choisis qui répond à tes questions sur tes finances : Claude, ChatGPT ou une IA de ton ordinateur.",
};

const ALL = [...SECTIONS, SETTINGS];

export function sectionOf(view: View): Section | null {
  return ALL.find((s) => s.view === view) ?? null;
}

export function subOf(view: View, tab: Tab | null): SubPage | null {
  return sectionOf(view)?.subs.find((s) => s.tab === tab) ?? null;
}

/** A page's title, question and breadcrumb. */
export function pageInfo(view: View, tab: Tab | null): { title: string; question: string; crumbs: string[] } {
  if (view === "import") return { title: IMPORT_PAGE.label, question: IMPORT_PAGE.question, crumbs: [] };
  if (view === "assistant") return { title: ASSISTANT_PAGE.label, question: ASSISTANT_PAGE.question, crumbs: [] };
  const s = sectionOf(view);
  const sub = subOf(view, tab);
  if (!s) return { title: "", question: "", crumbs: [] };
  if (!sub) return { title: s.label, question: s.question, crumbs: [] };
  return { title: sub.label, question: sub.question, crumbs: [s.label] };
}

/** A page's path as the menu displays it: "Famille › Mon foyer". To be used in messages. */
export function pagePath(view: View, tab: Tab | null = null): string {
  const s = sectionOf(view);
  if (!s) return view === "import" ? IMPORT_PAGE.label : view === "assistant" ? ASSISTANT_PAGE.label : "";
  const sub = subOf(view, tab);
  return sub ? `${s.label} › ${sub.label}` : s.label;
}

// ---- Menu tailored to the household ----

/** What the household owns: used to hide pages that don't apply to it. */
export interface Household {
  immobilier: boolean;
  crypto: boolean;
  joint: boolean;
  contrat: boolean;
  famille: boolean;
  /** Absent = shown (before "Ce qui te concerne"). */
  salarie?: boolean;
  independant?: boolean;
}

/** Menu pages; the displayed page always stays, even if hidden (reached via Ctrl+K or a link). */
export function visibleSubs(section: Section, h: Household | null, showAll: boolean, current: Tab | null = null): SubPage[] {
  if (showAll || !h) return section.subs;
  return section.subs.filter((s) => !s.needs || hasNeed(h, s.needs) || s.tab === current);
}

function hasNeed(h: Household, n: Need): boolean {
  if (n === "transmission") return h.famille || h.contrat;
  if (n === "salarie" || n === "independant") return h[n] ?? true;
  return h[n];
}

/** Hidden pages (for "Afficher les n pages masquées"). */
export function hiddenCount(h: Household | null, showAll: boolean): number {
  if (showAll || !h) return 0;
  return SECTIONS.reduce((n, s) => n + s.subs.length - visibleSubs(s, h, false).length, 0);
}
