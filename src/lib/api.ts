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
  link_id: number | null;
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
  invested_cents: number | null;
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

export interface Gain {
  invested_cents: number;
  gain_cents: number;
  pct: number | null;
}

export interface AccountSummary {
  account: Account;
  value_cents: number;
  last_date: string | null;
  change_30d: Change | null;
  invested_cents: number | null;
  gain: Gain | null;
}

export interface Dashboard {
  as_of: string;
  total_cents: number;
  changes: Change[];
  by_category: Slice<Category>[];
  by_kind: Slice<AccountKind>[];
  history: HistoryPoint[];
  accounts: AccountSummary[];
  gain: Gain | null;
}

export interface VaultStatus {
  exists: boolean;
  unlocked: boolean;
  location: string;
}

export type Provider = "coinbase" | "enable_banking";
export type LinkStatus = "active" | "error" | "expired";

export interface Link {
  id: number;
  provider: Provider;
  label: string;
  status: LinkStatus;
  last_sync_at: string | null;
  last_error: string | null;
  expires_at: string | null;
  created_at: string;
}

export interface SyncReport {
  link_id: number;
  label: string;
  ok: boolean;
  message: string;
}

export interface Aspsp {
  name: string;
  country: string;
  logo?: string | null;
  maximum_consent_validity?: number | null;
  psu_types: string[];
}

export interface BankSetup {
  redirect_urls: string[];
  aspsps: Aspsp[];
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
  setValuation: (accountId: number, date: string, valueCents: number, investedCents: number | null = null) =>
    invoke<Valuation>("set_valuation", { accountId, date, valueCents, investedCents }),
  deleteValuation: (id: number) => invoke<void>("delete_valuation", { id }),

  listLinks: () => invoke<Link[]>("list_links"),
  deleteLink: (id: number) => invoke<void>("delete_link", { id }),
  addCoinbase: (keyName: string, privateKey: string) =>
    invoke<SyncReport>("add_coinbase", { keyName, privateKey }),
  bankSetup: (appId: string, privateKey: string) => invoke<BankSetup>("bank_setup", { appId, privateKey }),
  bankAuthorize: (input: {
    link_id?: number;
    app_id?: string;
    private_key?: string;
    aspsp?: Aspsp;
    redirect_url?: string;
  }) => invoke<{ link_id: number; url: string }>("bank_authorize", { input }),
  bankComplete: (linkId: number, redirectedUrl: string) =>
    invoke<SyncReport>("bank_complete", { linkId, redirectedUrl }),
  syncLink: (id: number) => invoke<SyncReport>("sync_link", { id }),
  syncAll: () => invoke<SyncReport[]>("sync_all"),
};

export function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}
