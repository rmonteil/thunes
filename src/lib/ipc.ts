// Calls a Rust core command, timed when measurement is enabled.
//
// Performance measurement (perf audit): `localStorage.setItem("thunes.perf", "1")`
// then reload. Each call is recorded in `window.__thunesPerf.calls`
// (command, start, duration); `pending` counts in-flight calls, which lets
// the benchmark know when a screen has finished loading.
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
 * Side-effect-free reads: two identical concurrent requests (same
 * command, same arguments) share the same response instead of making the core
 * compute twice. On unlock, "À faire" (to-do) was requested 4 times in a row
 * by the home screen, the badge and the menu (see the performance audit).
 */
const READS = new Set([
  "account_dismemberment", "account_history", "assistant_settings", "background_settings", "cash_flow", "couple_union",
  "crypto_view", "custom_categories", "data_gaps", "declaration_guide", "documents_list", "dossier_view", "exceptional_suggestions", "fee_cost",
  "finance_indicators", "finance_profile", "freelance_overview", "fx_summary", "get_dashboard", "get_draft",
  "household_tax_estimate", "invoice_queue", "joint_overview", "joint_preview", "last_backup", "list_accounts",
  "list_links", "list_persons", "list_properties", "list_valuations", "misread_imports", "monthly_recap", "spending_pace",
  "operations_overview", "operations_review", "passive_income", "payslip_queue", "pending_work", "person_photos", "per_verdict",
  "portfolio_allocation", "projection_context", "projects_overview", "reconcile_overview", "retirement_overview",
  "run_projections", "salary_overview", "simulate_gift", "standing_overview", "succession_report",
  "transmission_overview", "transmission_report", "usages", "vault_status",
]);
const inFlight = new Map<string, Promise<unknown>>();

export function invoke<T>(cmd: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  if (options || !READS.has(cmd)) return timed<T>(cmd, args, options);
  const key = cmd + "\u0000" + JSON.stringify(args ?? null);
  const pending = inFlight.get(key);
  // Copy: a screen that mutates its response does not affect the other's.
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
