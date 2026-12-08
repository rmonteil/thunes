// Appels typés vers le cœur Rust (src-tauri/src/lib.rs).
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

/** Comptes en devises (moteur `thunes_core::fx`, taux de référence de la BCE). */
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
  date: string; // AAAA-MM-JJ
  value_cents: number;
  source: string;
  invested_cents: number | null;
}

/** D'où vient un point de l'encours (voir `thunes_core::history::Origin`). */
export type HistoryOrigin = "saisi" | "synchro" | "releve" | "calcule" | "estime" | "cours" | "crypto" | "marche";

export interface HistoryPoint {
  date: string;
  value_cents: number;
  invested_cents: number | null;
  origin: HistoryOrigin;
}

export interface HistoryMonth extends HistoryPoint {
  month: string; // AAAA-MM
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

/** Historique d'un compte : encours, un solde par mois, mouvements à part. */
/** Rapprochement bancaire mensuel (moteur unique `thunes_core::reconcile`). */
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
  /** Part de chaque personne retenue, par id. */
  by_person: Record<string, number>;
}

export interface Gain {
  invested_cents: number;
  gain_cents: number;
  pct: number | null;
  /** Le versé date de plus de 3 mois avant la valeur : gain à confirmer. */
  stale: boolean;
}

export interface AccountSummary {
  account: Account;
  value_cents: number;
  last_date: string | null;
  change_30d: Change | null;
  invested_cents: number | null;
  /** Date du dernier « montant versé » connu. */
  invested_on: string | null;
  gain: Gain | null;
  /** Part du compte comptée dans le périmètre (0..1). */
  weight: number;
  /** Valeur du compte entier (bien : net du crédit). */
  full_value_cents: number;
  owners: Owner[];
  /** Bien financé à crédit : capital restant dû (même quote-part que la valeur, déjà déduit). */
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

/** Un coffre de cet ordinateur (un profil : moi, un proche, un essai…). */
export interface VaultInfo {
  id: string;
  name: string;
  demo: boolean;
  created: string | null;
  last_opened: string | null;
  /** « Un rappel t'attend » même quand ce coffre est fermé. */
  locked_reminders: boolean;
  location: string;
}

export interface VaultStatus {
  /** Au moins un coffre existe sur cet ordinateur. */
  exists: boolean;
  unlocked: boolean;
  /** Coffre ouvert, sinon le dernier ouvert. */
  vault: VaultInfo | null;
  vaults: VaultInfo[];
  demo_password: string;
}

// ------------------------------------------------------------------ immobilier

export type PropertyType = "appartement" | "maison" | "terrain" | "parking" | "autre";
export type Usage = "residence_principale" | "residence_secondaire" | "locatif" | "occupe_par_un_proche";
/** Comment le bien est entré dans le patrimoine. */
export type Acquisition = "achat" | "donation" | "succession";

export type LoanKind = "amortissable" | "ptz" | "employeur" | "in_fine" | "autre";
export type Deferral = "aucun" | "partiel" | "total";
export type InsuranceBase = "initial" | "restant";

export interface Borrower {
  person_id: number | null;
  quota_pct: number;
}

export interface Insurance {
  /** Taux annuel par assuré, en %. */
  rate_pct: number;
  base: InsuranceBase;
  /** Cotisation mensuelle totale, si connue (assurance sur le capital initial). */
  monthly_cents: number | null;
  borrowers: Borrower[];
}

export interface ScheduleRow {
  date: string;
  /** Hors assurance : capital + intérêts payés. */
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
  /** true : même mensualité, le prêt finit plus tôt ; false : même durée, mensualité plus basse. */
  keep_payment: boolean;
  penalty_cents: number;
}

export interface Loan {
  label: string;
  kind: LoanKind;
  amount_cents: number;
  rate_pct: number;
  months: number;
  /** Déblocage : la 1re échéance tombe un mois plus tard. */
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

/** Tableau d'amortissement lu dans un fichier de la banque, à vérifier. */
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
  /** Prêts du bien entier (banque, PTZ, prêt employeur…). */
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
  /** Échéance du mois, assurance comprise (bien entier). */
  loan_payment_cents: number | null;
  loan_month: LoanMonth;
  loans: LoanSummary[];
  net_value_cents: number;
  gain: CapitalGain;
  /** Bien démembré, usufruit en cours : plus-value de chaque titulaire (hors usufruitier). */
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

/** Compte transmis par une banque : suivi, ou ignoré (jamais recréé par la synchro). */
export interface RemoteAccount {
  uid: string;
  name: string;
  card: boolean;
  followed: boolean;
  account_id: number | null;
}

// ------------------------------------------------------------------ cryptos

export type CryptoKind = "buy" | "sell" | "trade" | "deposit" | "withdrawal" | "reward" | "fee" | "spend";
export type CryptoClass = "auto" | "own" | "external" | "gift" | "payment" | "lost";
export interface CryptoLeg { asset: string; qty: number; fee?: boolean }
export interface CryptoTx {
  id: number;
  platform: string;
  source: "api" | "csv";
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
  info: CryptoPlatformInfo;
  value_cents: number;
  synced_cents: number | null;
  /** Valeur du compte dans le patrimoine (dernière connue). */
  account_value_cents: number | null;
  /** Historique sans trou : la valeur du compte peut en être tirée. */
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
// ------------------------------------------------------------ lignes de bourse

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
  /** Titre coté en devise : cours dans la devise de `security.currency`. */
  native_price: number | null;
  /** Part de la plus-value due au change depuis les achats. */
  fx_effect_cents: number | null;
}
export interface PositionsView {
  account_id: number; lines: PositionLine[]; cash_cents: number; total_cents: number; cost_cents: number | null;
  gain_cents: number | null; oldest_price: string | null; missing_prices: string[]; txs: number; dividends_cents: number;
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
/** Compte-titres : valeur et rendement si tout était vendu aujourd'hui, flat tax payée. */
export interface AfterTax { rate: number; value_cents: number; irr: number | null }
export interface Comparison { since: string; invested_cents: number; value_cents: number; irr: number | null; benchmarks: Bench[]; after_tax: AfterTax | null }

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
  /** Inflation propre au scénario ; sinon l'hypothèse générale s'applique. */
  inflation_custom: boolean;
  monthly: Partial<Record<AccountKind, number>>;
  contribution_growth: number;
  assumptions: Partial<Record<AccountKind, Assumption>>;
  goal_cents: number | null;
  /** Tranche marginale d'imposition à la sortie du PER (0.11 = 11 %). */
  per_tmi: number;
  per_deducted: boolean;
  /** Enveloppe qui reçoit les versements une fois un plafond atteint. */
  overflow_kind: AccountKind;
  /** Âge supposé du décès de l'usufruitier d'un bien démembré (pleine propriété ensuite). */
  usufruct_end_age: number;
}

export interface Position {
  kind: AccountKind;
  /** Bien immobilier : valeur brute, avant crédit. */
  value_cents: number;
  invested_cents: number | null;
  age_years: number | null;
  annual_fee: number;
  debt_by_year: number[];
  /** Bien démembré : part détenue chaque année, et après l'extinction de l'usufruit. */
  share_outlook: { by_year: number[]; after_reunion: number; usufructuary_age: number | null } | null;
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
  rates_as_of: string;
  /** Inflation générale (réglée dans Projections, vaut partout). */
  reference_inflation: number;
  current_tmi: number | null;
  current_tmi_from_notice: boolean;
  /** Départs à la retraite prévus (écran Retraite). */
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

// ------------------------------------------------------------------ retraite

export type RetirementStatus = "salarie" | "fonctionnaire" | "independant" | "sans_activite" | "retraite";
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
  current_pension_cents: number | null;
  /** La situation a été choisie : « Touches-tu déjà ta retraite ? » n'est plus posée. */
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
  /** Retraité : d'où vient la pension versée (le budget est la source unique). */
  pension_source: "aucune" | "budget" | "saisie" | "inconnue";
}

export interface PersonRetirement {
  person: Person;
  record: RetirementRecord;
  estimate: RetirementEstimate | null;
  payslip_years: number[];
  /** Pension nette mensuelle inscrite au budget pour cette personne. */
  budget_pension_cents: number | null;
  /** 62 ans ou plus, rien de saisi : demander si la retraite est déjà touchée. */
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
  /** Type de contrat deviné (PER, assurance vie…), pour un nouveau compte. */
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
  /** Empreintes calculées sur le fichier entier, une par opération. */
  fingerprints?: string[] | null;
}

export type ImportAnalysis = ImportPreview["analysis"];

/** Lecture brute d'un fichier (renvoyée telle quelle pour l'analyse). */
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

// ------------------------------------------------------------------ opérations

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
  /** Catégorie personnalisée choisie à la main, rangée sous `category`. */
  custom?: number | null;
  note: string;
  /** Compte en devise : montant d'origine (`amount_cents` est alors en euros, au taux BCE du jour). */
  native?: { cents: number; currency: string } | null;
  /** Ventilation saisie à la main (vide sinon). */
  splits?: SplitPart[];
  /** Étiquettes libres. */
  tags?: string[];
  /** Catégorie retenue : « depense:alimentation », « epargne »… ou « ventilee ». */
  category_key: string;
  manual: boolean;
  /** Parts d'une opération ventilée (à la main ou par une règle), vide sinon. */
  parts?: { amount_cents: number; category_key: string; note: string }[];
  split_by_rule?: boolean;
  /** Place de la règle qui classe l'opération dans la liste des règles (absente : à la main, par Thunes, ou à classer). */
  rule_index?: number | null;
  /** Remboursement : argent reçu classé dans une dépense, qu'il réduit. */
  refund?: boolean;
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
  /** Opérations portant toutes ces étiquettes. */
  tags?: string[];
  sort?: "date_desc" | "date_asc" | "montant_asc" | "montant_desc";
  offset?: number;
  limit?: number | null;
}

export interface MonthStat {
  month: string;
  income_cents: number;
  expense_cents: number;
  savings_cents: number;
  by_category: Record<string, number>;
}

/** Bilan du mois (Budget › Bilan du mois), moteur `thunes_core::recap`. */
export interface RecapTotals {
  month: string;
  income_cents: number;
  expense_cents: number;
  placed_cents: number;
  left_cents: number;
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
    market_cents: number | null;
    by_category: { category: Category; start_cents: number; end_cents: number; delta_cents: number }[];
  } | null;
  flows: { current: RecapTotals; previous: RecapTotals | null; average: RecapTotals | null; average_months: number } | null;
  expenses: RecapLine[];
  incomes: RecapLine[];
  unusual_ops: { id: number; account_id: number; date: string; label: string; category_key: string; amount_cents: number; usual_cents: number | null }[];
  budget: { planned_cents: number; spent_cents: number; over: [string, number][] } | null;
  highlights: string[];
  has_history: boolean;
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
  categories: { key: string; total_cents: number; count: number; monthly_cents: number }[];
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
    /** Mois sans opération notés « sans relevé » : plus signalés. */
    quiet: string[];
  }[];
  unknown_share: number;
  tag_stats: TagStat[];
  all_tags: string[];
  /** Détail par catégorie personnalisée (« perso:7 »), aussi compté dans le parent. */
  subcategories: { key: string; total_cents: number; count: number; monthly_cents: number }[];
  /** Remboursements déjà déduits des dépenses, en positif. */
  refunds_cents: number;
  /** Argent reçu non classé, compté en revenu (souvent des remboursements à classer). */
  unknown_income_cents: number;
  unknown_income_count: number;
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
  /** Mal lu par une ancienne version : à annuler puis refaire. */
  misread: boolean;
}

/** Import mal lu par une ancienne version (export CSV BoursoBank en français). */
export interface MisreadImport {
  id: number;
  account_id: number;
  account_name: string;
  file_name: string;
  imported_at: string;
  operations: number;
}

// ------------------------------------------------------------ indicateurs financiers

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
  /** Montant tenu à jour par les bulletins de paie (Revenus et impôt › Salaire). */
  from_payslips?: boolean;
  /** Montant tenu à jour par les factures encaissées (revenu d'indépendant). */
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
  /** Source officielle du chiffre cité (identifiant de `sources.ts`). */
  source?: SourceId | null;
}

/** D'où vient le taux de frais retenu (`finance::fee`, estimation unique). */
export type FeeSource = "saisi" | "lignes" | "etablissement" | "defaut";
export interface FeeEstimate {
  rate: number;
  source: FeeSource;
  /** « frais habituels chez BoursoBank », « frais moyens des fonds de ce compte »… */
  label: string;
  note: string | null;
}

export interface AccountMeta {
  annual_fee: number | null;
  opened_on: string | null;
  /** Taux d'un livret bancaire, d'un Livret jeune ou d'un PEL (0.03 = 3 %). */
  interest_rate?: number | null;
}
export type MatchKind = "contient" | "commence_par" | "finit_par" | "egal" | "mot_entier";
export type RuleSens = "debit" | "credit";
export interface CategoryRule {
  /** Texte cherché dans le libellé ou le bénéficiaire (vide : montant ou compte seuls). */
  pattern: string;
  /** Absent dans les anciennes règles : « contient ». */
  kind?: MatchKind;
  except?: string | null;
  sens?: RuleSens | null;
  /** Bornes sur la valeur absolue, en centimes. */
  min_cents?: number | null;
  max_cents?: number | null;
  account_id?: number | null;
  /** Catégorie, ou catégorie du reste quand la règle ventile. */
  category: OpCategory;
  /** Catégorie personnalisée rangée sous `category`. */
  custom?: number | null;
  /** Parts découpées avant le reste : pourcentage ou montant fixe (centimes). */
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
}

/** Catégorie créée par l'utilisateur, rangée sous une catégorie de Thunes. */
export interface CustomCategory {
  id: number;
  name: string;
  parent: OpCategory;
  /** Opérations qui la portent (liste des réglages). */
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
  /** Intérêts et assurance du mois : des coûts (le capital est de l'épargne). */
  loan_interest_monthly_cents: number;
  loan_insurance_monthly_cents: number;
  loan_account_ids: number[];
  savings_capacity_monthly_cents: number;
  remaining_to_live_monthly_cents: number;
  savings_rate: number | null;
  max_savings_rate: number | null;
  savings_rate_without_bonus: number | null;
  has_incomes: boolean;
  has_expenses: boolean;
}
export interface MonthSavings {
  month: string;
  savings_cents: number;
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
/** D'où vient un chiffre de référence. */
export type Source = "operations" | "patrimoine" | "budget" | "aucune";

/** Opération attendue dans la prévision de solde. */
export interface ForecastEvent { date: string; account_id: number; label: string; amount_cents: number; category: OpCategory; late: boolean; /** Date où elle était attendue (avant `date` si elle n'est pas encore passée). */ due: string; standing_id: number | null }
export interface Overdraft {
  account_id: number;
  account_name: string;
  date: string;
  lowest_cents: number;
  lowest_date: string;
  top_up_cents: number;
  cause: string | null;
}
export interface AccountForecast {
  account_id: number;
  name: string;
  balance_cents: number;
  balance_date: string;
  stale: boolean;
  end_of_month_cents: number;
  /** Solde après les opérations attendues d'ici la fin du mois, sans les dépenses courantes. */
  after_upcoming_cents: number;
  in_30_days_cents: number;
  lowest_cents: number;
  lowest_date: string;
  everyday_monthly_cents: number;
  overdraft: Overdraft | null;
}
/** Solde prévu des comptes courants : 30 jours et fin de mois. */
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

/** Règle proposée après plusieurs reclassements identiques. */
export interface RuleSuggestion {
  key: string;
  rule: CategoryRule;
  category_key: string;
  count: number;
  matching: number;
  examples: string[];
  ids: number[];
}
/** Boîte « À revoir » : nouvelles opérations et règles proposées. */
export interface OperationsReview {
  operations: OperationRow[];
  total: number;
  unknown: number;
  suggestions: RuleSuggestion[];
}

export interface Indicators {
  as_of: string;
  /** Solde prévu des comptes courants et découverts annoncés. */
  forecast: Forecast;
  /** Vrai disponible des comptes courants : solde − enveloppes − projets. */
  available: Available;
  /** Le taux d'épargne de référence (opérations, sinon patrimoine, sinon budget). */
  savings: { rate: number | null; monthly_cents: number; income_monthly_cents: number; source: Source; months: number; loan_principal_cents: number };
  /** Dépenses mensuelles retenues : réelles dès 3 mois d'opérations, sinon budget. */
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
    /** Liquidités réservées à des projets d'épargne, retirées de liquid_cents. */
    reserved_cents: number;
    /** Enveloppes des dépenses qui reviennent, retirées de liquid_cents. */
    provisions_cents: number;
  };
  debt: {
    monthly_payments_cents: number;
    ratio: number | null;
    limit: number;
    remaining_cents: number;
    loan_to_value: number | null;
    loans: { account_id: number; name: string; monthly_cents: number; interest_cents: number; insurance_cents: number; remaining_cents: number; rate_pct: number; end_date: string }[];
    extra_capacity_monthly_cents: number | null;
    borrowing_capacity_20y_cents: number | null;
    borrowing_capacity_25y_cents: number | null;
    assumed_rate: number;
    /** Revenus retenus, comme les banques : avant impôt à la source, loyers à 70 %. */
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
    savings_source: SavingsSource;
    months_to_fire: number | null;
    fire_date: string | null;
    fire_age: number | null;
    coast_target_cents: number | null;
    months_saved_per_100: number | null;
    /** Objectif sans les retraites (dépenses ÷ taux de retrait). */
    target_without_pension_cents: number;
    /** Retraites prévues du périmètre, net mensuel en euros d'aujourd'hui. */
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
      invested_cents: number | null; gain_cents: number | null; irr: number | null; expected: number;
      compare: Comparison | null;
    }[];
    compare: Comparison | null;
    /** Taux du jour des livrets (leur rendement est leur taux). */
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
    }[];
    maturities: { account_id: number; name: string; kind: AccountKind; opened_on: string | null; matures_on: string | null; mature: boolean; opened_estimated: boolean; tax_free_withdrawal_cents: number | null }[];
    per: { person_id: number | null; professional_income_cents: number; ceiling_cents: number; from_payslips: boolean; from_invoices?: boolean; paid_this_year_cents?: number; room_cents?: number }[];
  };
  diversification: {
    liquid_share: number | null;
    real_estate_share: number | null;
    market_share: number | null;
    crypto_share: number | null;
    largest_category: KindAmount<Category> | null;
    largest_category_share: number | null;
    institutions: { institution: string; deposits_cents: number; total_cents: number; over_guarantee: boolean }[];
  };
  runway: { liquid_months: number | null; financial_months: number | null };
  health: { score: number | null; parts: { key: string; label: string; score: number; weight: number; detail: string }[] };
  peers: { age: number; bracket: string; median_gross_cents: number; gross_cents: number; ratio: number } | null;
  insights: Insight[];
  ifi: { taxable_cents: number; duty_cents: number; main_home_allowance_cents: number; debts_cents: number };
}

// ------------------------------------------------------------------ personnes

export type Relation = "moi" | "conjoint" | "enfant" | "parent" | "frere_soeur" | "petit_enfant" | "neveu_niece" | "autre";
export type Right = "pleine_propriete" | "usufruit" | "nue_propriete";

export interface Person {
  id: number;
  name: string;
  relation: Relation;
  birth_date: string | null;
  color: string | null;
  in_household: boolean;
  archived: boolean;
  /** Date de décès : l'usufruit qu'elle détenait s'éteint ce jour-là. */
  death_date: string | null;
}

export interface NewPerson {
  name: string;
  relation: Relation;
  birth_date: string | null;
  color: string | null;
  in_household: boolean;
  archived: boolean;
  death_date: string | null;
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

// ------------------------------------------------ assurance vie : bénéficiaires

export interface Beneficiary {
  rank: number;
  person_id: number | null;
  label: string;
  kinship: Kinship;
  share_bp: number;
  right: Right;
  birth_date: string | null;
  accepted: boolean;
  /** Exonération particulière : frère ou sœur sous conditions, organisme d'intérêt général. */
  exemption: Exemption;
  /** Bénéficiaire en situation de handicap : +159 325 € d'abattement sur le 757 B. */
  disabled: boolean;
}

export type Exemption = "aucune" | "frere_soeur" | "organisme";
export type Unwind = "premier_deces" | "second_deces";
export type Union = "marie_communaute" | "marie_separation" | "pacse" | "concubin";

export interface LifeContract {
  account_id: number;
  insured_id: number;
  clause_text: string;
  premiums_before_70_cents: number | null;
  premiums_after_70_cents: number | null;
  reviewed_on: string | null;
  beneficiaries: Beneficiary[];
  /** Co-souscription : l'autre assuré. */
  co_insured_id: number | null;
  unwind: Unwind;
  /** Part en unités de compte (points de base), pour les prélèvements sociaux. */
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
  premiums_source: "manuel" | "versements" | "estime";
  base_990i_cents: number;
  base_757b_cents: number;
  social_levies_cents: number;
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
  praslicka_cents: number;
  heirs: [number, number][];
  /** Faux s'il peut exister d'autres héritiers non modélisés : droits minimum. */
  complete: boolean;
  gross_cents: number;
  debts_cents: number;
  insurance_repaid_cents: number;
  main_home_allowance_cents: number;
  funeral_cents: number;
}
export interface HeirDuty {
  person_id: number;
  name: string;
  fraction: number;
  share_cents: number;
  recalled_cents: number;
  allowance_cents: number;
  exempt: boolean;
  duties_cents: number;
}
export interface SuccessionEstimate {
  deceased_id: number;
  estate: Estate;
  heirs: HeirDuty[];
  duties_cents: number;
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

/** Donation d'un bien (ou d'une somme) à un ou plusieurs bénéficiaires. */
export interface GiftDeed {
  date: string;
  donor_id: number;
  kind: DonationKind;
  right: Right;
  /** Valeur du bien entier en pleine propriété au jour de l'acte. */
  full_value_cents: number;
  account_id: number | null;
  donees: { person_id: number; share_bp: number; kinship: Kinship | null; duties_paid_cents: number | null }[];
  update_owners: boolean;
  note: string;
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
  /** Part économique (0..1) de chaque titulaire. */
  shares: [number, number][];
}

// ------------------------------------------------------------ compte commun

export type SplitMode = "prorata" | "egal" | "parts" | "reste_a_vivre";

export interface JointSettings {
  account_id: number | null;
  persons: number[];
  mode: SplitMode;
  rounding_cents: number;
  cushion_cents: number;
  deduct_balance: boolean;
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
}

// ---- Revenus passifs (Revenus et impôt › Revenus du patrimoine)

export interface PassiveSplit {
  interest_cents: number;
  rents_cents: number;
  dividends_cents: number;
  total_cents: number;
}
export interface PassiveMonth extends PassiveSplit {
  /** « 2026-03 ». */
  month: string;
}
export interface PassiveYear extends PassiveSplit {
  year: number;
  /** Année en cours : la fin est estimée. */
  estimated: boolean;
  /** Déjà acquis ou encaissé. */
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
export interface PassiveReport {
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
  /** Part des dépenses couverte, après impôts et charges. */
  coverage: number | null;
  /** Même part, avant impôts et charges. */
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
  activity: MonthActivity[];
  reviews: MonthReview[];
  plans: JointPlan[];
  profile_incomes: Record<string, number>;
}

// ------------------------------------------------------------ ce qu'il manque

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
  /** Date limite d'une échéance (rubrique « echeances »), « AAAA-MM-JJ ». */
  due: string | null;
  /** Faux pour les points qui changent tout le calcul (statut du couple). */
  dismissable: boolean;
}
export interface GapsReport {
  score: number;
  checks: number;
  gaps: DataGap[];
  dismissed: DataGap[];
}

// ------------------------------------------------------------ arrière-plan et rappels

export interface BackgroundPrefs {
  tray: boolean;
  reminders: boolean;
  background_sync: boolean;
  sync_hours: number;
  hint_shown: boolean;
  /** Familles de rappels coupées. */
  muted: ReminderFamily[];
  /** Chercher une nouvelle version de Thunes au démarrage. */
  check_updates: boolean;
}
/** Nouvelle version publiée (mise à jour intégrée). */
export interface UpdateAvailable { version: string; notes: string | null; date: string | null }
export interface UpdateCheck { current: string; available: UpdateAvailable | null; disabled: boolean }
export type ReminderFamily = "echeances" | "comptes" | "sauvegarde" | "travaux" | "bilan";
export interface BackgroundView {
  prefs: BackgroundPrefs;
  autostart: boolean;
  tray_available: boolean;
  last_auto_sync: string | null;
  next_reminder: string | null;
  /** Prochain rappel de chaque famille (connu coffre ouvert). */
  next_by_family: Partial<Record<ReminderFamily, string>>;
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
  exportBackup: () => invoke<string>("export_backup"),
  lastBackup: () => invoke<string | null>("last_backup"),
  restoreBackup: (bytes: Uint8Array, password: string, name: string) =>
    invoke<void>("restore_backup", { bytes: Array.from(bytes), password, name }),
  changePassword: (old: string, next: string) => invoke<void>("change_password", { old, new: next }),
  dashboard: (scope?: Scope) => invoke<Dashboard>("get_dashboard", { scope: scope ?? null }),
  listPersons: () => invoke<Person[]>("list_persons"),
  createPerson: (input: NewPerson) => invoke<Person>("create_person", { input }),
  updatePerson: (id: number, input: NewPerson) => invoke<Person>("update_person", { id, input }),
  deletePerson: (id: number) => invoke<void>("delete_person", { id }),
  accountOwners: (accountId: number) => invoke<Owner[]>("get_account_owners", { accountId }),
  setAccountOwners: (accountId: number, owners: Owner[]) =>
    invoke<Owner[]>("set_account_owners", { accountId, owners }),
  transmissionReport: () => invoke<TransmissionReport>("transmission_report"),
  lifeInsuranceReport: (absent: number[] = []) => invoke<LifeInsuranceReport>("life_insurance_report", { absent }),
  saveLifeContract: (contract: LifeContract) => invoke<LifeContract>("save_life_contract", { contract }),
  coupleUnion: () => invoke<Union | null>("couple_union"),
  setCoupleUnion: (union: Union | null) => invoke<void>("set_couple_union", { union }),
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
  /** L'historique fait foi : retire les valeurs saisies à la main du compte de la plateforme. */
  cryptoUseHistory: (platform: string) => invoke<void>("crypto_use_history", { platform }),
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
  bankFetchHistory: (id: number) => invoke<SyncReport>("bank_fetch_history", { id }),
  bankAccounts: (id: number) => invoke<RemoteAccount[]>("bank_accounts", { id }),
  setBankAccountFollowed: (id: number, uid: string, followed: boolean) =>
    invoke<void>("set_bank_account_followed", { id, uid, followed }),
  operationsOverview: (scope: Scope | null, filter: OperationFilter) =>
    invoke<OperationsOverview>("operations_overview", { scope, filter }),
  /** Note des mois « sans relevé » (null = tous ceux signalés), ou les fait revenir. Renvoie les mois changés. */
  setMonthsWithoutStatement: (accountId: number, months: string[] | null, quiet: boolean) =>
    invoke<string[]>("set_months_without_statement", { accountId, months, quiet }),
  setOperationsCategory: (ids: number[], category: string | null, rule: string | null = null) =>
    invoke<number>("set_operations_category", { ids, category, rule }),
  customCategories: () => invoke<CustomCategory[]>("custom_categories"),
  /** Crée (`id` null) ou modifie une catégorie personnalisée ; `parent` en clé (« depense:enfants »). */
  saveCustomCategory: (id: number | null, name: string, parent: string) =>
    invoke<CustomCategory>("save_custom_category", { id, name, parent }),
  /** Supprime une catégorie personnalisée : rend le nombre d'opérations revenues dans le parent. */
  deleteCustomCategory: (id: number) => invoke<number>("delete_custom_category", { id }),
  setOperationNote: (id: number, note: string) => invoke<void>("set_operation_note", { id, note }),
  /** Ventile une opération (`parts` null : annule la ventilation). Catégories en clés. */
  setOperationSplits: (id: number, parts: { amount_cents: number; category: string; note: string }[] | null) =>
    invoke<void>("set_operation_splits", { id, parts }),
  editOperationsTags: (ids: number[], add: string[], remove: string[] = []) =>
    invoke<number>("edit_operations_tags", { ids, add, remove }),
  /** Renomme une étiquette partout ; `to` vide la supprime. */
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
  perVerdict: (scope: Scope | null = null) => invoke<PerAdvice | null>("per_verdict", { scope }),
  declarationGuide: (scope: Scope | null = null) => invoke<DeclarationGuide>("declaration_guide", { scope }),
  declarationCheck: (id: string, done: boolean) => invoke<void>("declaration_check", { id, done }),
  /** Corrige une opération du guide : `bucket` = ligne où la compter, "aucune" = nulle part, null = annuler la correction. */
  declarationSetOp: (id: number, bucket: DeclarationBucket | "aucune" | null) =>
    invoke<void>("declaration_set_op", { id, bucket }),
  setTaxNotice: (notice: TaxNotice) => invoke<void>("set_tax_notice", { notice }),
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
  /** `convert` : les montants déjà saisis étaient dans l'ancienne devise (convertis au taux BCE de leur date). */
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
  /** Frais retenus pour un compte : la même estimation sur tous les écrans. */
  feeEstimate: (id: number) => invoke<FeeEstimate>("fee_estimate", { id }),
  /** Frais estimés d'un compte en cours de création. */
  typicalFee: (institution: string, kind: AccountKind) => invoke<FeeEstimate>("typical_fee", { institution, kind }),
  deleteCategoryRule: (index: number, pattern: string) => invoke<void>("delete_category_rule", { index, pattern }),
  previewCategoryRule: (rule: CategoryRule, index: number | null, reclassify: boolean) =>
    invoke<RulePreview>("preview_category_rule", { rule, index, reclassify }),
  saveCategoryRule: (rule: CategoryRule, index: number | null, reclassify: boolean) =>
    invoke<number>("save_category_rule", { rule, index, reclassify }),
  financeIndicators: (scope: Scope | null = null) => invoke<Indicators>("finance_indicators", { scope }),
  monthlyRecap: (scope: Scope | null = null, month: string | null = null) => invoke<MonthlyRecap>("monthly_recap", { scope, month }),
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

// ------------------------------------------------------------------ salaire

export interface Payslip {
  id: number;
  person_id: number;
  /** AAAA-MM */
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
  label: string;
}
/** Règles du bulletin selon son mois (prélèvement à la source, mutuelle…). */
export interface PayslipEra {
  month: string;
  /** Prélèvement à la source (depuis janvier 2019). */
  withholding: boolean;
  /** Mutuelle d'entreprise obligatoire (depuis janvier 2016). */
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
  /** Lu par reconnaissance de texte (scan ou photo). */
  ocr: boolean;
  /** Nombre de montants principaux trouvés. */
  found: number;
}
/** Bulletin lu dans un fichier, en attente de vérification (gardé dans le coffre). */
export interface QueuedPayslip {
  file: string;
  draft: PayslipDraft;
}
// ------------------------------------------------ revenus d'indépendant

export type Regime = "micro_vente" | "micro_services" | "micro_bnc" | "micro_cipav" | "reel";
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
  /** Taux de cotisations personnalisé (ACRE…), 0,128 = 12,8 %. */
  rate_override: number | null;
  /** Au réel : charges en part du chiffre d'affaires. */
  expense_rate: number | null;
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
  madelin_ceiling_cents: number | null;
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
/** Document importé enregistré directement (récapitulatif de fin d'import). */
export interface AutoSaved {
  id: number;
  file: string;
  /** Mois du bulletin, numéro de la facture. */
  key: string;
  /** Employeur, client. */
  party: string;
  amount_cents: number;
  /** Détails facultatifs absents, à compléter plus tard. */
  missing: string[];
}

export interface QueueAdd {
  saved: AutoSaved[];
  queue: QueuedPayslip[];
  added: number;
  already_queued: number;
  /** Déjà enregistrés pour ce mois : pas remis dans la file. */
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
  /** 2019 et après : impôt prélevé à la source. Avant, payé à part. */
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
  /** Réductions et crédits d'impôt de l'avis (0 s'ils ne sont pas saisis). */
  reductions_cents: number;
  credits_cents: number;
  /** Impôt après réductions, 0 sous le seuil de 61 €. */
  net_tax_cents: number;
}
export type PerVerdictKind = "interessant" | "neutre" | "pas_interessant" | "pas_maintenant" | "impot_nul" | "plafond_atteint" | "trop_age";
/** Intérêt d'un versement PER (moteur unique salary::per). */
/** Guide de la déclaration de revenus (moteur salary::declaration). */
export type DeclarationGroup = "oublier" | "gagner" | "verifier" | "regarder";
export type DeclarationLink =
  | "payslips" | "freelance" | "plan" | "crypto_tax" | "accounts" | "realty"
  | "operations" | "family" | "tax_notice" | "passive" | "retirement";
/** Lignes du guide alimentées par les opérations bancaires (identifiants des lignes). */
export type DeclarationBucket =
  | "dons" | "emploi_domicile" | "garde_enfant" | "pension_alimentaire" | "pension_recue" | "syndicat";
export interface DeclarationOp {
  id: number;
  date: string;
  label: string;
  /** Montant compté (part du périmètre), positif. */
  amount_cents: number;
  /** Mise dans cette ligne par l'utilisateur. */
  by_user: boolean;
}
export interface DeclarationCorrection {
  op: DeclarationOp;
  detected: DeclarationBucket | null;
  /** null = comptée nulle part. */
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
  /** Opérations comptées dans cette ligne (vide si la ligne ne vient pas des opérations). */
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
  /** Opérations retirées d'une ligne ou mises dans une autre par l'utilisateur. */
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
}
export type ProjectKind = "voyage" | "voiture" | "apport" | "travaux" | "mariage" | "naissance" | "etudes" | "equipement" | "autre" | "provision";
/** Vrai disponible (finance::Available). */
export interface Available {
  balance_cents: number;
  provisions_cents: number;
  projects_cents: number;
  /** Sorties prévues d'ici la fin du mois (opérations permanentes et régulières). */
  upcoming_out_cents: number;
  /** Cotisations URSSAF déjà dues sur les factures encaissées. */
  urssaf_cents: number;
  available_cents: number;
  all_provisions_cents: number;
}
/** Échéancier d'une opération permanente de sortie (projects::Schedule). */
export interface ProvisionSchedule {
  id: number;
  label: string;
  amount_cents: number;
  period_months: number;
  next_due: string | null;
  account_id: number | null;
}
/** Rythme d'une opération permanente. */
export type StandingFrequency = "mensuelle" | "bimestrielle" | "trimestrielle" | "semestrielle" | "annuelle";
export const FREQUENCIES: { value: StandingFrequency; label: string; months: number }[] = [
  { value: "mensuelle", label: "Chaque mois", months: 1 },
  { value: "bimestrielle", label: "Tous les 2 mois", months: 2 },
  { value: "trimestrielle", label: "Chaque trimestre", months: 3 },
  { value: "semestrielle", label: "Tous les 6 mois", months: 6 },
  { value: "annuelle", label: "Chaque année", months: 12 },
];
/** Opération permanente (loyer le 5, assurance chaque trimestre…). */
export interface StandingOrder {
  id: number;
  account_id: number;
  label: string;
  /** Signé : négatif = sortie. */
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
  /** Tout le compte est dédié au projet (sa valeur fait foi). */
  whole_account: boolean;
  /** Part réservée du compte, ou montant noté à la main sans compte. */
  saved_cents: number;
  /** Effort mensuel choisi ; null = celui qu'il faut pour tenir la date. */
  monthly_cents: number | null;
  person_id: number | null;
  note: string;
  created_on: string | null;
  done_on: string | null;
  /** Dépense qui revient : tous les combien de mois (12 = chaque année). */
  period_months?: number;
  /** Dépense qui revient : opération permanente qui fait foi (montant, rythme, échéance). */
  standing_id?: number | null;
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
  /** Dépenses qui reviennent : project.target_date = prochaine échéance, saved_cents = enveloppe. */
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
  /** Bulletins importés à qui il manque un détail facultatif, du plus récent au plus ancien. */
  to_complete: { id: number; missing: string[]; /** Champs du formulaire (`health_cents`…), montrés en premier. */ fields: (keyof Payslip)[] }[];
  report: SalaryReport;
  advice: SalaryAdvice;
  payslips: Payslip[];
  extras: PayExtra[];
  employers: string[];
  links: { person_id: number; linked_line: string | null; manual_monthly_cents: number }[];
  persons: number[];
}

/** Brouillon d'une action en plusieurs étapes, gardé chiffré dans le coffre. */
export interface Draft<T = unknown> {
  kind: string;
  title: string;
  summary: string;
  updated_at: string;
  data: T;
}
/** Un travail à reprendre (brouillon ou file à vérifier). */
export interface PendingWork {
  kind: string;
  title: string;
  summary: string;
  updated_at: string;
  /** Nombre d'éléments en attente (0 pour un brouillon). */
  count: number;
}

// ------------------------------------------------------------ coffre de documents et dossier pour mes proches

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
  /** `contacts`, `wishes:<champ>`, `clause:<compte>`, `documents`, `seal`. */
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
  /** Le fichier passe en binaire brut (pas en JSON), sa description dans un en-tête. */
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

/** « 1,2 Mo », « 34 ko ». */
export function fileSize(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toLocaleString("fr-FR", { maximumFractionDigits: 1 })} Mo`;
  return `${Math.max(1, Math.ceil(bytes / 1024))} ko`;
}

// ---- Assistant IA local (facultatif) ----

export type AssistantEngine = "ollama" | "open_ai" | "claude_code" | "codex";
/** Claude ou ChatGPT avec le compte de l'utilisateur (programme officiel installé). */
export const isCloudEngine = (e: AssistantEngine | undefined | null) => e === "claude_code" || e === "codex";

/** Claude Code ou Codex sur cet ordinateur. */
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
  /** Sait appeler des outils ; null quand le moteur ne le dit pas. */
  tools: boolean | null;
}

export interface AssistantFound {
  kind: AssistantEngine;
  url: string;
  version: string | null;
  /** Nom de l'appli d'après son adresse habituelle (« LM Studio », « Jan »…). */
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
  sources: AssistantSource[];
  /** Nombres de la réponse introuvables dans les données lues. */
  unverified: string[];
  no_data: boolean;
  seconds: number;
}

export interface AssistantTurn {
  role: "user" | "assistant";
  content: string;
}

export const assistantApi = {
  settings: () => invoke<AssistantSettings>("assistant_settings"),
  save: (settings: AssistantSettings) => invoke<void>("assistant_save", { settings }),
  detect: () => invoke<AssistantFound[]>("assistant_detect"),
  ask: (question: string, history: AssistantTurn[]) => invoke<AssistantAnswer>("assistant_ask", { question, history }),
  /** Vérifie l'installation et la connexion, sans rien demander au modèle. */
  accounts: () => invoke<AssistantAccount[]>("assistant_accounts"),
  /** Bouton « Tester » : une question minuscule, sans aucune donnée. */
  test: (kind: AssistantEngine, model: string) => invoke<{ text: string; seconds: number }>("assistant_test", { kind, model }),
};

// ------------------------------------------------------------ bilan patrimonial (PDF)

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

/** Rubriques par défaut selon le destinataire (même règle que le cœur, `Audience::defaults`). */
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
