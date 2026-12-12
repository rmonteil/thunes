// The couple's status and the surviving spouse's options: the single label table
// (person sheet, welcome, life insurance, transmission overview).
import type { SpouseOption, Union } from "./api";

/** Full wording, as in the person sheet's list. */
export const UNION_LABELS: Record<Union, string> = {
  marie_communaute: "Mariés sans contrat de mariage (communauté légale)",
  marie_separation: "Mariés avec séparation de biens",
  marie_participation: "Mariés avec participation aux acquêts",
  marie_communaute_universelle: "Mariés en communauté universelle",
  marie_communaute_universelle_integrale: "Mariés en communauté universelle, avec attribution intégrale au survivant",
  pacse: "Pacsés",
  concubin: "En union libre (concubinage)",
};

/** Short wording, inside a sentence ("Couple : mariés (séparation de biens)"). */
export const UNION_SHORT: Record<Union, string> = {
  marie_communaute: "mariés sans contrat",
  marie_separation: "mariés (séparation de biens)",
  marie_participation: "mariés (participation aux acquêts)",
  marie_communaute_universelle: "mariés (communauté universelle)",
  marie_communaute_universelle_integrale: "mariés (communauté universelle, attribution intégrale)",
  pacse: "pacsés",
  concubin: "en concubinage",
};

/** What the status changes, under the list (one or two sentences). */
export const UNION_HELP: Record<Union | "", string> = {
  marie_communaute:
    "Le régime de tous ceux qui se marient sans contrat. Ce que vous achetez pendant le mariage est à vous deux, moitié chacun ; ce que l'un possédait avant le mariage ou reçoit par donation ou héritage reste à lui (coche « Bien propre » sur la fiche du compte). Le conjoint hérite sans droits et choisit entre l'usufruit de tout et 1/4 en pleine propriété.",
  marie_separation:
    "Chacun garde ses biens : seule la part de celui qui décède entre dans sa succession. Le conjoint hérite sans droits.",
  marie_participation:
    "Pendant le mariage, comme une séparation de biens. Au décès, celui qui s'est le moins enrichi reçoit une créance pour équilibrer : le notaire la calcule, Thunes ne la chiffre pas.",
  marie_communaute_universelle:
    "Tous vos biens sont communs, même ceux d'avant le mariage ou reçus en héritage : au décès, la moitié de tout entre dans la succession.",
  marie_communaute_universelle_integrale:
    "Au premier décès, le survivant reçoit tout par le contrat de mariage, sans succession ni droits. Les enfants ne reçoivent rien avant le second décès, et n'ont alors qu'un seul abattement de 100 000 € chacun au lieu de deux.",
  pacse:
    "Ton partenaire reçoit l'assurance vie sans droits, mais n'hérite de rien sans testament. Avec un testament, il hérite sans droits.",
  concubin:
    "Ton concubin n'hérite pas sans testament, paie 60 % de droits sur ce qu'un testament lui donne, et des droits sur l'assurance vie au-delà de 152 500 € (versements avant 70 ans).",
  "": "Précise-le : cela change le calcul de la transmission.",
};

/** Married couples (all regimes). */
export const isMarried = (u: Union | null | undefined) => !!u && u !== "pacse" && u !== "concubin";
/** Regimes where the couple's assets are pooled (co-subscription possible). */
export const isCommunity = (u: Union | null | undefined) =>
  u === "marie_communaute" || u === "marie_communaute_universelle" || u === "marie_communaute_universelle_integrale";

/** The spouse's options, as a short name and what the children get. */
export const SPOUSE_OPTIONS: Record<SpouseOption, { label: string; detail: string }> = {
  usufruit: {
    label: "L'usufruit de tout",
    detail: "Le conjoint garde l'usage et les revenus de tout ; les enfants reçoivent la nue-propriété et récupèrent tout à son décès, sans droits.",
  },
  quart: {
    label: "1/4 en pleine propriété",
    detail: "Le conjoint reçoit un quart à lui ; les enfants se partagent les trois quarts tout de suite.",
  },
  quotite: {
    label: "La quotité disponible en pleine propriété",
    detail: "Le conjoint reçoit la plus grande part libre : la moitié avec 1 enfant, un tiers avec 2, un quart avec 3 ou plus.",
  },
  quart_usufruit: {
    label: "1/4 en pleine propriété et 3/4 en usufruit",
    detail: "Le conjoint reçoit un quart à lui et l'usage du reste ; les enfants reçoivent la nue-propriété des trois quarts.",
  },
};
