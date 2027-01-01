import type { AccountKind, FeeEstimate } from "./api";
import { findInstitution } from "./institutions";
import type { SourceId } from "./sources";
import { shortcut } from "./platform";

/**
 * Single catalog of input help: every field of the app has its entry here,
 * with a worked numeric example and, when useful, where to find the information.
 */
export interface HelpEntry {
  title?: string;
  text: string;
  /** Rare cases and limits, folded under « Cas particuliers »: the bubble stays short. */
  more?: string;
  example?: string;
  where?: string;
  /** Official sources of the quoted figures (single `sources.ts` table), displayed as links. */
  source?: SourceId | SourceId[];
}
export interface HelpCtx {
  kind?: AccountKind;
  institution?: string;
  /** Fees used by the engine for this account (`api.feeEstimate` / `api.typicalFee`). */
  fee?: FeeEstimate | null;
}

const MARKET: AccountKind[] = ["pea", "pea_pme", "cto"];
const INSURANCE: AccountKind[] = ["assurance_vie", "per"];
const SAVINGS: AccountKind[] = ["livret_a", "ldds", "lep", "livret_jeune", "pel", "cel", "autre_livret", "compte_courant"];

function accountValue(ctx: HelpCtx): HelpEntry {
  const k = ctx.kind;
  if (k && MARKET.includes(k))
    return {
      title: "Valeur du compte",
      text: "La valeur totale du compte (l'encours) à cette date : tes titres (actions, ETF) plus les espèces non investies qui dorment dessus. Pour une date passée dont tu ignores la valeur, note plutôt un versement : Thunes l'estimera.",
      example: "8 420 € de titres + 580 € d'espèces : saisis 9 000 €.",
      where: "Le montant « valorisation » ou « total du portefeuille » de ta banque inclut déjà les espèces. Ne prends pas la seule ligne « titres ».",
    };
  if (k && INSURANCE.includes(k))
    return {
      title: "Valeur du contrat",
      text: "L'épargne atteinte (encours) du contrat : fonds euros + unités de compte, plus-values comprises, avant impôt.",
      example: "Fonds euros 12 000 € + unités de compte 6 500 € : saisis 18 500 €.",
      where: "Sur l'espace client de l'assureur (« épargne atteinte », « encours », « valeur de rachat ») ou sur le relevé annuel.",
    };
  if (k === "crypto")
    return {
      title: "Valeur en euros",
      text: "La valeur de tous tes cryptos convertie en euros au cours du jour. Si le compte est relié (Coinbase, Binance) ou son historique importé, elle se met à jour toute seule.",
      example: "0,05 BTC à 80 000 € + 1 ETH à 3 000 € : saisis 7 000 €.",
    };
  if (k === "epargne_salariale")
    return {
      title: "Valeur de l'épargne salariale",
      text: "Le total de tous tes fonds (PEE, intéressement, participation), disponibles ou bloqués. Le PERCO/PERECO se saisit plutôt comme un PER. Bloqué 5 ans, sauf cas de déblocage (résidence principale, mariage ou pacs, 3e enfant ; tout enfant pour la participation…).",
      source: "employee_savings",
      example: "6 200 € disponibles + 3 800 € bloqués : saisis 10 000 €.",
      where: "Sur le site de ton teneur de compte (Amundi, Natixis Interépargne, Esalia…), rubrique « Mon épargne ».",
    };
  if (k === "credit")
    return {
      title: "Capital restant dû",
      text: "Ce qu'il te reste à rembourser en capital, sans les intérêts futurs. Saisis-le en positif : Thunes le déduit de ton patrimoine.",
      example: "Prêt de 15 000 €, 5 000 € déjà remboursés : saisis 10 000 €.",
      where: "Sur le tableau d'amortissement ou dans l'espace « crédits » de ta banque.",
    };
  if (k === "scpi")
    return {
      title: "Valeur des parts",
      text: "Nombre de parts × prix de retrait (ou valeur de reconstitution si tu n'as rien d'autre).",
      example: "40 parts × 190 € de prix de retrait : saisis 7 600 €.",
      where: "Les revenus versés sont des revenus fonciers : ta tranche plus 17,2 % de prélèvements sociaux, à déclarer d'après le relevé annuel de la société de gestion. Ils comptent dans Revenus du patrimoine quand l'opération contient « SCPI » ou est classée « Dividendes ».",
      source: "property_capital_gains",
    };
  if (k === "metaux")
    return { source: ["metaux", "property_capital_gains"], text: "Le prix auquel tu pourrais revendre aujourd'hui (cours de rachat), pas le prix d'achat.", example: "2 napoléons au cours de rachat du jour (par exemple 650 € pièce) : saisis 1 300 €.", where: "À la revente : taxe de 11,5 % du prix, ou 36,2 % de la plus-value avec un abattement de 5 % par an au-delà de 2 ans (exonération après 22 ans). Ce second choix demande une facture ou un acte à ton nom, avec la date et le prix : sans cette preuve, la taxe de 11,5 % est due même si tu vends à perte. Bijoux et objets d'art : taxe de 6,5 %, au-delà de 5 000 € par vente." };
  if (k && SAVINGS.includes(k))
    return { title: "Solde", text: "Le solde affiché par ta banque aujourd'hui.", example: "Livret A : 12 480,35 €." };
  return { title: "Valeur actuelle", text: "Ce que vaut ce placement aujourd'hui si tu le revendais.", example: "12 345,67" };
}

function accountInvested(ctx: HelpCtx): HelpEntry {
  const inst = ctx.institution ? findInstitution(ctx.institution) : null;
  const where =
    inst?.investedWhere ??
    (ctx.kind === "crypto"
      ? "Sur ta plateforme, additionne tes achats et dépôts en euros, moins tes ventes et retraits."
      : "Sur le relevé annuel, ligne « cumul des versements » ou « versements bruts ».");
  return {
    title: "Total versé (depuis l'ouverture)",
    text: "Le cumul de TOUS tes versements depuis l'ouverture jusqu'à cette date, moins ce que tu as retiré. Ce n'est pas le versement du jour : il ne fait que grimper au fil des versements. Il sert à séparer ton argent de tes gains. Pour noter un seul versement, choisis plutôt « J'ai fait un versement » : Thunes fait l'addition.",
    example: "1 000 € versés en janvier puis 500 € en mars : la ligne de mars a un total versé de 1 500 €.",
    where,
  };
}

function accountFee(ctx: HelpCtx): HelpEntry {
  const f = ctx.fee && ctx.fee.source !== "saisi" ? ctx.fee : null;
  const rate = f ? `${(f.rate * 100).toLocaleString("fr-FR", { maximumFractionDigits: 2 })} %` : "";
  return {
    title: "Frais annuels",
    text: "Ce que le placement te coûte chaque année, en % de sa valeur : frais de gestion du contrat ou droits de garde, plus les frais des fonds (ETF, OPCVM). Pas les frais d'entrée payés une seule fois. Laisse vide : Thunes prend tes frais réels s'il les connaît (lignes du compte), sinon les frais habituels de l'établissement, sinon la moyenne du marché. C'est ce même chiffre qui sert partout (Mes comptes, projections, coût sur 20 ans).",
    example: f
      ? `Sans saisie, Thunes retient ${rate} (${f.label}).${f.note ? " " + f.note : ""}`
      : "Assurance vie en ligne à 0,6 % + ETF à 0,2 % : saisis 0,8.",
    where: "Dans le document d'informations clés (DIC) ou le relevé annuel de frais, envoyé chaque année.",
  };
}

export const STATIC = {
  "position.isin": {
    title: "Titre (nom ou code ISIN)",
    text: "Tape le nom du fonds ou de l'action, son mnémonique (CW8, WPEA…) ou son code ISIN : 2 lettres puis 10 chiffres ou lettres. Thunes vérifie le code et retrouve le cours tout seul.",
    example: "Amundi PEA Monde : FR001400U5Q4.",
    where: "Dans ta banque, page « Portefeuille » ou « Positions » du PEA, ou sur un avis d'opéré (« Code ISIN »).",
  },
  "position.quantity": {
    title: "Quantité",
    text: "Le nombre de parts ou d'actions que tu détiens aujourd'hui sur ce compte, pas le nombre acheté la dernière fois.",
    example: "Tu as acheté 10 parts puis 5 : saisis 15.",
    where: "Colonne « Quantité » ou « Nombre » du portefeuille dans ta banque.",
  },
  "position.price": {
    title: "Cours du jour",
    text: "Le prix d'une part aujourd'hui. Thunes le récupère tout seul chaque jour quand le titre est connu ; ne le saisis que s'il manque (fonds peu courant, titre non coté).",
    example: "Un ETF MSCI World à 112,40 € la part.",
    where: "Colonne « Cours » ou « Dernier cours » du portefeuille dans ta banque.",
  },
  "position.gain": {
    title: "Gain sur tes titres actuels",
    text: "Valeur des titres que tu détiens aujourd'hui moins ce qu'ils t'ont coûté (quantité × PRU). Il ne compte ni les espèces du compte, ni les titres déjà vendus. La plus-value du compte, plus haut sur la fiche, compare la valeur totale du compte à tout ce que tu y as versé : les deux chiffres diffèrent dès que tu as vendu des titres, reçu des dividendes ou laissé des espèces.",
    example: "Titres achetés 30 000 €, valant 36 000 € : gain de 6 000 €. Avec 1 500 € de gains déjà encaissés sur des titres vendus, la plus-value du compte est de 7 500 €.",
  },
  "position.realized": {
    title: "Plus-values des titres vendus",
    text: "Pour chaque vente : ce que tu as reçu, frais déduits, moins le prix d'achat moyen des parts vendues, frais d'achat compris (prix moyen pondéré). Une vente partielle ne change pas le prix moyen des parts qui restent. Sur un compte-titres, ces gains se déclarent l'année suivante (case 3VG, ou 3VH pour une perte) ; une perte s'impute sur les gains de la même année puis des 10 années suivantes. Dans un PEA, rien à déclarer tant que tu ne retires pas d'argent.",
    example: "100 parts achetées 95 € et 200 parts à 110 € : prix moyen 105 €. 150 parts vendues 18 000 € nets : gain de 18 000 − 15 750 = 2 250 €.",
    where: "Ta banque française calcule ces gains sur l'imprimé fiscal unique (IFU) et ils sont préremplis ; une banque étrangère non : formulaire 2074. Thunes calcule un prix moyen par compte, comme le fait chaque banque : si tu as le même titre sur deux comptes-titres, le prix moyen sur l'ensemble peut donner un autre gain, et Thunes le signale sous la vente. Il ne compte ni les moins-values des années passées, ni les divisions d'actions, ni les abattements des titres achetés avant 2018 : à vérifier si tu es concerné.",
    source: ["securities_gains", "securities_sale"],
  },
  "position.pru": {
    title: "Prix d'achat moyen (PRU)",
    text: "Ce que t'a coûté une part en moyenne, frais d'achat compris. Il sert à calculer ta plus-value. Facultatif.",
    example: "10 parts à 50 € + 5 parts à 56 €, 2 € de frais : (500 + 280 + 2) ÷ 15 = 52,13 €.",
    where: "Colonne « PRU » ou « Prix de revient » du portefeuille dans ta banque.",
  },
  "position.cash": {
    title: "Espèces",
    text: "L'argent versé sur le compte mais pas encore investi. Il s'ajoute à la valeur des titres.",
    example: "Tu as versé 500 € et acheté pour 420 € : 80 € d'espèces.",
    where: "Ligne « Espèces » ou « Solde espèces » du PEA ou du compte-titres.",
  },
  "position.lines": {
    title: "Portefeuille",
    text: "Note tes titres (ETF, actions) et leur quantité : la valeur du compte suit alors les cours de la bourse chaque jour, et tu vois où ton argent est placé (pays, secteurs) et les frais de tes fonds. Clique sur une ligne pour changer sa quantité, son prix de revient ou son cours. Une valeur saisie à la main pour aujourd'hui reste prioritaire sur les cours.",
    example: "15 parts d'un ETF MSCI World à 5,62 € : la ligne vaut 84,30 €, et suit le cours tous les jours.",
    where: "Tu peux aussi déposer tes avis d'opéré BoursoBank ou un fichier de positions sur cette section.",
  },
  "position.import": {
    title: "Importer depuis ta banque",
    text: "Dépose tes avis d'opéré (un PDF par achat ou vente) et tes relevés de coupons BoursoBank : Thunes en tire les quantités, le prix de revient et les dividendes. Un fichier CSV de positions (ISIN, quantité, PRU) marche aussi, quelle que soit la banque. Tu vérifies tout avant l'enregistrement.",
    where: "BoursoBank : Mes documents › Avis d'opéré et Relevés de coupons. Plusieurs fichiers d'un coup, c'est possible.",
  },
  "security.index": {
    title: "Indice suivi",
    text: "Un ETF copie un indice : sa répartition par pays et par secteur est celle de l'indice. Choisis-le pour un fonds que Thunes ne connaît pas.",
    example: "Un ETF « MSCI World » : 70 % d'actions américaines environ.",
    where: "Dans le nom du fonds ou sur sa fiche (document d'informations clés).",
  },
  "security.ter": {
    title: "Frais courants du fonds",
    text: "Les frais prélevés chaque année par le fonds lui-même, en plus des frais de ton courtier. Ils sont déjà déduits du cours.",
    example: "0,20 % sur 10 000 € : 20 € par an.",
    where: "Document d'informations clés (DIC) du fonds, ligne « Frais courants » ou « TER ».",
  },
  couple: {
    source: ["assurance_vie", "inheritance_tax"],
    title: "Situation du couple",
    text: "Elle change la transmission : un époux ou un partenaire de PACS reçoit l'assurance vie sans droits, un concubin non. Sans testament, seul un conjoint marié hérite.",
    where: "Livret de famille ou contrat de mariage. Sans contrat de mariage : communauté légale.",
  },
  "life.coinsured": {
    title: "Contrat co-souscrit",
    text: "Un contrat ouvert à deux, en général par des époux mariés en communauté : les deux sont assurés.",
    where: "Sur les conditions particulières : deux noms à « Souscripteur / Assuré ».",
  },
  "life.unwind": {
    title: "Quand le capital est versé",
    text: "Au premier des deux décès, ou seulement au second : le survivant garde alors le contrat et peut continuer à s'en servir.",
    where: "Conditions particulières, rubrique « dénouement ».",
  },
  "life.siblingExempt": {
    source: "inheritance_tax",
    title: "Frère ou sœur exonéré",
    text: "Aucun droit si, au jour du décès, ton frère ou ta sœur : 1) est célibataire, veuf, divorcé ou séparé ; 2) a plus de 50 ans ou une infirmité qui l'empêche de travailler ; 3) a vécu avec toi les 5 années précédentes.",
    example: "Ta sœur de 62 ans, veuve, qui habite chez toi depuis 2018.",
  },
  "life.represented": {
    title: "Vivant ou représenté",
    text: "Si ta clause dit « vivants ou représentés » et que ce bénéficiaire meurt avant toi, ses enfants reçoivent sa part. Sans ces mots, elle va aux autres bénéficiaires du même rang. Il faut avoir indiqué « enfant de » dans la fiche de ses enfants.",
    example: "Deux enfants à 50 % : si ta fille décède avant toi, ses deux enfants reçoivent 25 % chacun.",
    where: "Dans le texte de la clause, chez l'assureur.",
  },
  "life.charity": {
    source: "inheritance_tax",
    title: "Organisme exonéré",
    text: "Association ou fondation reconnue d'utilité publique, fonds de dotation, État, commune ou établissement public : aucun droit. Une simple association qui délivre des reçus fiscaux n'est pas forcément exonérée.",
    example: "Fondation de France, Institut Pasteur.",
  },
  "life.disabled": {
    source: "inheritance_tax",
    title: "Bénéficiaire handicapé",
    text: "Une personne qui, à cause d'une infirmité, ne peut pas travailler ou suivre une scolarité normale : 159 325 € d'abattement en plus, sur les versements après 70 ans et la succession.",
    example: "Un enfant titulaire d'une carte d'invalidité.",
  },
  "life.uc": {
    source: "assurance_vie",
    title: "Part en unités de compte",
    text: "La part du contrat placée hors fonds euros (actions, ETF, SCPI…). Sur ses gains, les prélèvements sociaux (17,2 %) sont retenus au décès ; le fonds euros les paie chaque année. Rien n'est prélevé sur un PER versé au décès.",
    example: "Contrat de 50 000 € dont 20 000 € en unités de compte : saisis 40.",
    where: "Relevé annuel, « répartition par support ».",
  },
  "life.estate": {
    title: "Héritage hors assurance vie",
    text: "Tes comptes et biens hors assurance vie (ta part, usufruit exclu). Ils passent avant les versements après 70 ans dans le calcul des droits.",
  },
  "life.before70": {
    source: "assurance_vie",
    title: "Versé avant les 70 ans de l'assuré",
    text: "Le total des primes versées avant les 70 ans de l'assuré. Au décès, chaque bénéficiaire reçoit jusqu'à 152 500 € sans droits sur le capital qui en est issu (gains compris), tous contrats confondus, puis 20 % sur les 700 000 € suivants et 31,25 % au-delà. Laisse vide : Thunes le déduit des versements saisis sur le compte.",
    example: "40 000 € versés à 55 ans, devenus 60 000 € : deux enfants bénéficiaires reçoivent 30 000 € chacun sans droits.",
    where: "Relevé annuel du contrat, ligne « cumul des versements » ; ton assureur peut te donner la part versée avant 70 ans.",
  },
  "per.match": {
    source: "per",
    title: "Abondement sur le PER collectif",
    text: "Ce que ton employeur verse sur ton PER d'entreprise collectif (PERECO, ancien PERCO) est retiré de ton plafond de déduction de l'année : 10 % de tes revenus d'activité de l'année d'avant, moins cet abondement (et moins les cotisations d'un PER obligatoire d'entreprise). Thunes le déduit pour toi. Ton avis d'impôt donne le plafond exact.",
    example: "Plafond de 5 000 €, 1 200 € d'abondement sur le PERECO : 3 800 € de versements déductibles.",
  },
  "life.before1998": {
    source: "av_before_1998",
    title: "Versé avant le 13 octobre 1998",
    text: "Les primes versées avant le 13/10/1998 ne sont pas taxées au décès (sauf, sur un contrat ouvert à partir du 20/11/1991, celles versées après 70 ans). Un contrat ouvert avant le 20/11/1991 ne connaît pas la règle des 70 ans : tout ce qui a été versé depuis le 13/10/1998 relève de l'abattement de 152 500 € par bénéficiaire. Indique la date d'ouverture dans la fiche du compte.",
    example: "Contrat ouvert en 1988, 60 000 € versés avant 1998 sur 100 000 € : 60 % du capital passe sans aucune taxe.",
    where: "Relevé de situation ou historique des versements demandé à l'assureur.",
  },
  "life.after70": {
    source: "assurance_vie",
    title: "Versé après 70 ans",
    text: "Les primes versées après les 70 ans de l'assuré : 30 500 € d'abattement en tout, partagés entre les bénéficiaires taxables, puis droits de succession selon le lien de parenté. Les gains de ces versements sont exonérés. Sur un PER, c'est l'âge au décès qui compte : après 70 ans, tout le capital est taxé au-delà de 30 500 €, gains compris.",
    example: "50 000 € versés à 75 ans, devenus 65 000 € au décès : seuls 50 000 − 30 500 = 19 500 € sont taxables.",
    where: "Relevé annuel ou historique des versements du contrat (date de chaque versement).",
  },
  "gift.kinship": {
    source: "gift_tax",
    title: "Lien de parenté",
    text: "Il fixe l'abattement et le barème des droits. Abattements renouvelables tous les 15 ans : 100 000 € entre un parent et un enfant, 31 865 € d'un grand-parent à un petit-enfant, 15 932 € entre frères et sœurs, 7 967 € pour un neveu ou une nièce, 80 724 € entre époux ou partenaires de PACS.",
    example: "Tu donnes 120 000 € à ta fille : 100 000 € sans droits, les 20 000 € restants taxés à 5 à 20 %.",
  },
  "gift.form": {
    source: ["gift_exemptions", "cash_gifts_2027"],
    title: "Forme du don",
    text: "Donation-partage ou donation simple : chez le notaire. Don manuel (virement, chèque, titres) : à déclarer aux impôts sur impots.gouv.fr (formulaire 2735). Don familial de sommes d'argent à un majeur : 70 000 € de plus sans droits en 2027, à tout âge, puis 6 % (les autres années : 31 865 € et moins de 80 ans). Don pour un logement neuf ou des travaux de rénovation énergétique : seulement pour les dons versés du 15/02/2025 au 31/12/2026. Présent d'usage : cadeau d'anniversaire ou de mariage proportionné à tes revenus, sans déclaration.",
    example: "20 000 € virés à ton fils de 25 ans : don familial de sommes d'argent, déclaré dans le mois.",
  },
  "gift.object": {
    title: "Ce qui est donné",
    text: "Une somme d'argent ou des titres, ou un de tes comptes et biens. Choisir un compte ou un bien met à jour ses titulaires (case cochée) : le bénéficiaire en devient propriétaire, ou nu-propriétaire.",
    example: "La maison de famille donnée en nue-propriété à tes deux enfants.",
  },
  "gift.outside_share": {
    source: "civil_recall",
    title: "Hors part successorale",
    text: "Par défaut, une donation à un héritier est une avance sur sa part d'héritage : à ton décès, elle est ajoutée à la succession pour calculer les parts, et il reçoit d'autant moins (c'est le « rapport », quel que soit l'âge du don). Faite « hors part successorale » (mention dans l'acte), elle s'ajoute à sa part au lieu de s'y imputer, dans la limite de la quotité disponible (la moitié avec un enfant, un tiers avec deux, un quart avec trois ou plus). Une donation-partage et un présent d'usage ne sont jamais rapportés.",
    example: "Tu as donné 100 000 € à ta fille et laisses 300 000 € à tes deux enfants : chacun a droit à 200 000 €, ta fille reçoit 100 000 € et son frère 200 000 €.",
    where: "Dans l'acte de donation ou la déclaration de don manuel : la mention « hors part successorale » ou « par préciput ». Sans mention, c'est une avance.",
  },
  "gift.right": {
    source: "demembrement",
    title: "Droit transmis",
    text: "Pleine propriété : tout est donné. Nue-propriété : tu gardes l'usage du bien et ses revenus (l'usufruit) ; les droits ne portent que sur une partie de la valeur, d'autant plus petite que tu es jeune (60 % à 61-70 ans, 70 % à 71-80 ans). À ton décès, le bénéficiaire récupère la pleine propriété sans droits.",
    example: "Maison de 400 000 € donnée en nue-propriété à 65 ans : droits calculés sur 240 000 €.",
  },
  "proj.contribution_growth": {
    title: "Hausse annuelle des versements",
    text: "De combien tes versements mensuels augmentent chaque année, par exemple avec ton salaire. 0 % : le même montant jusqu'au bout.",
    example: "200 €/mois et 2 % par an : 244 €/mois dans 10 ans.",
  },
  "proj.usufruct_end": {
    title: "Décès supposé de l'usufruitier",
    text: "L'âge auquel Thunes suppose que l'usufruit s'éteint : ta nue-propriété devient alors pleine propriété, sans droits. Une hypothèse, pas une prévision : 87 ans est l'espérance de vie moyenne à 65 ans.",
  },
  "dossier.password": {
    title: "Mot de passe pour tes proches",
    text: "Il ouvre le fichier chiffré que tu leur remets. Il ne sert qu'à ce fichier : ce n'est pas le mot de passe de Thunes. Donne-le-leur autrement que le fichier (sur papier chez le notaire, de vive voix) ; perdu, personne ne peut ouvrir le fichier, pas même Thunes.",
    example: "Une phrase de 4 ou 5 mots : « marmotte-velo-cerise-1987 ».",
  },
  "dossier.hint": {
    title: "Indice",
    text: "Une phrase qui aide tes proches à retrouver le mot de passe sans le donner. Elle s'affiche avant l'ouverture du fichier : n'importe qui peut la lire.",
    example: "« Le nom de notre premier chien, puis l'année de la maison ».",
  },
  "dossier.contact": {
    title: "Contact",
    text: "Quelqu'un que tes proches devront joindre : notaire, banquier, assureur, comptable, une personne de confiance. Il apparaît dans le fichier chiffré et l'impression.",
    example: "Notaire : Me Durand, étude de la place, 04 78 00 00 00.",
  },
  "doc.kind": {
    title: "Sorte de document",
    text: "Elle range le document (contrat, relevé, acte, avis d'impôt…) et le place au bon endroit du dossier pour tes proches.",
  },
  "doc.account": {
    title: "Rattaché à",
    text: "Le document s'affiche dans la fiche de ce compte ou de ce bien. Sans compte : il est rangé dans tes papiers personnels.",
    example: "Les conditions générales de ton assurance vie, rattachées à ce contrat.",
  },
  "doc.dossier": {
    title: "Joindre au dossier pour mes proches",
    text: "Tes proches le trouveront dans le fichier chiffré et dans l'impression du dossier. Les autres documents restent seulement dans ton coffre.",
  },
  "account.name": { text: "Un nom qui te parle, pour reconnaître le compte dans les listes.", example: "« PEA Bourso », « Livret A de Léa », « AV Linxea »." },
  "account.kind": {
    text: "Le type d'enveloppe : il fixe la fiscalité, les plafonds et la façon dont Thunes projette ce placement.",
    example: "Un contrat chez un assureur → Assurance vie. Des actions hors PEA → Compte-titres. Un PERCO ou PERECO → PER.",
  },
  "account.currency": {
    text: "La devise dans laquelle la banque tient le compte. Les montants se saisissent et s'affichent dans cette devise, comme sur tes relevés ; ton patrimoine les compte en euros au taux de référence de la Banque centrale européenne (BCE), mis à jour chaque jour ouvré.",
    example: "Un compte Wise ou Revolut en dollars, un compte dans une banque suisse en francs, un compte-titres chez un courtier américain.",
    where: "Sur ton relevé ou dans l'application de la banque, à côté du solde (USD, CHF, GBP…).",
    source: "ecb_rates",
  },
  "account.institution": { text: "La banque, l'assureur ou la plateforme qui tient le compte. Commence à taper pour choisir dans la liste.", example: "BoursoBank, Crédit Agricole, Linxea, Coinbase…" },
  "account.held_abroad": {
    title: "Compte ou contrat à l'étranger",
    text: "Un compte ou une assurance vie tenus par un établissement hors de France se déclarent chaque année (formulaire 3916, ou 3916-bis pour les cryptos). Thunes le devine d'après le nom de l'établissement et la devise ; choisis Oui ou Non s'il se trompe.",
    where: "Le siège de l'établissement est écrit dans les conditions générales ou au bas des relevés.",
  },
  "account.opened": {
    source: ["assurance_vie", "pea_tax"],
    title: "Date d'ouverture",
    text: "Elle compte pour la fiscalité : 8 ans pour l'assurance vie, 5 ans pour le PEA. Pour une assurance vie, prends la date d'effet du contrat ; pour un PEA, la date du premier versement.",
    where: "Sur les conditions particulières du contrat ou le premier relevé.",
  },
  "account.interest_rate": {
    source: ["pel", "livret_a"],
    title: "Taux d'intérêt du livret",
    text: "Le taux annuel brut que ta banque applique. Il sert à estimer tes intérêts dans Revenus et impôt › Revenus du patrimoine. Le Livret A, le LDDS, le LEP et le CEL suivent les taux fixés par l'État : rien à saisir. Un taux promotionnel limité à quelques mois ne compte pas : prends le taux de base.",
    example: "Livret bancaire à 1,5 % : saisis 1,5. PEL ouvert en 2024 : 2,25 % (déjà déduit de la date d'ouverture).",
    where: "Sur le relevé annuel du livret ou dans les conditions tarifaires de la banque.",
  },
  "deposit.amount": {
    title: "Montant versé ce jour-là",
    text: "Seulement ce que tu as versé ce jour-là. Thunes l'ajoute à tes versements précédents pour tenir le total versé à jour, y compris pour un versement oublié dans le passé.",
    example: "Virement de 200 € vers ton PEA le 5 mars : saisis 200.",
    where: "Dans l'historique des opérations du compte, ou sur ton relevé de compte courant (virement sortant).",
  },
  "deposit.value": {
    title: "Valeur du compte ce jour-là",
    text: "L'encours total du compte ce jour-là, versement compris. Personne ne le sait pour une date passée : laisse « Je ne sais pas » coché. Thunes l'estime à partir des valeurs que tu connais (la valeur d'aujourd'hui suffit), en supposant que ta plus-value a évolué régulièrement entre deux valeurs connues, et l'affiche avec un ≈.",
    example: "Tu connais la valeur d'aujourd'hui (12 400 €) mais pas celle de mars 2023 : laisse coché, saisis seulement 12 400 € aujourd'hui.",
  },
  "valuation.date": { text: "Le jour où ta banque affichait ce montant. Par défaut, aujourd'hui.", example: "Relevé de fin d'année : 31/12/2025." },
  "owners": {
    title: "Titulaires",
    text: "À qui appartient le compte, et dans quelle proportion. Un compte joint se partage souvent 50/50. Pour un bien donné avec réserve d'usufruit, choisis « usufruit » pour le donateur et « nue-propriété » pour les enfants.",
    example: "Compte joint d'un couple : toi 50 %, ton conjoint 50 %.",
  },
  "owners_since": {
    title: "Depuis quand",
    text: "Si les titulaires ont changé à une date (compte devenu joint, donation, séparation), indique-la : avant cette date, l'historique de ton patrimoine garde les anciens titulaires. Laisse vide si les titulaires saisis valent depuis toujours (une erreur de saisie corrigée, par exemple).",
    example: "Livret ouvert seul en 2015, devenu joint au mariage le 12/06/2021 : indique le 12/06/2021.",
  },
  "usufruct_reversion": {
    title: "Réversion d'usufruit",
    text: "Clause de l'acte de donation : quand les deux parents donnent la nue-propriété en gardant l'usufruit, celui qui survit garde l'usufruit de tout le bien. Sans elle, la part d'usufruit du premier qui décède revient aux nus-propriétaires. Entre époux, cette réversion ne coûte pas de droits.",
    where: "Dans l'acte de donation, chez le notaire (« réserve d'usufruit au profit du donateur et, après son décès, de son conjoint »).",
    source: "gift_exemptions",
  },
} satisfies Record<string, HelpEntry>;

/** Real estate property sheet. */
export const PROPERTY_HELP = {
  usage: { source: "property_capital_gains", text: "Résidence principale : pas d'impôt sur la plus-value à la vente. Locatif : pense à saisir les loyers dans ton budget. Un bien occupé par l'usufruitier (tes parents, par exemple) : choisis l'usage réel du bien." },
  departement: { text: "Le numéro du département, pour suivre les prix de ta commune. 2 chiffres en métropole, 2A ou 2B pour la Corse, 3 chiffres outre-mer.", example: "Rennes : 35. Ajaccio : 2A. Saint-Denis de La Réunion : 974." },
  date_achat: { text: "La date de l'acte authentique signé chez le notaire (pas celle du compromis).", where: "En première page de ton acte de vente." },
  date_acte: { text: "La date de l'acte de donation ou de la déclaration de succession." },
  prix: { text: "Le prix net vendeur inscrit dans l'acte, pour 100 % du bien, même si tu n'en possèdes qu'une part (ta part se règle dans Propriétaires).", example: "Acheté 350 000 francs en 1978 : 350 000 ÷ 6,55957 = 53 357 €." },
  valeur_acte: { text: "La valeur du bien entier en pleine propriété retenue dans l'acte, même si tu n'as reçu que la nue-propriété. Elle sert de prix d'acquisition pour la plus-value.", where: "Dans l'acte de donation ou la déclaration de succession, chez le notaire." },
  surface: { text: "La surface habitable (loi Carrez pour un appartement), sans cave, garage ni balcon. Elle sert à estimer la valeur avec le prix au m² du quartier.", example: "Appartement de 3 pièces : 62 m²." },
  notaire: { source: "notaire", text: "Droits de mutation et émoluments du notaire. Pré-remplis à 8 % du prix dans l'ancien (environ 7,5 % pour un primo-accédant, 2 à 3 % dans le neuf).", where: "Sur le décompte du notaire remis après la vente." },
  agence: { text: "Seulement si tu les as payés en plus du prix. Prix annoncé « FAI » (frais d'agence inclus) : laisse 0." },
  travaux: { source: "property_capital_gains", text: "Agrandissement, rénovation, construction, avec factures d'entreprise. Ils réduisent l'impôt sur la plus-value d'un bien locatif ou secondaire. Pas l'entretien courant. Après 5 ans de détention, un forfait de 15 % du prix s'applique si c'est plus favorable (pas pour un terrain). Ne compte pas les travaux déjà déduits de tes revenus fonciers." },
  proprietaires: {
    title: "Propriétaires",
    text: "Qui possède le bien, et comment. Acheté à deux : 50 % chacun. Donné à tes enfants en gardant le droit d'y vivre : usufruit pour toi, nue-propriété pour eux (bouton « Donation avec réserve d'usufruit »).",
    example: "Maison de 400 000 €, usufruitier de 74 ans : usufruit 30 % (120 000 €) ; 2 enfants nus-propriétaires à 140 000 € chacun.",
  },
  emprunt: { text: "Le capital emprunté à l'origine (offre de prêt), pas le restant dû : Thunes calcule lui-même le capital restant chaque mois. Plusieurs prêts (banque + PTZ + prêt employeur) ? Ajoute-les un par un sous ce bien.", example: "Offre de prêt : 220 000 €.", where: "En première page de l'offre de prêt." },
  taux: { text: "Le taux nominal du prêt, hors assurance (pas le TAEG, qui inclut assurance et frais). PTZ : 0.", example: "3,2 pour 3,2 %.", where: "Sur l'offre de prêt ou le tableau d'amortissement." },
  duree: { text: "La durée totale du prêt à l'origine, différé compris, en années (ou en mois : écris « 240 mois »).", example: "25, ou 300 mois.", where: "Sur l'offre de prêt." },
  debut: { text: "La date de la toute première échéance prélevée (pas celle de la signature). Vide : un mois après la date d'achat.", example: "Achat le 5 mars, 1re échéance le 5 avril.", where: "Première ligne du tableau d'amortissement." },
  type_pret: { text: "Prêt bancaire classique, PTZ (prêt à taux zéro de l'État), prêt employeur / Action Logement (taux réduit), ou prêt in fine (tu ne paies que les intérêts, le capital est remboursé d'un coup à la fin)." },
  libelle_pret: { text: "Un nom pour reconnaître ce prêt.", example: "Prêt principal, PTZ, Action Logement." },
  assurance: { text: "L'assurance emprunteur couvre le prêt en cas de décès ou d'invalidité. C'est un coût, comme les intérêts : elle ne rembourse rien de ton capital. En début de prêt, intérêts + assurance pèsent souvent plus lourd que le capital remboursé.", where: "Sur l'offre de prêt (« coût de l'assurance », « TAEA ») ou le tableau d'amortissement (colonne « assurance »)." },
  assurance_taux: { text: "Taux annuel par personne assurée, appliqué au capital emprunté (ou au capital restant dû selon le contrat).", example: "0,30 % sur 200 000 € = 50 € par mois et par assuré.", where: "Offre de prêt ou certificat d'adhésion à l'assurance." },
  assurance_mensuel: { text: "Le montant total prélevé chaque mois pour l'assurance, tous assurés confondus. Plus simple que le taux si tu le connais.", example: "62,40 € par mois.", where: "Colonne « assurance » du tableau d'amortissement ou ton relevé de compte." },
  assurance_base: { text: "Contrat de groupe de la banque : souvent calculé sur le capital emprunté, donc fixe pendant tout le prêt. Délégation d'assurance (contrat individuel) : souvent sur le capital restant dû, donc de moins en moins chère.", where: "Conditions de ton contrat d'assurance emprunteur." },
  quotite: { text: "Part du prêt que l'assurance rembourse si cette personne décède. À 50 % chacun : si l'un décède, l'assurance rembourse la moitié du capital restant et le survivant paie l'autre moitié. À 100 % chacun : le prêt est soldé quel que soit le décès (plus cher). Pour un PTZ, vérifie sur ton offre s'il est assuré.", example: "Couple : 100 % chacun, ou 70 % / 30 % selon les revenus.", where: "Offre de prêt, rubrique assurance." },
  differe: { source: "ptz", text: "Période en début de prêt où tu ne rembourses pas encore le capital. Partiel : tu paies les intérêts et l'assurance. Total : tu ne paies que l'assurance, les intérêts s'ajoutent à ta dette (une fois par an dans Thunes). Fréquent pour un PTZ ou pendant des travaux. Achat sur plan : la banque verse le prêt en plusieurs fois, importe son tableau pour des chiffres exacts.", example: "PTZ avec 10 ans de différé total : 120 mois.", where: "Offre de prêt, « durée du différé »." },
  paliers: { text: "Prêt à mensualités qui changent : par exemple, une mensualité réduite pendant le différé du PTZ, puis plus élevée. Indique chaque palier (durée et mensualité hors assurance) ; Thunes calcule la suite pour finir à la bonne date.", where: "Tableau d'amortissement : la mensualité change à certaines dates." },
  frais_dossier: { text: "Frais de dossier de la banque et frais de courtier. Ce sont des coûts du crédit, comptés dans le TAEG.", example: "1 000 € de frais de dossier + 2 000 € de courtier.", where: "Offre de prêt, « frais »." },
  garantie: { text: "Caution (Crédit Logement, CAMCA…) ou hypothèque / privilège de prêteur de deniers. Une partie de la caution peut être restituée à la fin du prêt : saisis ce que tu as payé.", example: "Crédit Logement : 2 400 €.", where: "Offre de prêt ou acte de vente." },
  anticipe: { text: "Somme remboursée en plus des échéances (prime, épargne, vente). Les intérêts sur cette somme s'arrêtent le jour du remboursement. Garder la mensualité raccourcit le prêt et économise le plus d'intérêts ; garder la durée baisse la mensualité.", example: "10 000 € le 15/06/2026, indemnités 300 €.", where: "Courrier de la banque confirmant le remboursement anticipé." },
  ira: { source: "ira", title: "Indemnités de remboursement anticipé (IRA)", text: "Ce que la banque peut facturer quand tu rembourses en avance. La loi les plafonne au plus petit de deux montants : 6 mois d'intérêts sur la somme remboursée, ou 3 % du capital restant dû avant le remboursement. Thunes pré-remplit ce maximum. Elles sont souvent nulles après une vente liée à une mutation, un décès ou une perte d'emploi, et pour un PTZ.", example: "30 000 € remboursés à 3,5 % : 6 mois d'intérêts = 525 €.", where: "Ton offre de prêt (clause « remboursement anticipé ») ou le décompte envoyé par la banque." },
  tableau_banque: { text: "Le tableau d'amortissement de ta banque est la référence : importe-le (PDF ou CSV de ton espace client) et Thunes reprend chaque échéance telle quelle, assurance comprise. Tu vérifies avant d'enregistrer.", where: "Espace client de la banque › Mes crédits › Tableau d'amortissement, ou l'annexe de l'offre de prêt." },
} satisfies Record<string, HelpEntry>;

/** One line under the chosen type: what this account wrapper is for. */
export const KIND_HINTS: Partial<Record<AccountKind, string>> = {
  compte_courant: "Ton compte de tous les jours. Un compte joint se partage entre titulaires juste en dessous.",
  livret_a: "Garanti par l'État, sans impôt, disponible à tout moment. Plafond 22 950 €, un seul par personne.",
  ldds: "Comme le Livret A, plafond 12 000 €, un seul par personne.",
  lep: "Le livret le mieux rémunéré, réservé aux revenus modestes. Plafond 10 000 €.",
  livret_jeune: "De 12 à 25 ans, plafond 1 600 €.",
  pel: "Épargne logement bloquée, taux fixé à l'ouverture. Plafond 61 200 €.",
  cel: "Épargne logement disponible, plafond 15 300 €.",
  autre_livret: "Livret bancaire ordinaire (livret « boosté », super livret…), intérêts imposés.",
  pea: "Actions européennes et ETF. Plafond 150 000 € de versements (20 000 € pour un adulte rattaché au foyer fiscal de ses parents), gains sans impôt sur le revenu après 5 ans.",
  pea_pme: "PEA dédié aux PME, plafond 225 000 € cumulé avec le PEA.",
  cto: "Compte-titres ordinaire : toutes les actions et ETF, sans plafond ni avantage fiscal.",
  assurance_vie: "Contrat chez un assureur : fonds euros et unités de compte. Avantage fiscal après 8 ans et pour la transmission.",
  per: "Épargne retraite, bloquée jusqu'à la retraite, sauf achat de la résidence principale et accidents de la vie (invalidité, décès du conjoint, fin de droits au chômage, surendettement). Versements déductibles du revenu imposable. PERCO et PERECO aussi.",
  epargne_salariale: "PEE de ton entreprise (Amundi, Natixis, Esalia…). Un PERCO ou PERECO ? Choisis PER.",
  crypto: "Bitcoin, Ethereum… Coinbase et Binance peuvent se connecter ; l'historique importé donne la plus-value et l'aide à la déclaration.",
  immobilier: "Un bien immobilier : sa valeur suit les prix du quartier.",
  scpi: "Parts de sociétés civiles de placement immobilier (« pierre-papier »). Les revenus versés sont imposés comme des loyers.",
  metaux: "Or physique, pièces, lingots, bijoux.",
  credit: "Crédit conso, auto, étudiant, prêt familial. Le crédit immobilier se saisit avec son bien.",
};

/** Official source of the cap or rule quoted in `KIND_HINTS`. */
export const KIND_SOURCES: Partial<Record<AccountKind, SourceId>> = {
  livret_a: "livret_a",
  ldds: "ldds",
  lep: "lep",
  livret_jeune: "livret_jeune",
  pel: "pel",
  cel: "cel",
  pea: "pea",
  pea_pme: "pea",
  assurance_vie: "assurance_vie",
  per: "per",
};

/** Help per income type of the planned budget. */
export const INCOME_HELP: Record<string, HelpEntry> = {
  salaire: {
    title: "Salaire net versé",
    text: "Ce qui arrive chaque mois sur ton compte : le net à payer, après l'impôt prélevé à la source. C'est le même montant que celui de tes opérations bancaires, donc le prévu et le réel se comparent directement. N'ajoute en « Impôts » que ce qui est prélevé à part (taxe foncière, solde d'impôt).",
    example: "Fiche de paie : « Net à payer » 2 460 € (après 190 € d'impôt à la source) → saisis 2 460 € par mois.",
    where: "Sur ta fiche de paie, dernière ligne « Net à payer », ou sur le virement reçu sur ton compte.",
  },
  prime: { text: "Les primes ponctuelles, en montant net annuel : Thunes les lisse sur 12 mois.", example: "Prime de fin d'année de 1 500 € net → 1 500 € par an." },
  treizieme_mois: { text: "Le 13e mois net, par an.", example: "Un mois de salaire net, versé en décembre : 2 650 € par an." },
  interessement: { text: "Intéressement et participation que tu touches (pas ceux placés sur le PEE), par an.", example: "1 200 € touchés en mai → 1 200 € par an." },
  independant: {
    title: "Revenu d'indépendant",
    text: "Ce que tu te verses réellement sur ton compte personnel, en moyenne, pas ton chiffre d'affaires. Si tes revenus varient, prends la moyenne des 12 derniers mois. Si ton activité passe par ton compte personnel, saisis plutôt ton chiffre d'affaires et les cotisations URSSAF en dépense.",
    example: "38 400 € versés sur ton compte perso en un an → 3 200 € par mois.",
  },
  loyers: { text: "Les loyers perçus, charges récupérables déduites.", example: "Studio loué 650 € dont 50 € de charges : 600 € par mois." },
  dividendes: { text: "Dividendes et intérêts que tu dépenses. S'ils restent placés, ne les saisis pas : ils sont déjà dans la valeur de tes placements." },
  pension: { text: "Ta pension nette versée sur ton compte (après CSG et impôt prélevé à la source), retraites de base et complémentaire additionnées.", example: "Base 1 300 € + Agirc-Arrco 600 € : 1 900 € par mois.", where: "Sur ton relevé de paiement ou sur info-retraite.fr." },
  allocations: { text: "Allocations familiales, APL, prime d'activité…", example: "Allocations familiales pour 2 enfants : environ 150 € par mois." },
  autre: { text: "Tout autre revenu régulier : pension alimentaire reçue, rente…" },
};

/** Help per expense category. */
export const EXPENSE_HELP: Record<string, HelpEntry> = {
  logement: { text: "Loyer et charges, ou charges de copropriété si tu es propriétaire.", example: "Loyer 850 € + charges 70 € : 920 € par mois." },
  credit_immo: { text: "Les mensualités de crédits immobiliers saisis avec tes biens sont déjà comptées : n'ajoute ici que les autres." },
  credit_conso: { text: "Mensualités de crédit auto, travaux, conso, LOA.", example: "LOA voiture 289 € par mois." },
  impots: { text: "Les impôts payés à part : taxe foncière, solde ou acomptes d'impôt sur le revenu prélevés sur ton compte, taxe d'habitation d'une résidence secondaire. L'impôt déjà retenu sur ta fiche de paie n'est pas à saisir ici.", example: "Taxe foncière 1 100 € par an." },
  urssaf: { source: "micro_contributions", title: "Cotisations sociales (URSSAF)", text: "Pour un indépendant : les cotisations et contributions payées à l'URSSAF, et l'impôt versé en libératoire.", example: "Micro-entrepreneur en prestations de services commerciales ou artisanales (BIC, 21,2 %) : 4 000 € encaissés, environ 850 € de cotisations. En profession libérale, compte plutôt 25 %." },
  assurances: { text: "Habitation, auto, mutuelle, prévoyance, assurance emprunteur si elle est payée à part." },
  enfants: { text: "Crèche, nounou (après aides CAF et crédit d'impôt), cantine, activités.", example: "Nounou 900 € − CMG 400 € : 500 € par mois." },
  vacances: { text: "Le budget vacances de l'année entière : saisis-le par an.", example: "2 500 € par an." },
};

/** Calculation assumptions (Réglages / Settings). */
export const HYPOTHESIS_HELP = {
  withdrawal_rate: { title: "Taux de retrait « sûr »", text: "La part de ton patrimoine (hors résidence principale) que tu pourrais retirer chaque année, avant impôt, avec une forte probabilité de tenir 30 ans d'après les historiques américains. Ce n'est pas une garantie. 4 % est la règle classique ; 3,5 % est plus prudent pour une retraite longue.", example: "Avec 600 000 € et 3,5 % : 21 000 € par an." },
  fire_spending: { title: "Dépenses visées", text: "Ce que tu comptes dépenser par an une fois libre de travailler. Vide : tes dépenses actuelles.", example: "Sans loyer une fois le crédit fini : 28 000 € par an." },
  emergency: { title: "Épargne de précaution", text: "Le matelas disponible tout de suite pour un imprévu, en mois de dépenses. 3 mois pour un salarié en CDI, 6 à 12 pour un indépendant ou un foyer à un seul revenu.", example: "Dépenses 2 500 €/mois × 6 = 15 000 € sur livrets." },
  inflation: { title: "Inflation", text: "La hausse moyenne des prix supposée chaque année. Les projections l'utilisent pour afficher des euros d'aujourd'hui.", example: "2 % : 100 € d'aujourd'hui en vaudront 82 dans 10 ans." },
  savings_source: { title: "Épargne mensuelle", text: "D'où vient l'épargne mensuelle prise pour estimer ta date d'indépendance. « Automatique » prend tes opérations réelles s'il y a au moins 3 mois, sinon l'évolution de ton patrimoine, sinon ton budget prévu." },
  main_residence: { text: "La résidence principale ne produit pas de revenu : la plupart des calculs d'indépendance l'excluent. Coche si tu comptes la vendre ou réduire ton logement." },
  inflation_global: { title: "Inflation", text: "La hausse moyenne des prix supposée chaque année. Un seul réglage pour toute l'application : projections, indépendance financière, salaire en euros constants. La Banque de France prévoit autour de 2 % à moyen terme.", example: "2 % : 100 € d'aujourd'hui en vaudront 82 dans 10 ans." },
  per_exit_tmi: { source: "income_tax_brochure", title: "Tranche à la sortie du PER", text: "Les versements déduits aujourd'hui sont imposés à la sortie, à ta tranche de ce moment-là. Thunes la calcule d'après ta retraite estimée (écran Retraite) ; sans elle, il prend la tranche juste en dessous de la tienne, car les revenus baissent en général à la retraite. Sortir par morceaux sur plusieurs années évite de monter de tranche.", example: "1 800 € nets de pension par mois, seul : tranche à 11 %, environ 16 % réels avec la décote." },
} satisfies Record<string, HelpEntry>;

/** Planned budget, entered in the "Dépenses par poste" list (Budget › Vue d'ensemble). */
export const BUDGET_HELP = {
  planned: { title: "Budget prévu", text: "Ta cible pour ce poste. Thunes la compare à ce que tu dépenses vraiment, d'après tes opérations. Laisse vide pour ne pas suivre ce poste.", example: "Courses : 450 € par mois, alors que tu en dépenses 631 € en moyenne." },
  unit: { title: "Par mois ou par an", text: "Les dépenses qui tombent une ou deux fois par an (impôts, assurance auto, vacances, cadeaux) se saisissent plus facilement par an : Thunes les lisse sur 12 mois.", example: "Vacances : 1 800 € par an = 150 € par mois." },
  essential: { title: "Indispensable", text: "Une dépense difficile à réduire : logement, énergie, assurances, crédits, courses. Thunes s'en sert pour calculer ce que tu pourrais épargner au plus, et ton autonomie si tes revenus s'arrêtaient.", example: "Loyer : indispensable. Restaurants : pas indispensable." },
  fill: { title: "Prendre mes dépenses réelles", text: "Remplit chaque case vide avec ta dépense moyenne de la période choisie, arrondie à 10 €. Tu ajustes ensuite là où tu veux dépenser moins." },
  incomes: { title: "Revenus prévus", text: "Ce que chacun gagne par mois, net après impôt prélevé à la source (ligne « Net à payer » de la fiche de paie). Chaque revenu appartient à une personne : le filtre de personne n'en garde que les siens. Le salaire suivi par les bulletins de paie se met à jour tout seul ; « Reprendre d'après mes opérations » remplit les autres avec ce que tes relevés montrent. Ils servent quand il manque des opérations (taux d'épargne, projections, impôt estimé) et au calcul du compte commun.", example: "Robin : salaire 3 300 € par mois (bulletins). Léa : salaire 2 600 € par mois (opérations)." },
  fromOps: { title: "Reprendre d'après mes opérations", text: "Remplit les revenus prévus avec ce que tes relevés montrent sur la période choisie, personne par personne : un salaire versé sur le compte commun compte pour celui qui le gagne (son prénom ou son employeur dans le libellé, sinon le titulaire du compte). Un salaire suivi par les bulletins de paie n'est pas touché. Tu vérifies ensuite chaque montant." },
  contributions: { title: "Apports du foyer", text: "L'argent qu'un autre membre du foyer verse sur tes comptes, par exemple son virement sur le compte commun. Ce n'est pas un revenu (il l'a déjà gagné) ni une dépense, mais il paie une partie des dépenses : il compte donc dans ton épargne. Thunes le reconnaît au prénom dans le libellé. Filtré sur une personne, les virements des autres sur le compte commun ne comptent pas : à la place, seule ta part de ses dépenses est comptée.", example: "Léa vire 1 100 € par mois sur le compte commun : 1 100 € d'apports du foyer, pas 1 100 € de revenus." },
} satisfies Record<string, HelpEntry>;

/** "Ce qui te concerne" (what applies to you; first launch, Preferences). */
export const VAULTS_HELP: HelpEntry = {
  title: "Plusieurs coffres",
  text: "Un coffre, c'est un fichier chiffré qui contient tout un profil : comptes, opérations, foyer, réglages. Chaque coffre a son propre mot de passe et rien n'est partagé entre deux coffres. Un seul est ouvert à la fois : « Verrouiller » ramène à cet écran pour en choisir un autre.",
  example: "Un coffre pour toi, un autre pour les comptes de ta mère que tu gères, et un coffre de démonstration pour essayer une fonction sans toucher à tes vraies données.",
  where: "Les noms des coffres sont visibles sur cet écran sans mot de passe : évite d'y mettre une information sensible.",
};

export const DEVICE_SYNC_HELP: HelpEntry = {
  title: "Le même coffre sur plusieurs appareils",
  text: "Thunes enregistre une copie chiffrée de ton coffre (un fichier .thunes) dans un dossier que tu choisis et que ton propre service synchronise : Google Drive, Dropbox, OneDrive, Nextcloud, Syncthing… Ton autre appareil (téléphone, autre ordinateur) ouvre ce même fichier avec ton mot de passe. Il n'y a aucun serveur Thunes : la copie reste chiffrée de bout en bout, le service de synchronisation ne voit qu'un fichier illisible.",
  example: "Le soir, tu ajoutes une dépense sur ton téléphone ; le lendemain, ton ordinateur reprend automatiquement cette version en ouvrant le coffre.",
  where: "Si le coffre a été modifié sur les deux appareils avant que la copie ait eu le temps de se synchroniser, Thunes te demande quelle version garder, et l'autre reste disponible comme coffre à part : rien n'est perdu, mais ce que tu avais saisi dans la version écartée est à reprendre à la main en l'ouvrant. Pour l'éviter, laisse quelques secondes à ton service de synchronisation avant de passer d'un appareil à l'autre. La copie synchronisée ne remplace pas une sauvegarde : une erreur faite sur un appareil part aussi sur l'autre. Comme ce fichier est stocké chez ton service, choisis un mot de passe long (une phrase de 4 mots ou plus) : il protège tes données même si ce compte était piraté.",
};

export const TERRITORY_HELP: HelpEntry = {
  source: "lep",
  title: "Où tu habites",
  text: "Le revenu à ne pas dépasser pour ouvrir un LEP est plus élevé outre-mer. Thunes s'en sert pour dire si tu y as droit.",
  example: "Une part en 2026 : 23 028 € en métropole, 27 251 € à La Réunion, 28 489 € en Guyane.",
};

export const USAGE_HELP: HelpEntry = {
  title: "Ce qui te concerne",
  text: `Thunes masque les pages et les choix qui ne te servent pas. Une page réapparaît d'elle-même dès que tu y ajoutes quelque chose (un compte crypto, une facture…). Tu peux changer d'avis à tout moment dans Réglages › Préférences, et la recherche (${shortcut("Ctrl+K")}) trouve toujours toutes les pages.`,
  example: "Retraité sans crypto : ni « Factures », ni « Salaire », ni « Mes cryptos » dans le menu.",
};

/** Technical terms explained simply, reused everywhere. */
export const GLOSSARY = {
  comparaison: { source: ["livret_a", "investment_income"], title: "Comparé à…", text: "Thunes rejoue tes versements, aux mêmes dates et pour les mêmes montants, sur un Livret A (taux officiels de chaque période, sans plafond), sur la simple inflation (ce qu'il fallait pour garder ton pouvoir d'achat) et sur un fonds MSCI World (iShares Core MSCI World en euros, dividendes réinvestis, frais déduits). Le Livret A est net d'impôt, tes placements sont affichés bruts. Pour un compte-titres, Thunes affiche aussi le rendement après flat tax (31,4 % des gains).", example: "Si le MSCI World affiche 9 % et ton compte 6 %, tes placements ont rapporté 3 points de moins par an. Un fonds d'actions est aussi plus risqué : la comparaison ne dit pas ce qu'il rapportera demain." },
  tri: { title: "Rendement par an (TRI)", text: "Le rendement annuel effectif de ton placement, avant inflation, en tenant compte de la date de chaque versement (taux de rendement interne). Il faut au moins un an d'historique avec le total versé.", example: "5 % par an : comme si chaque euro versé avait rapporté 5 % par an." },
  plus_value: { title: "Plus-value", text: "Valeur actuelle moins total versé. Elle n'est imposable que si tu retires.", example: "13 400 € pour 11 000 € versés : +2 400 €." },
  variation_30j: { title: "Sur 30 jours", text: "Écart avec la valeur d'il y a 30 jours, versements et retraits compris : ce n'est pas que de la performance.", example: "+600 € dont 500 € versés : 100 € de gain réel." },
  cout_20_ans: { title: "Coût des frais sur 20 ans", text: "Ce que tes frais actuels te coûteraient en 20 ans, rendement perdu compris : chaque euro prélevé ne rapporte plus rien ensuite.", example: "0,6 % de frais sur 50 000 € : environ 12 000 € en 20 ans avec un rendement de 4 %." },
  reste_a_verser: { source: ["livret_a", "ldds", "pea"], title: "Reste à verser", text: "Ce que tu peux encore verser avant le plafond : 22 950 € pour un Livret A, 12 000 € pour un LDDS, 150 000 € de versements pour un PEA (20 000 € pour un adulte rattaché au foyer fiscal de ses parents). « plein » : le plafond est atteint, les intérêts peuvent continuer à s'ajouter.", example: "Livret A à 15 000 € : 7 950 € de reste à verser." },
  fgdr: { source: ["fgdr_accounts", "fgdr_securities"], title: "Garantie des dépôts", text: "Si une banque fait faillite, le fonds de garantie des dépôts rembourse jusqu'à 100 000 € par personne et par banque, l'argent non investi d'un PEA compris. Un compte joint est partagé à parts égales. Livret A, LDDS et LEP sont garantis à part par l'État, jusqu'à 100 000 €. Les titres restent à toi ; s'ils ont disparu, la garantie va jusqu'à 70 000 € par personne et par établissement. Les cryptos ne sont pas couvertes, et l'assurance vie a son propre fonds.", example: "150 000 € sur un compte joint : 75 000 € chacun, tout est garanti. Deux marques d'une même banque peuvent compter comme une seule." },
  endettement: { source: ["hcsf", "hcsf_cost"], title: "Taux d'endettement", text: "Tes mensualités de crédit, assurance emprunteur comprise, divisées par tes revenus avant impôt. Les banques doivent rester à 35 % au plus (sauf une petite part de leurs prêts), sur 25 ans au plus (27 ans avec un différé pour construction ou travaux) : c'est la règle du Haut Conseil de stabilité financière.", example: "1 050 € de mensualités pour 3 000 € de revenus : 35 %." },
  fire: { title: "FIRE (indépendance financière)", text: "Le moment où ton patrimoine placé peut couvrir tes dépenses sans travailler, en n'en retirant qu'un petit pourcentage par an (souvent 3,5 à 4 %).", example: "30 000 € de dépenses par an ÷ 4 % = 750 000 € à atteindre." },
  montecarlo: { title: "Simulation Monte-Carlo", text: "Thunes rejoue des milliers d'avenirs possibles avec des bonnes et mauvaises années tirées au hasard, pour montrer une fourchette plutôt qu'un seul chiffre.", example: "« 8 chances sur 10 d'avoir au moins 300 000 € à 60 ans »." },
  demembrement: { source: "demembrement", title: "Démembrement", text: "La propriété est coupée en deux : l'usufruitier utilise le bien ou en touche les revenus, le nu-propriétaire le récupère entièrement au décès de l'usufruitier, sans droits de succession.", example: "Des parents donnent la nue-propriété de leur maison à leurs enfants et continuent d'y vivre (usufruit)." },
  abattement: { source: ["inheritance_tax", "assurance_vie"], title: "Abattement", text: "Une part exonérée d'impôt. En transmission, chaque enfant reçoit 100 000 € de chaque parent sans droits, renouvelable tous les 15 ans.", example: "Assurance vie : 152 500 € par bénéficiaire pour les versements avant 70 ans." },
  coast: { title: "Coast FIRE", text: "Le montant qui, placé aujourd'hui et sans plus rien verser, grossirait tout seul jusqu'à ton objectif à l'âge de la retraite. Une fois atteint, tu n'as plus qu'à couvrir tes dépenses courantes.", example: "100 000 € placés à 5 % réels pendant 30 ans deviennent environ 430 000 €." },
  fire_retraite: { title: "Indépendance financière et retraite", text: "Les pensions de retraite prennent le relais de ton patrimoine : il doit couvrir toutes tes dépenses jusqu'au départ, puis seulement ce que la pension ne couvre pas. L'objectif baisse d'autant. Si tu arrêtes de travailler tôt, tu valides moins de trimestres et de points : Thunes recalcule la pension pour chaque date d'arrêt.", example: "30 000 € de dépenses, 18 000 € de pension à 64 ans : il faut tenir jusqu'à 64 ans, puis ne financer que 12 000 € par an (300 000 € à 4 %)." },
  revenu_passif: { title: "Revenu passif possible", text: "Ce que le patrimoine retenu dans ton plan (sans ta résidence principale, sauf si tu l'as comptée) pourrait te verser chaque mois, avant impôt, selon le taux de retrait choisi. Ce n'est pas une garantie : à 4 %, il a tenu 30 ans dans la plupart des historiques américains.", example: "300 000 € × 4 % ÷ 12 = 1 000 € par mois." },
  mediane: { title: "Médiane", text: "Le résultat du milieu : une chance sur deux de faire mieux, une sur deux de faire moins bien. Plus parlant qu'une moyenne, que quelques scénarios très favorables tirent vers le haut." },
  mediane_volatile: { title: "Médiane d'un placement très variable", text: "Un placement qui monte et baisse fortement (crypto, actions d'un seul pays) peut finir, dans le cas du milieu, sous sa valeur d'aujourd'hui malgré un bon rendement moyen : une baisse de 50 % demande une hausse de 100 % pour revenir au point de départ. Les quelques très bons scénarios tirent la moyenne vers le haut, pas la médiane.", example: "Avec 12 % de rendement moyen et 50 % de volatilité : la médiane à 20 ans peut être sous la valeur actuelle." },
  purge_av: { source: "assurance_vie", title: "Retrait sans impôt d'une assurance vie", text: "Après 8 ans, les gains retirés chaque année bénéficient d'un abattement de 4 600 € (9 200 € en imposition commune) sur l'impôt sur le revenu : un seul pour le foyer fiscal, tous contrats réunis. Un retrait contient du capital et des gains au prorata : il peut donc dépasser 4 600 €. Les prélèvements sociaux (17,2 % des gains) restent dus.", more: "L'assureur prélève d'abord un acompte d'impôt sur les gains, rendu après la déclaration. Un nouveau versement peut payer des frais d'entrée. Non calculées ici, des règles plus favorables : contrats d'avant 1983, versements d'avant le 26/09/1997, licenciement, invalidité ou retraite anticipée.", example: "Contrat de 50 000 € dont 10 000 € de gains : 20 % de gains par retrait, donc 23 000 € sans impôt sur le revenu, mais 791 € de prélèvements sociaux (moins si le fonds euros les a déjà payés)." },
  flat_tax: { source: ["investment_income", "pea_tax", "assurance_vie", "pel"], title: "Flat tax (prélèvement forfaitaire unique)", text: "L'impôt sur la plupart des gains de placement : 31,4 %, soit 12,8 % d'impôt sur le revenu et 18,6 % de prélèvements sociaux. Assurance vie, PEL et CEL restent à 30 % (prélèvements sociaux à 17,2 %) ; un PEL ou un CEL ouvert avant 2018 ne paie que 17,2 %, et le PEL passe à 30 % après 12 ans. Après 5 ans pour un PEA et 8 ans pour une assurance vie, l'impôt sur le revenu disparaît ou baisse fortement ; seuls restent les prélèvements sociaux.", example: "1 000 € de plus-value sur un compte-titres : 314 € d'impôt." },
  volatilite: { title: "Volatilité", text: "L'ampleur des hausses et des baisses d'une année sur l'autre. Plus elle est forte, plus la fourchette des projections est large.", example: "Actions mondiales : environ 15 %, une année sur six fait pire que −8 %. Fonds euros : presque 0 %." },
  tmi: { source: "income_tax_brochure", title: "Tranche marginale d'imposition (TMI)", text: "Le taux d'impôt sur ta dernière tranche de revenus. Elle détermine l'économie d'impôt d'un versement sur un PER et l'impôt à la sortie.", example: "Célibataire avec 35 000 € de revenu imposable : 30 %.", where: "Sur ton avis d'impôt ou le simulateur impots.gouv.fr." },
  rendement: { title: "Rendement annuel", text: "Le gain moyen supposé par an, avant frais (les frais de chaque compte sont déduits ensuite). C'est une hypothèse, pas une promesse : les performances passées ne préjugent pas des performances futures et tu peux perdre de l'argent. Les cryptos sont à 0 % par défaut, faute de source sérieuse.", example: "Fonds euros 2,5 %, actions du monde entier 6 à 7 %." },
  taeg: { title: "TAEG (taux annuel effectif global)", text: "Le vrai coût du crédit en pourcentage : intérêts, assurance, frais de dossier et garantie compris. C'est lui qu'on compare entre deux offres, pas le taux nominal.", example: "Taux nominal 3,5 %, TAEG 4,1 % une fois l'assurance et les frais ajoutés.", where: "Offre de prêt, page « coût total du crédit »." },
  tmi_reelle: { source: "income_tax_brochure", title: "Ce que coûte 1 000 € de revenu en plus", text: "La tranche ne suffit pas toujours : avec la décote (petits impôts) ou le plafonnement du quotient familial (familles), un euro de plus coûte plus ou moins que le taux de la tranche. Thunes calcule l'impôt réel avec et sans 1 000 € de plus.", example: "Célibataire à 20 000 € imposables : tranche 11 %, mais 1 000 € de plus coûtent 160 € à cause de la décote." },
  epargne_periode: { title: "Épargne", text: "Revenus moins dépenses de tes comptes courants : c'est le seul taux d'épargne de l'app. Les virements vers tes placements sont de l'épargne, pas des dépenses ; le capital remboursé de ton crédit immobilier aussi. Le mois en cours ne compte pas dans les moyennes. Les intérêts et l'assurance du crédit restent des dépenses, tes dépenses exceptionnelles aussi. Ce que les autres membres du foyer versent sur tes comptes (apports) compte aussi : le taux se mesure alors sur tes revenus et ces apports.", example: "3 000 € de revenus, 2 400 € de dépenses dont 500 € de capital de prêt : 1 100 € épargnés, 37 %." },
  epargne_max: { title: "Épargne maximale", text: "Ce qu'il resterait si tu ne gardais que les dépenses contraintes (logement, crédits, impôts, assurances, énergie, alimentation, transport…). C'est un plafond théorique, pas un objectif.", example: "3 000 € de revenus − 1 500 € de dépenses contraintes : 1 500 € par mois au maximum." },
  pouvoir_achat: { title: "Pouvoir d'achat", text: "L'évolution de ton salaire une fois l'inflation retirée. Positif : tu peux acheter plus qu'avant avec ton salaire. Négatif : les prix ont monté plus vite que lui.", example: "Salaire +6 %, inflation +4 % : pouvoir d'achat ≈ +1,9 %." },
  taux_epargne: { title: "Taux d'épargne", text: "La part de tes revenus que tu mets de côté chaque mois (avec les apports des autres membres du foyer s'il y en a, comme l'Insee rapporte l'épargne à tout le revenu disponible).", example: "3 000 € de revenus, 450 € épargnés : 15 %." },
} satisfies Record<string, HelpEntry>;

/** Payslip (Revenus et impôt › Salaire): one field = one line of the "clarifié" (simplified-format) payslip. */
export const PAYSLIP_HELP: Record<string, HelpEntry> = {
  month: {
    title: "Mois du bulletin",
    text: "Le mois travaillé et payé. Un rappel versé plus tard reste sur le bulletin du mois où il est payé.",
    where: "En haut du bulletin : « Période du 01/03 au 31/03 » ou « Mars 2026 ».",
  },
  employer: {
    title: "Employeur",
    text: "Sert à séparer deux emplois du même mois et à suivre tes changements de poste.",
    where: "En haut à gauche du bulletin, avec l'adresse et le SIRET.",
  },
  gross_cents: {
    title: "Salaire brut",
    text: "Ta rémunération avant cotisations, primes du mois comprises.",
    example: "Salaire de base 3 200 € + prime 300 € : brut 3 500 €.",
    where: "Ligne « Salaire brut » ou « Total brut », juste après les éléments de rémunération.",
  },
  net_before_tax_cents: {
    title: "Net à payer avant impôt",
    text: "Le salaire après cotisations, avant le prélèvement à la source. C'est lui qui sert à comparer tes années, quel que soit ton taux d'impôt. Avant 2019, il n'y avait pas de prélèvement : le « net à payer » suffit, ce champ n'est pas demandé.",
    example: "Brut 3 500 € − 760 € de cotisations : 2 740 €.",
    where: "Ligne « Net à payer avant impôt sur le revenu », en gras vers le bas du bulletin.",
  },
  net_taxable_cents: {
    title: "Net imposable",
    text: "Le montant déclaré aux impôts : un peu plus que le net, car une partie de la CSG et (depuis 2013) la part de mutuelle payée par l'employeur sont imposables. Les heures supplémentaires exonérées (2007-2012, puis depuis 2019) n'y sont pas. Ne le confonds pas avec le « montant net social » (depuis juillet 2023), qui sert à la CAF. Sert au plafond PER et à l'estimation de ta tranche d'impôt.",
    example: "Net avant impôt 2 740 € → net imposable 2 905 €.",
    where: "Ligne « Montant net imposable » ou « Net fiscal ». Ne prends pas la colonne des cumuls annuels.",
  },
  tax_cents: {
    title: "Impôt prélevé à la source",
    text: "L'impôt sur le revenu retenu par l'employeur ce mois-ci. Mets 0 si tu n'es pas imposable. Il n'existe que depuis janvier 2019 : sur un bulletin plus ancien, le champ n'est pas demandé (l'impôt se payait à part).",
    example: "Net imposable 2 905 € × taux de 5,4 % = 156,87 €.",
    where: "Ligne « Impôt sur le revenu prélevé à la source », colonne montant.",
  },
  tax_rate: {
    title: "Taux du prélèvement à la source",
    text: "Le taux appliqué par l'employeur : ton taux personnalisé, ou le taux neutre si tu as choisi de ne pas le communiquer.",
    example: "5,4 %.",
    where: "Sur la même ligne que l'impôt prélevé, colonne « Taux ».",
  },
  net_paid_cents: {
    title: "Net payé",
    text: "Ce qui arrive sur ton compte : le net avant impôt, moins l'impôt prélevé et ta part des titres-restaurant. Il doit correspondre au virement reçu.",
    example: "2 740 € − 156,87 € d'impôt − 54 € de titres-restaurant = 2 529,13 €.",
    where: "Dernière ligne du bulletin : « Net payé » ou « Net à payer au salarié ».",
  },
  bonus_cents: {
    title: "Primes du mois",
    text: "Primes, 13e mois et gratifications versés ce mois-ci, en brut. Elles sont déjà dans le brut : ce champ sert seulement à les repérer dans tes statistiques.",
    example: "Prime annuelle sur objectifs : 2 000 € brut en mars.",
    where: "Lignes « Prime… », « 13e mois », « Gratification » dans les éléments de rémunération.",
  },
  health_cents: {
    title: "Mutuelle (ta part)",
    text: "Ce que tu paies pour la complémentaire santé d'entreprise, chaque mois. L'employeur en paie au moins la moitié. Elle n'est obligatoire que depuis janvier 2016 : avant, laisse vide si ton bulletin n'en parle pas.",
    example: "36 € retenus sur ton salaire.",
    where: "Rubrique « Santé », ligne « Complémentaire santé », colonne « part salarié » ou « montant salarié ».",
  },
  provident_cents: {
    title: "Prévoyance (ta part)",
    text: "La cotisation qui te couvre en cas d'arrêt de travail long, d'invalidité ou de décès.",
    example: "22,50 € retenus sur ton salaire.",
    where: "Rubrique « Santé », ligne « Complémentaire incapacité, invalidité, décès » ou « Prévoyance », colonne salarié.",
  },
  meal_employee_cents: {
    title: "Titres-restaurant (ta part)",
    text: "Ce que tu paies de tes titres-restaurant : c'est retenu sur ton salaire net.",
    example: "20 titres de 9 € pris en charge à 50 % : 90 € retenus.",
    where: "Ligne « Titres-restaurant » ou « Tickets restaurant », sous le net avant impôt.",
  },
  meal_employer_cents: {
    title: "Titres-restaurant (part employeur)",
    text: "Ce que ton employeur paie de tes titres-restaurant : un complément de salaire sans impôt ni cotisations.",
    example: "20 titres de 9 € pris en charge à 50 % : 90 € offerts.",
    where: "Même ligne, colonne « part patronale » ; parfois absente du bulletin (laisse vide).",
  },
  employer_cost_cents: {
    title: "Coût total pour l'employeur",
    text: "Ton brut plus les cotisations patronales : ce que tu coûtes vraiment à ton employeur. Utile pour négocier ou comparer avec une mission en indépendant.",
    example: "Brut 3 500 € + 1 400 € de cotisations patronales : 4 900 €.",
    where: "Ligne « Total versé par l'employeur » ou « Coût global », en bas du bulletin.",
  },
  net_verse_moyen: {
    title: "Net versé moyen",
    text: "La moyenne des 12 derniers mois de ce qui arrive sur ton compte, primes lissées et impôt à la source déjà retiré. C'est ce chiffre que suit ton budget.",
    example: "11 mois à 2 500 € et une prime de 1 200 € en décembre : 2 600 € par mois.",
  },
  extra: {
    source: ["employee_savings", "profit_sharing"],
    title: "Épargne salariale et primes hors bulletin",
    text: "L'intéressement et la participation sont versés une fois par an, en général au printemps. Placés sur le PEE (bloqué 5 ans) ou le PER collectif (bloqué jusqu'à la retraite, sauf cas prévus), ils échappent à l'impôt sur le revenu dans la limite de 36 675 € par an en 2027. L'abondement est ce que ton employeur ajoute à tes versements. Jusqu'au 28/12/2027, tu peux débloquer une seule fois jusqu'à 7 500 € d'intéressement et de participation placés avant 2027, pour acheter un bien ou un service (pas depuis un PER).",
    example: "Intéressement 2025 de 1 800 € placé sur le PEE en mai 2026, abondé de 900 €.",
    where: "Sur le site de ton teneur de compte (Amundi, Natixis Interépargne, Esalia…) ou le courrier de choix d'affectation.",
  },
};

export type HelpKey =
  | keyof typeof STATIC
  | `glossary.${keyof typeof GLOSSARY}`
  | "account.value"
  | "account.invested"
  | "account.fee";

export function helpFor(key: HelpKey, ctx: HelpCtx = {}): HelpEntry {
  switch (key) {
    case "account.value":
      return accountValue(ctx);
    case "account.invested":
      return accountInvested(ctx);
    case "account.fee":
      return accountFee(ctx);
  }
  if (key.startsWith("glossary.")) return GLOSSARY[key.slice(9) as keyof typeof GLOSSARY];
  return STATIC[key as keyof typeof STATIC];
}


/** Inheritance excluding life insurance (Transmission). */
export const SUCCESSION_HELP: Record<string, HelpEntry> = {
  civil_recall: {
    title: "Donations rapportées",
    source: "civil_recall",
    text: "Une donation faite à un héritier en avance sur sa part, quel que soit son âge, est ajoutée à la succession pour calculer la part de chacun, puis retirée de ce qu'il reçoit : les enfants sont traités à égalité. Les droits portent sur ce que chacun reçoit vraiment. Thunes compte chaque don à sa valeur du jour du don ; le notaire retient la valeur du bien au moment du partage (pour une somme d'argent, le montant donné). Pas de rapport pour une donation-partage, un présent d'usage ou un don « hors part successorale ».",
    example: "300 000 € à partager entre deux enfants, dont l'une a reçu 100 000 € : 200 000 € chacun, elle reçoit 100 000 € et son frère 200 000 €.",
  },
  gross: {
    title: "Comptes et biens de la personne",
    source: "marriage_contract",
    text: "Sa part de chaque compte et de chaque bien, à leur valeur d'aujourd'hui, sans l'assurance vie ni le PER d'assurance (versés à part). Mariés sans contrat : la moitié de ce qui a été acheté, et ce qu'il a reçu par donation ou héritage en entier ; communauté universelle : la moitié de tout. Un usufruit s'éteint au décès et ne compte pas.",
    example: "Moitié d'un appartement à 400 000 € + livret de 20 000 € : 220 000 €.",
  },
  main_home: {
    source: "inheritance_calculation",
    title: "Abattement de 20 % sur la résidence principale",
    text: "Si le conjoint, le partenaire de PACS, un enfant mineur, ou un enfant majeur protégé ou handicapé vit encore dans la résidence principale au décès, sa valeur est réduite de 20 % pour le calcul des droits. Thunes compte les enfants de ton foyer, et le handicap indiqué dans leur fiche.",
    example: "Part de 250 000 € de la résidence principale : 200 000 € retenus.",
  },
  debts: {
    source: "inheritance_calculation",
    title: "Dettes déductibles",
    text: "Le capital restant dû des crédits, sauf la part que l'assurance emprunteur rembourse au décès (selon la quotité de la personne décédée).",
    example: "Prêt de 200 000 € assuré à 50 % sur la tête du défunt : 100 000 € de dette déductible.",
  },
  funeral: {
    source: "inheritance_calculation",
    title: "Frais d'obsèques",
    text: "Déductibles sans justificatif dans la limite de 1 500 € (plus avec les factures).",
  },
  allowance: {
    source: "inheritance_tax",
    title: "Abattement",
    text: "Part reçue sans droits : 100 000 € par enfant et par parent, diminués des donations de moins de 15 ans. Ceux qui remplacent un enfant décédé, ou qui renonce, se partagent ce qui reste de son abattement. Le conjoint marié ou pacsé est exonéré.",
    example: "Donation de 40 000 € il y a 6 ans : il reste 60 000 € d'abattement.",
  },
  unsure: {
    source: ["inheritance_tax", "fiscal_recall"],
    title: "Droits à confirmer",
    text: "Trois points que les fiches officielles ne tranchent pas. Un petit-enfant déjà gratifié : l'abattement de 1 594 € de la succession reste-t-il dû quand la donation a utilisé celui de 31 865 € ? Un héritier qui vient à la place de son parent : les donations faites à ce parent réduisent-elles l'abattement qu'il reprend ? Des neveux seuls à la place de l'unique frère ou sœur : son barème (35 % puis 45 %) ou 55 % ? Thunes compte le montant le plus élevé et affiche l'autre.",
    example: "Petit-enfant qui a reçu 31 865 € en 2020, puis un legs de 50 000 € : 8 194 € de droits, ou 7 876 € si les 1 594 € restent dus.",
  },
};

/** Donations › what can still be given, envelope by envelope. */
export const GIFT_HELP: Record<string, HelpEntry> = {
  allowance: {
    source: "gift_tax",
    title: "L'abattement",
    text: "Ce que tu peux donner sans droits à une même personne, quelle que soit la forme du don : argent, maison, titres, en pleine propriété ou en nue-propriété. 100 000 € par parent et par enfant, 31 865 € d'un grand-parent à un petit-enfant, 80 724 € entre époux ou partenaires de PACS, 15 932 € entre frères et sœurs, 7 967 € pour un neveu ou une nièce. Chaque don l'entame ; il se reconstitue 15 ans après.",
    example: "Tu as donné 40 000 € à ta fille en 2020 : il te reste 60 000 € jusqu'en 2035, puis à nouveau 100 000 €.",
  },
  family_cash: {
    source: ["gift_exemptions", "gift_tax", "cash_gifts_2027", "cash_gifts_2027_report"],
    title: "Le don d'argent en plus (don familial)",
    text: "Un don d'argent à un majeur (ou émancipé) : enfant, petit-enfant, arrière-petit-enfant, ou neveu ou nièce si tu n'as pas de descendant. En 2027 : 70 000 € sans droits par donateur, quel que soit son âge, puis 6 % jusqu'à 150 000 €. Les autres années : 31 865 € et un donateur de moins de 80 ans. L'enveloppe se recharge 15 ans après chaque don.",
    more: "En 2027, 300 000 € reçus au plus par personne ; 5 % au lieu de 6 % si le bénéficiaire verse au moins 1,1 % de la somme à certains organismes d'intérêt général ; la part à 6 % n'entame pas l'abattement. À confirmer : la loi, l'exemple officiel et le rapport du Sénat appliquent ces 6 % sans abattement, l'administration ne l'a pas encore commenté. Thunes affiche les deux montants.",
    example: "Un parent de 85 ans donne 90 000 € à sa fille en 2027 : 70 000 € sans droits, 20 000 € à 6 %, soit 1 200 €. S'il avait donné 30 000 € en 2025, il resterait 40 000 € sans droits.",
    where: "À déclarer dans le mois sur impots.gouv.fr (ou formulaire 2735).",
  },
  housing: {
    source: "gift_exemptions",
    title: "Le don pour un logement neuf ou des travaux",
    text: "Dispositif terminé : il valait pour l'argent versé du 15/02/2025 au 31/12/2026, jusqu'à 100 000 € par donateur et 300 000 € par bénéficiaire, à un enfant, petit-enfant ou arrière-petit-enfant (à défaut, un neveu ou une nièce). Le bénéficiaire devait s'en servir dans les 6 mois pour un logement neuf ou des travaux de rénovation énergétique de sa résidence principale, à garder 5 ans. Enregistre ici les dons déjà faits : ils n'entament pas l'abattement.",
  },
  amount: {
    source: "gift_tax",
    title: "Montant du don",
    text: "La valeur de ce qui est donné, le jour du don. Pour une nue-propriété, la valeur de la pleine propriété réduite selon l'âge du donateur (barème fiscal) : saisis-la dans « Enregistrer une donation », qui fait le calcul.",
    example: "Virement de 50 000 € à ta fille : 50 000 €.",
  },
  recalled: {
    source: "gift_tax",
    title: "Ce qui compte encore",
    text: "Les dons de moins de 15 ans qui entament l'abattement. Le don d'argent en plus, l'enveloppe logement et les présents d'usage (cadeaux d'anniversaire proportionnés) n'en font pas partie.",
  },
};

/** Transmission › overview: estate, life insurance and gifts together. */
/** Death covers (prévoyance), Transmission › Assurance vie, PER, prévoyance. */
export const COVER_HELP: Record<string, HelpEntry> = {
  what: {
    title: "La prévoyance",
    source: "death_cover_tax",
    text: "Une assurance, pas une épargne : elle ne rapporte rien et on ne peut rien en retirer. Si l'assuré décède, l'assureur verse un capital aux bénéficiaires de la clause, hors succession. Elle couvre aussi souvent l'arrêt de travail et l'invalidité. Celle de ton employeur (contrat collectif) n'est pas soumise au prélèvement de l'assurance vie : le capital arrive sans droits.",
    example: "Capital de 300 % du salaire brut, salaire de 45 000 € : 135 000 € versés à ton conjoint, sans droits.",
    where: "Notice d'information remise par ton employeur (ou ton espace en ligne chez l'assureur). Ta part de cotisation figure sur ta fiche de paie, ligne « Prévoyance ».",
  },
  kind: {
    title: "Type de contrat",
    source: "death_cover_tax",
    text: "Collectif : souscrit par ton employeur pour les salariés (ou contrat Madelin d'indépendant). Hors prélèvement de l'assurance vie. Individuel : une assurance décès que tu as prise toi-même ; seule la prime de la dernière année compte pour l'abattement de 152 500 € par bénéficiaire, donc en pratique pas de droits non plus.",
  },
  capital: {
    title: "Capital décès",
    text: "Souvent un pourcentage du salaire brut annuel (le « salaire de référence » du contrat), parfois majoré selon ta situation de famille ou par enfant à charge. Certains contrats le doublent en cas d'accident : Thunes compte le capital de base.",
    example: "300 % du salaire + 100 % par enfant à charge, 2 enfants, salaire 40 000 € : 500 % × 40 000 € = 200 000 €.",
    where: "Notice d'information, tableau des garanties, ligne « Décès toutes causes ».",
  },
  salary: {
    title: "Salaire de référence",
    text: "Le brut des douze derniers mois, en général. Laisse vide : Thunes l'additionne d'après tes bulletins de paie (et l'extrapole s'il en manque).",
  },
  dependents: {
    title: "Enfants à charge",
    text: "Au sens de ton contrat (la notice dit jusqu'à quel âge, et s'ils doivent étudier). Laisse vide : Thunes compte les enfants mineurs de l'assuré.",
  },
  premium: {
    title: "Prime annuelle",
    source: "death_cover_tax",
    text: "Contrat individuel seulement : ce que tu paies par an. C'est elle, et non le capital, qui entre dans le calcul des droits au décès.",
  },
  ends: {
    title: "Fin de la garantie",
    text: "Un contrat d'employeur s'arrête quand tu quittes l'entreprise (avec parfois un maintien temporaire, la portabilité) ou à la retraite. Indique la date si tu la connais : après, Thunes ne compte plus le capital.",
  },
  annuities: {
    title: "Rentes",
    text: "En plus du capital, certains contrats versent une rente au conjoint (rente de conjoint) et une rente à chaque enfant jusqu'à un âge donné (rente éducation). Thunes les affiche à part : elles ne sont pas comptées dans ce que chacun reçoit.",
    where: "Notice d'information, lignes « Rente de conjoint » et « Rente éducation ».",
  },
  clause: {
    title: "Bénéficiaires",
    text: "Sans désignation de ta part, la clause type du contrat s'applique : le plus souvent ton conjoint ou partenaire de PACS, à défaut tes enfants à parts égales, à défaut tes héritiers (certains contrats ajoutent le concubin ou les parents). Tu peux désigner d'autres bénéficiaires auprès de l'assureur, par écrit.",
    where: "Notice d'information, article « Bénéficiaires du capital décès ».",
  },
};

export const ESTATE_HELP: Record<string, HelpEntry> = {
  horizon: {
    title: "Quand ?",
    text: "Aujourd'hui : les valeurs connues. Plus tard : chaque compte grandit à son rendement moyen attendu (celui des projections, frais déduits, le taux saisi pour un livret ou un PEL), les crédits sont remboursés selon leur tableau, chacun a vieilli (l'usufruit vaut moins) et les donations de plus de 15 ans ne réduisent plus l'abattement. Sans nouveaux versements ni donations.",
    example: "Dans 20 ans, une assurance vie de 200 000 € à 4 % vaut environ 438 000 €.",
  },
  bequests: {
    title: "Legs particuliers",
    source: ["will", "inheritance_tax"],
    text: "Un bien précis ou une somme laissés par testament à une personne. Le légataire ne paie pas les dettes de la succession, mais il paie des droits selon son lien avec toi (60 % pour quelqu'un sans lien de parenté, après 1 594 €). Un legs à un enfant s'ajoute à sa part ; un legs au conjoint compte dans ses droits. Avec des enfants, les legs ne peuvent pas dépasser la quotité disponible (la moitié avec un enfant, un tiers avec deux, un quart avec trois ou plus) ; sans enfant, un conjoint marié garde au moins un quart. Au-delà, Thunes les réduit.",
    example: "Ta montre à ton filleul et 10 000 € à une amie : ils sortent de la succession, tes enfants se partagent le reste.",
    where: "Dans ton testament (olographe ou chez le notaire).",
  },
  union: {
    source: "marriage_contract",
    title: "Ton régime",
    text: "Il dit ce qui entre dans la succession. Sans contrat : la moitié de ce que vous avez acheté pendant le mariage, plus ce qui est à la personne seule (possédé avant le mariage, reçu par donation ou héritage). Séparation de biens ou participation : sa part seulement. Communauté universelle : la moitié de tout. Avec attribution intégrale : rien au premier décès, tout va au survivant.",
    example: "Mariés sans contrat, maison achetée ensemble 400 000 € : 200 000 € dans la succession du premier.",
  },
  provision_married: {
    source: "last_survivor_gift",
    title: "Donation au dernier vivant",
    text: "Un acte chez le notaire qui augmente la part du conjoint. Avec des enfants, il peut alors choisir la quotité disponible en pleine propriété, 1/4 en pleine propriété et 3/4 en usufruit, ou l'usufruit de tout. Sans enfant, il peut recevoir tout. Coche la case si vous l'avez fait l'un pour l'autre.",
  },
  provision_will: {
    source: "heirs_with_children",
    title: "Testament en faveur de l'autre",
    text: "Sans testament, un partenaire de PACS ou un concubin n'hérite de rien. Avec un testament, il reçoit au plus la quotité disponible : la moitié avec 1 enfant, un tiers avec 2, un quart avec 3 ou plus, tout s'il n'y a pas d'enfant. Le partenaire de PACS est exonéré de droits ; le concubin paie 60 % après 1 594 €.",
  },
  option: {
    source: ["heirs_with_children", "demembrement"],
    title: "Le choix du conjoint",
    text: "Avec des enfants communs, le conjoint marié choisit au décès. Sans réponse de sa part dans les 3 mois après qu'un héritier le lui a demandé, c'est l'usufruit de tout. L'usufruit vaut d'autant moins qu'il est âgé (barème fiscal) : les enfants paient des droits sur la nue-propriété, puis récupèrent tout à son décès sans droits. Le quart en pleine propriété n'est pas taxé au premier décès (le conjoint est exonéré), mais il l'est au second, quand les enfants en héritent. Ce quart se calcule en ajoutant les donations que les enfants ont reçues en avance sur leur part.",
    example: "Conjoint de 65 ans, usufruit de tout : les enfants sont taxés sur 60 % de l'héritage aujourd'hui, et sur rien de plus au second décès.",
  },
  recipients: {
    title: "Ce que chacun reçoit",
    text: "Tout ce qui passe à une personne à ce décès : sa part de l'héritage, ce que le contrat de mariage attribue au conjoint, les assurances vie et PER dont elle est bénéficiaire. Les donations déjà faites sont rappelées à part : elles ont été reçues du vivant de la personne.",
  },
  keeps: {
    source: "marriage_contract",
    title: "Garde déjà",
    text: "Ce qui appartient déjà au survivant et n'entre pas dans la succession : sa moitié des biens communs ou achetés à deux, et ses propres comptes. Ce n'est pas un héritage : pas de droits.",
  },
  gifts: {
    title: "Déjà reçu en donation",
    text: "Toutes les donations enregistrées de la personne décédée vers ce proche. Celles de moins de 15 ans ont entamé son abattement : il paie donc plus de droits à la succession.",
  },
  inheritance: {
    source: ["heirs_with_children", "heirs_without_children", "heirs_orders"],
    title: "Héritage",
    text: "Sa part des comptes et biens hors assurance vie, à leur valeur pour les droits : un usufruit ou une nue-propriété est compté selon l'âge du conjoint (barème fiscal).",
  },
  insurance: {
    source: ["assurance_vie", "death_cover_tax"],
    title: "Assurance vie, PER et prévoyance",
    text: "Le capital versé par les contrats dont il est bénéficiaire, après prélèvements sociaux. Hors succession : la clause bénéficiaire décide, et chaque bénéficiaire a 152 500 € sans droits sur les versements faits avant 70 ans. Le capital décès d'une prévoyance d'employeur arrive sans droits.",
  },
  recovered: {
    source: "demembrement",
    title: "Récupère sans droits",
    text: "Au décès du conjoint qui avait l'usufruit, les enfants deviennent pleins propriétaires de ce dont ils avaient la nue-propriété. Ils ne paient rien de plus : les droits ont été payés au premier décès.",
  },
  second: {
    title: "Après les deux décès",
    text: "Le plus âgé est supposé décéder le premier, puis l'autre le même jour, aux valeurs de la date choisie (aujourd'hui ou plus tard). Le survivant transmet ses propres biens, plus ce qu'il a reçu en pleine propriété et en assurance vie au premier décès. C'est la vue qui permet de comparer les choix : un abattement de 100 000 € par enfant et par parent, deux fois.",
  },
  participation: {
    source: "marriage_contract",
    title: "Créance de participation",
    text: "En participation aux acquêts, au décès, le notaire compare ce que chaque époux a gagné pendant le mariage : son patrimoine d'aujourd'hui, moins ce qu'il avait avant le mariage et ce qu'il a reçu par donation ou héritage (« bien propre » dans la fiche du compte). Celui qui s'est le moins enrichi reçoit la moitié de la différence. Ce n'est pas un héritage : pas de droits sur cette somme. Thunes prend les valeurs d'aujourd'hui ; le notaire réévalue les biens d'avant le mariage.",
    example: "Tu as gagné 300 000 € pendant le mariage, ton conjoint 100 000 € : la succession du premier qui décède règle 100 000 € (ou les reçoit).",
  },
  own_property: {
    source: "marriage_contract",
    title: "Bien propre",
    text: "Mariés sans contrat, ce que tu possédais avant le mariage, ou ce que tu as reçu par donation ou héritage, reste à toi seul : il entre en entier dans ta succession, sans moitié pour ton conjoint. En participation aux acquêts, il ne compte pas dans ton enrichissement pendant le mariage. Les biens immobiliers reçus en donation ou en héritage sont déjà comptés ainsi.",
  },
  housing_right: {
    source: "survivor_housing",
    title: "Le droit de rester dans le logement",
    text: "Le conjoint marié peut rester dans la résidence principale au moins un an, et toute sa vie s'il le demande aux autres héritiers dans l'année. Le partenaire de PACS a un an, sauf testament contraire. Le concubin n'a aucun droit sans testament. Thunes ne le chiffre pas à part : il s'ajoute à ce que chacun reçoit.",
  },
  step_children: {
    source: "heirs_with_children",
    title: "Un enfant d'une autre union",
    text: "S'il y a un enfant qui n'est pas celui des deux, le conjoint marié n'a plus le choix de l'usufruit : il reçoit 1/4 en pleine propriété. Une donation au dernier vivant peut lui donner plus, mais cet enfant garde des recours sur sa réserve : fais-toi conseiller par un notaire.",
  },
  renounce: {
    source: ["inheritance_tax", "inheritance_allowances"],
    title: "Et s'il renonce à l'héritage ?",
    text: "Un héritier peut refuser sa part. Ses enfants la reçoivent à sa place et se partagent son abattement : l'héritage saute une génération avec une seule fois les droits. Sans enfant, sa part va aux autres héritiers. Renoncer à l'héritage ne change rien aux assurances vie.",
    example: "Ta fille renonce à 200 000 € : ses deux enfants reçoivent 100 000 € chacun, avec 50 000 € d'abattement chacun.",
    where: "Au tribunal ou chez un notaire, après le décès seulement.",
  },
  securities_per: {
    source: "per",
    title: "PER compte-titres",
    text: "Il existe deux sortes de PER. Le PER d'assurance (le plus courant) a une clause bénéficiaire. Le PER ouvert en banque ou chez un courtier est un compte-titres : pas de clause, il entre dans ta succession avec tes autres comptes.",
    where: "Contrat ou relevé annuel : « contrat d'assurance de groupe » pour un PER d'assurance, « compte-titres » sinon.",
  },
  limits: {
    source: ["heirs_without_children", "heirs_orders"],
    title: "Ce que Thunes ne calcule pas",
    text: "Les legs universels d'un testament, l'adoption simple, les exonérations partielles (entreprise, bois, terres agricoles), un proche ou un bien à l'étranger, les dettes autres que les crédits. Pour une décision, fais valider le chiffrage par un notaire.",
    more: "Aussi : les récompenses entre la communauté et chaque époux ; la valeur au jour du partage des biens donnés (Thunes garde celle du jour du don) ; les droits de retour, celui des parents sur ce qu'ils t'ont donné, celui des frères et sœurs sur la moitié des biens de famille quand le défunt marié n'a ni enfant ni parent ; côté assurance vie, les contrats « vie-génération » et les unités de compte réservées (loi de finances pour 2027). Un proche dont tu n'as pas dit le côté (père ou mère) est placé du côté où il n'y a personne d'autre. Plus tard, chaque compte grandit à son rendement moyen attendu, sans nouveaux versements : un ordre de grandeur.",
  },
  matrimonial: {
    source: "marriage_contract",
    title: "Par le contrat de mariage",
    text: "Avec la communauté universelle et l'attribution intégrale, le survivant reçoit toute la communauté : ce n'est pas un héritage, il n'y a ni succession ni droits.",
  },
};

/** Avis d'impôt (tax notice; Revenus et impôt › Mon impôt): it prevails over the estimate. */
export const TAX_HELP: Record<string, HelpEntry> = {
  read_notice: {
    source: ["tax_notice_2ddoc", "twoddoc"],
    title: "Lire mon avis d'impôt",
    text: "Dépose le PDF téléchargé sur impots.gouv.fr (ou une photo nette de la première page). Thunes lit le code 2D-Doc imprimé en haut de l'avis : signé par les impôts, il garantit l'année, le revenu fiscal de référence et le nombre de parts. Le reste (revenu imposable, plafond épargne retraite, réductions et crédits) est lu dans le texte. Tu peux aussi glisser le fichier sur la carte. Tout se fait dans Thunes, rien n'est envoyé.",
    example: "Avis 2025 sur les revenus 2024 : 2 déclarants, 3 parts, plafonds épargne retraite des deux déclarants additionnés.",
    where: "impots.gouv.fr › Espace particulier › Documents › Avis d'impôt (PDF).",
  },
  year: {
    source: "income_tax_brochure",
    title: "Année des revenus",
    text: "L'avis reçu à l'été porte sur les revenus de l'année précédente.",
    example: "Avis reçu en août 2026 : revenus 2025.",
    where: "En haut de l'avis : « Avis d'impôt 2026 sur les revenus de l'année 2025 ».",
  },
  taxable: {
    source: "income_tax_brochure",
    title: "Revenu net imposable",
    text: "Le total de tes revenus après l'abattement de 10 % sur les salaires et les déductions (versements PER, pensions alimentaires…). C'est la base de l'impôt.",
    example: "Deux salaires de 30 000 € nets imposables : environ 54 000 € après abattement.",
    where: "Avis d'impôt, cadre « Détail des revenus », ligne « Revenu net imposable » (ou « Revenu imposable »).",
  },
  rfr: {
    source: ["income_tax_brochure", "lep"],
    title: "Revenu fiscal de référence",
    text: "Sert à vérifier tes droits : LEP, exonérations, aides. Il ajoute au revenu imposable certains revenus exonérés ou taxés à part (plus-values, dividendes au prélèvement forfaitaire).",
    example: "Pour ouvrir un LEP, il doit rester sous un plafond qui dépend de ton nombre de parts.",
    where: "Avis d'impôt, première page, cadre « Vos références », ligne « Revenu fiscal de référence ».",
  },
  parts: {
    source: "income_tax_brochure",
    title: "Nombre de parts",
    text: "Le quotient familial : 1 part par adulte imposé, une demi-part pour chacun des deux premiers enfants, une part entière à partir du troisième. Une garde alternée compte pour moitié.",
    example: "Couple marié avec 2 enfants : 3 parts.",
    where: "Avis d'impôt, première page, « Nombre de parts ».",
  },
  withholding: {
    source: "income_tax_brochure",
    title: "Taux de prélèvement à la source",
    text: "Le taux appliqué à ton salaire chaque mois. Il est recalculé chaque septembre d'après ce dernier avis.",
    example: "7,5 % sur 3 000 € nets imposables : 225 € retenus par mois.",
    where: "Avis d'impôt, dernière page « Votre taux de prélèvement à la source », ou ton bulletin de paie.",
  },
  per_room: {
    source: ["per", "income_tax_brochure"],
    title: "Plafond épargne retraite disponible",
    text: "Ce que tu peux verser sur un PER cette année en le déduisant de tes revenus, reports des années passées compris. Il ne vaut que pour l'année indiquée : l'année suivante, Thunes l'estime en attendant ton nouvel avis. Pour un couple, additionne les deux montants (on peut mutualiser).",
    example: "Avis 2026 : plafond de l'année de 4 710 € + 3 900 € non utilisés des années passées, soit 8 610 € pour les versements de 2026.",
    where: "Avis d'impôt, dernière page, cadre « Plafond épargne retraite », colonne « Plafond pour les cotisations versées en… ».",
  },
  extra_part: {
    source: "income_tax_brochure",
    title: "La part en plus",
    text: "L'économie d'impôt de chaque demi-part est plafonnée, et ce plafond dépend de sa raison. Avec la bonne réponse, ton impôt est calculé juste.",
    where: "Ta déclaration, cadre « Situation du foyer » : case L (enfant élevé seul), P ou F (invalidité), W ou S (ancien combattant).",
  },
  lives_alone: {
    source: "income_tax_brochure",
    title: "Je vis seul(e) avec mes enfants",
    text: "Case T de la déclaration : un parent qui élève seul ses enfants a une demi-part en plus. Elle n'est pas due en concubinage.",
    where: "Ta déclaration de revenus, cadre « Situation du foyer », case T.",
  },
  reductions: {
    source: "income_tax_brochure",
    title: "Réductions d'impôt",
    text: "Dons aux associations, investissement locatif (Pinel, Denormandie), souscription au capital de PME… Elles diminuent l'impôt mais ne sont jamais remboursées : si ton impôt est déjà effacé par elles, un versement PER ne te fait rien gagner.",
    example: "1 000 € de dons : 660 € de réduction d'impôt.",
    where: "Avis d'impôt, cadre « Détail du calcul », ligne « Réductions d'impôt ». Additionne-les si l'avis les détaille.",
  },
  credits: {
    source: "income_tax_brochure",
    title: "Crédits d'impôt",
    text: "Emploi d'un salarié à domicile (ménage, jardinage), garde d'enfant de moins de 6 ans… Ils sont remboursés même si tu ne paies pas d'impôt : ils ne changent donc rien à l'intérêt du PER. Thunes les note pour te le montrer.",
    example: "4 000 € de ménage à domicile : 2 000 € de crédit d'impôt.",
    where: "Avis d'impôt, cadre « Détail du calcul », ligne « Crédits d'impôt » (ou « Restitution »).",
  },
};

/** PER advice: where the figures come from (engine salary::per). */
/**
 * Income tax return guide (Mon impôt): one entry per `help` key
 * of the boxes from the engine's salary::declaration. Rules for 2026 income (return
 * filed in spring 2027), audit thunes/audits/audit-metier-declaration.md.
 */
export const DECLARATION_HELP: Record<string, HelpEntry> = {
  guide: {
    source: ["income_tax_scale", "income_tax_brochure"],
    title: "Guide de ma déclaration",
    text: "Thunes relit ce qu'il sait de ton année (bulletins, factures, PER, loyers, dividendes, cryptos, comptes, dépenses) et liste les cases qui te concernent. Les gains sont estimés avec ton impôt actuel.",
    example: "4 000 € versés sur un PER, revenu imposable de 40 000 € pour une part : environ 1 200 € d'impôt en moins (calcul exact fait par Thunes), à condition de remplir la case 6NS.",
    where: "Sur impots.gouv.fr, espace particulier, « Déclarer mes revenus », d'avril à début juin selon ton département.",
  },
  total: {
    source: "tax_breaks_cap",
    title: "Ce que ta déclaration peut te faire gagner",
    text: "Le gain de toutes les lignes ensemble : déductions d'abord, puis réductions dans la limite de l'impôt restant, puis crédits, avec le plafond global de 10 000 € par an. Il peut donc être plus petit que la somme des lignes. Les lignes « si ça te concerne » ne sont pas comptées. L'amende évitée est celle des comptes à l'étranger non déclarés.",
  },
  groupe_oublier: {
    source: "income_tax_brochure",
    title: "À ne pas oublier",
    text: "Ces revenus ou ces comptes ne sont pas préremplis par les impôts : sans toi, les cases restent vides, et un oubli peut coûter un redressement ou une amende.",
  },
  groupe_gagner: {
    source: "income_tax_brochure",
    title: "Peut te faire gagner de l'argent",
    text: "Des dépenses et des options qui baissent ton impôt. Un crédit d'impôt est versé même si tu ne paies pas d'impôt ; une réduction ne peut pas dépasser ton impôt.",
  },
  groupe_verifier: {
    source: "income_tax_brochure",
    title: "À vérifier",
    text: "Les impôts préremplissent ces montants d'après ce que déclarent ton employeur, ta caisse de retraite ou ta banque. Compare-les avec ce que Thunes connaît ; corrige seulement s'ils sont faux.",
  },
  groupe_regarder: {
    source: "income_tax_brochure",
    title: "À regarder si ça te concerne",
    text: "Des choix qui ne sont intéressants que dans certaines situations : Thunes ne sait pas trancher pour toi, réponds à la question.",
  },
  micro: {
    source: ["income_tax_brochure", "micro_thresholds"],
    title: "Chiffre d'affaires micro-entrepreneur",
    text: "Chiffre d'affaires hors taxes encaissé du 1er janvier au 31 décembre, pas le bénéfice : les impôts retirent l'abattement (71 % vente, 50 % services, 34 % libéral). Avec le versement libératoire, il se déclare aussi, dans les cases 5TA, 5TB ou 5TE.",
    example: "Graphiste en micro BNC, 30 000 € encaissés sans versement libératoire : 30 000 € en case 5HQ, imposés sur 19 800 €.",
    where: "Annexe 2042 C PRO, rubrique « Revenus des professions non salariées », régime micro. Ton total encaissé est aussi sur autoentrepreneur.urssaf.fr.",
  },
  reel: {
    source: "income_tax_brochure",
    title: "Activité au réel",
    text: "Au réel, le bénéfice se calcule sur une déclaration professionnelle (2031 en BIC, 2035 en BNC), déposée avant la déclaration de revenus, puis se reporte sur la 2042 C PRO.",
    where: "Liasse fiscale établie par toi ou ton comptable.",
  },
  per: {
    source: ["per", "income_tax_brochure"],
    title: "Versements sur un PER",
    text: "Les versements sur un plan d'épargne retraite individuel se déduisent du revenu imposable, dans la limite de ton plafond. Ils ne sont pas toujours préremplis : sans la case, pas de déduction. Depuis 2026, les versements faits à partir de 70 ans ne sont plus déductibles.",
    example: "3 000 € versés, revenu imposable de 36 000 € pour une part : environ 900 € d'impôt en moins.",
    where: "Attestation fiscale de ton assureur ou de ta banque (février). Cases 6NS (déclarant 1), 6NT (déclarant 2). Ton plafond est sur ton avis d'impôt.",
  },
  per_mutualisation: {
    source: ["per", "income_tax_brochure"],
    title: "Mutualiser les plafonds PER",
    text: "Un couple marié ou pacsé peut additionner ses plafonds : si l'un verse plus que son propre plafond, la case 6QR lui permet d'utiliser celui de l'autre.",
    example: "Robin verse 10 000 € pour un plafond de 6 000 €, Léa a 5 000 € de plafond inutilisé : avec 6QR, les 10 000 € sont déductibles.",
    where: "Déclaration 2042, rubrique « Charges déductibles », case 6QR à cocher.",
  },
  pension_alimentaire: {
    source: "income_tax_brochure",
    title: "Pension alimentaire versée",
    text: "Une pension versée à un enfant majeur (case 6EL, plafonnée par enfant) ou à un enfant mineur ou un ex-conjoint en vertu d'un jugement (case 6GU) se déduit du revenu. Elle est imposable chez celui qui la reçoit.",
    example: "300 € par mois à un étudiant de 20 ans non rattaché : 3 600 € en case 6EL.",
    where: "Tes virements, le jugement ou la convention de divorce.",
  },
  enfant_majeur: {
    source: ["adult_child", "adult_child_pension"],
    title: "Enfant majeur : rattacher ou déduire",
    text: "Un enfant majeur de moins de 21 ans (25 ans s'il étudie) peut être rattaché à ta déclaration (une demi-part, avantage plafonné) ou rester seul, et tu déduis alors l'aide que tu lui verses. S'il vit chez toi, un forfait de 4 165 € est admis sans justificatif (revenus 2026). Pas les deux à la fois. À partir de septembre 2027, certains étudiants de plus de 20 ans dont les parents ont des revenus élevés perdent aussi leur aide au logement.",
    example: "Forte tranche (41 %) : 4 165 € déduits font gagner environ 1 708 €, une demi-part au plus 1 847 € : à comparer.",
    where: "Déclaration 2042, case 6EL ; ton enfant fait sa propre déclaration et y reporte la pension reçue.",
  },
  scolarite: {
    source: "school_fees",
    title: "Frais de scolarité",
    text: "Supprimée par la loi de finances 2027 : Thunes ne la compte plus à partir des revenus 2026 (année à confirmer à la sortie de la déclaration 2027). Pour les revenus 2025 et avant : réduction d'impôt forfaitaire par enfant à charge scolarisé au 31 décembre : 61 € au collège, 153 € au lycée, 183 € dans le supérieur. On indique le nombre d'enfants dans chaque case, pas un montant. Une réduction diminue l'impôt sans jamais être remboursée.",
    example: "Un collégien et un lycéen : 1 en case 7EA, 1 en case 7EC, 214 € de moins.",
    where: "Annexe 2042 RICI, rubrique « Enfants à charge poursuivant leurs études ».",
  },
  emploi_domicile: {
    source: "income_tax_brochure",
    title: "Emploi à domicile",
    text: "Ménage, soutien scolaire, garde d'enfant à domicile, jardinage, aide aux personnes âgées : crédit d'impôt de 50 % des dépenses, aides déduites, dans la limite de 12 000 € par an, plus 1 500 € par enfant à charge ou par membre du foyer de plus de 65 ans (15 000 € au plus ; la première année, 15 000 € et jusqu'à 18 000 €). Un crédit est remboursé même si tu ne paies pas d'impôt.",
    example: "2 400 € de ménage déclarés en CESU : 1 200 € de crédit.",
    where: "Attestation fiscale du CESU ou de l'organisme (février). Annexe 2042 RICI, case 7DB (7DQ la première année). L'avance immédiate déjà perçue est préremplie.",
  },
  garde_enfant: {
    source: "income_tax_brochure",
    title: "Garde d'un jeune enfant hors du domicile",
    text: "Crèche, micro-crèche, assistante maternelle, garderie : crédit de 50 % des frais retenus dans la limite de 3 500 € par enfant de moins de 6 ans au 1er janvier (1 750 € de crédit au plus), hors repas et après déduction du complément de libre choix (CMG) de la CAF. Remboursé même sans impôt.",
    example: "4 200 € de crèche, 600 € de CMG : 3 500 € retenus, 1 750 € de crédit.",
    where: "Attestation annuelle de la crèche, ou relevé Pajemploi. Annexe 2042 RICI, cases 7GA, 7GB, 7GC (une par enfant).",
  },
  dons: {
    source: "income_tax_brochure",
    title: "Dons aux associations",
    text: "Réduction de 66 % des dons aux organismes d'intérêt général, dans la limite de 20 % du revenu imposable. 75 % jusqu'à 2 000 € pour les organismes d'aide aux personnes en difficulté (repas, logement, soins). Une réduction ne peut pas dépasser ton impôt et n'est pas remboursée.",
    example: "200 € aux Restos du cœur et 100 € à une autre association : 150 € + 66 € = 216 € d'impôt en moins.",
    where: "Reçus fiscaux des associations. Annexe 2042 RICI, cases 7UD (75 %) et 7UF (66 %).",
  },
  foncier_micro: {
    source: "income_tax_brochure",
    title: "Loyers au micro-foncier",
    text: "Jusqu'à 15 000 € de loyers bruts dans l'année (location vide), tu déclares le brut et les impôts retirent 30 % pour les charges. Les charges récupérables payées par le locataire ne comptent pas.",
    example: "800 € de loyer par mois : 9 600 € en case 4BE, imposés sur 6 720 €.",
    where: "Tes quittances ou tes relevés. Déclaration 2042, rubrique « Revenus fonciers », case 4BE.",
  },
  foncier_option_reel: {
    source: ["income_tax_brochure", "property_deficit"],
    title: "Régime réel des revenus fonciers",
    text: "Au réel, tu déduis tes vraies charges : intérêts et assurance d'emprunt, taxe foncière, assurance, travaux, frais de gestion. Intéressant si elles dépassent 30 % des loyers, souvent les premières années d'un crédit. Si elles dépassent les loyers, la perte due à l'emprunt se déduit des loyers des 10 années suivantes, le reste de tes autres revenus jusqu'à 10 700 € par an. Le choix vaut pour 3 ans.",
    example: "9 600 € de loyers, 4 300 € d'intérêts et d'assurance : 5 280 € imposés au lieu de 6 720 €.",
    where: "Déclaration 2044, puis case 4BA de la 2042. Intérêts : tableau d'amortissement ou attestation annuelle de la banque.",
  },
  foncier_reel: {
    source: "income_tax_brochure",
    title: "Loyers au régime réel",
    text: "Au-delà de 15 000 € de loyers bruts, la déclaration 2044 est obligatoire : on y déclare les loyers et on déduit les charges réelles.",
    where: "Déclaration 2044 (en ligne, rubrique « Revenus fonciers »), résultat reporté en 4BA.",
  },
  dividendes: {
    source: ["investment_income", "income_tax_brochure"],
    title: "Dividendes préremplis",
    text: "Ta banque française déclare tes dividendes et coupons, et a déjà retenu un acompte de 12,8 % (sauf dispense). Vérifie le prérempli : le brut en 2DC, l'acompte en 2CK.",
    where: "Imprimé fiscal unique (IFU) envoyé par ta banque en février, rubrique « Revenus de capitaux mobiliers ».",
  },
  dividendes_etranger: {
    source: "income_tax_brochure",
    title: "Dividendes d'un courtier étranger",
    text: "Un courtier sans IFU français (Trade Republic Allemagne, Degiro, Interactive Brokers…) ne déclare rien pour toi : reporte le brut et, si tu l'as payé, l'acompte de 12,8 % (formulaire 2778-DIV).",
    example: "300 € de dividendes bruts en 2026 : 300 € en case 2DC.",
    where: "Relevé fiscal annuel du courtier. Cases 2DC (dividendes), 2TR (intérêts), 2CK (acompte payé).",
  },
  option_bareme: {
    source: ["investment_income", "income_tax_brochure", "securities_sale"],
    title: "Option pour le barème (case 2OP)",
    text: "Par défaut, dividendes et intérêts sont taxés à 12,8 % (plus les prélèvements sociaux). L'option pour le barème applique ta tranche, avec un abattement de 40 % sur les dividendes : gagnante si ta tranche est de 0 ou 11 %. Elle vaut pour tous les revenus de placement du foyer de l'année. Pour les revenus 2027 et suivants, tu pourras y renoncer par réclamation si elle se révèle défavorable ; pour ceux de 2026, compare avant de cocher.",
    example: "1 000 € de dividendes, tranche à 11 % : 66 € au barème au lieu de 128 €.",
    where: "Déclaration 2042, case 2OP. Le simulateur d'impôts permet de comparer avant de cocher.",
  },
  crypto_2086: {
    source: "income_tax_brochure",
    title: "Ventes de cryptos (2086)",
    text: "Chaque vente de cryptos contre des euros ou un bien se déclare sur le formulaire 2086 ; le total va en case 3AN (plus-value) ou 3BN (moins-value). Pas d'impôt si le total des ventes de l'année ne dépasse pas 305 €, mais la 2086 se joint quand même. Les échanges entre cryptos ne sont pas imposables.",
    where: "Mes cryptos › Déclarer : Thunes a préparé chaque ligne du formulaire.",
  },
  crypto_3cn: {
    source: ["crypto", "income_tax_brochure"],
    title: "Option pour le barème des cryptos (3CN)",
    text: "La plus-value crypto est taxée à 12,8 % par défaut. Si ta tranche est plus basse, l'option 3CN applique le barème, indépendamment de l'option 2OP des dividendes. Elle porte sur toutes les ventes de cryptos du foyer de l'année et ne se retire pas une fois la déclaration faite.",
    where: "Annexe 2042 C, case 3CN.",
  },
  crypto_3916bis: {
    source: ["crypto", "income_tax_brochure"],
    title: "Comptes crypto à l'étranger (3916-bis)",
    text: "Un compte ouvert sur une plateforme étrangère (Coinbase, Binance, Kraken…) se déclare chaque année, même sans vente et même vide. L'oubli coûte 750 € par compte, ou 1 500 € si tes comptes crypto à l'étranger ont dépassé 50 000 € ensemble dans l'année. Un portefeuille personnel (Ledger, Metamask) ne se déclare pas.",
    where: "Sur impots.gouv.fr, Annexes › « 3916-3916 bis », et case 8UU cochée. Mes cryptos › Déclarer pré-remplit chaque compte.",
  },
  comptes_etranger: {
    source: "income_tax_brochure",
    title: "Comptes et contrats à l'étranger (3916)",
    text: "Tout compte bancaire, de paiement ou titres ouvert, utilisé ou fermé à l'étranger dans l'année se déclare, même sans argent dessus (Revolut, N26, Trade Republic, Wise, PayPal…), comme les contrats d'assurance vie ou de capitalisation souscrits à l'étranger (au Luxembourg par exemple). Thunes les devine d'après l'établissement ; tu peux le corriger dans la fiche du compte. Un compte tenu par la succursale française de l'établissement (IBAN en FR) est en principe un compte en France. En cas de doute, déclare-le : c'est gratuit, l'oubli coûte 1 500 € par compte.",
    where: "Sur impots.gouv.fr, Annexes › « 3916-3916 bis », et case 8UU cochée. Il faut le nom et l'adresse de l'établissement et le numéro du compte.",
  },
  frais_reels: {
    source: "income_tax_brochure",
    title: "Frais réels ou abattement de 10 %",
    text: "Par défaut, 10 % de ton salaire sont retirés pour tes frais professionnels. Si tes frais réels sont plus élevés (trajets, repas, double résidence, déménagement pour un nouvel emploi), déclare-les à la place, avec justificatifs. Choix par personne.",
    example: "15 km aller (30 km aller-retour) par jour en voiture de 5 CV, 218 jours : 6 540 km, environ 3 730 € de frais kilométriques.",
    where: "Déclaration 2042, cases 1AK (déclarant 1) et 1BK (déclarant 2). Barème kilométrique sur impots.gouv.fr.",
  },
  salaires: {
    source: "income_tax_brochure",
    title: "Salaires préremplis",
    text: "Ton employeur déclare ton net imposable : vérifie qu'il correspond à tes bulletins. Les heures supplémentaires exonérées (jusqu'à 7 500 €) ont leur propre case (1GH).",
    where: "Bulletin de décembre, ligne « cumul net imposable ». Cases 1AJ (déclarant 1), 1BJ (déclarant 2).",
  },
  pensions: {
    source: ["pension_allowance", "income_tax_brochure"],
    title: "Retraite préremplie",
    text: "Les caisses de retraite déclarent tes pensions, complémentaires comprises. Vérifie le total ; une pension étrangère n'est pas préremplie. L'abattement de 10 % est appliqué pour toi, dans la limite de 1 000 € par foyer depuis les revenus 2026 (4 537 € si ton impôt sur les revenus 2025 était de moins de 61 €).",
    where: "Relevé fiscal annuel de chaque caisse (février), ou info-retraite.fr. Cases 1AS (déclarant 1), 1BS (déclarant 2).",
  },
  pension_recue: {
    source: "income_tax_brochure",
    title: "Pension alimentaire reçue",
    text: "Une pension alimentaire reçue (ex-conjoint, parent) est imposable chez celui qui la reçoit, et elle n'est jamais préremplie.",
    example: "250 € par mois reçus pour toi : 3 000 € en case 1AO.",
    where: "Tes relevés, le jugement ou la convention. Déclaration 2042, cases 1AO (déclarant 1) et 1BO (déclarant 2).",
  },
  interets_etranger: {
    source: "income_tax_brochure",
    title: "Intérêts d'un compte à l'étranger",
    text: "Les intérêts versés par une banque ou un courtier étranger (Revolut, Trade Republic, N26…) ne sont pas préremplis : déclare-les toi-même.",
    example: "120 € d'intérêts Trade Republic en 2026 : 120 € en case 2TR.",
    where: "Relevé fiscal annuel de l'établissement. Case 2TR ; 2CK seulement pour l'acompte que tu as payé (formulaire 2778).",
  },
  plus_values_etranger: {
    source: ["income_tax_brochure", "securities_gains"],
    title: "Plus-values d'un compte-titres étranger",
    text: "Un courtier étranger ne calcule pas ta plus-value pour les impôts. Thunes la calcule d'après les avis d'opéré importés : prix de vente net des frais moins le prix moyen pondéré d'achat des parts vendues, frais d'achat compris. Il te faut tous les achats depuis l'ouverture du compte.",
    where: "Formulaire 2074 si besoin, puis cases 3VG (gain) ou 3VH (perte) de la 2042.",
  },
  syndicat: {
    source: "income_tax_brochure",
    title: "Cotisations syndicales",
    text: "Crédit d'impôt de 66 % des cotisations versées à un syndicat de salariés, dans la limite de 1 % de tes salaires. Pas cumulable avec les frais réels (elles sont alors à inclure dans tes frais).",
    example: "180 € de cotisations : 119 € de crédit.",
    where: "Reçu du syndicat. Annexe 2042 RICI, cases 7AC (déclarant 1), 7AE (déclarant 2).",
  },
  operations: {
    title: "Opérations comptées",
    text: "Thunes repère ces opérations d'après leur catégorie et leur libellé. Une opération classée Transport, Courses, Restaurants, Énergie, crédit ou impôts n'est jamais comptée ici. Si l'une n'a rien à faire là (un péage pris pour un syndicat, par exemple), retire-la ou mets-la dans la bonne ligne : Thunes s'en souvient, et tu peux annuler à tout moment en bas du guide.",
    example: "« Autoroutes du Sud » n'est pas le syndicat SUD : « Retirer de cette ligne ».",
    where: "Pour changer la catégorie de l'opération dans ton budget, « Changer sa catégorie » ouvre la page Opérations.",
  },
  corrections: {
    title: "Opérations corrigées",
    text: "Les opérations que tu as retirées d'une ligne ou mises dans une autre. « Annuler » rend la main à Thunes : l'opération retourne là où il l'avait repérée, ou nulle part.",
  },
  case_t: {
    source: "income_tax_brochure",
    title: "Case T : parent isolé",
    text: "Tu vis seul(e) avec au moins un enfant à charge : la case T donne une demi-part supplémentaire. Elle est interdite si tu vis en couple, même sans être marié(e).",
    where: "Déclaration 2042, situation du foyer, case T.",
  },
  concubins: {
    source: "income_tax_brochure",
    title: "Couple non marié ni pacsé",
    text: "En concubinage, chacun fait sa déclaration. Un enfant ne peut être rattaché qu'à un seul parent : comparez les deux, ce n'est pas toujours le plus imposé qui y gagne le plus.",
    where: "Chacun sur son espace impots.gouv.fr.",
  },
};

export const PER_HELP = {
  verdict: {
    source: ["per", "income_tax_brochure"],
    title: "Ce que le PER changerait pour toi",
    text: "Thunes calcule ce que ton impôt baisserait vraiment (décote, quotient familial et réductions d'impôt compris), puis compare, pour le même effort, ce qu'il te resterait à la retraite après impôt avec un PER, un PEA et une assurance vie. Le calcul n'est dit favorable que si le PER fait nettement mieux (au moins 10 %), car l'argent y est bloqué jusqu'à la retraite.",
    example: "Seul, 45 000 € de revenu imposable : 4 500 € versés, 1 350 € d'impôt en moins. À la retraite (tranche à 11 %), environ 23 % de plus qu'avec un PEA.",
  },
  saving: {
    source: ["per", "income_tax_brochure"],
    title: "Économie d'impôt",
    text: "La différence entre ton impôt sans le versement et avec, calculée tranche par tranche sur l'impôt que tu paies vraiment : après décote et réductions d'impôt. Un impôt inférieur à 61 € n'est pas réclamé. Les crédits d'impôt (emploi à domicile, garde d'enfant) sont remboursés de toute façon et ne comptent pas.",
  },
  useful: {
    source: ["per", "income_tax_scale"],
    title: "Montant utile",
    text: "Au-delà, ton revenu passe dans la tranche du dessous : chaque euro versé en plus ne fait presque plus baisser l'impôt, alors qu'il sera imposé à la sortie. Thunes s'arrête là, même si ton plafond permet de verser plus.",
    example: "45 000 € de revenu imposable, seul : utile jusqu'à environ 14 770 €, ce qui ramène le revenu à 30 230 €, bas de la tranche à 30 %.",
  },
  compare: {
    source: ["per", "income_tax_brochure"],
    title: "Comparaison à effort égal",
    text: "Pour le PER, ce que tu verses moins l'impôt évité ; pour le PEA et l'assurance vie, ce même effort placé directement. Même rendement supposé (4 % par an) jusqu'à ta retraite : seule la fiscalité change. À la sortie, le PER impose les versements déduits à ta tranche d'alors et les gains à 31,4 % ; le PEA prélève 18,6 % sur les gains après 5 ans ; l'assurance vie 17,2 % plus 7,5 % au-delà de l'abattement après 8 ans.",
  },
} satisfies Record<string, HelpEntry>;

/** Crypto portfolio and tax return (article 150 VH bis of the CGI). */
export const CRYPTO_HELP = {
  manual: {
    title: "Saisir des opérations à la main",
    text: "Pour une plateforme sans export lu par Thunes ni clé d'API (Revolut, Kraken, Bitpanda…), saisis chaque achat, vente, envoi et réception depuis l'ouverture du compte. Elles comptent dans ton portefeuille global : plus-values, transferts entre tes comptes reliés, valeur du compte et déclaration 3916-bis.",
    where: "Les montants figurent dans l'historique ou les relevés de la plateforme. Garde-les comme justificatifs.",
  },
  binanceKey: {
    title: "Clé d'API Binance",
    text: "Une clé en lecture seule permet à Thunes de lire tes soldes et tes opérations récentes. Elle ne permet ni de vendre ni de retirer quoi que ce soit.",
    where: "Binance › Profil › Gestion des API › Créer une API › « Générée par le système ». Ne coche que « Activer la lecture » (Enable Reading).",
  },
  binanceSecret: {
    title: "Clé secrète",
    text: "Affichée une seule fois par Binance, juste après la création de la clé. Copie-la tout de suite ; elle reste chiffrée dans ton coffre.",
    example: "Une suite de 64 lettres et chiffres.",
  },
  csv: {
    title: "Historique complet",
    text: "Les API ne remontent qu'une partie de l'historique (Binance : 1 an pour les dépôts, retraits et conversions). Pour ta déclaration, il faut tout depuis ton premier achat : importe les exports CSV.",
    where: "Coinbase : Profil › Relevés › Générer un rapport › Historique des transactions (CSV). Binance : Commandes › Historique des transactions › Générer tous les relevés, depuis la création du compte (une année par fichier si besoin).",
  },
  latent: {
    source: "crypto",
    title: "Plus-value latente",
    text: "Ce que tu gagnerais si tu vendais tout aujourd'hui : valeur actuelle de toutes tes cryptos moins le prix d'acquisition restant (ce que tu as payé en euros, diminué de la part déjà « consommée » par tes ventes passées). C'est la méthode fiscale française : un seul portefeuille, toutes plateformes confondues.",
    example: "Tu as payé 10 000 €, déjà vendu une partie dont 2 000 € de prix d'acquisition ; tout vaut 15 000 € : 15 000 − 8 000 = 7 000 € de plus-value latente.",
  },
  acquisition: {
    source: "crypto",
    title: "Prix total d'acquisition",
    text: "La somme payée en euros (frais compris) pour tous tes achats de cryptos, sur toutes les plateformes, depuis le premier. Les échanges crypto contre crypto (stablecoins comme USDC ou USDT compris) ne le changent pas. Il baisse après chaque vente ou don de la « fraction de capital initial » cédée. Staking et airdrops comptent pour 0 €. Minage ou staking exercés comme une activité : revenus à déclarer à part, non gérés ici. NFT : depuis 2026, leur imposition suit en principe le bien qu'ils représentent ; ne les mélange pas avec tes cryptos.",
  },
  exemption: {
    source: "crypto",
    title: "Seuil de 305 €",
    text: "Si le total des ventes contre des euros (et paiements en crypto) de l'année ne dépasse pas 305 € pour tout le foyer fiscal (conjoint compris), les plus-values de l'année sont exonérées. C'est le total des prix de vente qui compte, pas le gain. Les échanges entre cryptos et les dons n'entrent pas dans ce total. Thunes raisonne pour tout le coffre : deux concubins, qui déclarent chacun de leur côté, doivent refaire le calcul séparément.",
    example: "Ventes de 120 € et 150 € dans l'année : 270 € ≤ 305 €, exonéré. Le formulaire 2086 se joint quand même à la déclaration (brochure officielle de l'impôt sur le revenu).",
  },
  portfolio: {
    source: "crypto",
    title: "Valeur globale du portefeuille (ligne 212)",
    text: "La valeur de toutes tes cryptos, toutes plateformes et portefeuilles personnels confondus, juste avant la vente. Thunes la calcule avec les cours du jour ; tu peux la corriger si tu as un chiffre plus précis.",
    where: "Les plateformes n'affichent pas toujours l'historique de la valeur : utilise un cours de clôture du jour (CoinGecko, CoinMarketCap) multiplié par tes quantités.",
  },
  ownWallet: {
    source: "crypto",
    text: "Envoi vers un portefeuille à toi (Ledger, Metamask…) : les cryptos restent dans ton portefeuille global, ce n'est pas une vente. Un portefeuille personnel ne se déclare pas sur le 3916-bis.",
  },
  extPrice: {
    title: "Prix payé",
    text: "Si ces cryptos ont été achetées ailleurs (autre plateforme non suivie, achat entre particuliers), indique le prix payé en euros, frais compris. Il s'ajoute à ton prix d'acquisition et réduit l'impôt. Un cadeau reçu : sa valeur le jour du don.",
    example: "0,05 BTC achetés 1 500 € sur une autre plateforme : saisis 1 500.",
  },
  platformEntity: {
    source: "crypto",
    title: "Organisme qui tient le compte",
    text: "Le nom et l'adresse de la société avec laquelle tu as signé (dans les conditions d'utilisation ou en bas des relevés). C'est elle qui détermine si le compte est « à l'étranger ».",
    where: "Coinbase : Coinbase Luxembourg S.A., 22-24 boulevard Royal, L-2449 Luxembourg (depuis 2025 ; avant : Coinbase Europe Ltd, Dublin, Irlande). Binance : regarde l'entité indiquée dans tes conditions d'utilisation.",
  },
  accountRef: {
    title: "Numéro du compte",
    text: "L'identifiant de ton compte sur la plateforme (« User ID » chez Binance), ou à défaut l'adresse e-mail utilisée.",
    where: "Binance : Profil, sous ton pseudo. Coinbase : Paramètres › Profil.",
  },
  opened: {
    source: "crypto",
    title: "Ouverture et clôture",
    text: "Date d'ouverture du compte (ta première opération à défaut). Laisse « clôture » vide si le compte est toujours ouvert : il se déclare chaque année, même vide ou sans opération.",
  },
  simulate: {
    source: "crypto",
    title: "Et si je vendais ?",
    text: "Montant que tu envisages de vendre contre des euros. Thunes applique la formule officielle avec la valeur actuelle du portefeuille.",
    example: "Vendre 2 000 € quand le portefeuille vaut 10 000 € et le prix d'acquisition restant 6 000 € : plus-value = 2 000 − 6 000 × 2 000 / 10 000 = 800 €.",
  },
} satisfies Record<string, HelpEntry>;

/** Categorization rules (Budget › Opérations: "Règles de classement" and each row). */
export const RULE_HELP = {
  what: {
    title: "Règles de classement",
    text: "Une règle classe toute seule les opérations qui se ressemblent, dans l'historique et à chaque nouvelle synchronisation ou import : « le libellé commence par… », « contient… », avec si besoin un sens, un montant ou un compte. Tu n'as plus à les reclasser une par une.",
    example: "« PRLV NETFLIX » → Abonnements : tous tes prélèvements Netflix, passés et à venir, sont classés.",
    where: "Survole une opération puis « + règle » pour en créer une à partir de son libellé. Une opération classée par une règle affiche « règle » : un clic l'ouvre pour la modifier.",
  },
  pattern: {
    title: "Texte à chercher",
    text: "Un morceau du libellé tel qu'il apparaît sur ton relevé, ou le nom du bénéficiaire. Majuscules et accents ne comptent pas. « Commence par » et « finit par » évitent les faux amis ; « contient le mot » ignore les mots plus longs (« CORA » ne trouve pas « DÉCORATION »).",
    example: "« CB CARREFOUR » commence par : CB CARREFOUR CITY, CB CARREFOUR MARKET… mais pas VIR CARREFOUR BANQUE.",
    where: "Le plus simple : « + règle » sur une opération de Budget › Opérations remplit ce champ avec le début de son libellé, sans la date ni le numéro de carte qui changent à chaque fois.",
  },
  except: {
    title: "Sauf si le libellé contient",
    text: "Écarte les opérations qui contiennent aussi ce texte. Laisse vide si inutile.",
    example: "Libellé contient « AMAZON », sauf « PRIME » : tes achats, sans l'abonnement.",
  },
  sens: {
    title: "Entrées ou sorties",
    text: "Limite la règle à l'argent qui sort (paiements, prélèvements) ou qui rentre (salaire, remboursements).",
    example: "« VIR DURAND » en entrée = le loyer de ton locataire ; en sortie = un remboursement que tu lui fais.",
  },
  amount: {
    title: "Montant",
    text: "Sans signe : le sens se choisit juste au-dessus. « Exactement » sert aux abonnements à prix fixe, « entre » aux montants qui varient un peu.",
    example: "Netflix à 13,49 € : exactement 13,49. Facture d'électricité : entre 60 et 120.",
  },
  account: {
    title: "Compte",
    text: "Pour qu'une règle ne vaille que sur un compte : un même libellé peut avoir un sens différent sur le compte joint et sur ton compte perso.",
  },
  category: {
    title: "Catégorie",
    text: "La catégorie donnée aux opérations trouvées, sur tous les écrans (budget, indicateurs, compte commun). « Épargne » pour un versement vers un placement, « Virement interne » pour un mouvement entre deux de tes comptes, qui sera ignoré.",
  },
  priority: {
    title: "Quelle règle gagne ?",
    text: "Tes règles passent avant la détection automatique. Si plusieurs de tes règles trouvent la même opération, la plus précise gagne : celle qui a le plus de conditions (sens, montant, compte, exception), puis « est exactement », puis « commence / finit par », puis le texte le plus long. Une catégorie choisie à la main sur une opération passe avant toutes les règles.",
  },
  reclassify: {
    title: "Opérations classées à la main",
    text: "Une catégorie choisie à la main l'emporte sur les règles. Coche la case pour que ces opérations suivent désormais la règle.",
  },
  shares: {
    title: "Répartir sur plusieurs catégories",
    text: "Pour un achat qui mélange toujours plusieurs choses, la règle découpe chaque opération trouvée : d'abord les montants fixes, puis les pourcentages, et ce qui reste va dans la catégorie choisie au-dessus. Le montant total ne change pas : seule sa répartition entre catégories change, dans le budget et les dépenses.",
    example: "« CB CARREFOUR » : 20 % en Maison et shopping, le reste en Alimentation. Sur un ticket de 85 €, 17 € vont en Shopping et 68 € en Alimentation.",
    where: "Une ventilation faite à la main sur une opération passe avant celle de la règle.",
  },
} satisfies Record<string, HelpEntry>;

/** Famille › Mon foyer: the household and relatives outside it. */
export const PEOPLE_HELP = {
  parentage: {
    source: "heirs_with_children",
    title: "De qui est cet enfant",
    text: "Un enfant d'une autre union n'hérite que de son parent, et les dons de son beau-parent sont taxés à 60 %. Au décès, le conjoint marié n'a plus le choix de l'usufruit de tout : il reçoit 1/4 en pleine propriété.",
  },
  disabled: {
    source: ["inheritance_tax", "gift_tax"],
    title: "Personne handicapée",
    text: "Une personne qui ne peut pas travailler normalement à cause d'une infirmité (ou, mineure, suivre une formation normale) a 159 325 € de plus sans droits, sur les donations comme sur un héritage. Ils s'ajoutent à l'abattement de son lien de parenté.",
  },
  sibling_exempt: {
    source: "inheritance_tax",
    title: "Frère ou sœur exonéré",
    text: "Pas de droits sur l'héritage de son frère ou de sa sœur s'il réunit les trois conditions au décès : célibataire, veuf, divorcé ou séparé ; plus de 50 ans ou une infirmité qui l'empêche de travailler ; domicilié avec le défunt pendant les 5 ans avant le décès.",
  },
  relation: {
    source: ["gift_tax", "inheritance_allowances", "heirs_orders"],
    title: "Le lien de parenté",
    text: "Toujours vu de toi : la mère de ton père est ta grand-mère, le fils de ta sœur ton neveu. Thunes en déduit le lien entre deux proches (ta grand-mère et ton frère : grand-parent et petit-enfant) et donc les abattements et le barème : 100 000 € en ligne directe, 31 865 € pour un petit-enfant (donation), 15 932 € entre frères et sœurs, 7 967 € pour un neveu, rien jusqu'au 4e degré (55 %) et au-delà ou sans lien (60 %). Sur un héritage, faute d'autre abattement, 1 594 €.",
    example: "Ta grand-mère qui te donne 40 000 € : 31 865 € sans droits, 8 135 € taxés à 5 % et 10 %. Ton oncle qui te lègue 40 000 € : 1 594 € d'abattement, le reste à 55 %.",
    where: "La famille de ton conjoint n'a pas de lien de parenté avec toi : choisis « Sans lien de parenté ».",
  },
  family_side: {
    source: "heirs_orders",
    title: "Côté de ton père ou de ta mère",
    text: "Sans enfant, sans parents ni frères et sœurs (ni neveux), tes grands-parents héritent : une moitié pour chaque côté, ou tout s'il n'en reste que d'un côté. Ce n'est que si aucun n'est en vie que viennent les oncles et tantes, puis les cousins, une moitié pour la famille de ton père et une moitié pour celle de ta mère. Un seul parent en vie, sans frère ni sœur : il reçoit tout, sauf si un grand-parent de l'autre côté vit encore (moitié chacun).",
    example: "Ta grand-mère maternelle et deux cousins côté paternel : elle reçoit tout.",
  },
  parent_of: {
    source: ["heirs_orders", "inheritance_allowances"],
    title: "Enfant de qui",
    text: "Quand un enfant, un frère ou une sœur meurt avant toi, ses propres enfants héritent à sa place et se partagent sa part (la représentation). Ils prennent aussi son abattement et son barème : un neveu qui remplace ta sœur décédée a sa part des 15 932 € et paie 35 à 45 %, pas 55 %. Pour le don familial d'argent à un petit-neveu, son parent doit être décédé.",
    example: "Ta sœur décédée avait deux enfants : chacun reçoit la moitié de sa part et 7 966 € d'abattement.",
    where: "Ajoute aussi la personne décédée, avec sa date de décès, pour que Thunes sache qui remplacer.",
  },
  household: {
    title: "Ton foyer",
    text: "Les personnes dont le patrimoine s'additionne au tien : toi, ton conjoint, tes enfants qui vivent avec toi. « Foyer », en haut de chaque écran, montre leur total ; un clic sur une personne montre sa part seule.",
    example: "Toi, ta conjointe et vos deux enfants : 4 personnes dans le foyer.",
    where: "Dans la fiche d'une personne, coche ou décoche « Fait partie du foyer » pour la changer de groupe.",
  },
  outsiders: {
    title: "Tes proches, hors foyer",
    text: "Des personnes utiles aux calculs sans que leur patrimoine soit additionné au tien : tes parents (donations reçues, usufruit), un frère ou une sœur cotitulaire d'un bien en indivision, un bénéficiaire d'assurance vie, un enfant parti de la maison. Le montant affiché est leur part dans tes comptes et tes biens.",
    example: "Ta mère, usufruitière de l'appartement dont tu as la nue-propriété : elle reste hors foyer, sa part n'est pas comptée dans ton patrimoine.",
    where: "Tu peux quand même la regarder seule avec le filtre en haut de l'écran.",
  },
} satisfies Record<string, HelpEntry>;

/** Transactions (Budget › Opérations): missing statements, filters, splitting, tags. */
export const OPS_HELP = {
  statementGaps: {
    title: "Mois sans relevé",
    text: "Thunes signale les mois sans aucune opération entre la première et la dernière d'un compte : souvent un relevé oublié, qui fausse les moyennes de dépenses. Mais un compte sans aucun mouvement un mois donné (un livret où rien ne bouge) n'a pas de relevé ce mois-là : note-le, Thunes ne le signalera plus, ici comme dans « À faire ».",
    example: "Aucun versement ni retrait sur ton LDD en mars 2021 : pas de relevé, rien à importer. Clique sur « mars 2021 » pour le noter.",
    where: "Tu peux revenir en arrière à tout moment : « Aucun mouvement ce mois-là ? » (ou « mois notés sans relevé »), puis clique sur le mois marqué ↺ pour qu'il soit de nouveau signalé.",
  },
  searchReset: {
    title: "Effacer les filtres",
    text: "« Réinitialiser » remet tout comme à l'arrivée sur la page : 12 derniers mois, tous les comptes, toutes les catégories, entrées et sorties, sans montant ni étiquette, plus récentes d'abord. La croix dans la recherche n'efface que le texte.",
  },
  split: {
    title: "Ventiler une opération",
    text: "Une seule opération sur ton relevé, mais plusieurs choses achetées : répartis son montant entre plusieurs catégories. Le budget, les dépenses par catégorie, le compte commun et le solde prévu comptent chaque part dans sa catégorie. La somme des parts doit tomber pile sur le montant de l'opération.",
    example: "Ticket Carrefour de 120 € : 95 € de courses (Alimentation) et 25 € pour une lampe (Shopping).",
    where: "Ton ticket de caisse ou ta facture détaillent ce que tu as payé. Pour annuler, choisis simplement une catégorie unique dans la liste.",
  },
  remainder: {
    title: "Reste à répartir",
    text: "Ce qu'il manque (ou ce qui dépasse) pour que les parts fassent exactement le montant de l'opération. « Mettre le reste ici » complète la part de ton choix ; « Parts égales » divise le montant à parts égales entre toutes les parts.",
    example: "Opération de 50 € avec une part de 30 € : il reste 20 € à répartir.",
  },
  tags: {
    title: "Étiquettes",
    text: "Des mots à toi pour regrouper des opérations de catégories différentes : un voyage, des travaux, un mariage, des frais à te faire rembourser. Une opération peut en porter plusieurs. Elles ne changent rien au budget : elles servent à retrouver et additionner.",
    example: "« Vacances Bretagne 2026 » sur le péage, l'hôtel, les restaurants et les courses sur place : Thunes affiche le coût total du séjour.",
    where: "Sélectionne plusieurs opérations pour les étiqueter d'un coup. Majuscules et accents ne comptent pas : « vacances » rejoint « Vacances ».",
  },
  refund: {
    title: "Classer un remboursement",
    text: "De l'argent qui te revient pour une dépense (Sécu, mutuelle, achat retourné, ami qui te rend sa part, note de frais) se classe dans la catégorie de cette dépense, pas en revenu. Thunes le déduit de la dépense : tes dépenses montrent ce que tu as vraiment payé, et tes revenus comme ton taux d'épargne ne sont pas gonflés.",
    example: "Resto à 60 €, ton ami te vire 30 € : classe les 30 € en Restaurants, la sortie te coûte 30 €. Remboursement CPAM de 25 € : Santé.",
    where: "Dans la liste, choisis la dépense d'origine sous « Remboursement d'une dépense ». Un virement qui mélange un remboursement et autre chose se ventile. Si un même remboursement revient (CPAM, mutuelle, un même ami), crée une règle « en entrée ».",
  },
  unknownIncome: {
    title: "Argent reçu non classé",
    text: "Tant qu'une entrée d'argent n'est pas classée, Thunes la montre à part (« entrées à classer ») et non dans tes revenus, mais elle compte dans ton épargne. Si c'est un remboursement, ton épargne est alors surestimée : classe-la dans la dépense d'origine. Le virement d'un membre du foyer (son prénom dans le libellé) est reconnu tout seul comme un apport du foyer.",
    example: "Ton ami te rend 30 € pour le resto : non classés, ils gonflent ton épargne de 30 € ; classés en Restaurants, ils réduisent la dépense.",
  },
  tagTotals: {
    title: "Total par étiquette",
    text: "Ce que représentent les opérations de chaque étiquette, sur la période et les filtres choisis (sauf le filtre d'étiquette lui-même). Les virements entre tes comptes ne comptent pas. Clique une étiquette pour ne voir que ses opérations.",
    example: "Travaux cuisine : −8 450 € en 23 opérations, de mars à juin.",
  },
} satisfies Record<string, HelpEntry>;

/** Custom categories (Réglages › Mes catégories, transaction category lists). */
export const CUSTOM_CAT_HELP = {
  what: {
    title: "Mes catégories",
    text: "Crée tes propres catégories quand celles de Thunes sont trop larges : la cantine, le ménage, le club de foot, les croquettes du chat. Chacune est rangée dans une catégorie de Thunes : tes totaux par catégorie, ton budget, ton taux d'épargne et ton impôt restent justes, et tu vois en plus le détail.",
    example: "« Cantine » dans Enfants, garde : tes 80 € de cantine comptent dans Enfants (budget, bilan) et apparaissent à part dans Opérations et dans « Dépenses par poste ».",
    where: "Tu peux aussi en créer une directement depuis la liste de catégories d'une opération : « + Nouvelle catégorie… ».",
  },
  name: {
    title: "Nom",
    text: "Un nom court que tu reconnaîtras dans les listes. Deux catégories ne peuvent pas porter le même nom (majuscules et accents ne comptent pas).",
    example: "Cantine, Ménage, Club de foot, Animaux.",
  },
  parent: {
    title: "Rangée dans",
    text: "La catégorie de Thunes qui l'englobe. C'est elle que comptent le budget, le bilan du mois et les indicateurs. Si tu la changes plus tard, ses opérations et ses règles suivent.",
    example: "Ménage à domicile : « Loyer, charges » ou « Autres dépenses ». Rémunération d'une plateforme : « Revenu d'indépendant ».",
  },
  delete: {
    title: "Supprimer une catégorie",
    text: "Ses opérations, parts de ventilation et règles reviennent dans la catégorie où elle était rangée : rien ne se perd et tes totaux ne bougent pas.",
  },
} satisfies Record<string, HelpEntry>;

/** Dossier for my relatives: one help question per instruction (Famille › Dossier pour mes proches). */
export const DOSSIER_HELP: Record<string, HelpEntry & { label: string; placeholder?: string }> = {
  message: {
    label: "Un mot pour tes proches",
    title: "Un mot pour tes proches",
    text: "Il s'affiche en tête du dossier. Quelques phrases suffisent : ce qui compte pour toi, ce que tu veux qu'ils sachent d'abord.",
    placeholder: "Tout est rangé ici. Prenez le temps, rien ne presse sauf les quelques points ci-dessous…",
  },
  will: {
    label: "Testament",
    title: "Testament",
    text: "Dis si tu en as un, et où est l'original. Un testament déposé chez un notaire est inscrit au Fichier central des dispositions de dernières volontés (FCDDV) : tout notaire le retrouve.",
    example: "Testament olographe de 2024, original déposé chez Me Durand à Lyon.",
    placeholder: "Pas de testament. / Testament chez Me …, déposé en …",
  },
  funeral: {
    label: "Obsèques",
    title: "Obsèques",
    text: "Inhumation ou crémation, cérémonie, lieu, musique, don d'organes, contrat obsèques déjà souscrit (et auprès de qui).",
    example: "Crémation, cendres dispersées en mer. Contrat obsèques chez … n° …",
    placeholder: "Mes souhaits, et un éventuel contrat obsèques…",
  },
  originals: {
    label: "Où sont les originaux",
    title: "Où sont les originaux",
    text: "Actes notariés, livret de famille, contrat de mariage, titres de propriété, coffre-fort à la banque : où les trouver. Les copies peuvent être jointes plus bas.",
    example: "Classeur bleu, 2e tiroir du bureau. Coffre BNP agence Bellecour, la clé est dans…",
    placeholder: "Le classeur bleu dans le bureau…",
  },
  digital: {
    label: "Comptes en ligne et accès",
    title: "Comptes en ligne et accès",
    text: "Où trouver tes accès : gestionnaire de mots de passe (et comment l'ouvrir), téléphone, ordinateur. N'écris jamais de mot de passe ici : indique plutôt qui connaît le code principal ou où il est rangé.",
    example: "Mots de passe dans Bitwarden ; le code maître est sous enveloppe chez Me Durand.",
    placeholder: "Gestionnaire de mots de passe, code du téléphone confié à…",
  },
  urgent: {
    label: "À faire vite",
    title: "À faire vite",
    text: "Ce qui ne peut pas attendre : loyer, animaux, abonnements à résilier, échéances à payer, personnes à prévenir.",
    example: "Le chat chez la voisine (Mme Martin, 06…). Résilier la box et la salle de sport.",
    placeholder: "Animaux, loyers, abonnements à résilier…",
  },
  other: {
    label: "Autres consignes",
    title: "Autres consignes",
    text: "Tout le reste : souvenirs à transmettre, objets à donner à quelqu'un, associations à soutenir.",
    placeholder: "La montre de papa pour Tom…",
  },
  seal: {
    label: "Fichier chiffré",
    title: "Le fichier pour tes proches",
    text: "Un seul fichier .html, qui s'ouvre dans n'importe quel navigateur avec un mot de passe, même sans Thunes, et contient aussi les documents joints. Donne le fichier (clé USB, e-mail, cloud) et le mot de passe séparément, par exemple le mot de passe sous enveloppe chez ton notaire.",
    where: "Créé dans ton dossier Documents. Refais-le après un changement important : il n'est pas mis à jour tout seul.",
  },
  documents: {
    label: "Documents",
    title: "Coffre de documents",
    text: "Les documents sont rangés dans ton coffre chiffré, pas ailleurs sur l'appareil. Rattache-les à un compte ou à un bien pour les retrouver sur sa fiche. Ceux marqués « Dans le dossier » partent dans le fichier de tes proches.",
    example: "Conditions générales d'une assurance vie, offre de prêt, acte d'achat, avis d'impôt, livret de famille.",
  },
};

/** Self-employment income: business and invoices (Revenus et impôt › Factures). */
export const FREELANCE_HELP: Record<string, HelpEntry> = {
  name: {
    title: "Nom de l'activité",
    text: "Pour t'y retrouver si tu en as plusieurs : ton nom commercial ou ce que tu fais.",
    example: "« Graphisme », « Cours de yoga », « Location meublée ».",
  },
  regime: {
    source: ["micro_contributions", "micro_thresholds"],
    title: "Type d'activité",
    text: "Il fixe les cotisations URSSAF, l'abattement pour l'impôt et les plafonds. Vente : tu revends des marchandises, tu fais de la restauration ou de l'hébergement. Prestations commerciales ou artisanales : tu vends un service manuel, commercial ou artisanal (BIC). Libéral : tu vends un savoir-faire intellectuel (conseil, informatique, formation, création). Au réel : tu n'es pas en micro-entreprise, un comptable établit ton bénéfice. Meublés de tourisme, location meublée, auteurs et avocats ont des taux ou des seuils à part : indique ton taux dans « Taux particulier ».",
    where: "Sur ton attestation d'immatriculation (avis de situation Insee ou extrait du registre national des entreprises), et en haut de ta déclaration sur autoentrepreneur.urssaf.fr.",
  },
  artisan: {
    source: "cfp",
    title: "Activité artisanale",
    text: "Coche si tu es inscrit comme artisan (métiers manuels : coiffure, bâtiment, réparation…). La contribution à la formation professionnelle passe de 0,1 % à 0,3 % du chiffre d'affaires, et la taxe de la chambre de métiers remplace celle de la chambre de commerce (au-delà de 5 000 € par an). Thunes compte les deux.",
  },
  liberatoire: {
    source: "micro_liberatoire",
    title: "Versement libératoire de l'impôt",
    text: "Option qui fait payer ton impôt sur le revenu avec tes cotisations : 1 % (vente), 1,7 % (prestations) ou 2,2 % (libéral) du chiffre d'affaires. Ce revenu n'est plus imposé au barème, mais son montant après abattement s'ajoute à tes autres revenus pour fixer leur taux (taux effectif) et compte dans ton revenu fiscal de référence. Intéressant si ta tranche d'imposition est d'au moins 11 % ; possible seulement si le revenu fiscal de référence de ton foyer de l'avant-dernière année ne dépasse pas un plafond par part (29 579 € pour une personne seule en 2027). À la création, l'option se prend avant la fin du 3e mois. Si ton avis d'impôt est saisi, Thunes vérifie le plafond pour toi.",
    where: "Sur ton compte autoentrepreneur.urssaf.fr : la ligne « versement libératoire » apparaît sur chaque déclaration si tu l'as choisi.",
  },
  vat_liable: {
    source: "vat_exemption",
    title: "Je facture la TVA",
    text: "En micro-entreprise, tu es normalement en « franchise en base » : pas de TVA, et la mention « TVA non applicable, art. 293 B du CGI » sur tes factures. Coche si tu as dépassé le seuil ou choisi de facturer la TVA. Thunes surveille les seuils pour toi.",
  },
  quarterly: {
    source: "micro_declaration",
    title: "Déclaration trimestrielle",
    text: "Tu déclares ton chiffre d'affaires à l'URSSAF chaque mois ou chaque trimestre, selon ton choix à la création. Même sans recette, la déclaration est obligatoire (« néant »). La première couvre tes 3 premiers mois, ou le trimestre suivant celui de ta création. Thunes calcule le montant à déclarer pour la bonne période et te rappelle la date limite.",
    where: "Sur autoentrepreneur.urssaf.fr, rubrique « Mon compte » : périodicité de déclaration.",
  },
  started_on: {
    source: "cfe_micro",
    title: "Début d'activité",
    text: "L'année de création, les plafonds de la micro-entreprise et de la TVA sont réduits au prorata des jours d'activité, et la CFE est exonérée si tu envoies la déclaration 1447-C-SD avant le 31 décembre. Tu reprends une activité arrêtée depuis longtemps ? Crée une nouvelle activité avec sa propre date de début, et indique la date de fin de l'ancienne : Thunes ne mélange pas les deux.",
    where: "Sur l'avis de situation Insee (date de début d'activité).",
  },
  ended_on: {
    title: "Fin d'activité",
    text: "Date de cessation déclarée. Après elle, Thunes n'attend plus de factures ni de déclaration URSSAF pour cette activité (sauf la dernière, pour la période qui contient cette date), et ses vieilles factures impayées ne comptent plus dans « à encaisser ». Son historique reste dans tes revenus.",
    where: "Sur le certificat de cessation ou l'avis de situation Insee de l'époque. Une date approximative suffit.",
  },
  siret: {
    title: "SIRET",
    text: "14 chiffres qui identifient ton établissement. Une activité reprise après un arrêt peut avoir un SIRET différent de l'ancienne : indique celui de chaque période. Quand une facture importée porte ce numéro, Thunes la range dans la bonne activité.",
    where: "Sur l'avis de situation Insee, ou en en-tête de tes factures.",
    example: "123 456 789 00012",
  },
  acre: {
    source: "acre",
    title: "ACRE",
    text: "Réduction de cotisations pour certains créateurs (demandeur d'emploi indemnisé ou inscrit depuis 6 mois, RSA, moins de 26 ans, quartier prioritaire…), à demander à l'URSSAF dans les 60 jours après le début d'activité, et impossible si tu l'as eue dans les 3 dernières années. Pour une micro-entreprise créée depuis le 1er juillet 2026, tes cotisations sont à 75 % du taux normal (50 % avant cette date), jusqu'à la fin du 3e trimestre civil qui suit ton début d'activité. Thunes applique le bon taux à chaque encaissement, puis repasse seul au taux normal.",
    where: "Sur le courrier ou le message de l'URSSAF qui accorde l'ACRE.",
  },
  rate_override: {
    source: "micro_contributions",
    title: "Taux de cotisations personnalisé",
    text: "À remplir seulement si ton taux n'est ni le taux normal ni celui de l'ACRE (que Thunes calcule seul : coche « ACRE »). Ce taux s'applique alors à tous tes encaissements. Laisse vide sinon : Thunes applique le barème de l'année d'encaissement (2026 : 12,3 % vente, 21,2 % prestations, 25,6 % libéral, 23,2 % Cipav).",
    where: "Sur ta dernière déclaration URSSAF, le taux appliqué à ton chiffre d'affaires.",
  },
  madelin_health: {
    title: "Madelin prévoyance et santé",
    source: "madelin_insurance",
    text: "Au réel : tes cotisations annuelles de contrats Madelin de prévoyance (arrêt de travail, invalidité, décès) et de mutuelle santé. Elles se déduisent de ton bénéfice jusqu'à 3,75 % du bénéfice plus 7 % du plafond de la Sécurité sociale, sans dépasser 3 % de 8 fois ce plafond. Au-delà, la part en trop n'est pas déductible.",
    example: "Bénéfice de 56 000 € en 2026 : jusqu'à 2 100 + 3 364 = 5 464 € déductibles.",
    where: "Attestation annuelle de ton assureur (« cotisations déductibles loi Madelin »).",
  },
  madelin_job_loss: {
    title: "Madelin perte d'emploi",
    source: "madelin_insurance",
    text: "Au réel : tes cotisations annuelles d'assurance perte d'emploi subie (chômage du chef d'entreprise). Déductibles jusqu'à 1,875 % du bénéfice (dans la limite de 8 fois le plafond de la Sécurité sociale), avec un minimum de 2,5 % de ce plafond.",
    example: "Bénéfice de 100 000 € : jusqu'à 1 875 € déductibles.",
  },
  expense_rate: {
    title: "Charges de l'activité",
    text: "Au réel seulement : tes frais (matériel, loyer, déplacements…) en part de ton chiffre d'affaires. Sert à estimer ton bénéfice. Les cotisations, environ 31 % du bénéfice, sont un ordre de grandeur : elles baissent quand le revenu monte et ont un minimum.",
    example: "20 000 € de frais pour 100 000 € de chiffre d'affaires : 20 %.",
  },
  number: {
    title: "Numéro de facture",
    text: "Obligatoire, unique et chronologique, sans trou. Thunes propose la suite du dernier numéro.",
    example: "2026-014, puis 2026-015.",
  },
  client: {
    title: "Client",
    text: "Le nom de ton client. Il aide Thunes à retrouver le virement correspondant dans tes opérations bancaires.",
  },
  issued_on: { title: "Date de la facture", text: "Le jour où tu l'as émise.", where: "En haut de la facture, près du numéro." },
  due_on: {
    title: "Échéance",
    text: "Date limite de paiement. Sans échéance écrite, c'est 30 jours après la facture. Passé ce délai, Thunes te propose de relancer.",
  },
  amount_ht_cents: {
    title: "Montant hors taxes",
    text: "Ton chiffre d'affaires, c'est le hors taxes. En franchise de TVA, le hors taxes et le total sont identiques.",
    where: "Ligne « Total HT » de la facture.",
  },
  vat_cents: {
    source: "vat_exemption",
    title: "TVA facturée",
    text: "0 en franchise en base. Sinon, le montant de TVA de la facture : il ne fait pas partie de ton chiffre d'affaires, tu le reverses à l'État.",
    where: "Ligne « TVA 20 % » de la facture.",
  },
  paid_on: {
    title: "Encaissée le",
    text: "Le jour où l'argent est arrivé sur ton compte. En micro-entreprise, c'est cette date qui compte pour l'URSSAF et l'impôt, pas celle de la facture. Laisse vide tant que tu n'es pas payé.",
    where: "Dans tes opérations bancaires : Thunes te propose le virement quand il le trouve.",
  },
};

/** Forecast balance (Budget › Vue d'ensemble) and "À revoir" (to review) box (Budget › Opérations). */
export const FORECAST_HELP = {
  pace: {
    title: "Dépenses du mois",
    text: "Ce que tu as dépensé depuis le 1er du mois, jour après jour (trait plein), à côté du mois dernier (pointillés). Si tu as fixé un budget, la ligne en tirets montre le rythme qui le respecte : rester en dessous, c'est tenir ton budget. Si ton budget ne couvre que certains postes, la courbe verte suit seulement ces postes-là, et c'est elle qu'il faut comparer aux tirets : les autres dépenses ne comptent pas dans ce budget.",
    example: "Au 10 du mois, 600 € dépensés contre 750 € le mois dernier à la même date : tu dépenses moins vite.",
    where: "Mêmes dépenses que le reste du budget : virements entre tes comptes et épargne exclus, remboursements déduits. Un gros prélèvement en début de mois (loyer, impôt) fait monter la courbe d'un coup : c'est normal.",
  },
  forecast: {
    title: "Solde prévu",
    text: "Le solde de tes comptes courants dans les 30 prochains jours. Thunes part du dernier solde connu, ajoute tes opérations permanentes (Budget › Opérations permanentes) et celles qui reviennent chaque mois dans ton historique (salaire, loyer, prélèvements) à leur date, et retire chaque jour tes dépenses courantes moyennes (carte, achats ponctuels).",
    example: "Salaire de 2 500 € le 28, loyer de 900 € le 5, 1 000 € de courses par mois : le solde baisse d'environ 33 € par jour et remonte le 28.",
    where: "Plus ton historique d'opérations est complet (au moins 3 mois), plus la prévision est juste. Une opération exceptionnelle (impôt, gros achat) n'est pas prévue.",
  },
  everyday: {
    title: "Dépenses courantes",
    text: "Moyenne par jour de tes sorties des 90 derniers jours, hors opérations régulières, épargne et virements entre tes comptes. Elles sont étalées sur chaque jour de la prévision. Un compte qui sert rarement n'a pas d'habitudes : ses achats passés ne sont pas prolongés.",
  },
  mode: {
    title: "Prévision et alerte",
    text: "Automatique : Thunes prolonge tes dépenses habituelles seulement si le compte sert régulièrement (des achats au moins 2 semaines sur 5). Sur un compte peu utilisé, seules les opérations prévues comptent : prélèvements, opérations permanentes, virements. Tu peux forcer l'un ou l'autre, ou ne plus recevoir d'alerte de découvert pour ce compte.",
    example: "Un compte qui n'a servi qu'à trois achats en trois mois n'annonce pas de découvert, sauf si un prélèvement prévu dépasse son solde.",
  },
  overdraft: {
    title: "Découvert prévu",
    text: "Un compte passerait sous zéro avant la fin de la période. Le virement conseillé couvre le point le plus bas, arrondi aux 50 € supérieurs. C'est une estimation : vérifie le solde réel avant de virer.",
    example: "Solde au plus bas à −120 € le 24 : un virement de 150 € avant le 23 l'évite.",
  },
  balances: {
    title: "Aujourd'hui, fin du mois, au plus bas",
    text: "Aujourd'hui : le dernier solde connu du compte, plus les opérations passées depuis. Fin du mois : la prévision, avec les opérations attendues (prélèvements, virements, salaire) et tes dépenses courantes habituelles (carte, courses). Au plus bas : le point le plus bas de la prévision dans les 30 prochains jours, celui qui dit s'il y a un risque de découvert. Pour savoir ce que tu peux dépenser, regarde le « vrai disponible » dans Budget › Vue d'ensemble.",
    example: "1 500 € aujourd'hui, loyer de 900 € le 5 et salaire de 2 500 € le 28, environ 1 000 € de courses dans le mois : 2 100 € en fin de mois, 500 € au plus bas le 27.",
    where: "Ajoute tes opérations permanentes dans Budget › Opérations permanentes pour une prévision juste.",
  },
} satisfies Record<string, HelpEntry>;

/** Joint account (Budget › Compte commun). */
export const JOINT_HELP = {
  days: {
    title: "Jour des virements",
    text: "Le jour où l'argent de chacun arrive sur le compte commun. Thunes s'en sert pour prévoir le solde et ne pas annoncer un découvert que vos virements évitent. Vide, il reprend le jour de vos derniers virements, sinon celui où le salaire arrive. Le montant est celui du mois enregistré, sinon celui du dernier mois enregistré (3 mois au plus).",
    example: "Le 28 : le virement du 28 décembre compte pour janvier. Le 3 : il compte pour le mois en cours.",
  },
} satisfies Record<string, HelpEntry>;

/** Recurring transactions (Budget › Opérations permanentes). */
export const STANDING_HELP = {
  page: {
    title: "Opérations permanentes",
    text: "Ce qui revient à date fixe sur tes comptes : loyer, salaire, abonnements, assurances, impôts, virements vers ton épargne. Thunes s'en sert seulement pour prévoir ton solde et t'avertir d'un découvert : un salaire noté ici ne compte pas en plus dans tes revenus. Les échéances trimestrielles ou annuelles (taxe foncière, assurance auto) ne se devinent pas toutes seules : ajoute-les ici.",
    source: "property_tax_dates",
    example: "Loyer 900 € le 5 de chaque mois ; taxe foncière 1 200 € chaque 15 octobre (date limite 2026, 20 octobre en ligne) ; assurance auto 180 € chaque trimestre.",
    where: "Tes prélèvements sont sur tes relevés (« PRLV »), et ton échéancier d'impôts locaux sur impots.gouv.fr, espace particulier, rubrique Paiements.",
  },
  suggestions: {
    title: "Repérées dans tes opérations",
    text: "Des opérations vues au moins 3 mois, au même libellé et à un montant proche. Garde-les d'un clic pour pouvoir les modifier, les suspendre ou leur donner une date de fin. « Ce n'en est pas une » les fait disparaître pour de bon.",
  },
  account: {
    title: "Compte",
    text: "Le compte sur lequel l'opération passe (en général ton compte courant).",
  },
  label: {
    title: "Nom",
    text: "Le nom que tu verras partout dans Thunes.",
    example: "Loyer, Taxe foncière, Assurance auto, Netflix.",
  },
  sens: {
    title: "Je paie ou je reçois",
    text: "« Je paie » pour une sortie d'argent (loyer, abonnement), « Je reçois » pour une entrée (salaire, pension, loyer que tu touches).",
  },
  amount: {
    title: "Montant à chaque échéance",
    text: "Le montant prélevé ou reçu à chaque fois, pas par mois. Pour un montant qui varie un peu (électricité), mets le montant habituel.",
    example: "Assurance auto payée 180 € par trimestre : 180, rythme « Chaque trimestre ».",
    where: "Sur ton relevé, ton contrat ou ton échéancier.",
  },
  frequency: {
    title: "Rythme",
    text: "Tous les combien l'opération revient. Le montant ramené au mois (1 200 € par an = 100 € par mois) sert au total en haut de la page.",
  },
  first_date: {
    title: "Prochaine échéance (ou une passée)",
    text: "Une date où l'opération passe : elle fixe le jour du mois et, pour un rythme trimestriel ou annuel, les mois concernés. Un 31 tombe le dernier jour des mois plus courts.",
    example: "15/10/2026 en « Chaque année » : chaque 15 octobre.",
  },
  end_date: {
    title: "Date de fin (facultative)",
    text: "La dernière échéance : fin d'un crédit, d'un bail, d'un abonnement résilié. Laisse vide si elle continue.",
  },
  match_label: {
    title: "Mot du libellé bancaire (facultatif)",
    text: "Un mot qui figure dans le libellé de l'opération sur ton relevé. Thunes reconnaît ainsi qu'une échéance est passée, pour ne pas la compter deux fois. Vide : les mots du nom sont cherchés, dans n'importe quel ordre. À défaut, un montant à 3 % près vers la date prévue suffit (crédit, électricité qui varient un peu). Une échéance pas encore vue n'est dite « en retard » qu'après 3 jours ouvrés.",
    example: "« DGFIP » pour la taxe foncière, « AGENCE DUPONT » pour le loyer.",
  },
  category: {
    title: "Catégorie",
    text: "Le poste du budget de l'opération. Vide : la catégorie donnée par tes règles de classement.",
  },
  paused: {
    title: "Suspendre",
    text: "L'opération n'est plus prévue, mais reste dans la liste pour la reprendre plus tard (abonnement mis en pause, loyer pendant des travaux).",
  },
} satisfies Record<string, HelpEntry>;

export const REVIEW_HELP = {
  review: {
    title: "À revoir",
    text: "Les opérations arrivées récemment (synchronisation ou import) et classées automatiquement. Valide la catégorie proposée d'un clic, ou choisis-en une autre : Thunes apprend de tes corrections.",
    example: "« PRLV FREE MOBILE » classé en Abonnements : corrige en Téléphone et internet deux fois, et Thunes te propose de toujours le faire.",
    where: "Seules les opérations des 45 derniers jours y entrent : un historique importé d'un coup n'encombre pas la liste.",
  },
  suggestion: {
    title: "Règle proposée",
    text: "Tu as classé plusieurs fois à la main des opérations au même libellé dans la même catégorie. Une règle le fera pour toi, sur l'historique et les prochaines opérations. Tu pourras la modifier ou la supprimer dans « Règles de classement », en haut de Budget › Opérations.",
  },
} satisfies Record<string, HelpEntry>;
/** Exceptional expenses (Budget › Vue d'ensemble, Opérations, Compte commun, Bilan du mois). */
export const EXCEPTIONAL_HELP = {
  what: {
    title: "Dépense exceptionnelle",
    text: "Une dépense qui ne revient pas : un lave-linge à remplacer, une réparation de voiture, un mariage. Elle reste dans tes dépenses réelles (liste des opérations, dépenses du mois, bilan du mois), mais Thunes ne la compte plus dans tes dépenses habituelles : budget conseillé du compte commun, « Prendre mes dépenses réelles », épargne de précaution, taux d'épargne et solde prévu.",
    example: "Un lave-linge à 649 € en novembre, pour 1 400 € de dépenses d'habitude : marqué exceptionnel, le budget conseillé de décembre reste autour de 1 400 €.",
    where: "Une dépense qui revient chaque année (taxe foncière, assurance auto) n'est pas exceptionnelle : mets-la plutôt de côté avec « Mes projets › Dépenses qui reviennent ».",
  },
  suggestions: {
    title: "Dépenses qui sortent de l'ordinaire",
    text: "Thunes repère les grosses dépenses des 3 derniers mois jamais vues chez ce bénéficiaire (ou au moins 3 fois plus chères que d'habitude) : au moins 300 € et au moins le quart d'un mois habituel. Dis-lui si elles sont exceptionnelles ; « Non, normale » ne la proposera plus.",
  },
  capped: {
    title: "Mois ramené à la normale",
    text: "Un mois bien plus cher que les autres (environ un tiers au-dessus du mois habituel, ou nettement hors de l'écart courant) est compté au plus à ce niveau dans le budget conseillé, et ne crée pas de « tendance à la hausse ». Marquer la dépense en cause comme exceptionnelle la retire tout à fait du calcul.",
  },
} satisfies Record<string, HelpEntry>;
/** Savings projects (Objectifs › Mon plan d'épargne). */
export const PROJECT_HELP = {
  name: { title: "Nom du projet", text: "Ce que tu veux financer, en clair : il apparaît dans ton plan d'épargne et dans les alertes.", example: "« Voyage au Japon », « Apport maison », « Voiture de Léa »." },
  target: { source: "notaire", title: "Montant à réunir", text: "La somme dont tu auras besoin à la date du projet, en euros d'aujourd'hui. Pour un achat immobilier, l'apport couvre en général au moins les frais de notaire et de garantie (8 à 10 % du prix dans l'ancien).", example: "Voyage de 3 semaines pour deux : 6 000 €. Apport pour un appartement à 250 000 € : 25 000 €." },
  date: { title: "Pour quand ?", text: "La date à laquelle l'argent doit être disponible. Elle donne l'effort mensuel nécessaire et le bon placement : plus elle est proche, plus l'argent doit être à l'abri des baisses. Laisse vide si tu n'as pas de date.", example: "Départ en juillet 2027 : choisis le 1er juin 2027 pour avoir l'argent avant de réserver." },
  funding: { title: "Où est l'argent du projet ?", text: "Un compte entier dédié au projet (sa valeur fait foi, mise à jour par tes relevés), une part d'un compte que tu partages avec autre chose (tu indiques combien est réservé), ou aucun compte précis (tu notes ce qui est de côté).", example: "Un LDDS ouvert pour le voyage : compte entier. 4 000 € du Livret A pour la voiture : part réservée." },
  saved: { title: "Déjà mis de côté", text: "Ce qui est déjà réservé au projet. Ensuite, le bouton « J'ai mis de côté » l'augmente à chaque virement. Cet argent n'est plus compté dans ton épargne de précaution.", example: "Tu as 10 000 € sur ton Livret A, dont 3 000 € pour le voyage : saisis 3 000 €." },
  monthly: { title: "Effort par mois", text: "Ce que tu comptes mettre de côté chaque mois pour ce projet. Laisse vide : Thunes prend ce qu'il faut pour tenir la date. Il est retiré de ce que ton plan d'épargne propose d'investir.", example: "Il manque 2 400 € dans 12 mois : 200 € par mois." },
  person: { title: "Pour qui ?", text: "Un projet du foyer apparaît pour tout le monde. Un projet personnel n'apparaît que lorsqu'on regarde cette personne.", example: "Le permis de conduire de ton fils : projet de ton fils." },
} satisfies Record<string, HelpEntry>;

/** Recurring expenses (provisions), in Mes projets. */
export const PROVISION_HELP = {
  provisions: { title: "Dépenses qui reviennent", text: "Les grosses dépenses qui tombent une ou quelques fois par an (taxe foncière, assurance auto payée à l'année, entretien de la chaudière…). Thunes en met virtuellement une part de côté chaque mois dans une enveloppe : le jour du paiement, l'argent est là, et ton budget du mois n'est pas plombé.", example: "Taxe foncière de 1 200 € le 15 octobre : 100 € par mois. En avril, l'enveloppe contient environ 600 €." },
  envelope: { title: "Enveloppe", text: "Ce qui devrait déjà être de côté aujourd'hui pour la prochaine échéance : la part du montant qui correspond au temps écoulé depuis le dernier paiement. Elle se remplit toute seule chaque jour et repart de zéro le lendemain de l'échéance. Cet argent n'est compté ni dans ton épargne de précaution, ni dans ce que tu peux dépenser.", example: "Assurance de 480 € payée le 1er juillet : au 1er janvier, l'enveloppe contient 240 €." },
  name: { title: "Nom de la dépense", text: "Ce que tu paies, en clair : il apparaît dans tes enveloppes et ton plan d'épargne.", example: "« Taxe foncière », « Assurance auto », « Révision de la voiture »." },
  amount: { title: "Montant de chaque échéance", text: "Ce que tu paies à chaque fois, pas le total de l'année. Reprends le dernier avis ou la dernière facture ; arrondis un peu au-dessus si le montant augmente chaque année.", example: "Taxe foncière 2026 de 1 143 € : saisis 1 200 € pour avoir de la marge." },
  period: { title: "Tous les combien ?", text: "Le temps entre deux paiements. Thunes divise le montant par ce nombre de mois pour savoir combien mettre de côté chaque mois.", example: "Assurance auto payée chaque trimestre 150 € : 50 € par mois." },
  due: { source: ["property_tax_dates", "property_tax_monthly_payment"], title: "Prochaine échéance", text: "La date du prochain paiement. Les suivantes s'en déduisent avec le rythme choisi : pas besoin de la changer chaque année. Taxe foncière : la date limite est le 15 octobre (20 octobre en payant en ligne, prélèvement à partir du 26 octobre en 2026). Plutôt que de la provisionner, tu peux aussi la mensualiser : en adhérant avant le 15 décembre sur impots.gouv.fr, les prélèvements commencent le 15 janvier.", example: "Taxe foncière payée en ligne : le 20 octobre.", where: "Sur ton avis d'impôt, ton échéancier d'assurance ou ton dernier relevé." },
  account: { title: "Où attend l'enveloppe ?", text: "Par défaut, l'argent reste sur tes comptes courants et Thunes le retire de ce que tu peux dépenser. Si tu fais un virement chaque mois vers un livret à part, choisis ce livret : l'enveloppe rapporte alors des intérêts et ne sert plus de précaution.", example: "Virement automatique de 100 € par mois vers un LDDS « Impôts »." },
  standing: { title: "Opération permanente liée", text: "Si la dépense est déjà enregistrée comme opération permanente (Budget), lie-la : son montant, son rythme et sa date font alors foi, et l'enveloppe suit leurs changements.", example: "Opération permanente « Assurance habitation, 480 € chaque année le 1er juillet »." },
  available: { source: "micro_declaration", title: "Vrai disponible", text: "Ce que tu peux dépenser d'ici la fin du mois sans toucher à ce qui est déjà promis : le solde de tes comptes courants, moins les sorties prévues avant la fin du mois (loyer, prélèvements, opérations permanentes), les enveloppes de tes dépenses qui reviennent, les parts réservées à tes projets et, si tu es indépendant, les cotisations URSSAF des factures déjà encaissées. Les rentrées attendues (salaire) ne sont pas comptées tant qu'elles ne sont pas arrivées.", example: "2 000 € sur le compte, loyer de 700 € le 5, 300 € d'enveloppe pour la taxe foncière : 1 000 € vraiment disponibles.", where: "La « Fin du mois » à côté ajoute tes dépenses courantes habituelles : c'est une estimation, le vrai disponible est ce qui reste à répartir." },
} satisfies Record<string, HelpEntry>;

/** Mandatory pension (Objectifs › Ma retraite). */
export const RETIREMENT_HELP: Record<string, HelpEntry> = {
  statement: {
    title: "Relevé de carrière",
    text: "Le document officiel qui liste, année par année, tes revenus, tes trimestres et tes points dans tous les régimes de retraite obligatoires. Thunes le lit lui-même et te montre chaque valeur avant de l'enregistrer.",
    example: "« Relevé de situation individuelle » de 6 pages : 96 trimestres, 4 812 points Agirc-Arrco.",
    where: "info-retraite.fr › Se connecter (FranceConnect) › Mon relevé de carrière › Télécharger. À partir de 55 ans, l'« estimation indicative globale » donne en plus le montant par âge de départ.",
  },
  status: {
    title: "Ta situation",
    text: "Elle décide des régimes qui continuent de s'alimenter jusqu'à ton départ. Salarié du privé : régime général et Agirc-Arrco. Fonctionnaire : pension calculée sur le traitement indiciaire. Artisan, commerçant, micro-entrepreneur : base alignée sur le régime général, complémentaire à saisir. Profession libérale réglementée : régimes en points, montants à saisir.",
    example: "Infirmière à l'hôpital public : fonctionnaire. Graphiste en micro-entreprise : indépendant.",
  },
  statement_date: {
    title: "Date du relevé",
    text: "Les totaux du relevé valent jusqu'au 31 décembre de l'année précédente. Les années suivantes sont complétées par tes bulletins de paie ou ton revenu actuel.",
    example: "Relevé édité le 12 mars 2026 : trimestres comptés jusqu'à fin 2025.",
    where: "En haut de la première page (« situation au », « édité le »).",
  },
  quarters: {
    source: ["retirement_age", "quarter_income"],
    title: "Trimestres validés",
    text: "Le total tous régimes, y compris les trimestres « assimilés » (chômage, maladie, maternité, service militaire). Il en faut entre 167 et 172 selon ton année de naissance pour partir sans décote. En 2027, 1 876,50 € brut de revenu valident un trimestre, 4 au plus par an.",
    example: "Né en 1990, en poste depuis 2013 : environ 52 trimestres fin 2025, 172 exigés.",
    where: "Relevé de carrière, ligne « total des trimestres » ou « durée d'assurance ».",
  },
  points: {
    source: "agirc_arrco",
    title: "Points Agirc-Arrco",
    text: "La retraite complémentaire des salariés du privé se compte en points. Chaque point vaut 1,4587 € de pension par an (depuis le 1er novembre 2026).",
    example: "4 800 points × 1,4587 € = 7 002 € par an, soit 583 € brut par mois.",
    where: "Relevé de carrière, partie « Agirc-Arrco » (« nombre total de points »), ou ton espace sur agirc-arrco.fr.",
  },
  career_start: {
    title: "Premier emploi",
    text: "Sans relevé, Thunes suppose une carrière continue depuis cette année-là, au niveau de ton premier revenu connu. C'est un ordre de grandeur : le relevé donne les vrais trimestres.",
    example: "Premier CDI en septembre 2013 : 2013.",
  },
  annual_income: {
    title: "Revenu annuel brut actuel",
    text: "Ce que tu gagnes aujourd'hui, avant cotisations, primes comprises. Il sert pour les années d'ici ton départ, supposé stable en pouvoir d'achat. Avec des bulletins de paie, Thunes prend leurs 12 derniers mois.",
    example: "2 900 € nets par mois sur 12 mois ≈ 44 600 € brut par an.",
    where: "Bulletin de décembre, ligne « brut cumulé » ou « cumul annuel brut ».",
  },
  civil_servant: {
    source: "civil_pension",
    title: "Traitement indiciaire brut",
    text: "La pension de base d'un fonctionnaire vaut 75 % du traitement indiciaire des 6 derniers mois au taux plein, sans les primes. Au taux plein, elle ne descend pas sous le minimum garanti (1 390,94 € brut par mois pour 40 ans de services).",
    example: "Traitement de 2 400 €, carrière complète : 1 800 € brut par mois.",
    where: "Fiche de paie, ligne « traitement brut » ou « traitement indiciaire ».",
  },
  stop_age: {
    source: "retirement_age",
    title: "Âge d'arrêt de ton activité",
    text: "Si tu arrêtes de travailler avant de demander ta retraite (indépendance financière, rupture, expatriation), tu valides moins de trimestres et de points. Vide : tu travailles jusqu'au départ.",
    example: "Arrêt à 55 ans, départ à 67 ans pour éviter la décote.",
  },
  claim_age: {
    source: "retirement_age",
    title: "Âge de départ",
    text: "Avant l'âge du taux plein, une décote réduit la pension à vie ; après, une surcote l'augmente de 1,25 % par trimestre. À 67 ans, le taux plein est automatique.",
    example: "4 trimestres manquants à 64 ans : base réduite de 2,5 points (47,5 % au lieu de 50 %) et complémentaire de 4 %.",
  },
  average: {
    source: "basic_pension",
    title: "Salaire annuel moyen",
    text: "La moyenne de tes 25 meilleures années, dans la limite du plafond de la Sécurité sociale. Avec des trimestres pour enfants : 24 années pour un enfant, 23 à partir de deux.",
  },
  child_quarters: {
    source: ["pension_children", "parental_surcote"],
    title: "Trimestres pour enfants",
    text: "Les trimestres gratuits de maternité, d'adoption et d'éducation déjà comptés dans ton total. Avec au moins un, ta moyenne porte sur moins d'années, et travailler l'année avant l'âge légal avec tous tes trimestres augmente ta pension (surcote parentale, 5 % au plus).",
    where: "Relevé de carrière, ligne « majoration pour enfants ». Beaucoup de relevés ne les montrent qu'à l'approche de la retraite.",
  },
  contributed_quarters: {
    source: "basic_pension",
    title: "Trimestres cotisés",
    text: "Ceux où tu as vraiment cotisé, sans le chômage, la maladie ni les enfants. À partir de 120, ils relèvent le minimum contributif : de 787,14 € à 940,81 € brut par mois au taux plein, dans la limite de 1 468 € toutes pensions comprises.",
    where: "Relevé de carrière. Vide : Thunes les déduit de tes revenus.",
  },
  scheme_quarters: {
    source: "basic_pension",
    title: "Plusieurs régimes",
    text: "Chaque régime paie les trimestres passés chez lui ; le total sert seulement au taux plein. Indique ceux de ton régime actuel, puis la pension de l'autre dans « Autres régimes ».",
    example: "Fonctionnaire depuis 20 ans après 15 ans dans le privé : 80 trimestres ici.",
  },
  children: {
    source: "pension_children",
    title: "Enfants eus ou élevés",
    text: "À partir de 3 enfants, la pension de base et la complémentaire sont majorées de 10 % (la complémentaire dans la limite d'un plafond fixé chaque année). Fonctionnaire : 5 % de plus par enfant au-delà du troisième. Les trimestres pour enfants (jusqu'à 8 par enfant pour la mère) figurent déjà sur le relevé.",
    example: "3 enfants : 1 500 € deviennent 1 650 €.",
  },
  other: {
    title: "Autres régimes",
    text: "Une pension que Thunes ne calcule pas : complémentaire des indépendants, Ircantec, régime spécial, retraite d'un pays étranger. Indique le montant mensuel brut prévu.",
    example: "Complémentaire des indépendants : 180 € brut par mois à 64 ans.",
    where: "Estimation indicative globale ou simulateur « Mon estimation retraite » d'info-retraite.fr.",
  },
  official: {
    title: "Estimation officielle",
    text: "Le montant donné par ta caisse pour un âge de départ. Thunes s'en sert d'étalon : les autres âges sont ajustés dans la même proportion.",
    example: "« À 64 ans : 2 310 € brut par mois » sur l'estimation indicative globale.",
    where: "info-retraite.fr › Mon estimation retraite (simulateur, tous âges) ; estimation indicative globale envoyée à 55, 60 et 65 ans.",
  },
  current_pension: {
    title: "Pension versée",
    text: "Ce qui arrive sur ton compte chaque mois, tous régimes, comme le salaire du budget : après prélèvements sociaux et prélèvement à la source. C'est la ligne « Pension, retraite » de ton budget, saisie une seule fois : l'impôt, le reste à vivre et le plan la reprennent.",
    example: "1 450 € de base + 520 € d'Agirc-Arrco = 1 970 € versés.",
    where: "Relevé de paiement de ta caisse, ou les virements « CARSAT », « AGIRC-ARRCO » de ton compte.",
  },
  net: {
    source: "pension_csg",
    title: "Pension nette",
    text: "Après CSG, CRDS et Casa, avant impôt sur le revenu. En euros d'aujourd'hui : les pensions suivent à peu près l'inflation. Le taux dépend du revenu fiscal de référence du foyer : 0, 4,3, 7,4 ou 9,1 % (1 point de plus sur la complémentaire, sauf au taux zéro). Thunes ne compte que les pensions du foyer : des loyers ou d'autres revenus peuvent le faire monter.",
    example: "1 000 € de base et 500 € de complémentaire, seul : 4,3 % et 5,3 % retirés, 1 430 € nets.",
  },
  not_computed: {
    title: "Ce que Thunes ne calcule pas",
    text: "L'estimation part de l'âge légal. Un départ plus tôt (carrière longue, handicap, incapacité, inaptitude, pénibilité) n'est pas calculé : si tu y as droit, ta pension commence avant et sans décote. La pension de réversion d'un conjoint décédé et les droits gagnés en travaillant après la retraite ne sont pas comptés non plus.",
    where: "Le simulateur « Mon estimation retraite » d'info-retraite.fr tient compte de ces situations : reporte son montant dans « Estimations officielles ».",
  },
  replacement: {
    source: "pass",
    title: "Taux de remplacement",
    text: "Ta pension nette comparée à ton salaire net actuel. Les salariés du privé touchent souvent 60 à 75 % de leur dernier salaire ; moins quand le salaire dépasse le plafond de la Sécurité sociale (4 075 € brut par mois en 2027).",
    example: "Pension de 2 100 € pour un salaire de 3 000 € : 70 %.",
  },
};

/** Passive income (Revenus et impôt › Revenus du patrimoine). */
export const PASSIVE_HELP: Record<string, HelpEntry> = {
  upcoming: {
    source: "livret_a",
    title: "À venir",
    text: "Les revenus du patrimoine attendus dans les 12 prochains mois. Intérêts des livrets : ajoutés à tes livrets le 31 décembre, pour toute l'année (ce qui est déjà acquis plus les quinzaines restantes au solde d'aujourd'hui), sur une seule ligne pour tous tes livrets, après impôt pour ceux qui sont imposés (PEL, CEL : flat tax prélevée par la banque). Dividendes : chaque dividende reçu ces 12 derniers mois est attendu à nouveau un an plus tard, du même montant. Loyers : un loyer reçu au moins 3 fois en 12 mois revient un mois après le dernier.",
    where: "Ce sont des estimations : une entreprise peut changer son dividende, un locataire partir. Les montants sont ceux que tu as reçus, nets.",
  },
  page: {
    title: "Revenus passifs",
    text: "Ce que ton patrimoine te rapporte sans que tu travailles : intérêts des livrets, loyers encaissés, dividendes et coupons. Les plus-values des placements ne sont pas comptées : elles ne se touchent qu'en vendant.",
  },
  quinzaine: {
    source: ["livret_a", "lep"],
    title: "Intérêts calculés à la quinzaine",
    text: "Sur les livrets réglementés, les banques comptent les intérêts par quinzaine : du 1er au 15 et du 16 à la fin du mois. Un versement rapporte à partir de la quinzaine suivante ; un retrait cesse de rapporter dès le début de sa quinzaine. Les intérêts de l'année sont versés le 31 décembre et rapportent à leur tour l'année suivante.",
    example: "5 000 € versés le 15 mars rapportent dès le 16 mars ; versés le 16, ils attendent le 1er avril.",
  },
  estimated: {
    title: "Intérêts estimés ou relevés",
    text: "Thunes recalcule les intérêts à partir des opérations du livret (sinon de ses soldes successifs) et des taux en vigueur à chaque date. Quand le relevé montre les intérêts versés le 31 décembre, c'est ce montant qui compte.",
    where: "Sur le relevé de fin d'année du livret : ligne « Intérêts créditeurs » ou « Intérêts de l'année ».",
  },
  rents: {
    title: "Loyers encaissés",
    text: "Les virements classés « Loyers » dans tes opérations, avant charges, taxe foncière et impôts. Sans opération classée, Thunes reprend le loyer saisi dans ton budget.",
    example: "Ton locataire vire 750 € le 5 du mois : classe un virement en Loyers, une règle se propose pour les suivants.",
  },
  dividends: {
    title: "Dividendes et coupons",
    text: "Les dividendes lus sur tes avis BoursoBank et relevés de coupons (fiche du PEA ou du compte-titres), puis les opérations classées « Dividendes ». Les montants sont nets : ce qui est arrivé sur le compte, après retenues et prélèvements.",
  },
  coverage: {
    source: ["investment_income", "income_tax_brochure"],
    title: "Part de tes dépenses couvertes",
    text: "Revenus passifs attendus sur les 12 prochains mois, après impôts et charges, divisés par tes dépenses de référence (les mêmes que pour l'épargne de précaution et l'indépendance financière). Les loyers perdent un forfait de 20 % de charges puis l'impôt du micro-foncier à ta tranche (plus 17,2 % de prélèvements sociaux) ; les intérêts imposables perdent la flat tax. À 100 %, ton patrimoine paie déjà ton train de vie sans y toucher.",
    example: "Un studio loué 750 € par mois rapporte environ 350 € nets à la tranche de 30 % : pour 2 000 € de dépenses, il en couvre 18 %, pas 37 %.",
  },
  real_vs_possible: {
    title: "Ce que tu touches, ce que tu pourrais toucher",
    text: "« Ce que tu touches » : les intérêts, loyers et dividendes réellement versés. « Possible » : ce que ton patrimoine pourrait te verser chaque mois avec une forte probabilité de tenir 30 ans, selon le taux de retrait de ton plan (règle des 4 %), en vendant un peu chaque année. L'écart vient surtout des placements qui capitalisent (assurance vie, ETF, PER) au lieu de distribuer.",
  },
  projection: {
    title: "Projection sans nouveau versement",
    text: "Les livrets gardent leur solde du jour et leurs intérêts s'ajoutent chaque année, au taux du jour. Les loyers et dividendes suivent l'inflation retenue dans les hypothèses. Tes versements futurs ne sont pas comptés : c'est un plancher, pas un objectif.",
  },
};

/** Budget › Bilan du mois (engine `thunes_core::recap`). */
export const RECAP_HELP = {
  recap: {
    title: "Bilan du mois",
    text: "Ce qui a bougé pendant le mois : ton patrimoine net, ce que tu as dépensé et gagné, ce qu'il t'est resté, comparés au mois précédent, à ta moyenne des 3 mois d'avant et à ton budget. Les chiffres sont ceux de Budget › Vue d'ensemble et de Patrimoine : rien n'est recalculé autrement.",
    where: "Le 1er de chaque mois, Thunes te prévient que le bilan du mois écoulé est prêt (réglable dans Réglages › Préférences › Rappels).",
  },
  unusual: {
    title: "Ce qui sort de l'habitude",
    text: "Un poste est en hausse quand il dépasse sa moyenne des 3 mois précédents d'au moins 50 € et d'au moins 30 %. Une dépense est inhabituelle quand elle coûte au moins 100 € et au moins deux fois son montant habituel pour le même commerçant, ou quand elle n'a jamais été vue en 6 mois et dépasse 150 €.",
    example: "Train : 50 € par mois d'habitude, 200 € ce mois-ci → signalé. Courses : 400 € d'habitude, 700 € ce mois-ci → poste en hausse.",
    where: "Il faut au moins 2 mois d'opérations avant le mois du bilan pour juger de l'habitude.",
  },
  flow: {
    title: "Où va ton argent",
    text: "À gauche, ce qui est entré sur tes comptes (salaire, factures, loyers, dividendes…) ; à droite, où c'est parti : tes dépenses par poste, ce que tu as placé (livrets, assurance vie, PEA…) et ce qui est resté sur tes comptes. Plus un flux est épais, plus le montant est gros. Les petits postes sont regroupés dans « Autres dépenses ». Les virements entre tes propres comptes ne comptent pas, et les remboursements sont déduits de la dépense d'origine. Si tu as dépensé plus que tes revenus, la différence apparaît à gauche : « Retiré de l'épargne » ou « Puisé dans tes comptes ». Le capital de ton crédit immobilier remboursé chaque mois est montré à part, en bleu comme l'épargne : il reste dans ton patrimoine. Quand tu regardes la part d'une seule personne, seuls ses revenus comptent, et les dépenses du compte commun comptent selon ce qu'elle y verse chaque mois (60 % si elle met 1 200 € sur 2 000 €). Son virement vers ce compte n'est donc pas compté en plus. Seul le capital de crédit remboursé suit la part de propriété du bien.",
    example: "Sur 100 € gagnés : 32 € en loyer et charges, 18 € placés, 12 € en courses… : la même chose en une phrase.",
    where: "Les chiffres sont ceux de Budget › Vue d'ensemble, pour le mois du bilan ou toute son année.",
  },
  worth: {
    title: "D'où vient la variation",
    text: "La variation du patrimoine net se partage entre ce que tu as mis de côté (versements, livrets, capital de crédit remboursé) ce que tu as reçu par donation ou succession, et le reste : hausse ou baisse des marchés, des cryptos et de la valeur de tes biens. Le partage n'est fait que si tous tes placements ont un « total versé » renseigné. Ce chiffre est plus grand que « Il te reste » : celui-ci ne compte que ce qui entre et sort de tes comptes courants, alors que l'épargne du patrimoine compte aussi le capital de tes crédits remboursé chaque mois, les intérêts des livrets et l'épargne salariale.",
  },
};

/** Account sheet › Historique › Solde mois par mois: reconciliation (engine `thunes_core::reconcile`). */
export const RECONCILE_HELP = {
  reconcile: {
    title: "Rapprocher un mois",
    text: "Comparer le relevé de ta banque à ce que Thunes connaît : on part du solde de début du relevé, on coche les opérations qui y figurent, et le total doit retomber sur le solde de fin. Tu repères ainsi une opération oubliée, comptée deux fois, ou un prélèvement que tu ne connais pas. Une fois validé, le mois est verrouillé : le relevé qui contient ses opérations ne peut plus être retiré, et Thunes te prévient si une opération y arrive ensuite.",
    where: "Sur ton relevé mensuel (PDF dans l'espace client de ta banque) : « ancien solde » ou « solde au » en haut, « nouveau solde » en bas.",
  },
  opening: {
    title: "Solde de début du relevé",
    text: "Le solde au début de la période du relevé. Thunes le préremplit avec le solde de fin du mois précédent si tu l'as rapproché, sinon avec le solde qu'il calcule d'après tes opérations. Corrige-le s'il diffère de ton relevé.",
    example: "« Ancien solde au 31/10/2026 : 1 245,30 € » → écris 1245,30.",
    where: "En haut du relevé : « ancien solde », « solde précédent » ou « solde au ».",
  },
  closing: {
    title: "Solde de fin du relevé",
    text: "Le solde à la dernière date du relevé. Si tu as importé le relevé PDF de ce mois, Thunes l'a déjà lu. Découvert : écris un nombre négatif.",
    example: "« Nouveau solde au 30/11/2026 : 1 532,18 € » → écris 1532,18. Découvert de 85 € → −85.",
    where: "En bas du relevé : « nouveau solde » ou « solde au ».",
  },
  statement_date: {
    title: "Fin du relevé",
    text: "Certaines banques arrêtent le relevé à une autre date que la fin du mois (le 5, le 25…). Les opérations après cette date ne sont pas cochées d'office : elles passeront sur le relevé suivant.",
    example: "Relevé du 26 octobre au 25 novembre : choisis le 25/11.",
  },
  carried: {
    title: "Reportée",
    text: "Opération d'un mois précédent qui n'était pas sur son relevé (paiement par carte débité plus tard, chèque encaissé après…). Elle apparaît ici jusqu'à ce que tu la coches.",
  },
};

export const ASSISTANT_ACCOUNT_HELP: HelpEntry = {
  title: "Avec ton compte Claude ou ChatGPT",
  text: "Thunes utilise le programme officiel déjà installé sur ton ordinateur (Claude Code pour Claude, Codex pour ChatGPT), connecté à ton compte. Pas de clé à saisir : c'est ton abonnement habituel qui sert, et Thunes ne voit jamais ton mot de passe. Une question part seulement quand tu cliques sur « Demander ».",
  example: "« Combien j'ai dépensé en restaurants en novembre ? » : Claude demande à Thunes les opérations de novembre classées Restaurants, puis répond. Seules ces opérations partent chez Anthropic.",
  where: "Le programme n'a aucun outil : il ne peut ni lire tes fichiers, ni lancer de commande, ni aller sur internet, et la conversation n'est pas gardée sur ton disque.",
};

export const ASSISTANT_MODEL_HELP: HelpEntry = {
  title: "Modèle",
  text: "« Par défaut » utilise le modèle prévu par ton abonnement (Opus pour Claude aujourd'hui). Un autre modèle ne marche que si ton abonnement y donne accès ; avec une IA de cet ordinateur, la liste montre les modèles installés.",
  example: "Pour Claude : sonnet (rapide), opus (très poussé), haiku (le plus léger).",
  source: ["claude_code_models", "codex_models"],
};

export const ASSISTANT_LOCAL_HELP: HelpEntry = {
  title: "IA sur cet ordinateur",
  text: "Une appli comme LM Studio ou Jan fait tourner un modèle d'IA sur ton ordinateur : rien ne part sur internet. Il faut un ordinateur assez puissant (8 Go de mémoire au minimum, 16 Go conseillés) et les réponses sont plus lentes et moins fines qu'avec Claude ou ChatGPT.",
  example: "Avec LM Studio et Qwen 3.5 (9B), compte de quelques secondes à une minute par réponse selon ton ordinateur.",
};
