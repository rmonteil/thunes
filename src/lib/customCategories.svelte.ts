// Catégories personnalisées : une seule liste chargée pour toute l'interface,
// lue par financeLabels (libellés, listes de catégories) et rechargée après
// chaque création, modification ou suppression.
import { api, type CustomCategory } from "./api";

export const customCats = $state<{ list: CustomCategory[] }>({ list: [] });

export async function refreshCustomCats() {
  try {
    customCats.list = await api.customCategories();
  } catch {
    // Coffre verrouillé : la liste reste vide.
  }
}
