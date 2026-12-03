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

// ------------------------------------------------------------------ immobilier

export type PropertyType = "appartement" | "maison" | "terrain" | "parking" | "autre";
export type Usage = "residence_principale" | "residence_secondaire" | "locatif";

export interface Loan {
  amount_cents: number;
  rate_pct: number;
  months: number;
  start_date: string;
}

export interface Property {
  account_id: number;
  property_type: PropertyType;
  usage: Usage;
  address: string;
  commune_code: string;
  commune_name: string;
  surface_m2: number | null;
  purchase_date: string;
  purchase_price_cents: number;
  notary_fees_cents: number;
  agency_fees_cents: number;
  works_cents: number;
  share_pct: number;
  loan: Loan | null;
}

export interface IndexPoint {
  year: number;
  date: string;
  median_m2: number;
  sales: number;
  rel_se: number;
}

export interface MarketIndex {
  level: "commune" | "departement";
  code: string;
  name: string;
  housing: "appartement" | "maison";
  points: IndexPoint[];
}

export interface CapitalGain {
  sale_price_cents: number;
  total_cost_cents: number;
  gross_gain_cents: number;
  tax_basis_cents: number;
  taxable_gain_cents: number;
  years_held: number;
  exempt: boolean;
  ir_allowance_pct: number;
  ps_allowance_pct: number;
  ir_cents: number;
  ps_cents: number;
  surtax_cents: number;
  total_tax_cents: number;
  net_gain_cents: number;
}

export interface PropertyReport {
  property: Property;
  as_of: string;
  market_value_cents: number;
  value_source: string;
  value_date: string;
  low_cents: number | null;
  high_cents: number | null;
  median_value_cents: number | null;
  loan_remaining_cents: number;
  loan_payment_cents: number | null;
  net_value_cents: number;
  gain: CapitalGain;
  index: MarketIndex | null;
  history: [string, number, string][];
  notes: string[];
}

export interface MarketImport {
  departement: string;
  years: number[];
  imported_at: string;
}

export interface Commune {
  code: string;
  name: string;
  sales: number;
}

export interface MarketProgress {
  departement: string;
  year: number;
  step: number;
  steps: number;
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
  createProperty: (name: string, institution: string, property: Property) =>
    invoke<Property>("create_property", { name, institution, property }),
  updateProperty: (accountId: number, name: string, institution: string, archived: boolean, property: Property) =>
    invoke<Property>("update_property", { accountId, name, institution, archived, property }),
  listProperties: () => invoke<Property[]>("list_properties"),
  propertyReport: (accountId: number) => invoke<PropertyReport | null>("get_property_report", { accountId }),
  marketImports: () => invoke<MarketImport[]>("market_imports"),
  marketCommunes: (departement: string) => invoke<Commune[]>("market_communes", { departement }),
  importMarketPrices: (departement: string) => invoke<MarketImport>("import_market_prices", { departement }),
};

export function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}
