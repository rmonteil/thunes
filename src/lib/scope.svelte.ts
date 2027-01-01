// Global scope (people, asset types) shared by all screens.
import { api, type Category, type Kinship, type Owner, type Person, type Scope } from "./api";

const KEY = "thunes.scope";

function load(): Scope {
  try {
    const raw = localStorage.getItem(KEY);
    if (raw) {
      const s = JSON.parse(raw);
      return { persons: s.persons ?? [], categories: s.categories ?? [] };
    }
  } catch {
    /* storage unavailable: default scope */
  }
  return { persons: [], categories: [] };
}

/** Reactive object: empty `persons` = whole household, empty `categories` = all assets. */
export const scope = $state<Scope>(load());

/** Known people, reloaded by `loadPersons()`. */
export const people = $state<{ list: Person[] }>({ list: [] });

/** People's photos (`data:` URLs) by person id; absent = initials and color. */
export const photos = $state<{ byId: Record<number, string> }>({ byId: {} });

/** Kinship of every pair of people ("from-to" → kinship), computed by the engine. */
export const kinships = $state<{ byPair: Record<string, Kinship> }>({ byPair: {} });

/** Tax kinship from one person (donor, deceased) to another, as the engine sees it. */
export function kinshipOf(from: number | undefined | null, to: number | undefined | null): Kinship {
  if (from == null || to == null) return "autre";
  return kinships.byPair[`${from}-${to}`] ?? "autre";
}

export async function loadPersons() {
  const [list, pics, kin] = await Promise.all([
    api.listPersons(),
    // a photo that cannot be read must never block the people list
    Promise.resolve().then(() => api.personPhotos()).catch(() => null),
    Promise.resolve().then(() => api.personKinships()).catch(() => null),
  ]);
  people.list = list;
  if (kin) kinships.byPair = Object.fromEntries(kin.map(([a, b, k]) => [`${a}-${b}`, k]));
  if (pics) photos.byId = Object.fromEntries(pics.map((p) => [p.person_id, p.data_url]));
  // remove from the filter people who no longer exist
  const ids = new Set(people.list.map((p) => p.id));
  if (scope.persons.some((id) => !ids.has(id))) setPersons(scope.persons.filter((id) => ids.has(id)));
}

function save() {
  try {
    localStorage.setItem(KEY, JSON.stringify({ persons: scope.persons, categories: scope.categories }));
  } catch {
    /* nothing */
  }
}

export function setPersons(ids: number[]) {
  scope.persons = ids;
  save();
}

export function setCategories(c: Category[]) {
  scope.categories = c;
  save();
}

export function resetScope() {
  scope.persons = [];
  scope.categories = [];
  save();
}

/** "People" scope only: the budget is about current accounts, so
 * filtering by asset type makes no sense there. */
export const personsScope = (): Scope => ({ persons: [...scope.persons], categories: [] });

/** Plain copy to pass to Tauri commands. */
export const scopeValue = (): Scope => ({ persons: [...scope.persons], categories: [...scope.categories] });

const PALETTE = ["#5b8def", "#e0795b", "#3fb58a", "#b26be0", "#e0b43f", "#e05b9a", "#4fb3c9", "#8a9b5b"];

export function personColor(p: Person | undefined): string {
  if (!p) return "#888";
  return p.color ?? PALETTE[(p.id - 1) % PALETTE.length];
}

/** Suggested color for a new person: the first palette color still free. */
export function freeColor(): string {
  const used = new Set(people.list.map((p) => personColor(p).toLowerCase()));
  return PALETTE.find((c) => !used.has(c)) ?? PALETTE[people.list.length % PALETTE.length];
}

/** Shows a new photo (or none) at once on every avatar, without reloading. */
export function setPhoto(personId: number, dataUrl: string | null) {
  const next = { ...photos.byId };
  if (dataUrl) next[personId] = dataUrl;
  else delete next[personId];
  photos.byId = next;
}

export const personById = (id: number) => people.list.find((p) => p.id === id);

export function initials(name: string): string {
  const parts = name.trim().split(/\s+/);
  return ((parts[0]?.[0] ?? "") + (parts[1]?.[0] ?? "")).toUpperCase() || "?";
}

export const RELATION_LABELS: Record<Person["relation"], string> = {
  moi: "Moi",
  conjoint: "Conjoint(e)",
  enfant: "Enfant",
  parent: "Parent",
  frere_soeur: "Frère / sœur",
  petit_enfant: "Petit-enfant",
  neveu_niece: "Neveu / nièce",
  grand_parent: "Grand-parent",
  arriere_petit_enfant: "Arrière-petit-enfant",
  oncle_tante: "Oncle / tante",
  cousin: "Cousin(e) germain(e)",
  petit_neveu: "Petit-neveu / petite-nièce",
  grand_oncle: "Grand-oncle / grand-tante",
  parent_eloigne: "Parent éloigné",
  autre: "Sans lien de parenté",
};

/** Relationships grouped for the pickers (closest first). */
export const RELATION_GROUPS: { label: string; relations: Person["relation"][] }[] = [
  { label: "Famille proche", relations: ["conjoint", "enfant", "parent", "frere_soeur", "petit_enfant"] },
  { label: "Grands-parents et descendants", relations: ["grand_parent", "arriere_petit_enfant"] },
  { label: "Oncles, neveux, cousins", relations: ["neveu_niece", "oncle_tante", "cousin", "petit_neveu", "grand_oncle", "parent_eloigne"] },
  { label: "Hors famille", relations: ["autre"] },
];

/** One line on what each relationship changes for gifts and inheritance (help under the picker). */
export const RELATION_HINTS: Partial<Record<Person["relation"], string>> = {
  conjoint: "Marié ou pacsé : exonéré de droits de succession, 80 724 € sans droits sur les donations. Concubin : taxé comme un tiers (60 %).",
  enfant: "100 000 € sans droits par parent, en donation comme en héritage, renouvelables tous les 15 ans.",
  parent: "Ligne directe : 100 000 € sans droits dans les deux sens. Hérite de toi si tu n'as pas d'enfant.",
  frere_soeur: "15 932 € sans droits, puis 35 % et 45 %. Hérite de toi sans enfant ; exonéré sous conditions.",
  petit_enfant: "Donation : 31 865 € sans droits. Héritage : 1 594 € seulement, sauf s'il vient à la place de son parent décédé (100 000 € partagés).",
  grand_parent: "Ascendant : 100 000 € sans droits s'il reçoit de toi ; s'il te donne, tu as 31 865 €. Hérite de toi sans enfant, parents ni frères et sœurs.",
  arriere_petit_enfant: "Donation : 5 310 € sans droits. Héritage : 1 594 €, sauf à la place d'un parent décédé.",
  neveu_niece: "7 967 € sans droits puis 55 %. Héritier à la place d'un frère ou d'une sœur décédé : taxé comme lui (15 932 €, 35 à 45 %).",
  oncle_tante: "Parent au 3e degré : 55 %, sans abattement sur les donations (1 594 € sur un héritage).",
  cousin: "Parent au 4e degré : 55 %, sans abattement sur les donations (1 594 € sur un héritage).",
  petit_neveu: "Parent au 4e degré : 55 %. Don familial d'argent (70 000 € en 2027, 31 865 € sinon) possible si son parent est décédé et que tu n'as pas de descendant.",
  grand_oncle: "Parent au 4e degré : 55 %, sans abattement sur les donations (1 594 € sur un héritage).",
  parent_eloigne: "Au-delà du 4e degré (enfant de cousin, petit-cousin…) : 60 %. Hérite encore jusqu'au 6e degré.",
  autre: "Ami, filleul, famille de ton conjoint : 60 %, aucun abattement sur les donations (1 594 € sur un héritage).",
};

/** Relationships for which the father's or mother's side matters (art. 746 of the Civil Code). */
export const HAS_SIDE: Person["relation"][] = ["parent", "grand_parent", "oncle_tante", "cousin", "grand_oncle", "parent_eloigne"];

/** Relation of a person's parent, for the "child of" link. */
export const PARENT_RELATION: Partial<Record<Person["relation"], Person["relation"]>> = {
  petit_enfant: "enfant",
  arriere_petit_enfant: "petit_enfant",
  neveu_niece: "frere_soeur",
  petit_neveu: "neveu_niece",
  cousin: "oncle_tante",
};

export const RIGHT_LABELS = {
  pleine_propriete: "Pleine propriété",
  usufruit: "Usufruit",
  nue_propriete: "Nue-propriété",
} as const;

export function ageOf(birth: string | null): number | null {
  if (!birth) return null;
  const b = new Date(birth + "T00:00:00");
  const n = new Date();
  let a = n.getFullYear() - b.getFullYear();
  if (n.getMonth() < b.getMonth() || (n.getMonth() === b.getMonth() && n.getDate() < b.getDate())) a--;
  return a;
}

/** Tax scale for usufruct (usufruit, art. 669 CGI). */
export function usufructRate(age: number): number {
  const bounds = [20, 30, 40, 50, 60, 70, 80, 90];
  const i = bounds.findIndex((b) => age <= b);
  return i === -1 ? 0.1 : 0.9 - 0.1 * i;
}

/** Editable row for an owner (share entered in %). */
export interface OwnerRow {
  person_id: number;
  pct: string;
  right: "pleine_propriete" | "usufruit" | "nue_propriete";
}

export const ownersToRows = (owners: { person_id: number; share_bp: number; right: OwnerRow["right"] }[]): OwnerRow[] =>
  owners.map((o) => ({ person_id: o.person_id, pct: String(o.share_bp / 100).replace(".", ","), right: o.right }));

/** Converts the rows into owners, or returns an error message. */
export function rowsToOwners(rows: OwnerRow[]) {
  const out: Owner[] = [];
  for (const r of rows) {
    const v = parseFloat(r.pct.replace(/\s/g, "").replace(",", "."));
    if (!Number.isFinite(v) || v <= 0 || v > 100) return "Chaque quote-part doit être comprise entre 0 et 100 %.";
    out.push({ person_id: r.person_id, share_bp: Math.round(v * 100), right: r.right });
  }
  if (!out.length) return "Il faut au moins un titulaire.";
  const sum = (right: OwnerRow["right"]) => out.filter((o) => o.right === right).reduce((s, o) => s + o.share_bp, 0);
  const pp = sum("pleine_propriete");
  if (pp + sum("usufruit") > 10_000 || pp + sum("nue_propriete") > 10_000) return "Le total des quote-parts dépasse 100 %.";
  return out;
}
