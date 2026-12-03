// Appels typés vers le cœur Rust (src-tauri/src/lib.rs).
import { invoke } from "@tauri-apps/api/core";

export type AccountKind =
  | "compte_courant" | "livret_a" | "ldds" | "lep" | "pel" | "autre_livret"
  | "pea" | "cto" | "assurance_vie" | "per" | "crypto" | "immobilier" | "autre";

export type Category =
  | "liquidites" | "epargne_reglementee" | "bourse" | "assurance_retraite"
  | "crypto" | "immobilier" | "autre";

export interface Account {
  id: number;
  name: string;
  institution: string;
  kind: AccountKind;
  currency: string;
  archived: boolean;
  created_at: string;
}

export interface NewAccount {
  name: string;
  institution: string;
  kind: AccountKind;
}

export interface Valuation {
  id: number;
  account_id: number;
  date: string; // AAAA-MM-JJ
  value_cents: number;
  source: string;
}

export interface Change {
  days: number;
  delta_cents: number;
  pct: number | null;
}

export interface Slice<K> {
  key: K;
  value_cents: number;
  share: number;
}

export interface HistoryPoint {
  date: string;
  total_cents: number;
  by_category: Partial<Record<Category, number>>;
}

export interface AccountSummary {
  account: Account;
  value_cents: number;
  last_date: string | null;
  change_30d: Change | null;
}

export interface Dashboard {
  as_of: string;
  total_cents: number;
  changes: Change[];
  by_category: Slice<Category>[];
  by_kind: Slice<AccountKind>[];
  history: HistoryPoint[];
  accounts: AccountSummary[];
}

export interface VaultStatus {
  exists: boolean;
  unlocked: boolean;
  location: string;
}

export const api = {
  vaultStatus: () => invoke<VaultStatus>("vault_status"),
  unlock: (password: string, create: boolean) => invoke<void>("unlock", { password, create }),
  lock: () => invoke<void>("lock"),
  dashboard: () => invoke<Dashboard>("get_dashboard"),
  createAccount: (input: NewAccount) => invoke<Account>("create_account", { input }),
  updateAccount: (id: number, input: NewAccount, archived: boolean) =>
    invoke<Account>("update_account", { id, input, archived }),
  deleteAccount: (id: number) => invoke<void>("delete_account", { id }),
  listValuations: (accountId: number) => invoke<Valuation[]>("list_valuations", { accountId }),
  setValuation: (accountId: number, date: string, valueCents: number) =>
    invoke<Valuation>("set_valuation", { accountId, date, valueCents }),
  deleteValuation: (id: number) => invoke<void>("delete_valuation", { id }),
};

export function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}
