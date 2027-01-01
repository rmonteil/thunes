// Typed calls into the Rust core (src-tauri/src/lib.rs).
import { invoke } from "./ipc";
import type { SourceId } from "./sources";

export type AccountKind =
  | "compte_courant" | "livret_a" | "ldds" | "lep" | "pel" | "autre_livret"
  | "pea" | "cto" | "assurance_vie" | "per" | "crypto" | "immobilier" | "autre"
  | "cel" | "livret_jeune" | "pea_pme" | "epargne_salariale" | "scpi" | "metaux" | "credit";

export type Category =
  | "liquidites" | "epargne_reglementee" | "bourse" | "assurance_retraite"
  | "crypto" | "immobilier" | "autre" | "dettes";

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

/** Foreign-currency accounts (`thunes_core::fx` engine, ECB reference rates). */
export interface CurrencyInfo { code: string; name: string; symbol: string }
export interface FxEffect { from: string; to: string; cents: number; rate_from: number; rate_to: number; currency_change: number }
export interface ForeignAccount {
  account_id: number; name: string; currency: string;
  native_cents: number | null; value_date: string | null; eur_cents: number | null; effect_12m: FxEffect | null;
}
export interface CurrencyExposure {
  currency: string; name: string; native_cents: number; eur_cents: number | null; effect_12m_cents: number | null;
  rate: number | null; rate_date: string | null; change_12m: number | null; accounts: ForeignAccount[];
}
export interface FxSummary { exposures: CurrencyExposure[]; missing_rates: string[]; latest_rate_date: string | null; source_url: string }
export interface FxRefresh { skipped: boolean; added: number; error: string | null }

export interface NewAccount {
  name: string;
  institution: string;
  kind: AccountKind;
}

export interface Valuation {
  id: number;
  account_id: number;
  date: string; // YYYY-MM-DD
  value_cents: number;
  source: string;
  invested_cents: number | null;
}

/** Where a balance point comes from (see `thunes_core::history::Origin`). */
export type HistoryOrigin = "saisi" | "synchro" | "releve" | "calcule" | "estime" | "cours" | "crypto" | "marche";

export interface HistoryPoint {
  date: string;
  value_cents: number;
  invested_cents: number | null;
  origin: HistoryOrigin;
}

export interface HistoryMonth extends HistoryPoint {
  month: string; // YYYY-MM
  change_cents: number | null;
}

export interface HistoryMovement {
  date: string;
  amount_cents: number;
  label: string;
  kind: "operation" | "versement" | "retrait";
  valuation_id: number | null;
  operation_id: number | null;
}

export interface HistoryMismatch {
  valuation_id: number;
  date: string;
  stored_cents: number;
  computed_cents: number;
  reference_date: string;
}

/** Account history: balance, one balance per month, movements separately. */
/** Monthly bank reconciliation (single engine `thunes_core::reconcile`). */
export type ReconcileStatus = "a_rapprocher" | "en_cours" | "rapproche" | "a_revoir";
export interface ReconcileLine {
  id: number;
  date: string;
  label: string;
  amount_cents: number;
  pointed: boolean;
  carried: boolean;
  after_end: boolean;
}
export interface ReconcileHint {
  text: string;
  op_id: number | null;
  action: "point" | "unpoint" | "point_all" | "import" | null;
}
export interface ReconcileMonth {
  month: string;
  start: string;
  end: string;
  month_end: string;
  status: ReconcileStatus;
  validated_on: string | null;
  opening_cents: number | null;
  opening_from: "saisi" | "mois_precedent" | "thunes" | null;
  thunes_opening_cents: number | null;
  closing_cents: number | null;
  closing_from: "saisi" | "releve" | null;
  thunes_closing_cents: number | null;
  lines: ReconcileLine[];
  pointed_cents: number;
  unpointed_cents: number;
  expected_cents: number | null;
  gap_cents: number | null;
  hints: ReconcileHint[];
  changes: string[];
  can_validate: boolean;
  previous_pending: string | null;
}
export interface ReconcileOverview {
  months: { month: string; status: ReconcileStatus }[];
  followed: boolean;
  next: string | null;
  to_review: string[];
}
export interface ReconcileInput {
  opening_cents: number | null;
  closing_cents: number | null;
  statement_date: string | null;
  pointed: number[] | null;
}

export interface AccountHistory {
  points: HistoryPoint[];
  months: HistoryMonth[];
  movements: HistoryMovement[];
  mismatches: HistoryMismatch[];
  from_operations: boolean;
  deposits: boolean;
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
  /** Share of each included person, by id. */
  by_person: Record<string, number>;
  /** Owned before debts (properties at their value). */
  assets_cents: number;
  /** Owed, positive: outstanding loans and accounts in the red. */
  debts_cents: number;
}

export interface Gain {
  invested_cents: number;
  gain_cents: number;
  pct: number | null;
  /** The amount deposited dates from more than 3 months before the value: gain to be confirmed. */
  stale: boolean;
}

export interface AccountSummary {
  account: Account;
  value_cents: number;
  last_date: string | null;
  change_30d: Change | null;
  invested_cents: number | null;
  /** Date of the last known "montant versé" (amount deposited). */
  invested_on: string | null;
  gain: Gain | null;
  /** Share of the account counted in the scope (0..1). */
  weight: number;
  /** Value of the whole account (property: net of the loan). */
  full_value_cents: number;
  owners: Owner[];
  /** Property financed with a loan: outstanding principal (same share as the value, already deducted). */
  loan_cents?: number | null;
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

/** A vault on this computer (a profile: me, a relative, a trial…). */
export interface VaultInfo {
  id: string;
  name: string;
  demo: boolean;
  created: string | null;
  last_opened: string | null;
  /** "Un rappel t'attend" (a reminder is waiting) even when this vault is closed. */
  locked_reminders: boolean;
  location: string;
}

export interface VaultStatus {
  /** At least one vault exists on this computer. */
  exists: boolean;
  unlocked: boolean;
  /** Open vault, otherwise the last one opened. */
  vault: VaultInfo | null;
  vaults: VaultInfo[];
  demo_password: string;
}

// ------------------------------------------------------------------ real estate

export type PropertyType = "appartement" | "maison" | "terrain" | "parking" | "autre";
export type Usage = "residence_principale" | "residence_secondaire" | "locatif" | "occupe_par_un_proche";
/** How the property entered the estate. */
export type Acquisition = "achat" | "donation" | "succession";

export type LoanKind = "amortissable" | "ptz" | "employeur" | "in_fine" | "autre";
export type Deferral = "aucun" | "partiel" | "total";
export type InsuranceBase = "initial" | "restant";

export interface Borrower {
  person_id: number | null;
  quota_pct: number;
}

export interface Insurance {
  /** Annual rate per insured person, in %. */
  rate_pct: number;
  base: InsuranceBase;
  /** Total monthly premium, if known (insurance on the initial principal). */
  monthly_cents: number | null;
  borrowers: Borrower[];
}

export interface ScheduleRow {
  date: string;
  /** Excluding insurance: principal + interest paid. */
  payment_cents: number;
  principal_cents: number;
  interest_cents: number;
  insurance_cents: number;
  prepaid_cents: number;
  penalty_cents: number;
  remaining_cents: number;
}

export interface Prepayment {
  date: string;
  amount_cents: number;
  /** true: same monthly payment, the loan ends earlier; false: same term, lower monthly payment. */
  keep_payment: boolean;
  penalty_cents: number;
}

export interface Loan {
  label: string;
  kind: LoanKind;
  amount_cents: number;
  rate_pct: number;
  months: number;
  /** Disbursement: the 1st installment falls one month later. */
  start_date: string;
  deferral: Deferral;
  deferral_months: number;
  steps: { months: number; payment_cents: number }[];
  insurance: Insurance | null;
  fees_cents: number;
  guarantee_cents: number;
  prepayments: Prepayment[];
  bank_schedule: ScheduleRow[];
}

export interface LoanMonth {
  principal_cents: number;
  interest_cents: number;
  insurance_cents: number;
}

export interface PrepaySimulation {
  interest_saved_cents: number;
  insurance_saved_cents: number;
  penalty_cents: number;
  end_date: string;
  new_end_date: string;
  payment_cents: number;
  new_payment_cents: number;
}
export interface LoanSummary {
  index: number;
  label: string;
  kind: LoanKind;
  amount_cents: number;
  rate_pct: number;
  remaining_cents: number;
  month: LoanMonth;
  start_date: string;
  end_date: string;
  paid_principal_cents: number;
  paid_interest_cents: number;
  paid_insurance_cents: number;
  insurance_initial_rate_pct: number | null;
  total_interest_cents: number;
  total_insurance_cents: number;
  fees_cents: number;
  total_cost_cents: number;
  taeg: number | null;
  from_bank: boolean;
  payments_left: number;
  coverage: { person_id: number | null; quota_pct: number; covered_cents: number }[];
  by_year: { year: number; principal_cents: number; interest_cents: number; insurance_cents: number; prepaid_cents: number; remaining_cents: number }[];
  rows: ScheduleRow[];
}

/** Amortization schedule read from a bank file, to be reviewed. */
export interface ParsedTable {
  rows: ScheduleRow[];
  dates_found: boolean;
  columns: string[];
  skipped_lines: number;
  anomalies: string[];
  amount_cents: number;
  months: number;
  first_due: string;
  last_due: string;
  rate_pct: number | null;
  insurance: Insurance | null;
  deferral: Deferral;
  deferral_months: number;
  total_interest_cents: number;
  total_insurance_cents: number;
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
  /** Loans on the whole property (bank, PTZ, employer loan…). */
  loans: Loan[];
  acquisition: Acquisition;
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
  /** Why there is no tax: main home, or price of 15 000 € or less per seller. */
  exemption?: "residence_principale" | "petit_prix" | null;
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
  /** Monthly installment, insurance included (whole property). */
  loan_payment_cents: number | null;
  loan_month: LoanMonth;
  loans: LoanSummary[];
  net_value_cents: number;
  gain: CapitalGain;
  /** Dismembered property (démembrement), usufruct ongoing: capital gain of each holder (excluding the usufructuary). */
  owner_gains: { person_id: number; right: Right; sale_fraction: number; gain: CapitalGain }[];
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

export type Provider = "coinbase" | "enable_banking" | "binance";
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

/** A connection offered in the « Synchroniser » dialog, with its bank accounts. */
export interface SyncTarget {
  link_id: number;
  label: string;
  provider: Provider;
  last_sync_at: string | null;
  accounts: RemoteAccount[];
}
/** A connection to sync, without the bank accounts unchecked for this run. */
export interface SyncChoice {
  link_id: number;
  skip: string[];
}

/** Account provided by a bank: tracked, or ignored (never recreated by sync). */
export interface RemoteAccount {
  uid: string;
  name: string;
  card: boolean;
  followed: boolean;
  account_id: number | null;
}

// ------------------------------------------------------------------ crypto

export type CryptoKind = "buy" | "sell" | "trade" | "deposit" | "withdrawal" | "reward" | "fee" | "spend";
export type CryptoClass = "auto" | "own" | "external" | "gift" | "payment" | "lost";
export interface CryptoLeg { asset: string; qty: number; fee?: boolean }
export interface CryptoManualEntry {
  platform: string;
  date: string;
  kind: "buy" | "sell" | "deposit" | "withdrawal" | "reward";
  asset: string;
  qty: number;
  eur_cents: number | null;
}
export interface CryptoTx {
  id: number;
  platform: string;
  source: "api" | "csv" | "csv_partiel" | "manuel";
  external_id: string;
  ts: string;
  kind: CryptoKind;
  legs: CryptoLeg[];
  eur_cents: number | null;
  label: string;
  class: CryptoClass;
  acq_cents: number | null;
  portfolio_cents: number | null;
  note: string;
}
export interface CryptoHolding {
  asset: string;
  qty: number;
  price_eur: number | null;
  value_cents: number | null;
  locations: { platform: string; qty: number }[];
}
export interface CryptoCession {
  tx_id: number;
  date: string;
  platform: string;
  nature: "vente" | "paiement" | "don";
  asset: string;
  qty: number;
  portfolio_cents: number;
  portfolio_manual: boolean;
  missing_prices: string[];
  price_cents: number;
  fees_cents: number;
  net_price_cents: number;
  acquisitions_cents: number;
  prior_fractions_cents: number;
  net_acquisition_cents: number;
  gain_cents: number;
  fraction_cents: number;
  taxable: boolean;
}
export interface CryptoYear {
  year: number;
  cessions: CryptoCession[];
  gifts: CryptoCession[];
  total_price_cents: number;
  gain_cents: number;
  exempt: boolean;
  old_regime: boolean;
  box_3an_cents: number;
  box_3bn_cents: number;
  ir_cents: number;
  social_rate: number;
  social_cents: number;
}
export interface CryptoIssue { tx_id: number | null; code: string; message: string }
export interface CryptoRole {
  tx_id: number;
  role: "achat" | "cession" | "echange" | "transfert" | "envoi" | "reception" | "revenu" | "frais" | "don" | "perte";
  matched_id: number | null;
  taxable: boolean;
  value_cents: number | null;
}
export interface CryptoReport {
  holdings: CryptoHolding[];
  value_cents: number;
  value_complete: boolean;
  acquisitions_cents: number;
  net_acquisition_cents: number;
  latent_gain_cents: number;
  invested_cents: number;
  years: CryptoYear[];
  transfers: { withdrawal_id: number; deposit_id: number; asset: string; from: string; to: string; sent: number; received: number }[];
  issues: CryptoIssue[];
  roles: CryptoRole[];
  history: { date: string; by_location: Record<string, number>; complete: boolean; net_acquisition_cents: number }[];
  first_date: string | null;
  last_date: string | null;
  tx_count: number;
  platforms: string[];
}
export interface CryptoPlatformInfo {
  platform: string;
  entity: string;
  address: string;
  country: string;
  account_ref: string;
  opened_on: string | null;
  closed_on: string | null;
}
export interface CryptoPlatform {
  platform: string;
  label: string;
  account_id: number | null;
  link_id: number | null;
  csv_range: [string, string] | null;
  api_range: [string, string] | null;
  manual_range: [string, string] | null;
  info: CryptoPlatformInfo;
  value_cents: number;
  synced_cents: number | null;
  /** Account value in the net worth (last known). */
  account_value_cents: number | null;
  /** Gap-free history: the account value can be derived from it. */
  history_complete: boolean;
  api_balances_on: string | null;
  gaps: { asset: string; api_qty: number; history_qty: number; value_cents: number | null }[];
}
export interface CryptoView { report: CryptoReport; txs: CryptoTx[]; platforms: CryptoPlatform[]; prices_until: string | null }
export interface CryptoPreview {
  platform: string;
  label: string;
  format: string;
  count: number;
  first: string | null;
  last: string | null;
  kinds: Record<string, number>;
  known: number;
  skipped: [string, number][];
  note: string | null;
  assets: string[];
}
// ------------------------------------------------------------ securities positions

export type SecKind = "etf" | "action" | "fonds" | "obligation" | "autre";
export interface Security {
  isin: string; name: string; symbol: string | null; currency: string; kind: SecKind;
  index_code: string | null; country: string | null; sector: string | null; ter: number | null; pea: boolean | null;
}
export interface Position { id: number; account_id: number; isin: string; quantity: number; pru: number | null; source: string }
export interface PositionLine {
  position: Position; security: Security; price: number | null; price_date: string | null; price_source: string | null;
  value_cents: number; cost_cents: number | null; gain_cents: number | null; gain_pct: number | null; weight: number;
  stale: boolean; dividends_cents: number;
  /** Security quoted in a foreign currency: price in the `security.currency` currency. */
  native_price: number | null;
  /** Share of the capital gain due to exchange rates since purchase. */
  fx_effect_cents: number | null;
}
export interface PositionsView {
  account_id: number; lines: PositionLine[]; cash_cents: number; total_cents: number; cost_cents: number | null;
  gain_cents: number | null; oldest_price: string | null; missing_prices: string[]; txs: number; dividends_cents: number;
  realized: RealizedGain[];
  /** Securities sold here that another securities account also holds: gain computed per account, to check. */
  sold_also_elsewhere?: string[];
}
export interface RealizedGain {
  tx_id: number; isin: string; name: string; date: string; quantity: number;
  proceeds_cents: number; cost_cents: number | null; gain_cents: number | null;
}
export interface SecurityHit { isin: string; name: string; symbol: string | null; kind: SecKind; pea: boolean | null; ter: number | null; known: boolean }
export type SecTxKind = "achat" | "vente" | "dividende";
export interface SecTx {
  id: number; account_id: number; isin: string; name: string; date: string; kind: SecTxKind; quantity: number;
  unit_price: number | null; gross_cents: number | null; fees_cents: number; tax_cents: number; net_cents: number;
  reference: string; source: string;
}
export interface ParsedLine { isin: string; name: string; quantity: number; pru: number | null; price: number | null }
export interface ParsedSecDoc { file: string; kind: "operations" | "positions" | "inconnu"; txs: SecTx[]; positions: ParsedLine[]; envelope: string | null; date: string | null; notes: string[] }
export interface LineChange { isin: string; name: string; before_qty: number; after_qty: number; before_pru: number | null; after_pru: number | null }
export interface SecImportPreview { docs: ParsedSecDoc[]; txs: SecTx[]; duplicates: number; positions: ParsedLine[]; changes: LineChange[]; envelope_warning: string | null }
export interface QuoteRefresh { added: number; missing: string[]; error: string | null; skipped: boolean }
export interface AllocSlice { code: string; label: string; value_cents: number; share: number }
export interface Allocation {
  total_cents: number; lines: number; accounts: number; countries: AllocSlice[]; regions: AllocSlice[]; sectors: AllocSlice[]; kinds: AllocSlice[];
  fees: { weighted_ter: number | null; annual_cents: number; unknown_cents: number; expensive: [string, number][] };
  known_share: number; top_line: [string, number] | null;
}
export interface Bench { code: "livret_a" | "inflation" | "msci_world"; label: string; value_cents: number; irr: number | null }
/** Securities account: value and return if everything were sold today, flat tax paid. */
export interface AfterTax { rate: number; value_cents: number; irr: number | null }
/** One month of the comparison over time (see `thunes_core::securities::perf::CurvePoint`). */
export interface CurvePoint {
  date: string; invested_cents: number; value_cents: number | null;
  livret_a_cents: number; inflation_cents: number; msci_world_cents: number | null;
}
export interface Comparison {
  since: string; invested_cents: number; value_cents: number; irr: number | null; benchmarks: Bench[]; after_tax: AfterTax | null;
  /** The same comparison month by month (overall comparison only; empty per account). */
  curve: CurvePoint[];
  /** MSCI World prices start after the first deposit: from that date. */
  msci_from: string | null;
}

export interface PriceRefresh { added: number; missing: string[]; error: string | null }
export interface CryptoImported { saved: { added: number; duplicates: number; replaced: number }; prices: PriceRefresh }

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
  /** Scenario-specific inflation; otherwise the general assumption applies. */
  inflation_custom: boolean;
  monthly: Partial<Record<AccountKind, number>>;
  contribution_growth: number;
  assumptions: Partial<Record<AccountKind, Assumption>>;
  goal_cents: number | null;
  /** Marginal tax rate when exiting the PER (0.11 = 11 %). */
  per_tmi: number;
  per_deducted: boolean;
  /** Wrapper that receives deposits once a ceiling is reached. */
  overflow_kind: AccountKind;
  /** Assumed age at death of the usufructuary of a dismembered property (full ownership afterwards). */
  usufruct_end_age: number;
}

export interface Position {
  kind: AccountKind;
  /** Real estate: gross value, before loan. */
  value_cents: number;
  invested_cents: number | null;
  age_years: number | null;
  annual_fee: number;
  debt_by_year: number[];
  /** Dismembered property: share held each year, and after the usufruct ends. */
  share_outlook: { by_year: number[]; after_reunion: number; usufructuary_age: number | null } | null;
}

/** What fees cost over 30 years: the same money with and without them. */
export interface FeeCost {
  value_cents: number;
  rate: number;
  /** Return before fees: the projections' default for the account type. */
  gross_return: number;
  points: { year: number; with_fees_cents: number; without_fees_cents: number }[];
}

export interface YearPoint {
  year: number;
  nominal: [number, number, number, number, number];
  real: [number, number, number, number, number];
  expected_nominal: number;
  expected_real: number;
  contributed: number;
  /** Same in today's euros: starting net worth + each payment at its date's prices. */
  contributed_real: number;
  /** Median without the main homes, the base of withdrawals. */
  spendable_nominal: number;
  spendable_real: number;
  /** What fees cost by that year on the expected path (nominal / today's euros). */
  fees_nominal: number;
  fees_real: number;
  /** What makes up that year, per wrapper (nominal euros); the horizon matches by_kind. */
  kinds: KindYear[];
}

export interface KindYear {
  kind: AccountKind;
  median_cents: number;
  /** Contributions from today to that year. */
  contributed_cents: number;
  /** Tax if everything were withdrawn that year. */
  tax_cents: number;
}

export interface KindOutcome {
  kind: AccountKind;
  start_cents: number;
  contributed_cents: number;
  median_cents: number;
  tax_cents: number;
  net_return: number;
  annual_fee: number;
  ceiling_year: number | null;
  redirected_cents: number;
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
  ceilings: Partial<Record<AccountKind, number>>;
  /** Livret A rate in force, and since when. */
  rates_as_of: string;
  livret_a_rate: number;
  /** General inflation (set in Projections, applies everywhere). */
  reference_inflation: number;
  current_tmi: number | null;
  current_tmi_from_notice: boolean;
  /** Planned retirements (Retraite screen). */
  retirement: RetirementMarker[];
}

export interface RetirementMarker {
  person_id: number;
  name: string;
  date: string;
  age_months: number;
  monthly_net_cents: number;
  confidence: RetirementConfidence;
}

// ------------------------------------------------------------------ retirement

export type RetirementStatus = "salarie" | "fonctionnaire" | "independant" | "profession_liberale" | "sans_activite" | "retraite";
export type RetirementConfidence = "officielle" | "releve" | "approximative";

export interface YearIncome { year: number; income_cents: number; quarters: number | null }
export interface OfficialEstimate { age_months: number; monthly_cents: number; gross: boolean }
export interface OtherPension { label: string; monthly_gross_cents: number }

export interface RetirementRecord {
  person_id: number;
  status: RetirementStatus;
  statement_date: string | null;
  quarters: number | null;
  incomes: YearIncome[];
  agirc_arrco_points: number | null;
  other: OtherPension[];
  official: OfficialEstimate[];
  career_start_year: number | null;
  annual_income_cents: number | null;
  civil_servant_monthly_cents: number | null;
  stop_age_months: number | null;
  claim_age_months: number | null;
  children: number | null;
  /** Among `quarters`: granted for children, actually paid for, in the current scheme. */
  child_quarters?: number | null;
  contributed_quarters?: number | null;
  scheme_quarters?: number | null;
  current_pension_cents: number | null;
  /** The situation has been chosen: "Touches-tu déjà ta retraite ?" is no longer asked. */
  status_confirmed: boolean;
  note: string;
}

export interface RetirementClaim {
  age_months: number;
  date: string;
  quarters: number;
  decote_quarters: number;
  surcote_quarters: number;
  full_rate: boolean;
  base_gross_cents: number;
  complementary_gross_cents: number;
  other_gross_cents: number;
  gross_cents: number;
  net_cents: number;
  /** CSG, CRDS and Casa rate applied. */
  social_rate?: number;
  /** Raised to the legal minimum pension. */
  minimum?: boolean;
  official: boolean;
}

export interface RetirementEstimate {
  person_id: number;
  legal_age_months: number;
  required_quarters: number;
  quarters_now: number;
  quarters_source: "relevé" | "bulletins" | "supposés";
  average_income_cents: number;
  years_counted: number;
  agirc_arrco_points_now: number | null;
  future_income_cents: number | null;
  future_income_source: "saisi" | "bulletins" | "budget" | "traitement" | "aucun" | "inconnu";
  stop_age_months: number;
  full_rate_age_months: number;
  claims: RetirementClaim[];
  chosen: RetirementClaim;
  replacement_rate: number | null;
  calibration: number | null;
  confidence: RetirementConfidence;
  notes: string[];
  missing: { field: string; label: string }[];
  already_retired: boolean;
  /** Retiree: where the pension paid comes from (the budget is the single source). */
  pension_source: "aucune" | "budget" | "saisie" | "inconnue";
}

export interface PersonRetirement {
  person: Person;
  record: RetirementRecord;
  estimate: RetirementEstimate | null;
  payslip_years: number[];
  /** Net monthly pension recorded in the budget for this person. */
  budget_pension_cents: number | null;
  /** 62 or older, nothing entered: ask whether the pension is already being drawn. */
  ask_retired: boolean;
}

export interface RetirementOverview {
  persons: PersonRetirement[];
  rules_as_of: string;
  point_value: number;
}

export interface StatementDraft {
  record: RetirementRecord;
  birth_date: string | null;
  evidence: Record<string, string>;
  notes: string[];
  ocr: boolean;
  found: number;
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
  /** Guessed contract type (PER, life insurance…), for a new account. */
  account_kind: AccountKind | null;
  account_id: number | null;
  suggested: boolean;
  analysis: {
    operations: (ParsedOp & { duplicate: boolean; fingerprint: string; duplicate_of: "import" | "banque" | null })[];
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
  /** Fingerprints computed over the whole file, one per transaction. */
  fingerprints?: string[] | null;
}

export type ImportAnalysis = ImportPreview["analysis"];

/** Raw read of a file (returned as-is for analysis). */
export interface ParsedFile {
  format: string;
  institution: string | null;
  account_hint: string | null;
  account_kind?: AccountKind | null;
  operations: ParsedOp[];
  balances: { date: string; value_cents: number; kind: "opening" | "closing"; evidence: string; date_guessed: boolean }[];
  invested: { date: string; cents: number; evidence: string }[];
  totals: [number, number] | null;
  notes: string[];
}

export interface BatchSection {
  file_name: string;
  file_hash: string;
  index: number;
  count: number;
  parsed: ParsedFile;
  account_id: number | null;
  suggested: boolean;
  previous_import: string | null;
}

// ------------------------------------------------------------------ transactions

export interface OperationRow {
  id: number;
  account_id: number;
  date: string;
  value_date: string | null;
  label: string;
  counterparty: string | null;
  amount_cents: number;
  source: "import" | "banque";
  category: OpCategory | null;
  /** Custom category chosen by hand, placed under `category`. */
  custom?: number | null;
  note: string;
  /** Foreign-currency account: original amount (`amount_cents` is then in euros, at the day's ECB rate). */
  native?: { cents: number; currency: string } | null;
  /** Split entered by hand (empty otherwise). */
  splits?: SplitPart[];
  /** Free-form tags. */
  tags?: string[];
  /** Marked « exceptionnelle »: actual spending, left out of the usual averages. */
  exceptional?: boolean;
  /** Category used: "depense:alimentation", "epargne"… or "ventilee". */
  category_key: string;
  manual: boolean;
  /** Shares of a split transaction (by hand or by a rule), empty otherwise. */
  parts?: { amount_cents: number; category_key: string; note: string }[];
  split_by_rule?: boolean;
  /** Position, in the rule list, of the rule that categorizes the transaction (absent: by hand, by Thunes, or uncategorized). */
  rule_index?: number | null;
  /** Refund: money received categorized under an expense, which it reduces. */
  refund?: boolean;
  /** Unclassified money received from this household member: a contribution, not income. */
  contribution_from?: number | null;
}

export interface SplitPart {
  amount_cents: number;
  category: OpCategory;
  custom?: number | null;
  note?: string;
}

export interface TagStat {
  tag: string;
  count: number;
  total_cents: number;
  income_cents: number;
  expense_cents: number;
  first: string;
  last: string;
}

export interface OperationFilter {
  accounts?: number[];
  categories?: string[];
  from?: string | null;
  to?: string | null;
  min_cents?: number | null;
  max_cents?: number | null;
  text?: string;
  direction?: "tout" | "credits" | "debits";
  include_internal?: boolean;
  uncategorized?: boolean;
  /** Transactions carrying all these tags. */
  tags?: string[];
  /** Only the expenses marked exceptional. */
  exceptional?: boolean;
  sort?: "date_desc" | "date_asc" | "montant_asc" | "montant_desc";
  offset?: number;
  limit?: number | null;
  /** Averages from the first month the history fully covers. */
  full_months?: boolean;
}

export interface MonthStat {
  month: string;
  income_cents: number;
  expense_cents: number;
  savings_cents: number;
  /** Household members' contributions + share of transfers between accounts held differently. */
  co_holders_cents: number;
  by_category: Record<string, number>;
}

/** Expenses of a joint account counted by what each person puts in (`thunes_core::funding`). */
export interface JointSplit {
  account_id: number;
  month: string;
  /** Part counted for the selected people (0..1). */
  weight: number;
  basis: "observed" | "planned" | "usual" | "ownership";
  shares: { person_id: number; paid_cents: number; share: number }[];
}
/** An income of the month and who earns it (`thunes_core::earners`). */
export interface IncomeSource {
  account_id: number;
  label: string;
  category_key: string;
  amount_cents: number;
  person_id: number | null;
  how: "chosen" | "label" | "holder" | "unknown";
}

/** Monthly review (Budget › Bilan du mois), `thunes_core::recap` engine. */
export interface RecapTotals {
  month: string;
  income_cents: number;
  expense_cents: number;
  placed_cents: number;
  /** Put in by the other household members (negative: given to them); counted in `left_cents`. */
  co_holders_cents: number;
  /** Part of it that is one's own money, from an account Thunes does not follow. */
  from_untracked_cents?: number;
  left_cents: number;
  principal_cents?: number;
  saved_cents?: number;
  /** Savings rate, loan principal repaid included; null while the month is too recent. */
  rate: number | null;
}
export interface RecapLine {
  key: string;
  amount_cents: number;
  previous_cents: number | null;
  average_cents: number | null;
  planned_cents: number | null;
  unusual: boolean;
}
/** Engine `thunes_core::cash_flow`: income → spending and savings, for the sankey. */
export interface CashFlowNode {
  side: "in" | "out";
  kind: "category" | "other_income" | "other_expenses" | "savings" | "withdrawn" | "left" | "deficit" | "loan_principal" | "from_co_holders" | "to_co_holders";
  keys: string[];
  amount_cents: number;
  /** Part made of unclassified credits (« Autres revenus »). */
  unclassified_cents: number;
}
/** Spending pace of the current month (see `thunes_core::pace::Pace`). */
export interface SpendingPace {
  month: string;
  days_in_month: number;
  today_day: number;
  /** Cumulative spending from the 1st, one value per day up to today. */
  current: number[];
  previous_month: string;
  /** Cumulative spending of last month, one value per day. */
  previous: number[];
  spent_cents: number;
  previous_same_day_cents: number;
  previous_total_cents: number;
  previous_empty: boolean;
  /** Cumulative spending on the budgeted items only (empty without a budget). */
  budgeted: number[];
  budgeted_spent_cents: number;
}

export interface CashFlow {
  from: string;
  to: string;
  income_cents: number;
  expense_cents: number;
  savings_cents: number;
  /** The contributions are only the selected people's own money. */
  own_contributions?: boolean;
  nodes: CashFlowNode[];
  per_hundred: string | null;
}

export interface MonthlyRecap {
  month: string;
  label: string;
  from: string;
  to: string;
  complete: boolean;
  worth: {
    start_cents: number;
    end_cents: number;
    delta_cents: number;
    pct: number | null;
    savings_cents: number | null;
    /** Property received as a gift or an inheritance. */
    received_cents?: number;
    market_cents: number | null;
    /** Savings according to the operations, when they differ by more than 10 %. */
    savings_by_operations_cents?: number | null;
    by_category: { category: Category; start_cents: number; end_cents: number; delta_cents: number }[];
  } | null;
  flows: { current: RecapTotals; previous: RecapTotals | null; average: RecapTotals | null; average_months: number } | null;
  expenses: RecapLine[];
  incomes: RecapLine[];
  unusual_ops: { id: number; account_id: number; date: string; label: string; category_key: string; amount_cents: number; usual_cents: number | null; exceptional: boolean }[];
  budget: { planned_cents: number; spent_cents: number; over: [string, number][] } | null;
  highlights: string[];
  has_history: boolean;
  joint_splits?: JointSplit[];
  /** Incomes of the whole household that month, and who earns them. */
  income_sources?: IncomeSource[];
  /** Accounts in one name that receive someone else's income. */
  maybe_joint?: { account_id: number; holder_id: number; others: number[] }[];
  first_month: string | null;
  current_month: string;
}

export interface OperationsOverview {
  operations: OperationRow[];
  total: number;
  income_cents: number;
  expense_cents: number;
  savings_cents: number;
  first: string | null;
  last: string | null;
  months: MonthStat[];
  avg_income_cents: number;
  avg_expense_cents: number;
  /** Complete months behind the averages. */
  months_counted?: number;
  /** Only the month under way: the averages are totals to date. */
  in_progress?: boolean;
  /** Savings per month and their rate (with `full_months`). */
  saved?: { loan_principal_cents: number; net_cents: number; resources_cents: number; rate: number | null } | null;
  /** `exceptional_cents`: part of the total from expenses marked exceptional (positive). */
  categories: { key: string; total_cents: number; count: number; monthly_cents: number; exceptional_cents: number }[];
  top_counterparties: { label: string; total_cents: number; count: number }[];
  largest_expenses: OperationRow[];
  coverage: {
    account_id: number;
    first: string;
    last: string;
    count: number;
    from_bank: number;
    from_import: number;
    gaps: string[];
    /** Months with no transactions marked "sans relevé" (no statement): no longer flagged. */
    quiet: string[];
  }[];
  unknown_share: number;
  tag_stats: TagStat[];
  all_tags: string[];
  /** Breakdown per custom category ("perso:7"), also counted in the parent. */
  subcategories: { key: string; total_cents: number; count: number; monthly_cents: number }[];
  /** Refunds already deducted from expenses, as positive. */
  refunds_cents: number;
  /** Uncategorized money received, counted as income (often refunds to categorize). */
  unknown_income_cents: number;
  unknown_income_count: number;
  /** Money household members put in (« VIREMENT DE LEA »): not in `income_cents`. */
  contributions_cents: number;
  /** Part of the contributions sent by a selected person, from an account Thunes does not follow. */
  from_untracked_cents: number;
  /** Contributions + scope share of transfers between accounts held differently (0 for the whole household). */
  co_holders_cents: number;
  avg_co_holders_cents: number;
  /** Income by earner and category key (person null: not attributed). */
  income_by_person: { person_id: number | null; key: string; income_cents: number }[];
  /** Expenses marked exceptional within `expense_cents` (positive), and how many. */
  exceptional_cents: number;
  exceptional_count: number;
  /** How the joint accounts are counted for the selected people (last month shown). */
  joint_splits?: JointSplit[];
}

/** A recent expense that looks exceptional (to mark, or to dismiss). */
export interface ExceptionalSuggestion {
  id: number;
  account_id: number;
  date: string;
  label: string;
  category_key: string;
  amount_cents: number;
  /** Usual spending of a month. */
  usual_month_cents: number;
  /** Usual amount paid to the same payee (null: never paid before). */
  usual_cents: number | null;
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
  /** Misread by an older version: to be undone then redone. */
  misread: boolean;
}

/** Import misread by an older version (BoursoBank CSV export in French). */
export interface MisreadImport {
  id: number;
  account_id: number;
  account_name: string;
  file_name: string;
  imported_at: string;
  operations: number;
}

// ------------------------------------------------------------ financial indicators

export type Frequency = "mensuel" | "trimestriel" | "annuel";
export type IncomeKind =
  | "salaire" | "prime" | "treizieme_mois" | "interessement" | "independant"
  | "loyers" | "dividendes" | "pension" | "allocations" | "autre";
export type ExpenseKind =
  | "logement" | "credit_immo" | "credit_conso" | "impots" | "urssaf" | "assurances" | "energie" | "telecom"
  | "transport" | "alimentation" | "enfants" | "sante" | "abonnements" | "shopping" | "restaurants"
  | "loisirs" | "vacances" | "dons" | "autre";
export type OpCategory =
  | { type: "revenu"; kind: IncomeKind }
  | { type: "depense"; kind: ExpenseKind }
  | { type: "epargne" }
  | { type: "interne" }
  | { type: "inconnu" };

export interface IncomeLine {
  id: string;
  person_id: number | null;
  label: string;
  kind: IncomeKind;
  amount_cents: number;
  frequency: Frequency;
  /** Amount kept up to date by payslips (Revenus et impôt › Salaire). */
  from_payslips?: boolean;
  /** Amount kept up to date by paid invoices (self-employed income). */
  from_invoices?: boolean;
}
export interface ExpenseLine {
  id: string;
  person_id: number | null;
  label: string;
  kind: ExpenseKind;
  amount_cents: number;
  frequency: Frequency;
  essential: boolean | null;
}
export interface InsightAction {
  label: string;
  view: string | null;
  tab: string | null;
  account_id: number | null;
  account_name: string | null;
  field: string | null;
}
export interface Insight {
  level: "good" | "info" | "warning";
  title: string;
  detail: string;
  action: InsightAction | null;
  /** Official source of the quoted figure (id from `sources.ts`). */
  source?: SourceId | null;
}

/** Where the fee rate used comes from (`finance::fee`, single estimate). */
export type FeeSource = "saisi" | "lignes" | "etablissement" | "defaut";
export interface FeeEstimate {
  rate: number;
  source: FeeSource;
  /** "frais habituels chez BoursoBank", "frais moyens des fonds de ce compte"… */
  label: string;
  note: string | null;
}

export interface AccountMeta {
  annual_fee: number | null;
  opened_on: string | null;
  /** Rate of a bank savings account, a Livret jeune or a PEL (0.03 = 3 %). */
  interest_rate?: number | null;
  /** Held abroad, to declare on form 3916 (missing: guessed from the institution). */
  held_abroad?: boolean | null;
  /** Legal community: the account is the holder's own property, outside the community. */
  own_property?: boolean;
  /** PER held on a securities account: no clause, part of the estate. */
  securities_per?: boolean;
  /** Current account: what the balance forecast relies on (missing: "auto"). */
  forecast?: ForecastMode;
}
export type ForecastMode = "auto" | "habitudes" | "prevu" | "sans_alerte";
export type MatchKind = "contient" | "commence_par" | "finit_par" | "egal" | "mot_entier";
export type RuleDirection = "debit" | "credit";
export interface CategoryRule {
  /** Text searched in the label or the payee (empty: amount or account only). */
  pattern: string;
  /** Missing in old rules: "contient" (contains). */
  kind?: MatchKind;
  except?: string | null;
  sens?: RuleDirection | null;
  /** Bounds on the absolute value, in cents. */
  min_cents?: number | null;
  max_cents?: number | null;
  account_id?: number | null;
  /** Category, or category of the remainder when the rule splits. */
  category: OpCategory;
  /** Custom category placed under `category`. */
  custom?: number | null;
  /** Shares split off before the remainder: percentage or fixed amount (cents). */
  shares?: RuleShare[];
}
export interface RuleShare {
  category: OpCategory;
  custom?: number | null;
  percent?: number | null;
  amount_cents?: number | null;
}
export interface RuleSample {
  id: number;
  account_id: number;
  date: string;
  label: string;
  counterparty: string | null;
  amount_cents: number;
  before_key: string;
  after_key: string;
  manual: boolean;
}
export interface RulePreview {
  matched: number;
  changed: number;
  manual: number;
  other_rule: number;
  total_cents: number;
  first: string | null;
  last: string | null;
  samples: RuleSample[];
}
export type SavingsSource = "auto" | "declared" | "measured";
export interface FinanceProfile {
  incomes: IncomeLine[];
  expenses: ExpenseLine[];
  accounts: Record<string, AccountMeta>;
  withdrawal_rate: number;
  fire_annual_spending_cents: number | null;
  fire_include_main_residence: boolean;
  savings_source: SavingsSource;
  emergency_target_months: number;
  inflation: number;
  category_rules: CategoryRule[];
  custom_categories?: CustomCategory[];
  /** Where the household lives (LEP income ceiling). */
  territory?: Territory;
}
export type Territory = "metropole" | "antilles_reunion" | "guyane_mayotte";

/** User-created category, placed under a Thunes category. */
export interface CustomCategory {
  id: number;
  name: string;
  parent: OpCategory;
  /** Transactions carrying it (settings list). */
  count?: number;
}

export interface KindAmount<K> {
  kind: K;
  amount_cents: number;
}
export interface Budget {
  income_monthly_cents: number;
  recurring_income_monthly_cents: number;
  variable_income_monthly_cents: number;
  passive_income_monthly_cents: number;
  income_by_kind: KindAmount<IncomeKind>[];
  expenses_monthly_cents: number;
  essential_monthly_cents: number;
  discretionary_monthly_cents: number;
  expenses_by_kind: KindAmount<ExpenseKind>[];
  auto_loan_monthly_cents: number;
  loan_principal_monthly_cents: number;
  /** Interest and insurance for the month: costs (the principal is savings). */
  loan_interest_monthly_cents: number;
  loan_insurance_monthly_cents: number;
  loan_account_ids: number[];
  savings_capacity_monthly_cents: number;
  remaining_to_live_monthly_cents: number;
  savings_rate: number | null;
  max_savings_rate: number | null;
  savings_rate_without_bonus: number | null;
  /** Filtered on a person: their part of the shared expenses (what they put in the joint account). */
  shared_expense_share?: number | null;
  has_incomes: boolean;
  has_expenses: boolean;
}
export interface MonthSavings {
  month: string;
  savings_cents: number;
  /** Property received (gift, inheritance): neither savings nor markets. */
  received_cents: number;
  rate: number | null;
  unknown: boolean;
}
export interface Measured {
  months: MonthSavings[];
  last_12m_cents: number;
  months_known: number;
  monthly_avg_cents: number | null;
  rate: number | null;
  excluded_accounts: string[];
}
export interface MonthFlows {
  month: string;
  income_cents: number;
  expense_cents: number;
  savings_cents: number;
  by_expense: KindAmount<ExpenseKind>[];
  /** Expenses marked exceptional, left out of `expense_cents`. */
  exceptional_cents: number;
}
export interface Spending {
  months: MonthFlows[];
  avg_income_cents: number;
  avg_expense_cents: number;
  avg_by_expense: KindAmount<ExpenseKind>[];
  avg_by_income: KindAmount<IncomeKind>[];
  unknown_share: number;
  top_unknown: { label: string; count: number; total_cents: number }[];
  recurring: { label: string; category: OpCategory; monthly_cents: number; months: number; last_date: string }[];
  operations: number;
  /** Monthly average of the expenses marked exceptional, left out of `avg_expense_cents`. */
  avg_exceptional_cents: number;
}
export interface Wealth {
  gross_cents: number;
  debt_cents: number;
  net_cents: number;
  liquid_cents: number;
  financial_cents: number;
  real_estate_net_cents: number;
  main_residence_net_cents: number;
  by_category: KindAmount<Category>[];
}
/** Where a reference figure comes from. */
export type Source = "operations" | "patrimoine" | "budget" | "aucune";

/** Transaction expected in the balance forecast. */
export interface ForecastEvent { date: string; account_id: number; label: string; amount_cents: number; category: OpCategory; late: boolean; /** Date when it was expected (before `date` if it hasn't passed yet). */ due: string; standing_id: number | null; /** Transfer to the joint account (« Compte commun »). */ joint?: boolean }
export interface Overdraft {
  account_id: number;
  account_name: string;
  date: string;
  lowest_cents: number;
  lowest_date: string;
  top_up_cents: number;
  cause: string | null;
  /** Everyday spending weighs in this forecast. */
  habits?: boolean;
  /** Joint account: transfers left out, and what to fill in. */
  note?: string | null;
}
export interface AccountForecast {
  account_id: number;
  name: string;
  balance_cents: number;
  balance_date: string;
  stale: boolean;
  end_of_month_cents: number;
  /** Balance after the transactions expected by the end of the month, without everyday expenses. */
  after_upcoming_cents: number;
  in_30_days_cents: number;
  lowest_cents: number;
  lowest_date: string;
  everyday_monthly_cents: number;
  /** Past purchases: carried forward, too rare to be a habit, or left out by the user. */
  habits?: "comptees" | "rares" | "exclues";
  overdraft: Overdraft | null;
}
/** Forecast balance of current accounts: 30 days and end of month. */
export interface Forecast {
  available: boolean;
  month_end: string | null;
  horizon_end: string | null;
  accounts: AccountForecast[];
  daily: { date: string; balance_cents: number }[];
  balance_cents: number;
  end_of_month_cents: number;
  after_upcoming_cents: number;
  in_30_days_cents: number;
  events: ForecastEvent[];
  everyday_monthly_cents: number;
  overdrafts: Overdraft[];
}

/** Rule suggested after several identical recategorizations. */
export interface RuleSuggestion {
  key: string;
  rule: CategoryRule;
  category_key: string;
  count: number;
  matching: number;
  examples: string[];
  ids: number[];
}
/** "À revoir" (to review) box: new transactions and suggested rules. */
export interface OperationsReview {
  operations: OperationRow[];
  total: number;
  unknown: number;
  suggestions: RuleSuggestion[];
}

export interface Indicators {
  as_of: string;
  /** Forecast balance of current accounts and announced overdrafts. */
  forecast: Forecast;
  /** True available cash of current accounts: balance − envelopes − projects. */
  available: Available;
  /** The reference savings rate (transactions, otherwise net worth, otherwise budget). */
  savings: { rate: number | null; monthly_cents: number; income_monthly_cents: number; contributions_monthly_cents: number; source: Source; months: number; loan_principal_cents: number; /** Exceptional expenses, deducted from the savings. */ exceptional_monthly_cents?: number };
  /** Monthly expenses used: actual ones from 3 months of transactions, otherwise budget. */
  expenses: { monthly_cents: number; essential_monthly_cents: number; source: Source };
  budget: Budget;
  measured: Measured;
  spending: Spending;
  wealth: Wealth;
  emergency: {
    liquid_cents: number;
    monthly_expenses_cents: number;
    months: number | null;
    target_months: number;
    target_cents: number;
    gap_cents: number;
    /** Cash reserved for savings projects, removed from liquid_cents. */
    reserved_cents: number;
    /** Envelopes for recurring expenses, removed from liquid_cents. */
    provisions_cents: number;
  };
  debt: {
    monthly_payments_cents: number;
    ratio: number | null;
    limit: number;
    remaining_cents: number;
    loan_to_value: number | null;
    loans: { account_id: number; name: string; monthly_cents: number; interest_cents: number; insurance_cents: number; remaining_cents: number; rate_pct: number | null; end_date: string | null }[];
    /** Loans still deferred: what they will add, and when. */
    deferred?: { name: string; from: string; monthly_cents: number }[];
    /** Of which consumer credits. */
    consumer_monthly_cents?: number;
    peak_payments_cents?: number;
    /** Debt ratio once the deferred loans are repaid, when above today's. */
    peak_ratio?: number | null;
    extra_capacity_monthly_cents: number | null;
    borrowing_capacity_20y_cents: number | null;
    borrowing_capacity_25y_cents: number | null;
    assumed_rate: number;
    /** Month those market rates were read ("2026-11"). */
    assumed_rate_as_of: string;
    /** Income used, like banks do: before withholding tax, rent at 70 %. */
    income_monthly_cents?: number;
    income_basis?: string;
  };
  fire: {
    annual_spending_cents: number;
    withdrawal_rate: number;
    target_cents: number;
    assets_cents: number;
    progress: number | null;
    passive_income_monthly_cents: number;
    expected_real_return: number;
    monthly_savings_cents: number;
    /** Loan principal of the main residence, taken off the savings above when the home is left out. */
    home_principal_monthly_cents?: number;
    savings_source: SavingsSource;
    months_to_fire: number | null;
    fire_date: string | null;
    fire_age: number | null;
    coast_target_cents: number | null;
    months_saved_per_100: number | null;
    /** Target excluding pensions (expenses ÷ withdrawal rate). */
    target_without_pension_cents: number;
    /** Planned pensions within the scope, net monthly in today's euros. */
    pension_monthly_cents: number | null;
    pension_start: string | null;
    target_at_fire_cents: number | null;
    pension_at_fire_monthly_cents: number | null;
    coast_age: number | null;
  };
  returns: {
    expected_nominal: number | null;
    expected_real: number | null;
    irr: number | null;
    accounts: {
      account_id: number; name: string; kind: AccountKind; value_cents: number;
      invested_cents: number | null; gain_cents: number | null; irr: number | null; /** Start of the measure. */ irr_since?: string | null; expected: number;
      compare: Comparison | null;
    }[];
    compare: Comparison | null;
    /** Current rate of livrets (their return is their rate). */
    livret_rates: { account_id: number; rate: number; source: "reglemente" | "ouverture" | "saisi" | "suppose" }[];
  };
  fees: {
    annual_cents: number;
    weighted_fee: number | null;
    cost_20y_cents: number;
    accounts: {
      account_id: number; name: string; kind: AccountKind; value_cents: number; fee: number;
      estimated: boolean; fee_source: FeeSource; fee_label: string; annual_cents: number; cost_20y_cents: number;
    }[];
  };
  ceilings: {
    accounts: {
      account_id: number; name: string; kind: AccountKind; limit_cents: number; used_cents: number;
      from_invested: boolean; fill: number; room_cents: number;
      /** PEA of an adult child attached to their parents' tax household: €20,000. */
      attached_child: boolean;
    }[];
    maturities: { account_id: number; name: string; kind: AccountKind; opened_on: string | null; matures_on: string | null; mature: boolean; opened_estimated: boolean }[];
    /** Withdrawal covered by the yearly life-insurance allowance, per tax household. */
    life_insurance: { joint: boolean; allowance_cents: number; withdrawal_cents: number; gains_cents: number; accounts: string[] }[];
    per: { person_id: number | null; professional_income_cents: number; ceiling_cents: number; from_payslips: boolean; from_invoices?: boolean; paid_this_year_cents?: number; room_cents?: number; floor_cents: number }[];
  };
  diversification: {
    liquid_share: number | null;
    real_estate_share: number | null;
    market_share: number | null;
    crypto_share: number | null;
    largest_category: KindAmount<Category> | null;
    largest_category_share: number | null;
    institutions: { institution: string; deposits_cents: number; total_cents: number; max_person_cents: number; over_guarantee: boolean }[];
  };
  runway: { liquid_months: number | null; financial_months: number | null };
  health: { score: number | null; parts: { key: string; label: string; score: number; weight: number; detail: string }[] };
  peers: { age: number; bracket: string; median_gross_cents: number; gross_cents: number; ratio: number } | null;
  insights: Insight[];
  ifi: { taxable_cents: number; duty_cents: number; main_home_allowance_cents: number; debts_cents: number };
}

// ------------------------------------------------------------------ persons

/** Relationship to "Moi" (every relationship is stated from "Moi"'s point of view). */
export type Relation =
  | "moi" | "conjoint" | "enfant" | "parent" | "frere_soeur" | "petit_enfant" | "neveu_niece"
  | "grand_parent" | "arriere_petit_enfant" | "oncle_tante" | "cousin" | "petit_neveu" | "grand_oncle"
  | "parent_eloigne" | "autre";
/** Father's or mother's side of "Moi"'s family. */
export type FamilySide = "paternel" | "maternel";
export type Right = "pleine_propriete" | "usufruit" | "nue_propriete";

/** A person's photo (avatar), as a `data:` URL. */
export interface PersonPhoto {
  person_id: number;
  data_url: string;
}

export interface Person {
  id: number;
  name: string;
  relation: Relation;
  birth_date: string | null;
  color: string | null;
  in_household: boolean;
  archived: boolean;
  /** Date of death: the usufruct the person held ends on that day. */
  death_date: string | null;
  /** A child's parents: both members of the couple, or only one (child of another union). */
  parentage: Parentage;
  /** Disabled person: extra 159 325 € allowance on gifts and inheritances. */
  disabled: boolean;
  /** Sibling exempt from inheritance tax (single, widowed or divorced, over 50 or disabled, lived with the deceased 5 years). */
  sibling_exempt: boolean;
  /** Father's or mother's side (parents, grandparents, uncles, cousins…). */
  family_side: FamilySide | null;
  /** "Child of": the tracked parent of a grandchild, nephew, cousin… (representation). */
  parent_id: number | null;
}
export type Parentage = "commun" | "moi" | "conjoint";

export interface NewPerson {
  name: string;
  relation: Relation;
  birth_date: string | null;
  color: string | null;
  in_household: boolean;
  archived: boolean;
  death_date: string | null;
  /** Default: "commun", false, false. Always send them when updating, or they are reset. */
  parentage?: Parentage;
  disabled?: boolean;
  sibling_exempt?: boolean;
  /** Default: null. Always send them when updating, or they are reset. */
  family_side?: FamilySide | null;
  parent_id?: number | null;
}

export interface Owner {
  person_id: number;
  /** Ownership share in basis points: 10 000 = 100 %. */
  share_bp: number;
  right: Right;
}

/** Scope being viewed: persons (empty = household) and asset families (empty = all). */
export interface Scope {
  persons: number[];
  categories: Category[];
}

export type DonationKind =
  | "donation_partage" | "donation_simple" | "don_manuel"
  | "don_familial_argent" | "don_logement" | "present_usage";
export type Kinship =
  | "ligne_directe" | "petit_enfant" | "arriere_petit_enfant"
  | "epoux" | "frere_soeur" | "neveu_niece" | "petit_neveu" | "parent_4e_degre" | "autre";

/** Earlier holders of an account, until a date (exclusive). */
export interface OwnerPeriod {
  until: string;
  owners: Owner[];
}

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
  /** Gift « hors part successorale »: not brought back when the estate is shared. */
  outside_share: boolean;
}

// ------------------------------------------------ life insurance: beneficiaries

export interface Beneficiary {
  rank: number;
  person_id: number | null;
  label: string;
  kinship: Kinship;
  share_bp: number;
  right: Right;
  birth_date: string | null;
  accepted: boolean;
  /** Special exemption: brother or sister under conditions, public-interest organization. */
  exemption: Exemption;
  /** Beneficiary with a disability: +159 325 € allowance under 757 B. */
  disabled: boolean;
  /** « Vivant ou représenté »: their descendants take their share if they died first. */
  represented: boolean;
}

export type Exemption = "aucune" | "frere_soeur" | "organisme";
export type Unwind = "premier_deces" | "second_deces";
export type Union =
  | "marie_communaute"
  | "marie_separation"
  | "marie_participation"
  | "marie_communaute_universelle"
  | "marie_communaute_universelle_integrale"
  | "pacse"
  | "concubin";
/** What the surviving spouse takes in the estate (art. 757 and 1094-1 of the Civil Code). */
export type SpouseOption = "quart" | "usufruit" | "quotite" | "quart_usufruit";
export interface HeirShare {
  person_id: number;
  full: number;
  usufruct: number;
  bare: number;
  value: number;
  /** Grandchild representing a deceased child: [child id, number of representatives]. */
  represents: [number, number] | null;
}
export interface Devolution {
  heirs: HeirShare[];
  complete: boolean;
  options: SpouseOption[];
  option: SpouseOption | null;
  partner_id: number | null;
  usufruct_rate: number | null;
  /** Married with a child who is not the couple's: the spouse gets a quarter, no usufruct choice. */
  step_children: boolean;
}
export interface CoupleSetup {
  union: Union | null;
  provision: boolean;
  option: SpouseOption | null;
}
export interface Recipient {
  person_id: number | null;
  name: string;
  kinship: Kinship;
  gifts_cents: number;
  inheritance_cents: number;
  full: number;
  usufruct: number;
  bare: number;
  matrimonial_cents: number;
  insurance_cents: number;
  /** Part of insurance_cents paid by death covers (prévoyance). */
  cover_cents: number;
  recovered_cents: number;
  duties_cents: number;
  net_cents: number;
  exempt: boolean;
  /** What the person had before the death and keeps (the survivor's own half, own accounts). */
  keeps_cents: number;
  /** Full value of the goods whose usufruct the person receives. */
  usufruct_base_cents: number;
  /** Grandchild representing this deceased child. */
  represents: number | null;
}
export interface DeathEvent {
  deceased_id: number;
  after_id: number | null;
  succession: SuccessionEstimate | null;
  insurance_cents: number;
  /** Part of insurance_cents paid by death covers (prévoyance). */
  cover_cents: number;
  insurance_to_estate_cents: number;
  insurance_deferred_cents: number;
  recipients: Recipient[];
  duties_cents: number;
  net_cents: number;
  gifts_cents: number;
  inherited_from_first_cents: number;
}
export interface OptionOutcome {
  /** Null for a PACS partner or a cohabitant (the row is then with or without a will). */
  option: SpouseOption | null;
  provision: boolean;
  /** The row matching the current setup. */
  current: boolean;
  spouse_cents: number;
  spouse_duties_cents: number;
  first_duties_cents: number;
  second_duties_cents: number;
  children_net_cents: number;
}
export interface OptionSet {
  first_id: number;
  survivor_id: number;
  rows: OptionOutcome[];
}
export interface GiftSummary {
  donor_id: number;
  given_cents: number;
  tax_free_left_cents: number;
  donee_ids: number[];
}
export interface TransmissionOverview {
  setup: CoupleSetup;
  /** One comparison per order of deaths. */
  options: OptionSet[];
  events: DeathEvent[];
  gifts: GiftSummary[];
  /** Date of the deaths simulated, and how many years from today. */
  as_of: string;
  years: number;
}

export interface LifeContract {
  account_id: number;
  insured_id: number;
  clause_text: string;
  premiums_before_70_cents: number | null;
  premiums_after_70_cents: number | null;
  /** Premiums paid before 13 October 1998 (part of the above). */
  premiums_before_1998_cents: number | null;
  reviewed_on: string | null;
  beneficiaries: Beneficiary[];
  /** Joint subscription: the other insured person. */
  co_insured_id: number | null;
  unwind: Unwind;
  /** Share in unit-linked funds (basis points), for social levies. */
  uc_share_bp: number | null;
}

export interface BeneficiaryKey {
  person_id: number | null;
  label: string;
}

export interface ShareLine {
  key: BeneficiaryKey;
  name: string;
  right: Right;
  fraction: number;
  gross_cents: number;
}

export interface ContractEstimate {
  account_id: number;
  name: string;
  kind: AccountKind;
  value_cents: number;
  premiums_before_70_cents: number;
  premiums_after_70_cents: number;
  /** Capital arising from premiums paid before 13 October 1998: no duties. */
  exempt_1998_cents: number;
  premiums_source: "manuel" | "versements" | "estime";
  base_990i_cents: number;
  base_757b_cents: number;
  social_levies_cents: number;
  /** Death cover (prévoyance): account_id is then minus the cover's id. */
  cover: boolean;
  rank_used: number | null;
  to_estate: boolean;
  shares: ShareLine[];
  warnings: string[];
}

export interface BeneficiaryTotal {
  key: BeneficiaryKey;
  name: string;
  kinship: Kinship;
  exempt: boolean;
  gross_cents: number;
  /** Part of gross_cents paid by death covers (prévoyance). */
  cover_cents: number;
  base_990i_cents: number;
  allowance_990i_cents: number;
  duties_990i_cents: number;
  base_757b_cents: number;
  allowance_757b_cents: number;
  succession_allowance_cents: number;
  estate_share_cents: number;
  duties_757b_cents: number;
  duties_cents: number;
  net_cents: number;
  cash_cents: number;
  restitution_cents: number;
  age: number | null;
  allowance_990i_left_cents: number;
}

export interface Estate {
  value_cents: number;
  /** Participation in acquests: claim on the survivor (+) or debt to them (−). */
  participation_cents: number;
  praslicka_cents: number;
  heirs: [number, number][];
  /** False if other, unmodeled heirs may exist: minimum duties. */
  complete: boolean;
  gross_cents: number;
  debts_cents: number;
  insurance_repaid_cents: number;
  main_home_allowance_cents: number;
  funeral_cents: number;
  /** Universal community with full attribution: the survivor's half, outside the estate. */
  matrimonial_cents: number;
  devolution: Devolution | null;
  /** Accounts and assets counted, with the share retained. */
  lines: EstateLine[];
}
export interface EstateLine {
  account_id: number;
  name: string;
  cents: number;
  factor: number;
  matrimonial: boolean;
}
export interface HeirDuty {
  person_id: number;
  name: string;
  fraction: number;
  full: number;
  usufruct: number;
  bare: number;
  share_cents: number;
  /** Particular bequest received on top of the share (included in share_cents). */
  bequest_cents: number;
  recalled_cents: number;
  allowance_cents: number;
  exempt: boolean;
  duties_cents: number;
  /** Duties under the other reading of the recall of past gifts (same as duties_cents when settled). */
  duties_low_cents: number;
}
export interface SuccessionEstimate {
  deceased_id: number;
  estate: Estate;
  heirs: HeirDuty[];
  duties_cents: number;
  /** Gifts in advance brought back when the estate is shared (art. 843 of the Civil Code). */
  civil_recall: CivilRecall[];
  /** Gifts « hors part successorale » above the disposable quota. */
  outside_share_excess_cents: number;
  /** Particular bequests, after any reduction to the disposable quota. */
  bequests: BequestValue[];
  bequests_reduced_cents: number;
}

export interface BequestValue {
  bequest_id: number;
  beneficiary_id: number;
  label: string;
  cents: number;
}

/** A particular bequest of a will (legs particulier). */
export interface Bequest {
  id: number;
  testator_id: number;
  beneficiary_id: number;
  /** Account or asset bequeathed; null for a sum of money. */
  account_id: number | null;
  /** Share of the testator's part of the account (10 000 = all). */
  share_bp: number;
  amount_cents: number | null;
  note: string;
}

export interface CivilRecall {
  person_id: number;
  gifts_cents: number;
  legal_cents: number;
  after_cents: number;
  exceeds: boolean;
}

export interface DeferredContract {
  account_id: number;
  name: string;
  value_cents: number;
  survivor_id: number;
}

export interface InsuredEstimate {
  insured_id: number;
  second_death_of: number | null;
  deferred: DeferredContract[];
  estate: Estate | null;
  social_levies_cents: number;
  age: number | null;
  seventy_on: string | null;
  contracts: ContractEstimate[];
  beneficiaries: BeneficiaryTotal[];
  value_cents: number;
  to_estate_cents: number;
  duties_cents: number;
  net_cents: number;
  allowance_757b_used_cents: number;
  tax_free_room_cents: number | null;
  hints: string[];
}

/** Death cover (prévoyance): capital paid on death, annuities, beneficiary clause. */
export interface DeathCover {
  id: number;
  insured_id: number;
  insurer: string;
  kind: "collectif" | "individuel";
  capital_mode: "salaire" | "montant";
  capital_cents: number | null;
  /** Capital as a share of the reference salary, in basis points (30 000 = 300 %). */
  salary_share_bp: number | null;
  child_share_bp: number | null;
  /** Reference annual gross; null = from the payslips. */
  salary_cents: number | null;
  /** Dependent children; null = the insured's minor children. */
  dependents: number | null;
  annual_premium_cents: number | null;
  ends_on: string | null;
  spouse_annuity_cents: number | null;
  education_annuity_cents: number | null;
  education_until_age: number | null;
  notes: string;
  reviewed_on: string | null;
  /** Empty: the contract's default clause applies. */
  beneficiaries: Beneficiary[];
}
export interface CoverView {
  cover: DeathCover;
  capital: {
    capital_cents: number;
    salary_cents: number | null;
    salary_source: "saisi" | "bulletins" | "bulletins_partiels" | "inconnu";
    dependents: number;
    dependents_counted: boolean;
  };
  annuities: {
    spouse_id: number | null;
    spouse_yearly_cents: number | null;
    education: { child_id: number; yearly_cents: number; years: number | null; total_cents: number | null }[];
  };
  clause: Beneficiary[];
  default_clause: boolean;
  active: boolean;
  warnings: string[];
}
export interface DeathCoverReport {
  covers: CoverView[];
  /** [person, yearly amount]: employee prévoyance contributions on recent payslips. */
  provident: [number, number][];
}

export interface LifeInsuranceReport {
  contracts: LifeContract[];
  estimates: InsuredEstimate[];
  couple_union: Union | null;
}

export interface AllowanceStatus {
  donor_id: number;
  donee_id: number;
  kinship: Kinship;
  allowance_cents: number;
  recalled_cents: number;
  allowance_left_cents: number;
  family_cash_left_cents: number;
  /** €70,000 for a gift made in 2027, €31,865 otherwise. */
  family_cash_ceiling_cents: number;
  /** Cash still taxable at the flat 6 % beyond the exemption (2027 only). */
  flat_rate_left_cents: number;
  family_cash_note: string | null;
  housing_left_cents: number;
  tax_free_left_cents: number;
  duties_estimated_cents: number;
  /** Same, if the allowance applies before the 6 % of the 2027 cash gifts. */
  duties_low_cents: number;
  duties_paid_cents: number;
  next_recharge: [string, number] | null;
  total_given_cents: number;
}

export interface TransmissionReport {
  donations: Donation[];
  allowances: AllowanceStatus[];
}

export interface GiftSimulation {
  value_cents: number;
  taxable_cents: number;
  duties_cents: number;
  /** Part taxed at the flat 6 % (2027 cash gifts). */
  flat_rate_cents: number;
  /** Duties if the allowance applies before the 6 %: the law does not say. */
  duties_low_cents: number;
  effective_rate: number;
}

export interface GiftPlan {
  status: AllowanceStatus;
  simulation: GiftSimulation;
}

/** Gift of a property (or a sum) to one or more beneficiaries. */
export interface GiftDeed {
  date: string;
  donor_id: number;
  kind: DonationKind;
  right: Right;
  /** Value of the whole property in full ownership on the day of the deed. */
  full_value_cents: number;
  account_id: number | null;
  donees: { person_id: number; share_bp: number; kinship: Kinship | null; duties_paid_cents: number | null }[];
  update_owners: boolean;
  note: string;
  /** Made « hors part successorale »: not brought back when the estate is shared. */
  outside_share: boolean;
}

export interface GiftLine {
  donee_id: number;
  kinship: Kinship;
  value_cents: number;
  status: AllowanceStatus;
  simulation: GiftPlan["simulation"];
}

export interface Dismemberment {
  as_of: string;
  usufructuaries: { person_id: number; share_bp: number; age: number | null; death_date: string | null }[];
  usufruct_rate: number;
  bare_rate: number;
  ended_on: string | null;
  missing_birth_date: boolean;
  next_steps: { date: string; person_id: number; age: number | null; bare_rate: number }[];
  /** Economic share (0..1) of each holder. */
  shares: [number, number][];
}

// ------------------------------------------------------------ joint account

export type SplitMode = "prorata" | "egal" | "parts" | "reste_a_vivre";

export interface JointSettings {
  account_id: number | null;
  persons: number[];
  mode: SplitMode;
  rounding_cents: number;
  cushion_cents: number;
  deduct_balance: boolean;
  /** Transfer day entered by hand, per person (missing: guessed). */
  transfer_days?: Record<string, number>;
}

export interface TransferDay {
  person_id: number;
  day: number | null;
  source: "saisi" | "historique" | "salaire" | null;
}

export interface Participant {
  person_id: number;
  income_cents: number;
  share_bp: number | null;
  paid: boolean;
}

export interface PlanInput {
  month: string;
  budget_cents: number;
  mode: SplitMode;
  deduct_balance: boolean;
  cushion_cents: number;
  rounding_cents: number;
  participants: Participant[];
  note: string;
}

export interface Contribution {
  person_id: number;
  income_cents: number;
  share_bp: number | null;
  amount_cents: number;
  share: number;
  effort: number | null;
  remaining_cents: number;
  paid: boolean;
  received_on: string | null;
}

export interface JointPlan {
  month: string;
  budget_cents: number;
  mode: SplitMode;
  deduct_balance: boolean;
  cushion_cents: number;
  rounding_cents: number;
  balance_cents: number | null;
  balance_used_cents: number;
  to_transfer_cents: number;
  total_cents: number;
  contributions: Contribution[];
  recommended_cents: number | null;
  note: string;
}

export interface MonthActivity {
  month: string;
  spent_cents: number;
  saved_cents: number;
  credits_cents: number;
  operations: number;
  partial: boolean;
  /** Part of `spent_cents` marked exceptional. */
  exceptional_cents: number;
}

export interface MonthReview {
  month: string;
  budget_cents: number | null;
  transferred_cents: number | null;
  spent_cents: number;
  gap_cents: number | null;
  partial: boolean;
}

export interface Recommendation {
  budget_cents: number;
  low_cents: number;
  high_cents: number;
  factors: { label: string; amount_cents: number; detail: string }[];
  months_used: number;
  confidence: string;
  advice: string[];
  /** Months counted for less than what was spent (exceptional expenses left out, or brought back to a usual level). */
  adjusted: { month: string; spent_cents: number; exceptional_cents: number; counted_cents: number; capped: boolean }[];
}

// ---- Passive income (Revenus et impôt › Revenus du patrimoine)

export interface PassiveSplit {
  interest_cents: number;
  rents_cents: number;
  dividends_cents: number;
  total_cents: number;
}
export interface PassiveMonth extends PassiveSplit {
  /** "2026-03". */
  month: string;
}
export interface PassiveYear extends PassiveSplit {
  year: number;
  /** Current year: the end is estimated. */
  estimated: boolean;
  /** Already earned or received. */
  done_cents: number;
  interest_from_bank: boolean;
  partial: boolean;
}
export type RateSource = "reglemente" | "ouverture" | "saisi" | "suppose";
export interface PassiveLivret {
  account_id: number;
  name: string;
  institution: string;
  kind: AccountKind;
  balance_cents: number;
  rate: number;
  rate_source: RateSource;
  earned_ytd_cents: number;
  this_year_cents: number;
  next_12m_cents: number;
  last_year_paid_cents: number | null;
  last_year_estimated_cents: number | null;
  tax_rate: number;
  known_since: string | null;
  below_inflation: boolean;
}
export type PassiveSource = "operations" | "budget" | "aucune";
export interface PassiveLine {
  label: string;
  last_12m_cents: number;
  count: number;
  last_date: string | null;
}
export interface PassiveTip {
  title: string;
  detail: string;
  view: string | null;
  tab: string | null;
}
/** Income expected over the next 12 months (see `thunes_core::passive::Upcoming`). */
export interface PassiveUpcoming {
  date: string;
  kind: "interest" | "rent" | "dividend";
  label: string;
  amount_cents: number;
  /** Comes back every month (rent): only the next one is listed. */
  monthly: boolean;
  account_id: number | null;
}

export interface PassiveReport {
  /** What should come in over the next 12 months, by date. */
  upcoming: PassiveUpcoming[];
  as_of: string;
  monthly_cents: number;
  last_12m: PassiveSplit;
  next_12m: PassiveSplit;
  months: PassiveMonth[];
  years: PassiveYear[];
  projection: PassiveYear[];
  livrets: PassiveLivret[];
  rents: { source: PassiveSource; last_12m_cents: number; monthly_cents: number; rental_properties: number; lines: PassiveLine[] };
  dividends: { source: PassiveSource; last_12m_cents: number; last_12m_gross_cents: number; last_12m_tax_cents: number; lines: PassiveLine[] };
  expenses_monthly_cents: number;
  /** Share of expenses covered, after taxes and charges. */
  coverage: number | null;
  /** Same share, before taxes and charges. */
  coverage_gross?: number | null;
  next_12m_after_tax?: PassiveSplit;
  fire_possible_monthly_cents: number;
  fire_target_cents: number;
  fire_progress: number | null;
  next_quinzaine: string;
  deposit_by: string;
  inflation: number;
  tips: PassiveTip[];
  empty: boolean;
}

export interface JointOverview {
  month: string;
  settings: JointSettings;
  account: Account | null;
  balance: { date: string; cents: number } | null;
  plan: JointPlan | null;
  draft: PlanInput;
  recommendation: Recommendation | null;
  /** Recent expenses of the joint account that look exceptional. */
  exceptional: ExceptionalSuggestion[];
  activity: MonthActivity[];
  reviews: MonthReview[];
  plans: JointPlan[];
  profile_incomes: Record<string, number>;
  /** Usual transfer day of each person, used by the balance forecast. */
  transfer_days?: TransferDay[];
}

// ------------------------------------------------------------ what's missing

export type GapArea = "securite" | "echeances" | "comptes" | "historique" | "famille" | "budget" | "impots" | "transmission" | "immobilier" | "crypto" | "retraite";
export type GapWeight = "essentiel" | "utile" | "bonus";
export interface GapFix {
  label: string;
  kind: "account" | "person" | "life_clause" | "view" | "budget_editor" | "import" | "crypto" | "backup" | "add_account" | "add_property";
  id: number | null;
  field: string | null;
  view: string | null;
  tab: string | null;
}
export interface DataGap {
  id: string;
  area: GapArea;
  weight: GapWeight;
  title: string;
  why: string;
  fix: GapFix | null;
  account_id: number | null;
  /** Deadline of a due item ("echeances" section), "YYYY-MM-DD". */
  due: string | null;
  /** False for items that change the whole calculation (couple status). */
  dismissable: boolean;
}
export interface GapsReport {
  score: number;
  checks: number;
  gaps: DataGap[];
  dismissed: DataGap[];
}

// ------------------------------------------------------------ background and reminders

export interface BackgroundPrefs {
  tray: boolean;
  reminders: boolean;
  background_sync: boolean;
  sync_hours: number;
  hint_shown: boolean;
  /** Reminder families turned off. */
  muted: ReminderFamily[];
  /** Check for a new Thunes version at startup. */
  check_updates: boolean;
}
/** New version published (built-in update). */
export interface UpdateAvailable { version: string; notes: string | null; date: string | null }
export interface UpdateCheck { current: string; available: UpdateAvailable | null; disabled: boolean }
export type ReminderFamily = "echeances" | "comptes" | "sauvegarde" | "travaux" | "bilan";
export interface BackgroundView {
  prefs: BackgroundPrefs;
  autostart: boolean;
  tray_available: boolean;
  last_auto_sync: string | null;
  next_reminder: string | null;
  /** Next reminder of each family (known while the vault is open). */
  next_by_family: Partial<Record<ReminderFamily, string>>;
}

export type DeviceSyncPhase = "off" | "up_to_date" | "pending" | "offline" | "remote_newer" | "conflict";
/** Synced copy of the open vault (same vault on several devices). */
export interface DeviceSyncView {
  phase: DeviceSyncPhase;
  /** Name of the copy's file. */
  label: string | null;
  /** Path of the copy (computer only). */
  location: string | null;
  last_sync: string | null;
  message: string | null;
  mobile: boolean;
}
export interface PickedCopy {
  target: string;
  label: string;
}

export const api = {
  backgroundSettings: () => invoke<BackgroundView>("background_settings"),
  setBackgroundSettings: (prefs: BackgroundPrefs) => invoke<BackgroundView>("set_background_settings", { prefs }),
  setAutostart: (enabled: boolean) => invoke<boolean>("set_autostart", { enabled }),
  testReminder: () => invoke<void>("test_reminder"),
  updateCheck: (manual: boolean) => invoke<UpdateCheck>("update_check", { manual }),
  updateInstall: () => invoke<void>("update_install"),
  vaultStatus: () => invoke<VaultStatus>("vault_status"),
  unlock: (id: string, password: string) => invoke<void>("unlock", { id, password }),
  createVault: (name: string, password: string) => invoke<void>("create_vault", { name, password }),
  createDemoVault: () => invoke<void>("create_demo_vault"),
  renameVault: (id: string, name: string) => invoke<void>("rename_vault", { id, name }),
  setVaultReminders: (id: string, on: boolean) => invoke<void>("set_vault_reminders", { id, on }),
  deleteVault: (id: string, confirm: string) => invoke<void>("delete_vault", { id, confirm }),
  lock: () => invoke<void>("lock"),
  /** Phone: leaves Thunes (Android "back" at the start). */
  quitApp: () => invoke<void>("quit_app"),
  exportBackup: () => invoke<string>("export_backup"),
  lastBackup: () => invoke<string | null>("last_backup"),
  restoreBackup: (bytes: Uint8Array, password: string, name: string) =>
    invoke<void>("restore_backup", { bytes: Array.from(bytes), password, name }),
  deviceSyncStatus: () => invoke<DeviceSyncView>("device_sync_status"),
  /** Chooses where to put the copy and writes it; `null`: cancelled. */
  deviceSyncLink: () => invoke<DeviceSyncView | null>("device_sync_link"),
  deviceSyncUnlink: () => invoke<DeviceSyncView>("device_sync_unlink"),
  deviceSyncNow: () => invoke<DeviceSyncView>("device_sync_now"),
  /** Takes the other device's newer version; `false`: locked, its password is needed. */
  deviceSyncUpdate: () => invoke<boolean>("device_sync_update"),
  deviceSyncResolve: (keep: "this" | "other") => invoke<boolean>("device_sync_resolve", { keep }),
  deviceSyncPickExisting: () => invoke<PickedCopy | null>("device_sync_pick_existing"),
  /** Opens a copy chosen on this device; `link`: keep it synced (otherwise a one-off restore). */
  openSyncedVault: (copy: PickedCopy, name: string, password: string, link: boolean) =>
    invoke<void>("open_synced_vault", { target: copy.target, label: copy.label, name, password, link }),
  /** Saves a backup where the user chooses (system dialog); `null`: cancelled. */
  saveBackupAs: () => invoke<string | null>("save_backup_as"),
  changePassword: (old: string, next: string) => invoke<void>("change_password", { old, new: next }),
  dashboard: (scope?: Scope) => invoke<Dashboard>("get_dashboard", { scope: scope ?? null }),
  listPersons: () => invoke<Person[]>("list_persons"),
  /** Kinship of every pair of people, computed by the engine: [from, to, kinship]. */
  personKinships: () => invoke<[number, number, Kinship][]>("person_kinships"),
  createPerson: (input: NewPerson) => invoke<Person>("create_person", { input }),
  updatePerson: (id: number, input: NewPerson) => invoke<Person>("update_person", { id, input }),
  deletePerson: (id: number) => invoke<void>("delete_person", { id }),
  personPhotos: () => invoke<PersonPhoto[]>("person_photos"),
  /** `image`: a `data:` URL; the core crops, shrinks and re-encodes it. */
  setPersonPhoto: (personId: number, image: string) => invoke<PersonPhoto>("set_person_photo", { personId, image }),
  deletePersonPhoto: (personId: number) => invoke<void>("delete_person_photo", { personId }),
  accountOwners: (accountId: number) => invoke<Owner[]>("get_account_owners", { accountId }),
  setAccountOwners: (accountId: number, owners: Owner[], reversion?: boolean, since?: string | null) =>
    invoke<Owner[]>("set_account_owners", { accountId, owners, reversion: reversion ?? null, since: since || null }),
  ownerPeriods: (accountId: number) => invoke<OwnerPeriod[]>("get_owner_periods", { accountId }),
  deleteOwnerPeriod: (accountId: number, until: string) => invoke<void>("delete_owner_period", { accountId, until }),
  usufructReversion: (accountId: number) => invoke<boolean>("get_usufruct_reversion", { accountId }),
  transmissionReport: () => invoke<TransmissionReport>("transmission_report"),
  lifeInsuranceReport: (absent: number[] = []) => invoke<LifeInsuranceReport>("life_insurance_report", { absent }),
  saveLifeContract: (contract: LifeContract) => invoke<LifeContract>("save_life_contract", { contract }),
  deathCoverReport: () => invoke<DeathCoverReport>("death_cover_report"),
  saveDeathCover: (cover: DeathCover) => invoke<number>("save_death_cover", { cover }),
  deleteDeathCover: (id: number) => invoke<void>("delete_death_cover", { id }),
  coupleUnion: () => invoke<Union | null>("couple_union"),
  setCoupleUnion: (union: Union | null) => invoke<void>("set_couple_union", { union }),
  transmissionOverview: (years = 0, renounced: number[] = []) => invoke<TransmissionOverview>("transmission_overview", { years, renounced }),
  listBequests: () => invoke<Bequest[]>("list_bequests"),
  saveBequest: (bequest: Bequest) => invoke<Bequest>("save_bequest", { bequest }),
  deleteBequest: (id: number) => invoke<void>("delete_bequest", { id }),
  setCoupleSetup: (provision: boolean, option: SpouseOption | null) =>
    invoke<void>("set_couple_setup", { provision, option }),
  standardClause: (insuredId: number) => invoke<Beneficiary[]>("standard_clause", { insuredId }),
  saveDonation: (donation: Donation) => invoke<Donation>("save_donation", { donation }),
  deleteDonation: (id: number) => invoke<void>("delete_donation", { id }),
  simulateGift: (donorId: number, doneeId: number, kinship: Kinship, kind: DonationKind, valueCents: number) =>
    invoke<GiftPlan>("simulate_gift", { donorId, doneeId, kinship, kind, valueCents }),
  planGift: (deed: GiftDeed) => invoke<GiftLine[]>("plan_gift", { deed }),
  recordGift: (deed: GiftDeed) => invoke<Donation[]>("record_gift", { deed }),
  accountDismemberment: (accountId: number) =>
    invoke<Dismemberment | null>("account_dismemberment", { accountId }),
  listAccounts: () => invoke<Account[]>("list_accounts"),
  createAccount: (input: NewAccount) => invoke<Account>("create_account", { input }),
  updateAccount: (id: number, input: NewAccount, archived: boolean) =>
    invoke<Account>("update_account", { id, input, archived }),
  deleteAccount: (id: number) => invoke<void>("delete_account", { id }),
  listValuations: (accountId: number) => invoke<Valuation[]>("list_valuations", { accountId }),
  accountHistory: (accountId: number) => invoke<AccountHistory>("account_history", { accountId }),
  reconcileOverview: (accountId: number) => invoke<ReconcileOverview>("reconcile_overview", { accountId }),
  reconcileMonth: (accountId: number, month: string) => invoke<ReconcileMonth>("reconcile_month", { accountId, month }),
  reconcileUpdate: (accountId: number, month: string, input: ReconcileInput) =>
    invoke<ReconcileMonth>("reconcile_update", { accountId, month, input }),
  reconcileValidate: (accountId: number, month: string) => invoke<ReconcileMonth>("reconcile_validate", { accountId, month }),
  reconcileReopen: (accountId: number, month: string) => invoke<ReconcileMonth>("reconcile_reopen", { accountId, month }),
  setValuation: (accountId: number, date: string, valueCents: number, investedCents: number | null = null) =>
    invoke<Valuation>("set_valuation", { accountId, date, valueCents, investedCents }),
  deleteValuation: (id: number) => invoke<void>("delete_valuation", { id }),
  addDeposit: (accountId: number, date: string, amountCents: number, valueCents: number | null) =>
    invoke<Valuation>("add_deposit", { accountId, date, amountCents, valueCents }),
  setUnknownValue: (accountId: number, date: string, investedCents: number) =>
    invoke<Valuation>("set_unknown_value", { accountId, date, investedCents }),
  updateValuation: (id: number, date: string, valueCents: number | null, investedCents: number | null) =>
    invoke<Valuation>("update_valuation", { id, date, valueCents, investedCents }),
  cumulateInvested: (accountId: number) => invoke<void>("cumulate_invested", { accountId }),
  createProperty: (name: string, institution: string, property: Property) =>
    invoke<Property>("create_property", { name, institution, property }),
  updateProperty: (accountId: number, name: string, institution: string, archived: boolean, property: Property) =>
    invoke<Property>("update_property", { accountId, name, institution, archived, property }),
  listProperties: () => invoke<Property[]>("list_properties"),
  propertyReport: (accountId: number) => invoke<PropertyReport | null>("get_property_report", { accountId }),
  loanPreview: (loan: Loan) => invoke<LoanSummary>("loan_preview", { loan }),
  loanPrepaySimulation: (accountId: number, index: number, amountCents: number, keepPayment: boolean) =>
    invoke<PrepaySimulation>("loan_prepay_simulation", { accountId, index, amountCents, keepPayment }),
  loanTablePreview: (fileName: string, bytes: number[], firstDue: string) =>
    invoke<ParsedTable>("loan_table_preview", { fileName, bytes, firstDue }),
  marketImports: () => invoke<MarketImport[]>("market_imports"),
  marketCommunes: (departement: string) => invoke<Commune[]>("market_communes", { departement }),
  importMarketPrices: (departement: string) => invoke<MarketImport>("import_market_prices", { departement }),

  listLinks: () => invoke<Link[]>("list_links"),
  deleteLink: (id: number) => invoke<void>("delete_link", { id }),
  addCoinbase: (keyName: string, privateKey: string) =>
    invoke<SyncReport>("add_coinbase", { keyName, privateKey }),
  addBinance: (apiKey: string, secretKey: string) => invoke<SyncReport>("add_binance", { apiKey, secretKey }),
  cryptoView: () => invoke<CryptoView>("crypto_view"),
  successionReport: () => invoke<SuccessionEstimate[]>("succession_report"),
  cryptoImportPreview: (bytes: number[], name?: string) => invoke<CryptoPreview | null>("crypto_import_preview", { bytes, name: name ?? null }),
  cryptoImport: (bytes: number[], name?: string) => invoke<CryptoImported>("crypto_import", { bytes, name: name ?? null }),
  cryptoRefresh: () => invoke<PriceRefresh>("crypto_refresh"),
  cryptoSetPrice: (asset: string, date: string, eur: number) => invoke<void>("crypto_set_price", { asset, date, eur }),
  cryptoReview: (review: { id: number; class: CryptoClass; acq_cents: number | null; portfolio_cents: number | null; note: string }) =>
    invoke<void>("crypto_review", { review }),
  cryptoSetPlatform: (info: CryptoPlatformInfo) => invoke<void>("crypto_set_platform", { info }),
  cryptoForgetPlatform: (platform: string) => invoke<number>("crypto_forget_platform", { platform }),
  /** The history is authoritative: removes the hand-entered values from the platform's account. */
  cryptoUseHistory: (platform: string) => invoke<void>("crypto_use_history", { platform }),
  cryptoAddManual: (entry: CryptoManualEntry) => invoke<number>("crypto_add_manual", { entry }),
  cryptoDeleteManual: (id: number) => invoke<void>("crypto_delete_manual", { id }),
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
  /** Connections and bank accounts offered in the « Synchroniser » dialog. */
  syncTargets: () => invoke<SyncTarget[]>("sync_targets"),
  /** Syncs the chosen connections, leaving out the unchecked bank accounts. */
  syncSelected: (choices: SyncChoice[]) => invoke<SyncReport[]>("sync_selected", { choices }),
  bankFetchHistory: (id: number) => invoke<SyncReport>("bank_fetch_history", { id }),
  bankAccounts: (id: number) => invoke<RemoteAccount[]>("bank_accounts", { id }),
  setBankAccountFollowed: (id: number, uid: string, followed: boolean) =>
    invoke<void>("set_bank_account_followed", { id, uid, followed }),
  operationsOverview: (scope: Scope | null, filter: OperationFilter) =>
    invoke<OperationsOverview>("operations_overview", { scope, filter }),
  /** Marks months as "sans relevé" (null = all flagged ones), or brings them back. Returns the changed months. */
  setMonthsWithoutStatement: (accountId: number, months: string[] | null, quiet: boolean) =>
    invoke<string[]>("set_months_without_statement", { accountId, months, quiet }),
  setOperationsCategory: (ids: number[], category: string | null, rule: string | null = null) =>
    invoke<number>("set_operations_category", { ids, category, rule }),
  customCategories: () => invoke<CustomCategory[]>("custom_categories"),
  /** Creates (`id` null) or edits a custom category; `parent` as a key ("depense:enfants"). */
  saveCustomCategory: (id: number | null, name: string, parent: string) =>
    invoke<CustomCategory>("save_custom_category", { id, name, parent }),
  /** Deletes a custom category: returns the number of transactions moved back to the parent. */
  deleteCustomCategory: (id: number) => invoke<number>("delete_custom_category", { id }),
  setOperationNote: (id: number, note: string) => invoke<void>("set_operation_note", { id, note }),
  /** Splits a transaction (`parts` null: cancels the split). Categories as keys. */
  setOperationSplits: (id: number, parts: { amount_cents: number; category: string; note: string }[] | null) =>
    invoke<void>("set_operation_splits", { id, parts }),
  /** Marks expenses as exceptional (false: back to normal, and the suggestion is not made again). */
  setOperationsExceptional: (ids: number[], exceptional: boolean) =>
    invoke<void>("set_operations_exceptional", { ids, exceptional }),
  /** Recent expenses that look exceptional (`accountId`: of one account only). */
  exceptionalSuggestions: (scope?: Scope, accountId: number | null = null) =>
    invoke<ExceptionalSuggestion[]>("exceptional_suggestions", { scope: scope ?? null, accountId }),
  editOperationsTags: (ids: number[], add: string[], remove: string[] = []) =>
    invoke<number>("edit_operations_tags", { ids, add, remove }),
  /** Renames a tag everywhere; an empty `to` deletes it. */
  renameTag: (from: string, to: string) => invoke<number>("rename_tag", { from, to }),
  importBatchRead: (fileName: string, bytes: number[]) =>
    invoke<BatchSection[]>("import_batch_read", { fileName, bytes }),
  importBatchAnalyze: (items: { parsed: ParsedFile; account_id: number | null; previous_import: string | null }[]) =>
    invoke<ImportAnalysis[]>("import_batch_analyze", { items }),

  projectionContext: (scope?: Scope) => invoke<ProjectionContext>("projection_context", { scope: scope ?? null }),
  retirementOverview: (scope?: Scope) => invoke<RetirementOverview>("retirement_overview", { scope: scope ?? null }),
  retirementPreview: (record: RetirementRecord) => invoke<RetirementEstimate | null>("retirement_preview", { record }),
  saveRetirementRecord: (record: RetirementRecord) => invoke<void>("save_retirement_record", { record }),
  setBudgetPension: (personId: number, monthlyCents: number) => invoke<void>("set_budget_pension", { personId, monthlyCents }),
  retirementRead: (bytes: number[]) => invoke<StatementDraft>("retirement_read", { bytes }),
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
  misreadImports: () => invoke<MisreadImport[]>("misread_imports"),
  listOperations: (accountId: number) => invoke<ParsedOp[]>("list_operations", { accountId }),

  financeProfile: () => invoke<FinanceProfile>("finance_profile"),
  usages: () => invoke<string[] | null>("usages"),
  setUsages: (usages: string[]) => invoke<void>("set_usages", { usages }),
  salaryOverview: (scope: Scope | null = null) => invoke<SalaryOverview>("salary_overview", { scope }),
  projectsOverview: (scope: Scope | null = null) => invoke<ProjectsSummary>("projects_overview", { scope }),
  saveProject: (project: Project) => invoke<number>("save_project", { project }),
  standingOverview: () => invoke<StandingOverview>("standing_overview"),
  listStandingOrders: () => invoke<StandingOrder[]>("list_standing_orders"),
  saveStandingOrder: (order: StandingOrder) => invoke<number>("save_standing_order", { order }),
  deleteStandingOrder: (id: number) => invoke<void>("delete_standing_order", { id }),
  dismissStandingSuggestion: (key: string) => invoke<void>("dismiss_standing_suggestion", { key }),
  standingChecks: (order: StandingOrder) => invoke<string[]>("standing_checks", { order }),
  deleteProject: (id: number) => invoke<void>("delete_project", { id }),
  addToProject: (id: number, amountCents: number) => invoke<Project>("add_to_project", { id, amountCents }),
  setProjectDone: (id: number, done: boolean) => invoke<void>("set_project_done", { id, done }),
  projectChecks: (project: Project) => invoke<string[]>("project_checks", { project }),
  provisionPreview: (project: Project) => invoke<ProjectStatus>("provision_preview", { project }),
  savePayslip: (payslip: Payslip) => invoke<number>("save_payslip", { payslip }),
  deletePayslip: (id: number) => invoke<void>("delete_payslip", { id }),
  payslipChecks: (payslip: Payslip) => invoke<string[]>("payslip_checks", { payslip }),
  payslipEra: (month: string) => invoke<PayslipEra>("payslip_era", { month }),
  savePayExtra: (extra: PayExtra) => invoke<number>("save_pay_extra", { extra }),
  deletePayExtra: (id: number) => invoke<void>("delete_pay_extra", { id }),
  payslipRead: (bytes: number[]) => invoke<PayslipDraft[]>("payslip_read", { bytes }),
  payslipQueue: () => invoke<QueuedPayslip[]>("payslip_queue"),
  enqueuePayslips: (items: QueuedPayslip[], includeSaved: boolean, saveComplete = false) =>
    invoke<QueueAdd>("enqueue_payslips", { items, includeSaved, saveComplete }),
  setPayslipQueue: (queue: QueuedPayslip[]) => invoke<void>("set_payslip_queue", { queue }),
  operationsReview: (scope: Scope | null) => invoke<OperationsReview>("operations_review", { scope }),
  markOperationsReviewed: (ids: number[]) => invoke<void>("mark_operations_reviewed", { ids }),
  dismissRuleSuggestion: (key: string) => invoke<void>("dismiss_rule_suggestion", { key }),
  pendingWork: () => invoke<PendingWork[]>("pending_work"),
  getDraft: <T = unknown>(kind: string) => invoke<Draft<T> | null>("get_draft", { kind }),
  saveDraft: (draft: Draft) => invoke<string>("save_draft", { draft }),
  deleteDraft: (kind: string) => invoke<void>("delete_draft", { kind }),
  linkSalaryBudget: (personId: number, linked: boolean) => invoke<void>("link_salary_budget", { personId, linked }),
  taxNotice: () => invoke<TaxNotice>("tax_notice"),
  householdTax: (scope: Scope | null = null) => invoke<TaxEstimate | null>("household_tax_estimate", { scope }),
  /** Yearly figures in use this year (PASS, PER bounds…). */
  rulesInfo: () => invoke<RulesInfo>("rules_info"),
  /** Downloads the official-rates feed (once a day unless `force`), records what changed. */
  rulesRefresh: (force: boolean) => invoke<RulesRefresh>("rules_refresh", { force }),
  perVerdict: (scope: Scope | null = null) => invoke<PerAdvice | null>("per_verdict", { scope }),
  declarationGuide: (scope: Scope | null = null) => invoke<DeclarationGuide>("declaration_guide", { scope }),
  declarationCheck: (id: string, done: boolean) => invoke<void>("declaration_check", { id, done }),
  /** Corrects a guide transaction: `bucket` = line to count it in, "aucune" = nowhere, null = cancel the correction. */
  declarationSetOp: (id: number, bucket: DeclarationBucket | "aucune" | null) =>
    invoke<void>("declaration_set_op", { id, bucket }),
  setTaxNotice: (notice: TaxNotice) => invoke<void>("set_tax_notice", { notice }),
  /** Reads a tax notice (PDF, scan or photo): 2D-Doc checked, figures of the text. Saves nothing. */
  taxNoticeRead: (bytes: number[]) => invoke<NoticeReading>("tax_notice_read", { bytes }),
  isTaxNotice: (fileName: string, bytes: number[]) => invoke<boolean>("is_tax_notice", { fileName, bytes }),
  freelanceOverview: (scope: Scope | null = null) => invoke<FreelanceOverview>("freelance_overview", { scope }),
  saveActivity: (activity: Activity) => invoke<number>("save_activity", { activity }),
  deleteActivity: (id: number) => invoke<void>("delete_activity", { id }),
  saveInvoice: (invoice: Invoice) => invoke<number>("save_invoice", { invoice }),
  deleteInvoice: (id: number) => invoke<void>("delete_invoice", { id }),
  setInvoicePaid: (id: number, paidOn: string | null) => invoke<void>("set_invoice_paid", { id, paidOn }),
  invoiceChecks: (invoice: Invoice) => invoke<string[]>("invoice_checks", { invoice }),
  nextInvoiceNumber: (activityId: number) => invoke<string>("next_invoice_number", { activityId }),
  invoiceRead: (bytes: number[], activityId: number) => invoke<InvoiceDraft>("invoice_read", { bytes, activityId }),
  invoiceQueue: () => invoke<QueuedInvoice[]>("invoice_queue"),
  enqueueInvoices: (items: QueuedInvoice[], includeSaved: boolean, saveComplete = false) =>
    invoke<InvoiceQueueAdd>("enqueue_invoices", { items, includeSaved, saveComplete }),
  setInvoiceQueue: (queue: QueuedInvoice[]) => invoke<void>("set_invoice_queue", { queue }),
  linkFreelanceBudget: (personId: number, linked: boolean) => invoke<void>("link_freelance_budget", { personId, linked }),
  saveFinanceProfile: (profile: FinanceProfile) => invoke<void>("save_finance_profile", { profile }),
  positionsView: (accountId: number) => invoke<PositionsView>("positions_view", { accountId }),
  securitySearch: (query: string) => invoke<SecurityHit[]>("security_search", { query }),
  positionSave: (accountId: number, isin: string, name: string, quantity: number, pru: number | null) =>
    invoke<PositionsView>("position_save", { accountId, isin, name, quantity, pru }),
  positionDelete: (id: number) => invoke<void>("position_delete", { id }),
  securitiesSetCash: (accountId: number, cents: number) => invoke<void>("securities_set_cash", { accountId, cents }),
  securityUpdate: (security: Security) => invoke<void>("security_update", { security }),
  securitySetPrice: (isin: string, date: string, price: number) => invoke<void>("security_set_price", { isin, date, price }),
  quotesRefresh: (force = false) => invoke<QuoteRefresh>("quotes_refresh", { force }),
  fxCurrencies: () => invoke<CurrencyInfo[]>("fx_currencies"),
  fxSummary: () => invoke<FxSummary>("fx_summary"),
  fxRefresh: (force = false) => invoke<FxRefresh>("fx_refresh", { force }),
  /** `convert`: the amounts already entered were in the old currency (converted at the ECB rate of their date). */
  setAccountCurrency: (id: number, currency: string, convert: boolean) => invoke<Account>("set_account_currency", { id, currency, convert }),
  setFxRate: (currency: string, date: string, rate: number) => invoke<FxSummary>("set_fx_rate", { currency, date, rate }),
  securitiesImportPreview: (accountId: number, files: { name: string; bytes: number[] }[]) =>
    invoke<SecImportPreview>("securities_import_preview", { accountId, files }),
  securitiesImportCommit: (accountId: number, txs: SecTx[], positions: ParsedLine[]) =>
    invoke<{ saved: { added: number; duplicates: number }; lines: number; view: PositionsView }>("securities_import_commit", { accountId, txs, positions }),
  secTxs: (accountId: number) => invoke<SecTx[]>("sec_txs", { accountId }),
  secTxDelete: (id: number) => invoke<void>("sec_tx_delete", { id }),
  portfolioAllocation: (scope?: Scope) => invoke<Allocation>("portfolio_allocation", { scope: scope ?? null }),
  accountMeta: (id: number) => invoke<AccountMeta>("account_meta", { id }),
  setAccountMeta: (id: number, meta: AccountMeta) => invoke<void>("set_account_meta", { id, meta }),
  /** Fees used for an account: the same estimate on every screen. */
  feeEstimate: (id: number) => invoke<FeeEstimate>("fee_estimate", { id }),
  feeCost: (kind: AccountKind, valueCents: number, rate: number) => invoke<FeeCost>("fee_cost", { kind, valueCents, rate }),
  /** Estimated fees for an account being created. */
  typicalFee: (institution: string, kind: AccountKind) => invoke<FeeEstimate>("typical_fee", { institution, kind }),
  deleteCategoryRule: (index: number, pattern: string) => invoke<void>("delete_category_rule", { index, pattern }),
  previewCategoryRule: (rule: CategoryRule, index: number | null, reclassify: boolean) =>
    invoke<RulePreview>("preview_category_rule", { rule, index, reclassify }),
  saveCategoryRule: (rule: CategoryRule, index: number | null, reclassify: boolean) =>
    invoke<number>("save_category_rule", { rule, index, reclassify }),
  financeIndicators: (scope: Scope | null = null) => invoke<Indicators>("finance_indicators", { scope }),
  monthlyRecap: (scope: Scope | null = null, month: string | null = null) => invoke<MonthlyRecap>("monthly_recap", { scope, month }),
  /** Says who earns the incomes with this label on this account (null: back to automatic). */
  setIncomeEarner: (accountId: number, label: string, personId: number | null) =>
    invoke<void>("set_income_earner", { accountId, label, personId }),
  /** Where the money went over a month (or its calendar year with `year`): sankey of Bilan du mois. */
  cashFlow: (scope: Scope | null, month: string, year: boolean) => invoke<CashFlow>("cash_flow", { scope, month, year }),
  /** Spending of the current month, day by day, next to last month's. */
  spendingPace: (scope: Scope | null = null, budgeted: ExpenseKind[] = []) => invoke<SpendingPace>("spending_pace", { scope, budgeted }),
  passiveIncome: (scope: Scope | null = null) => invoke<PassiveReport>("passive_income", { scope }),
  dataGaps: () => invoke<GapsReport>("data_gaps"),
  dismissDataGap: (id: string, dismissed: boolean) => invoke<void>("dismiss_data_gap", { id, dismissed }),

  jointOverview: (month: string | null = null) => invoke<JointOverview>("joint_overview", { month }),
  saveJointSettings: (settings: JointSettings) => invoke<void>("save_joint_settings", { settings }),
  jointPreview: (input: PlanInput) => invoke<JointPlan>("joint_preview", { input }),
  saveJointPlan: (input: PlanInput, recommendedCents: number | null) =>
    invoke<JointOverview>("save_joint_plan", { input, recommendedCents }),
  deleteJointPlan: (month: string) => invoke<JointOverview>("delete_joint_plan", { month }),
  setJointPaid: (month: string, personId: number, paid: boolean) =>
    invoke<void>("set_joint_paid", { month, personId, paid }),
};

export function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}

// ------------------------------------------------------------------ salary

export interface Payslip {
  id: number;
  person_id: number;
  /** YYYY-MM */
  month: string;
  employer: string;
  gross_cents: number | null;
  net_before_tax_cents: number | null;
  net_taxable_cents: number | null;
  tax_cents: number | null;
  /** 0,054 = 5,4 % */
  tax_rate: number | null;
  net_paid_cents: number;
  bonus_cents: number | null;
  health_cents: number | null;
  provident_cents: number | null;
  meal_employee_cents: number | null;
  meal_employer_cents: number | null;
  employer_cost_cents: number | null;
  note: string;
  source: string;
}
export type PayslipField = Exclude<keyof Payslip, "id" | "person_id" | "month" | "employer" | "note" | "source" | "tax_rate">;

export type ExtraKind = "interessement" | "participation" | "abondement" | "prime" | "avantage";
export interface PayExtra {
  id: number;
  person_id: number;
  date: string;
  kind: ExtraKind;
  amount_cents: number;
  placed: boolean;
  /** Paid into a PER collectif rather than a PEE (a match there reduces the PER ceiling). */
  to_per: boolean;
  label: string;
}
/** Payslip rules depending on its month (withholding tax, mutuelle…). */
export interface PayslipEra {
  month: string;
  /** Withholding tax (since January 2019). */
  withholding: boolean;
  /** Mandatory company mutuelle (health insurance) (since January 2016). */
  health_mandatory: boolean;
  employer_health_taxable: boolean;
  clarified: boolean;
  net_social: boolean;
  overtime_exempt: boolean;
  net_paid_label: string;
  facts: { title: string; text: string }[];
}
export interface PayslipDraft {
  payslip: Payslip;
  evidence: Record<string, string>;
  notes: string[];
  person_guessed: boolean;
  /** Read by text recognition (scan or photo). */
  ocr: boolean;
  /** Number of main amounts found. */
  found: number;
}
/** Payslip read from a file, awaiting review (kept in the vault). */
export interface QueuedPayslip {
  file: string;
  draft: PayslipDraft;
}
// ------------------------------------------------ self-employed income

export type Regime = "micro_vente" | "micro_services" | "micro_bnc" | "micro_cipav" | "reel";
export interface MadelinDeductions {
  health_cents: number;
  health_ceiling_cents: number;
  job_loss_cents: number;
  job_loss_ceiling_cents: number;
}

export interface Activity {
  id: number;
  person_id: number;
  name: string;
  regime: Regime;
  artisan: boolean;
  liberatoire: boolean;
  vat_liable: boolean;
  quarterly: boolean;
  started_on: string | null;
  /** End of the activity (cessation): a micro-entreprise resumed after a break is a new activity. */
  ended_on: string | null;
  /** SIRET of this activity period, 14 digits, may be empty. */
  siret: string;
  /** ACRE granted (micro only): reduced contributions until the end of the 3rd following quarter. */
  acre: boolean;
  /** Custom contribution rate, 0,128 = 12,8 %: replaces the scale and the ACRE. */
  rate_override: number | null;
  /** Actual-expenses regime (au réel): expenses as a share of revenue. */
  expense_rate: number | null;
  /** Real regime: yearly Madelin prévoyance / health contributions. */
  madelin_health_cents: number | null;
  /** Real regime: yearly Madelin loss-of-business contributions. */
  madelin_job_loss_cents: number | null;
  archived: boolean;
}
export interface Invoice {
  id: number;
  activity_id: number;
  number: string;
  client: string;
  issued_on: string | null;
  due_on: string | null;
  amount_ht_cents: number;
  vat_cents: number;
  paid_on: string | null;
  note: string;
  source: string;
}
export interface InvoiceDraft {
  invoice: Invoice;
  evidence: Record<string, string>;
  notes: string[];
  ocr: boolean;
  found: number;
  vat_exempt_mention: boolean;
  /** SIRET numbers printed on the invoice. */
  sirets?: string[];
}
export interface QueuedInvoice {
  file: string;
  draft: InvoiceDraft;
}
export interface InvoiceQueueAdd {
  saved: AutoSaved[];
  queue: QueuedInvoice[];
  added: number;
  already_queued: number;
  already_saved: QueuedInvoice[];
}
export interface FreelanceSplit {
  revenue_cents: number;
  social_cents: number;
  cfp_cents: number;
  liberatoire_cents: number;
  expenses_cents: number;
  net_cents: number;
}
export interface Declaration {
  activity_id: number;
  label: string;
  from: string;
  to: string;
  deadline: string;
  revenue_cents: number;
  due_cents: number;
  running: boolean;
}
export interface ActivityStat {
  activity_id: number;
  person_id: number;
  year: number;
  revenue_ytd_cents: number;
  revenue_projected_cents: number;
  ca_cap_cents: number | null;
  vat_threshold_cents: number | null;
  vat_threshold_major_cents: number | null;
  unpaid_cents: number;
  unpaid_count: number;
  overdue_count: number;
  urssaf_rate: number;
  /** Last day of the ACRE, if granted. */
  acre_until: string | null;
  madelin_ceiling_cents: number | null;
  madelin: MadelinDeductions | null;
  declarations: Declaration[];
}
export interface FreelanceAlert {
  level: "info" | "attention" | "urgent";
  activity_id: number | null;
  title: string;
  text: string;
}
export interface FreelanceReport {
  activities: ActivityStat[];
  months: (FreelanceSplit & { month: string; invoiced_cents: number })[];
  years: (FreelanceSplit & { year: number; invoices: number; taxable_cents: number; professional_cents: number; months: number })[];
  persons: { person_id: number; net_monthly_cents: number; months: number; taxable_cents: number; professional_cents: number; liberatoire_cents: number; basis: string }[];
  alerts: FreelanceAlert[];
  invoices: number;
}
export interface PaymentMatch {
  invoice_id: number;
  operation_id: number;
  account_id: number;
  date: string;
  label: string;
  amount_cents: number;
}
export interface FreelanceOverview {
  report: FreelanceReport;
  activities: Activity[];
  invoices: Invoice[];
  clients: string[];
  matches: PaymentMatch[];
  links: { person_id: number; linked: boolean; manual_monthly_cents: number }[];
  persons: number[];
}
/** Imported document saved directly (end-of-import summary). */
export interface AutoSaved {
  id: number;
  file: string;
  /** Payslip month, invoice number. */
  key: string;
  /** Employer, client. */
  party: string;
  amount_cents: number;
  /** Missing optional details, to complete later. */
  missing: string[];
}

export interface QueueAdd {
  saved: AutoSaved[];
  queue: QueuedPayslip[];
  added: number;
  already_queued: number;
  /** Already saved for this month: not put back in the queue. */
  already_saved: QueuedPayslip[];
}
export interface SalaryYear {
  year: number;
  months: number;
  complete: boolean;
  gross_cents: number;
  net_before_tax_cents: number;
  net_taxable_cents: number;
  tax_cents: number;
  net_paid_cents: number;
  bonus_cents: number;
  health_cents: number;
  provident_cents: number;
  meal_employee_cents: number;
  meal_employer_cents: number;
  employer_cost_cents: number;
  interessement_cents: number;
  participation_cents: number;
  abondement_cents: number;
  other_extras_cents: number;
  placed_cents: number;
  monthly_net_cents: number;
  tax_rate: number | null;
  /** 2019 and later: tax withheld at source. Before, paid separately. */
  withholding: boolean;
  net_to_gross: number | null;
  change: number | null;
  inflation: number;
  inflation_estimated: boolean;
  real_change: number | null;
}
export interface SalaryMonth {
  month: string;
  gross_cents: number;
  net_before_tax_cents: number;
  net_paid_cents: number;
  tax_cents: number;
  bonus_cents: number;
}
export interface SalaryTrend {
  from_year: number;
  to_year: number;
  nominal: number;
  inflation: number;
  /** Years whose inflation is still an assumption. */
  estimated_years?: number[];
  real: number;
  first_monthly_cents: number;
  last_monthly_cents: number;
}
export interface PersonSalary {
  person_id: number;
  employer: string;
  last_month: string;
  months_12m: number;
  net_paid_monthly_cents: number;
  net_before_tax_monthly_cents: number;
  net_taxable_annual_cents: number;
  taxable_year: number | null;
  per_ceiling_cents: number;
  /** Employer match on a PER collectif, already deducted from per_ceiling_cents. */
  per_match_cents: number;
  median_ratio: number | null;
  last_tax_rate: number | null;
}
export interface SalaryReport {
  years: SalaryYear[];
  months: SalaryMonth[];
  trend: SalaryTrend | null;
  persons: PersonSalary[];
  total_net_paid_cents: number;
  total_tax_cents: number;
  payslips: number;
  median_net_monthly_cents: number;
}
export interface TaxEstimate {
  taxable_cents: number;
  parts: number;
  couple: boolean;
  single_parent: boolean;
  tax_cents: number;
  marginal_rate: number;
  effective_rate: number;
  average_rate: number | null;
  qf_capped: boolean;
  decote_cents: number;
  from_notice: boolean;
  per_room_cents: number | null;
  withholding_rate: number | null;
  computed_parts: number;
  /** Tax reductions and credits from the notice (0 if not entered). */
  reductions_cents: number;
  credits_cents: number;
  /** Tax after reductions, 0 below the 61 € threshold. */
  net_tax_cents: number;
  /** Income year of the computation (notice year, or the current year). */
  income_year: number;
  rules_status: RulesStatus;
  /** Shown when the scale is from a bill or carried forward. */
  rules_note: string | null;
  qf_half_part_cap_cents: number;
  /** Said when the cap of some half-parts is only approximate. */
  parts_note?: string | null;
  /** Contribution on high incomes, on top of the tax. */
  high_income_cents?: number;
  high_income_note?: string | null;
  /** Contribution year of `per_room_cents`. */
  per_room_year?: number;
}
/** An official figure that changed (Livret A rate, PASS, tax scale). */
export interface RuleChange {
  key: string;
  value: string;
  title: string;
  why: string;
  applies_on: string | null;
  detected: string;
  view: string;
  tab: string | null;
}
export interface RulesRefresh {
  skipped: boolean;
  changes: RuleChange[];
  error: string | null;
  /** Last download of the feed, and the day it was last reviewed. */
  checked_on: string | null;
  feed_updated: string | null;
}
/** Dated yearly figures (thunes_core::rules). */
export type RulesStatus = "official" | "bill" | "carried";
export interface RulesInfo {
  income_year: number;
  income_tax_note: string | null;
  pass_year: number;
  pass_cents: number;
  pass_status: RulesStatus;
  per_floor_cents: number;
  per_cap_cents: number;
  pee_match_cap_cents: number;
  per_collectif_match_cap_cents: number;
}
export type PerVerdictKind = "interessant" | "neutre" | "pas_interessant" | "pas_maintenant" | "impot_nul" | "plafond_atteint" | "trop_age";
/** Benefit of a PER deposit (single engine salary::per). */
/** Income tax return guide (salary::declaration engine). */
export type DeclarationGroup = "oublier" | "gagner" | "verifier" | "regarder";
export type DeclarationLink =
  | "payslips" | "freelance" | "plan" | "crypto_tax" | "accounts" | "realty"
  | "operations" | "family" | "tax_notice" | "passive" | "retirement";
/** Guide lines fed by bank transactions (line ids). */
export type DeclarationBucket =
  | "dons" | "emploi_domicile" | "garde_enfant" | "pension_alimentaire" | "pension_recue" | "syndicat";
export interface DeclarationOp {
  id: number;
  date: string;
  label: string;
  /** Amount counted (scope share), positive. */
  amount_cents: number;
  /** Put in this line by the user. */
  by_user: boolean;
}
export interface DeclarationCorrection {
  op: DeclarationOp;
  detected: DeclarationBucket | null;
  /** null = counted nowhere. */
  chosen: DeclarationBucket | null;
}
export interface DeclarationCase {
  code: string;
  who: string;
  amount_cents: number | null;
}
export interface DeclarationItem {
  id: string;
  help: string;
  group: DeclarationGroup;
  form: string;
  title: string;
  action: string;
  detail: string;
  cases: DeclarationCase[];
  gain_cents: number | null;
  gain_kind: "credit" | "reduction" | "deduction" | null;
  fine_cents: number | null;
  link: DeclarationLink | null;
  done: boolean;
  uncertain: boolean;
  /** Transactions counted in this line (empty if the line doesn't come from transactions). */
  ops: DeclarationOp[];
}
export interface DeclarationGuide {
  year: number;
  filing_year: number;
  partial_year: boolean;
  items: DeclarationItem[];
  total_gain_cents: number;
  nothing_to_declare: string[];
  tax_known: boolean;
  /** Transactions removed from a line or put in another one by the user. */
  corrections: DeclarationCorrection[];
}

export interface PerAdvice {
  verdict: PerVerdictKind;
  title: string;
  detail: string;
  ceiling_cents: number;
  ceiling_from_notice: boolean;
  paid_cents: number;
  room_cents: number;
  gross_tax_cents: number;
  net_tax_cents: number;
  reductions_cents: number;
  credits_cents: number;
  useful_cents: number;
  amount_cents: number;
  saving_cents: number;
  saving_rate: number;
  saving_room_cents: number;
  exit: { tmi: number; years: number; from_pension: boolean; known_date: boolean };
  effort_cents: number;
  per_net_cents: number;
  pea_net_cents: number;
  av_net_cents: number;
  advantage: number;
  best_alternative: string;
}
export interface TaxNotice {
  year: number | null;
  taxable_cents: number | null;
  rfr_cents: number | null;
  parts: number | null;
  withholding_rate: number | null;
  per_room_cents: number | null;
  lives_alone: boolean | null;
  reductions_cents?: number | null;
  credits_cents?: number | null;
  /** Why the notice counts more parts than the family. */
  extra_part?: "raised_alone" | "disabled_or_veteran" | null;
}
/** Signature check of a 2D-Doc (twoddoc::Seal). */
export type Seal = "valid" | "invalid" | "unknown_key";
/** What Thunes read on a tax notice, to review (salary::notice::NoticeReading). */
export interface NoticeReading {
  notice: TaxNotice;
  /** Field of `notice` → notice line, or "Code 2D-Doc de l'avis". */
  evidence: Record<string, string>;
  /** Fields guaranteed by the signed 2D-Doc. */
  certified: string[];
  code: { seal: Seal; document: string; signed_on: string | null; key: string } | null;
  tax_cents: number | null;
  marginal_rate: number | null;
  declarants: string[];
  ocr: boolean;
  notes: string[];
}
export type ProjectKind = "voyage" | "voiture" | "apport" | "travaux" | "mariage" | "naissance" | "etudes" | "equipement" | "autre" | "provision";
/** True available cash (finance::Available). */
export interface Available {
  balance_cents: number;
  provisions_cents: number;
  projects_cents: number;
  /** Outflows expected by the end of the month (standing and regular transactions). */
  upcoming_out_cents: number;
  /** URSSAF contributions already due on paid invoices. */
  urssaf_cents: number;
  available_cents: number;
  all_provisions_cents: number;
}
/** Schedule of an outgoing standing order (projects::Schedule). */
export interface ProvisionSchedule {
  id: number;
  label: string;
  amount_cents: number;
  period_months: number;
  next_due: string | null;
  account_id: number | null;
}
/** Frequency of a standing order. */
export type StandingFrequency = "mensuelle" | "bimestrielle" | "trimestrielle" | "semestrielle" | "annuelle";
export const FREQUENCIES: { value: StandingFrequency; label: string; months: number }[] = [
  { value: "mensuelle", label: "Chaque mois", months: 1 },
  { value: "bimestrielle", label: "Tous les 2 mois", months: 2 },
  { value: "trimestrielle", label: "Chaque trimestre", months: 3 },
  { value: "semestrielle", label: "Tous les 6 mois", months: 6 },
  { value: "annuelle", label: "Chaque année", months: 12 },
];
/** Standing order (rent on the 5th, insurance every quarter…). */
export interface StandingOrder {
  id: number;
  account_id: number;
  label: string;
  /** Signed: negative = outflow. */
  amount_cents: number;
  category: OpCategory | null;
  frequency: StandingFrequency;
  first_date: string;
  end_date: string | null;
  paused: boolean;
  note: string;
  match_label: string;
  created_on: string | null;
}
export interface StandingRow {
  order: StandingOrder;
  account_name: string;
  active: boolean;
  next_due: string | null;
  last_seen: string | null;
  monthly_cents: number;
}
export interface StandingSuggestion { key: string; order: StandingOrder; months: number; last_date: string }
export interface StandingOverview {
  rows: StandingRow[];
  suggestions: StandingSuggestion[];
  monthly_out_cents: number;
  monthly_in_cents: number;
}

export interface Project {
  id: number;
  name: string;
  kind: ProjectKind;
  target_cents: number;
  target_date: string | null;
  account_id: number | null;
  /** The whole account is dedicated to the project (its value is authoritative). */
  whole_account: boolean;
  /** Reserved share of the account, or amount noted by hand without an account. */
  saved_cents: number;
  /** Chosen monthly effort; null = the one needed to meet the date. */
  monthly_cents: number | null;
  person_id: number | null;
  note: string;
  created_on: string | null;
  done_on: string | null;
  /** Recurring expense: every how many months (12 = every year). */
  period_months?: number;
  /** Recurring expense: standing order that is authoritative (amount, frequency, due date). */
  standing_id?: number | null;
  /** Amount set aside over time (kept by the app, not edited in the form). */
  history?: { date: string; cents: number }[];
}
export type ProjectState = "atteint" | "a_l_heure" | "en_retard" | "depasse" | "sans_date" | "realise" | "provision" | "suspendue";
export interface ProjectNote { level: "warning" | "info"; text: string }
export interface ProjectStatus {
  project: Project;
  state: ProjectState;
  saved_cents: number;
  remaining_cents: number;
  progress: number;
  account_name: string | null;
  account_kind: AccountKind | null;
  months_left: number | null;
  needed_monthly_cents: number | null;
  planned_monthly_cents: number;
  eta: string | null;
  measured_monthly_cents: number | null;
  placement: string;
  notes: ProjectNote[];
  /** Saved amount over time against the steady path (dated projects not reached yet). */
  trajectory: ProjectTrajectory | null;
}
export interface ProjectTrajectory {
  start: string;
  start_cents: number;
  points: { month: string; saved_cents: number | null; steady_cents: number; planned_cents: number | null }[];
  /** Today: saved − steady path; > 0 ahead, < 0 behind; null if started this month. */
  gap_cents: number | null;
}
export interface ProjectsSummary {
  projects: ProjectStatus[];
  done: ProjectStatus[];
  monthly_cents: number;
  target_cents: number;
  saved_cents: number;
  late: number;
  reserved_by_account: Record<string, number>;
  notes: ProjectNote[];
  /** Recurring expenses: project.target_date = next due date, saved_cents = envelope. */
  provisions: ProjectStatus[];
  provisions_done: ProjectStatus[];
  provisions_monthly_cents: number;
  provisions_cents: number;
  provisions_by_account: Record<string, number>;
  provisions_unassigned_cents: number;
  suggestions: ProvisionSchedule[];
}
export interface SavingsStep {
  key: string;
  title: string;
  detail: string;
  amount_cents: number | null;
  gain_cents: number | null;
  done: boolean;
  skipped: boolean;
  view: string | null;
  tab: string | null;
  action: string | null;
}
export interface SalaryAdvice {
  salary_monthly_cents: number;
  other_income_monthly_cents: number;
  expenses_monthly_cents: number;
  essential_monthly_cents: number;
  expenses_source: "operations" | "patrimoine" | "budget" | "aucune";
  possible_monthly_cents: number;
  max_monthly_cents: number;
  possible_rate: number | null;
  max_rate: number | null;
  actual_monthly_cents: number | null;
  actual_source: "operations" | "patrimoine" | "budget" | "aucune";
  tax: TaxEstimate | null;
  steps: SavingsStep[];
  notes: string[];
  per: PerAdvice | null;
}
export interface SalaryOverview {
  /** Imported payslips missing an optional detail, from most recent to oldest. */
  to_complete: { id: number; missing: string[]; /** Form fields (`health_cents`…), shown first. */ fields: (keyof Payslip)[] }[];
  report: SalaryReport;
  advice: SalaryAdvice;
  payslips: Payslip[];
  extras: PayExtra[];
  employers: string[];
  links: { person_id: number; linked_line: string | null; manual_monthly_cents: number }[];
  persons: number[];
}

/** Draft of a multi-step action, kept encrypted in the vault. */
export interface Draft<T = unknown> {
  kind: string;
  title: string;
  summary: string;
  updated_at: string;
  data: T;
}
/** Work to resume (draft or review queue). */
export interface PendingWork {
  kind: string;
  title: string;
  summary: string;
  updated_at: string;
  /** Number of pending items (0 for a draft). */
  count: number;
}

// ------------------------------------------------------------ document vault and file for my relatives

export type DocKind = "contrat" | "releve" | "pret" | "acte" | "testament" | "avis_impot" | "identite" | "assurance" | "facture" | "autre";
export const DOC_KIND_LABELS: Record<DocKind, string> = {
  contrat: "Contrat",
  releve: "Relevé",
  pret: "Prêt",
  acte: "Acte notarié",
  testament: "Testament",
  avis_impot: "Avis d'impôt",
  identite: "Papiers de famille",
  assurance: "Assurance",
  facture: "Facture",
  autre: "Autre",
};
export interface DocumentInfo {
  id: number;
  account_id: number | null;
  title: string;
  kind: DocKind;
  file_name: string;
  mime: string;
  size: number;
  sha256: string;
  doc_date: string | null;
  note: string;
  in_dossier: boolean;
  created_at: string;
}
export interface DocumentEdit {
  account_id: number | null;
  title: string;
  kind: DocKind;
  doc_date: string | null;
  note: string;
  in_dossier: boolean;
}
export type ContactRole = "notaire" | "banquier" | "conseiller_patrimoine" | "assureur" | "comptable" | "avocat" | "employeur" | "medecin" | "proche" | "autre";
export const CONTACT_ROLE_LABELS: Record<ContactRole, string> = {
  notaire: "Notaire",
  banquier: "Banquier",
  conseiller_patrimoine: "Conseiller en patrimoine",
  assureur: "Assureur",
  comptable: "Expert-comptable",
  avocat: "Avocat",
  employeur: "Employeur",
  medecin: "Médecin",
  proche: "Proche de confiance",
  autre: "Autre",
};
export interface Contact {
  role: ContactRole;
  name: string;
  organisation: string;
  phone: string;
  email: string;
  note: string;
}
export interface Wishes {
  message: string;
  will: string;
  funeral: string;
  originals: string;
  digital: string;
  urgent: string;
  other: string;
}
export interface DossierInput {
  contacts: Contact[];
  wishes: Wishes;
  password_hint: string;
  sealed_on: string | null;
}
export interface DossierMissing {
  text: string;
  /** `contacts`, `wishes:<field>`, `clause:<account>`, `documents`, `seal`. */
  action: string;
}
export interface DossierSummary {
  generated_on: string;
  owner_name: string;
  accounts: { id: number }[];
  contracts: { account_id: number }[];
  properties: { account_id: number }[];
  debts: { id: number }[];
  contacts: Contact[];
  document_count: number;
  document_bytes: number;
  sealed_on: string | null;
  missing: DossierMissing[];
}
export interface DossierView {
  input: DossierInput;
  dossier: DossierSummary;
  html: string;
}
export interface SealedDossier {
  path: string;
  documents: number;
  bytes: number;
}

export const docsApi = {
  list: () => invoke<DocumentInfo[]>("documents_list"),
  /** The file goes as raw binary (not JSON), its description in a header. */
  add: async (file: File, accountId: number | null, kind?: DocKind) => {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const meta = { file_name: file.name, mime: file.type || null, account_id: accountId, title: "", kind: kind ?? null };
    return invoke<DocumentInfo>("document_add", bytes, { headers: { "x-doc": encodeURIComponent(JSON.stringify(meta)) } });
  },
  update: (id: number, edit: DocumentEdit) => invoke<DocumentInfo>("document_update", { id, edit }),
  remove: (id: number) => invoke<void>("document_delete", { id }),
  open: (id: number) => invoke<void>("document_open", { id }),
  saveCopy: (id: number) => invoke<string>("document_save_copy", { id }),
  dossier: () => invoke<DossierView>("dossier_view"),
  saveDossier: (input: DossierInput) => invoke<DossierInput>("dossier_save", { input }),
  print: () => invoke<void>("dossier_print"),
  seal: (password: string, withDocuments: boolean) => invoke<SealedDossier>("dossier_seal", { request: { password, withDocuments } }),
};

/** "1,2 Mo", "34 ko". */
export function fileSize(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toLocaleString("fr-FR", { maximumFractionDigits: 1 })} Mo`;
  return `${Math.max(1, Math.ceil(bytes / 1024))} ko`;
}

// ---- Local AI assistant (optional) ----

export type AssistantEngine = "ollama" | "open_ai" | "claude_code" | "codex";
/** Claude or ChatGPT with the user's account (official program installed). */
export const isCloudEngine = (e: AssistantEngine | undefined | null) => e === "claude_code" || e === "codex";

/** Claude Code or Codex on this computer. */
export interface AssistantAccount {
  kind: AssistantEngine;
  installed: boolean;
  path: string | null;
  logged_in: boolean;
  method: string | null;
  problem: string | null;
}

export interface AssistantSettings {
  enabled: boolean;
  engine: AssistantEngine;
  url: string;
  model: string;
}

export interface AssistantModel {
  name: string;
  size_bytes: number | null;
  parameter_size: string | null;
  /** Can call tools; null when the engine doesn't say. */
  tools: boolean | null;
}

export interface AssistantFound {
  kind: AssistantEngine;
  url: string;
  version: string | null;
  /** App name based on its usual address ("LM Studio", "Jan"…). */
  app: string;
  models: AssistantModel[];
}

export interface AssistantSource {
  tool: string;
  label: string;
  view: string;
  tab: string;
  detail: string | null;
}

export interface AssistantAnswer {
  text: string;
  /** Visual part (OpenUI Lang): charts, key figures, table, buttons. */
  ui: string | null;
  sources: AssistantSource[];
  /** Numbers in the answer not found in the data read. */
  unverified: string[];
  no_data: boolean;
  seconds: number;
}

export interface AssistantTurn {
  role: "user" | "assistant";
  content: string;
}

/** One question of a saved conversation and what came back. */
export interface AssistantSavedTurn {
  question: string;
  answer: AssistantAnswer | null;
  error: string | null;
  stopped?: boolean;
  /** When it was asked (ISO): the figures date from then. */
  asked_at?: string | null;
  /** People of the filter when it was asked, null for the whole household. */
  for_whom?: string | null;
}

/** Conversation kept in the vault (history of the assistant). */
export interface AssistantConversation {
  id: string;
  /** Empty: the first question is used. */
  title: string;
  created_at: string;
  updated_at: string;
  turns: AssistantSavedTurn[];
}

export interface AssistantConversationSummary {
  id: string;
  title: string;
  created_at: string;
  updated_at: string;
  questions: number;
  /** Search: the passage that matches. */
  snippet: string;
}

export const assistantApi = {
  settings: () => invoke<AssistantSettings>("assistant_settings"),
  save: (settings: AssistantSettings) => invoke<void>("assistant_save", { settings }),
  detect: () => invoke<AssistantFound[]>("assistant_detect"),
  ask: (question: string, history: AssistantTurn[], scope: Scope) => invoke<AssistantAnswer>("assistant_ask", { question, history, scope }),
  /** « Arrêter » button: stops the question in progress. */
  stop: () => invoke<void>("assistant_stop"),
  /** History (encrypted in the vault): nothing here asks anything of the AI. */
  conversations: (query = "") => invoke<AssistantConversationSummary[]>("assistant_conversations", { query }),
  conversation: (id: string) => invoke<AssistantConversation | null>("assistant_conversation", { id }),
  saveConversation: (conversation: AssistantConversation) => invoke<AssistantConversation>("assistant_save_conversation", { conversation }),
  renameConversation: (id: string, title: string) => invoke<void>("assistant_rename_conversation", { id, title }),
  deleteConversation: (id: string) => invoke<void>("assistant_delete_conversation", { id }),
  clearConversations: () => invoke<number>("assistant_clear_conversations"),
  /** Checks the installation and the connection, without asking the model anything. */
  accounts: () => invoke<AssistantAccount[]>("assistant_accounts"),
  /** "Tester" button: a tiny question, with no data at all. */
  test: (kind: AssistantEngine, model: string) => invoke<{ text: string; seconds: number }>("assistant_test", { kind, model }),
};

// ------------------------------------------------------------ net worth report (bilan patrimonial, PDF)

export type BilanAudience = "banque" | "notaire" | "conseiller" | "moi";
export interface BilanSections {
  family: boolean;
  budget: boolean;
  transmission: boolean;
  positions: boolean;
  history: boolean;
}
export interface BilanOptions {
  audience: BilanAudience;
  sections: BilanSections;
}
export type ValueOrigin = "synchro" | "releve" | "cours" | "calcule" | "estime" | "prix_achat" | "estimation_marche" | "saisi";
export interface BilanAssetRow {
  account_id: number;
  name: string;
  institution: string;
  kind: string;
  value_cents: number;
  value_date: string | null;
  origin: ValueOrigin;
  counted_cents: number;
}
export interface BilanPropertyRow {
  account_id: number;
  name: string;
  value_cents: number;
  value_date: string | null;
  origin: ValueOrigin;
  counted_cents: number;
}
export interface Bilan {
  as_of: string;
  scope_label: string;
  totals: { gross_cents: number; debt_cents: number; net_cents: number; liquid_cents: number; change_12m_cents: number | null };
  properties: BilanPropertyRow[];
  groups: { title: string; rows: BilanAssetRow[]; total_cents: number }[];
  positions: { account: string }[];
  debts: { label: string; counted_cents: number }[];
  budget: { income_monthly_cents: number; debt_ratio: number | null } | null;
  transmission: { contracts: { account_id: number; name: string; beneficiaries: string[]; clause_text: string }[]; donations: unknown[] } | null;
  history: [string, number][];
  verified_share: number;
}
export interface BilanFile {
  path: string;
  bytes: number;
}

/** Default sections depending on the recipient (same rule as the core, `Audience::defaults`). */
export const BILAN_DEFAULTS: Record<BilanAudience, BilanSections> = {
  banque: { family: true, budget: true, transmission: false, positions: false, history: false },
  notaire: { family: true, budget: false, transmission: true, positions: false, history: false },
  conseiller: { family: true, budget: true, transmission: true, positions: true, history: true },
  moi: { family: true, budget: true, transmission: true, positions: true, history: true },
};

export const bilanApi = {
  preview: (scope: Scope, options: BilanOptions) => invoke<Bilan>("bilan_preview", { scope, options }),
  export: (scope: Scope, options: BilanOptions) => invoke<BilanFile>("bilan_export", { scope, options }),
  open: (path: string) => invoke<void>("bilan_open", { path }),
};
