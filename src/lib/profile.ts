// Les hypothèses de calcul se règlent là où elles servent (plan d'épargne,
// projections, budget) : chaque écran n'envoie que ce qu'il change, appliqué au
// profil enregistré le plus récent, pour ne pas écraser ce qu'un autre écran a modifié.
import { api, type FinanceProfile } from "./api";

export async function patchProfile(patch: Partial<FinanceProfile>): Promise<FinanceProfile> {
  const current = await api.financeProfile();
  const next = { ...current, ...patch };
  await api.saveFinanceProfile(next);
  return next;
}
