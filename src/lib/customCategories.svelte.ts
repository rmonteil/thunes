// Custom categories: a single list loaded for the whole UI,
// read by financeLabels (labels, category lists) and reloaded after
// every creation, edit or deletion.
import { api, type CustomCategory } from "./api";

export const customCats = $state<{ list: CustomCategory[] }>({ list: [] });

export async function refreshCustomCats() {
  try {
    customCats.list = await api.customCategories();
  } catch {
    // Vault locked: the list stays empty.
  }
}
