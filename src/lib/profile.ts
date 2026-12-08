// Calculation assumptions are set where they are used (savings plan,
// projections, budget): each screen sends only what it changes, applied to the
// most recently saved profile, so as not to overwrite what another screen modified.
import { api, type FinanceProfile } from "./api";

export async function patchProfile(patch: Partial<FinanceProfile>): Promise<FinanceProfile> {
  const current = await api.financeProfile();
  const next = { ...current, ...patch };
  await api.saveFinanceProfile(next);
  return next;
}
