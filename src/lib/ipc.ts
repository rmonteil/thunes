// Appel d'une commande du cœur Rust, mesuré quand la mesure est activée.
//
// Mesure des performances (audit perf) : `localStorage.setItem("thunes.perf", "1")`
// puis recharger. Chaque appel est noté dans `window.__thunesPerf.calls`
// (commande, début, durée) ; `pending` compte les appels en cours, ce qui permet
// au banc de mesure de savoir quand un écran a fini de charger.
import { invoke as tauriInvoke, type InvokeArgs, type InvokeOptions } from "@tauri-apps/api/core";

export interface PerfCall { cmd: string; start: number; ms: number }
export interface PerfLog { calls: PerfCall[]; pending: number }

function enabled(): boolean {
  try {
    return typeof localStorage !== "undefined" && localStorage.getItem("thunes.perf") === "1";
  } catch {
    return false;
  }
}

const log: PerfLog | null = enabled() ? { calls: [], pending: 0 } : null;
if (log && typeof window !== "undefined") (window as unknown as { __thunesPerf: PerfLog }).__thunesPerf = log;

/**
 * Lectures sans effet de bord : deux demandes identiques en même temps (même
 * commande, mêmes arguments) partagent la même réponse au lieu de faire calculer
 * deux fois le cœur. Au déverrouillage, « À faire » était demandé 4 fois de suite
 * par l'accueil, la pastille et le menu (voir l'audit de performances).
 */
const READS = new Set([
  "account_dismemberment", "account_history", "assistant_settings", "background_settings", "couple_union",
  "crypto_view", "custom_categories", "data_gaps", "declaration_guide", "documents_list", "dossier_view",
  "finance_indicators", "finance_profile", "freelance_overview", "fx_summary", "get_dashboard", "get_draft",
  "household_tax_estimate", "invoice_queue", "joint_overview", "joint_preview", "last_backup", "list_accounts",
  "list_links", "list_persons", "list_properties", "list_valuations", "misread_imports", "monthly_recap",
  "operations_overview", "operations_review", "passive_income", "payslip_queue", "pending_work", "per_verdict",
  "portfolio_allocation", "projection_context", "projects_overview", "reconcile_overview", "retirement_overview",
  "run_projections", "salary_overview", "simulate_gift", "standing_overview", "succession_report",
  "transmission_report", "usages", "vault_status",
]);
const inFlight = new Map<string, Promise<unknown>>();

export function invoke<T>(cmd: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  if (options || !READS.has(cmd)) return timed<T>(cmd, args, options);
  const key = cmd + "\u0000" + JSON.stringify(args ?? null);
  const pending = inFlight.get(key);
  // Copie : un écran qui modifie sa réponse ne touche pas celle de l'autre.
  if (pending) return pending.then((v) => structuredClone(v)) as Promise<T>;
  const p = timed<T>(cmd, args).finally(() => inFlight.delete(key));
  inFlight.set(key, p);
  return p;
}

async function timed<T>(cmd: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  if (!log) return tauriInvoke<T>(cmd, args, options);
  const start = performance.now();
  log.pending++;
  try {
    return await tauriInvoke<T>(cmd, args, options);
  } finally {
    log.pending--;
    if (log.calls.length < 20_000) log.calls.push({ cmd, start, ms: performance.now() - start });
  }
}
