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
  /** Part de chaque personne retenue, par id. */
  by_person: Record<string, number>;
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
  /** Part du compte comptée dans le périmètre (0..1). */
  weight: number;
  /** Valeur du compte entier (bien : net du crédit). */
  full_value_cents: number;
  owners: Owner[];
}

export interface Dashboard {
  as_of: string;
  total_cents: number;
  changes: Change[];
  by_category: Slice<Category>[];
  by_kind: Slice<AccountKind>[];
  by_person: Slice<number>[];
  history: HistoryPoint[];
  accounts: AccountSummary[];
  gain: Gain | null;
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

export interface Assumption {
  annual_return: number;
  volatility: number;
}

export interface Scenario {
  id: string;
  name: string;
  horizon_years: number;
  inflation: number;
  monthly: Partial<Record<AccountKind, number>>;
  contribution_growth: number;
  assumptions: Partial<Record<AccountKind, Assumption>>;
  goal_cents: number | null;
}

export interface Position {
  kind: AccountKind;
  value_cents: number;
  invested_cents: number | null;
}

export interface YearPoint {
  year: number;
  nominal: [number, number, number, number, number];
  real: [number, number, number, number, number];
  expected_nominal: number;
  expected_real: number;
  contributed: number;
}

export interface KindOutcome {
  kind: AccountKind;
  start_cents: number;
  contributed_cents: number;
  median_cents: number;
  tax_cents: number;
}

export interface Projection {
  years: YearPoint[];
  by_kind: KindOutcome[];
  median_after_tax_nominal: number;
  median_after_tax_real: number;
  goal_probability: number | null;
  goal_year: number | null;
  paths: number;
}

export interface ProjectionContext {
  positions: Position[];
  defaults: Record<AccountKind, Assumption>;
  scenarios: Scenario[];
}

// ------------------------------------------------------------------ import

export interface ParsedOp {
  date: string;
  label: string;
  amount_cents: number;
}

export interface ExistingValuation {
  date: string;
  value_cents: number;
  invested_cents: number | null;
  source: string;
}

export interface ProposedValuation {
  date: string;
  value_cents: number;
  invested_cents: number | null;
  origin: "fichier" | "calculé";
  evidence: string | null;
  existing: ExistingValuation | null;
  selected: boolean;
}

export type CheckLevel = "ok" | "info" | "warning" | "error";

export interface ImportCheck {
  level: CheckLevel;
  title: string;
  detail: string;
}

export interface ImportPreview {
  file_name: string;
  file_hash: string;
  format: string;
  institution: string | null;
  account_hint: string | null;
  account_id: number | null;
  suggested: boolean;
  analysis: {
    operations: (ParsedOp & { duplicate: boolean })[];
    new_operations: number;
    duplicate_operations: number;
    period: [string, string] | null;
    valuations: ProposedValuation[];
    checks: ImportCheck[];
    needs_closing_balance: boolean;
  };
}

export interface ImportCommit {
  file_name: string;
  file_hash: string;
  format: string;
  account_hint: string | null;
  account_id: number | null;
  new_account: NewAccount | null;
  operations: ParsedOp[];
  valuations: { date: string; value_cents: number; invested_cents: number | null }[];
}

export interface ImportSummary {
  import_id: number;
  account_id: number;
  operations_added: number;
  valuations_written: number;
}

export interface ImportRecord {
  id: number;
  account_id: number;
  account_name: string;
  file_name: string;
  format: string;
  period_start: string | null;
  period_end: string | null;
  operations: number;
  valuations: number;
  imported_at: string;
}

// ------------------------------------------------------------------ personnes

export type Relation = "moi" | "conjoint" | "enfant" | "parent" | "autre";
export type Right = "pleine_propriete" | "usufruit" | "nue_propriete";

export interface Person {
  id: number;
  name: string;
  relation: Relation;
  birth_date: string | null;
  color: string | null;
  in_household: boolean;
  archived: boolean;
}

export interface NewPerson {
  name: string;
  relation: Relation;
  birth_date: string | null;
  color: string | null;
  in_household: boolean;
  archived: boolean;
}

export interface Owner {
  person_id: number;
  /** Quote-part en points de base : 10 000 = 100 %. */
  share_bp: number;
  right: Right;
}

/** Périmètre regardé : personnes (vide = foyer) et familles de patrimoine (vide = toutes). */
export interface Scope {
  persons: number[];
  categories: Category[];
}

export type DonationKind =
  | "donation_partage" | "donation_simple" | "don_manuel"
  | "don_familial_argent" | "don_logement" | "present_usage";
export type Kinship =
  | "ligne_directe" | "petit_enfant" | "arriere_petit_enfant"
  | "epoux" | "frere_soeur" | "neveu_niece" | "autre";

export interface Donation {
  id: number;
  date: string;
  donor_id: number;
  donee_id: number;
  kind: DonationKind;
  kinship: Kinship;
  value_cents: number;
  right: Right;
  account_id: number | null;
  duties_paid_cents: number | null;
  note: string;
}

export interface AllowanceStatus {
  donor_id: number;
  donee_id: number;
  kinship: Kinship;
  allowance_cents: number;
  recalled_cents: number;
  allowance_left_cents: number;
  family_cash_left_cents: number;
  family_cash_note: string | null;
  housing_left_cents: number;
  tax_free_left_cents: number;
  duties_estimated_cents: number;
  duties_paid_cents: number;
  next_recharge: [string, number] | null;
  total_given_cents: number;
}

export interface TransmissionReport {
  donations: Donation[];
  allowances: AllowanceStatus[];
}

export interface GiftPlan {
  status: AllowanceStatus;
  simulation: { value_cents: number; taxable_cents: number; duties_cents: number; effective_rate: number };
}

export const api = {
  vaultStatus: () => invoke<VaultStatus>("vault_status"),
  unlock: (password: string, create: boolean) => invoke<void>("unlock", { password, create }),
  lock: () => invoke<void>("lock"),
  dashboard: (scope?: Scope) => invoke<Dashboard>("get_dashboard", { scope: scope ?? null }),
  listPersons: () => invoke<Person[]>("list_persons"),
  createPerson: (input: NewPerson) => invoke<Person>("create_person", { input }),
  updatePerson: (id: number, input: NewPerson) => invoke<Person>("update_person", { id, input }),
  deletePerson: (id: number) => invoke<void>("delete_person", { id }),
  accountOwners: (accountId: number) => invoke<Owner[]>("get_account_owners", { accountId }),
  setAccountOwners: (accountId: number, owners: Owner[]) =>
    invoke<Owner[]>("set_account_owners", { accountId, owners }),
  transmissionReport: () => invoke<TransmissionReport>("transmission_report"),
  saveDonation: (donation: Donation) => invoke<Donation>("save_donation", { donation }),
  deleteDonation: (id: number) => invoke<void>("delete_donation", { id }),
  simulateGift: (donorId: number, doneeId: number, kinship: Kinship, kind: DonationKind, valueCents: number) =>
    invoke<GiftPlan>("simulate_gift", { donorId, doneeId, kinship, kind, valueCents }),
  listAccounts: () => invoke<Account[]>("list_accounts"),
  createAccount: (input: NewAccount) => invoke<Account>("create_account", { input }),
  updateAccount: (id: number, input: NewAccount, archived: boolean) =>
    invoke<Account>("update_account", { id, input, archived }),
  deleteAccount: (id: number) => invoke<void>("delete_account", { id }),
  listValuations: (accountId: number) => invoke<Valuation[]>("list_valuations", { accountId }),
  setValuation: (accountId: number, date: string, valueCents: number, investedCents: number | null = null) =>
    invoke<Valuation>("set_valuation", { accountId, date, valueCents, investedCents }),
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

  projectionContext: (scope?: Scope) => invoke<ProjectionContext>("projection_context", { scope: scope ?? null }),
  saveScenarios: (scenarios: Scenario[]) => invoke<void>("save_scenarios", { scenarios }),
  runProjections: (scenarios: Scenario[], scope?: Scope) =>
    invoke<Projection[]>("run_projections", { scenarios, scope: scope ?? null }),
  importPreview: (
    fileName: string,
    bytes: number[],
    accountId: number | null,
    closingDate: string | null = null,
    closingCents: number | null = null,
  ) => invoke<ImportPreview>("import_preview", { fileName, bytes, accountId, closingDate, closingCents }),
  importCommit: (input: ImportCommit) => invoke<ImportSummary>("import_commit", { input }),
  listImports: () => invoke<ImportRecord[]>("list_imports"),
  undoImport: (id: number) => invoke<void>("undo_import", { id }),
  listOperations: (accountId: number) => invoke<ParsedOp[]>("list_operations", { accountId }),
};

export function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}
