//! Income tax return guide: the boxes not to forget, those that can save
//! money and those, prefilled, to check.
//!
//! Everything starts from data already in Thunes (payslips, invoices, PER, rents,
//! dividends, crypto, accounts, transactions, household). Savings are computed
//! with the single tax engine (`TaxEstimate`, brackets, décote, quotient cap,
//! reductions): never "bracket × amount".
//!
//! Rules and boxes checked for the spring 2027 tax return (2026 income):
//! audit thunes/audits/audit-metier-declaration.md, then proofread against
//! the official sources (impots.gouv.fr brochure pratique IR 2026, forms 2042,
//! 2042 C, 2042 C PRO, 2042 RICI, 2044 and 3916 2026 edition, BOFiP,
//! service-public.gouv.fr; 06/12/2026):
//! thunes/audits/verification-sources-officielles.md. Since the brackets for
//! 2026 income are not voted yet (the PLF 2027 proposes +2.1%), savings are
//! estimated with the rules and amounts in force, which the screen points out.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use super::{TaxEstimate, per, tax};
use crate::finance::categorize::{OpCategory, matches_words, normalize};
use crate::finance::profile::ExpenseKind;
use crate::freelance::Regime;
use crate::model::Cents;

// Amounts that are not indexed every year (brochure pratique IR 2026,
// impots.gouv.fr). The indexed ones (cap on the maintenance paid to an adult
// child, flat board and lodging, doubled if married or in a PACS) come from
// `crate::rules`, by income year.
/// Donations to organisations helping people in difficulty: 75% up to €2,000
/// (LF 2026 art. 28, donations made since 14/10/2025; brochure IR 2026, what's new).
pub const AID_DONATION_CAP_CENTS: Cents = 2_000_00;
/// Home help employment: €12,000 + €1,500 per dependent child and per household
/// member over 65 on 31 December, €15,000 at most (brochure IR 2026,
/// p. 238). First year of direct employment (box 7DQ): €15,000 + €1,500,
/// €18,000 at most; €20,000 with a disability card.
pub const HOME_HELP_BASE_CENTS: Cents = 12_000_00;
pub const HOME_HELP_STEP_CENTS: Cents = 1_500_00;
pub const HOME_HELP_MAX_CENTS: Cents = 15_000_00;
/// Out-of-home childcare for a child under 6 on 1 January: €3,500
/// per child, €1,750 in shared custody (brochure IR 2026, 2042 RICI).
pub const CHILDCARE_CAP_CENTS: Cents = 3_500_00;
/// Micro-foncier: gross rents up to €15,000, 30% allowance (form 2042, box 4BE).
pub const MICRO_FONCIER_CAP_CENTS: Cents = 15_000_00;
/// Social contributions on rental income: 17.2%, rental income
/// staying at 9.2% CSG (LFSS 2026 art. 12; brochure IR 2026, what's new).
/// Reference income per part above which an attached student over 20 loses
/// housing benefit from September 2027 (finance act for 2027, F3085).
const STUDENT_BENEFIT_INCOME_CENTS: Cents = 30_230_00;
/// CSG deductible from the income taxed on the scale (F2329).
const DEDUCTIBLE_CSG_RATE: f64 = 0.068;
pub const LAND_SOCIAL_RATE: f64 = 0.172;
/// Income tax part of the prélèvement forfaitaire unique (PFU, flat tax).
pub const PFU_IR_RATE: f64 = 0.128;

/// Group of a box in the guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// Nothing is prefilled: without action, it's forgotten (or a fine).
    #[serde(rename = "oublier")]
    DontForget,
    /// A box or an option that lowers the tax.
    #[serde(rename = "gagner")]
    Save,
    /// Prefilled by the tax authority: to check.
    #[serde(rename = "verifier")]
    Check,
    /// Only if the situation warrants it (actual expenses): not a box to tick.
    #[serde(rename = "regarder")]
    Consider,
}

/// Kind of saving: a credit is paid even with no tax, a reduction never
/// exceeds the tax, a deduction lowers taxable income.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GainKind {
    Credit,
    Reduction,
    Deduction,
}

/// A box (or a form line) with its amount, if Thunes knows it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Case {
    pub code: String,
    /// Who it relates to (first name), empty for the household.
    pub who: String,
    pub amount_cents: Option<Cents>,
}

/// Thunes screen that provides or corrects the information.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Link {
    Payslips,
    Freelance,
    Plan,
    CryptoTax,
    Accounts,
    Realty,
    Operations,
    Family,
    TaxNotice,
    Passive,
    Retirement,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Item {
    /// Stable identifier (used for ticked boxes and the `DECLARATION_HELP` help).
    pub id: String,
    /// Contextual help key (several items may share the same one).
    pub help: &'static str,
    pub group: Group,
    /// Form: "2042", "2042 C", "2042 C PRO", "2044", "2086", "3916"…
    pub form: &'static str,
    pub title: String,
    /// One-sentence instruction: what to report, where (shown upfront).
    pub action: String,
    /// Personalised details (shown under "Détails"); the general rule is
    /// in the contextual help.
    pub detail: String,
    pub cases: Vec<Case>,
    /// Estimated tax saved (credit, reduction or deduction), if quantifiable.
    pub gain_cents: Option<Cents>,
    pub gain_kind: Option<GainKind>,
    /// Part of the saving that is social contributions, not income tax.
    #[serde(skip)]
    pub social_gain_cents: Cents,
    /// The saving comes from no longer attaching an adult child.
    #[serde(skip)]
    pub detaches_child: bool,
    /// Amount at risk if forgotten (fine per undeclared account).
    pub fine_cents: Option<Cents>,
    pub link: Option<Link>,
    /// Ticked by the user ("done"), for the guide's year.
    pub done: bool,
    /// Rule not yet confirmed for the year: saving excluded from the total.
    pub uncertain: bool,
    /// Transactions counted in this amount (detected or added by the user),
    /// so one can be removed or moved to another box.
    pub ops: Vec<OpRef>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Guide {
    /// Year of the declared income.
    pub year: i32,
    /// Year of filing (spring).
    pub filing_year: i32,
    /// The year isn't over: amounts as of today or estimated.
    pub partial_year: bool,
    pub items: Vec<Item>,
    /// Sum of the quantified savings.
    pub total_gain_cents: Cents,
    /// Nothing to declare for these investments (reassuring, no box).
    pub nothing_to_declare: Vec<String>,
    /// Known tax (notice or estimate): without it, no quantified saving.
    pub tax_known: bool,
    /// Transactions the user removed from a box or moved to another.
    pub corrections: Vec<Correction>,
}

// ------------------------------------------------------------------ inputs

#[derive(Debug, Clone, PartialEq)]
pub struct Micro {
    pub activity: String,
    pub regime: Regime,
    pub liberatoire: bool,
    /// Revenue excluding VAT collected during the year.
    pub revenue_cents: Cents,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Declarant {
    pub person_id: i64,
    pub name: String,
    /// Cumulative taxable net from the year's payslips, and number of known months.
    pub salaries_cents: Option<Cents>,
    pub payslip_months: u32,
    /// Retired (known pension): box 1AS to check.
    pub pension: bool,
    /// PER contributions for the year, and estimated remaining ceiling before them.
    pub per_paid_cents: Cents,
    pub per_ceiling_cents: Option<Cents>,
    /// 70 before 1 January of the year: PER contributions not deductible (LF 2026).
    pub per_too_old: bool,
    /// Turned 70 during the year: only contributions before the birthday count.
    pub per_turns_70: bool,
    /// Birth date (higher home help cap after 65).
    pub birth_date: Option<NaiveDate>,
    pub micro: Vec<Micro>,
    /// Business under the réel regime (no micro box, professional return).
    pub real_regime: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Child {
    pub person_id: i64,
    pub name: String,
    pub birth_date: Option<NaiveDate>,
    /// Counted as dependent in the household's parts (under 21, at home).
    pub counted: bool,
    pub in_household: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rental {
    pub name: String,
    /// Loan interest and insurance paid during the year (share in scope).
    pub interest_cents: Cents,
    pub insurance_cents: Cents,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ForeignAccount {
    pub account_id: Option<i64>,
    pub name: String,
    pub institution: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct CryptoYear {
    pub gain_cents: Cents,
    pub loss_cents: Cents,
    pub disposals: usize,
    pub exempt: bool,
}

/// Expense detected in the year's transactions.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Spent {
    pub total_cents: Cents,
    pub count: u32,
    /// Detected payees (short labels), for the details.
    pub labels: Vec<String>,
    /// Counted transactions (shown under the guide line).
    pub ops: Vec<OpRef>,
}

/// Transaction of the year counted in a guide box.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OpRef {
    pub id: i64,
    pub date: NaiveDate,
    pub label: String,
    /// Counted amount (share in scope), always positive.
    pub amount_cents: Cents,
    /// Put in this box by the user, not detected by Thunes.
    pub by_user: bool,
}

/// Guide box fed by bank transactions. The serialized names
/// are the guide line identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bucket {
    #[serde(rename = "dons")]
    Donations,
    #[serde(rename = "emploi_domicile")]
    HomeHelp,
    #[serde(rename = "garde_enfant")]
    Childcare,
    #[serde(rename = "pension_alimentaire")]
    AlimonyPaid,
    #[serde(rename = "pension_recue")]
    AlimonyReceived,
    #[serde(rename = "syndicat")]
    UnionDues,
}

impl Bucket {
    pub const ALL: [Self; 6] = [
        Self::Donations,
        Self::HomeHelp,
        Self::Childcare,
        Self::AlimonyPaid,
        Self::AlimonyReceived,
        Self::UnionDues,
    ];

    /// Identifier of the guide line.
    pub fn item_id(self) -> &'static str {
        match self {
            Self::Donations => "dons",
            Self::HomeHelp => "emploi_domicile",
            Self::Childcare => "garde_enfant",
            Self::AlimonyPaid => "pension_alimentaire",
            Self::AlimonyReceived => "pension_recue",
            Self::UnionDues => "syndicat",
        }
    }

    pub fn from_item_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.item_id() == id)
    }

    /// Money received (maintenance) rather than spent.
    pub fn is_income(self) -> bool {
        self == Self::AlimonyReceived
    }
}

/// Transaction corrected by the user: removed from the box where Thunes had put it
/// (`chosen` empty) or moved to another box.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Correction {
    pub op: OpRef,
    /// Box where Thunes had detected it, if it had.
    pub detected: Option<Bucket>,
    /// Box chosen by the user; empty = counted nowhere.
    pub chosen: Option<Bucket>,
}

#[derive(Debug, Clone, Default)]
pub struct Inputs {
    pub year: i32,
    pub today: Option<NaiveDate>,
    pub estimate: Option<TaxEstimate>,
    /// Declarant 1 ("Moi") then optional declarant 2.
    pub declarants: Vec<Declarant>,
    pub children: Vec<Child>,
    /// Unmarried cohabiting partners: each files their own return.
    pub cohabiting: bool,
    /// Single parent (box T) from the household or the notice.
    pub single_parent: bool,
    /// Gross rents collected during the year (unfurnished letting) and rented properties.
    pub rents_cents: Cents,
    pub rents_from_budget: bool,
    pub rentals: Vec<Rental>,
    /// Gross dividends and coupons for the year on securities accounts, French / foreign banks.
    pub dividends_fr_cents: Cents,
    pub dividends_foreign_cents: Cents,
    pub crypto: Option<CryptoYear>,
    pub foreign_accounts: Vec<ForeignAccount>,
    pub crypto_platforms: Vec<String>,
    /// Highest total value of the foreign crypto accounts during the year, when known.
    pub crypto_foreign_peak_cents: Option<Cents>,
    pub donations: Spent,
    /// Share of donations made to organisations helping people in difficulty (75%).
    pub aid_donations_cents: Cents,
    pub home_help: Spent,
    /// The immediate tax credit advance is used (direct debits at half price).
    pub home_help_advance: bool,
    pub childcare: Spent,
    pub alimony: Spent,
    /// Maintenance received (taxable, box 1AO).
    pub alimony_received: Spent,
    /// Union dues paid.
    pub union_dues: Spent,
    /// Interest credited on foreign accounts (2TR, nothing prefilled).
    pub foreign_interest_cents: Cents,
    /// Securities sales on a foreign securities account (3VG to compute oneself).
    pub foreign_sales: u32,
    /// Net capital gain (or loss) of those sales at the weighted average cost;
    /// `None` when a purchase is unknown.
    pub foreign_gain_cents: Option<Cents>,
    /// Securities sold there that another securities account also holds: the
    /// average cost is computed per account, over all of them it may differ.
    pub foreign_gain_shared: Vec<String>,
    /// Transactions corrected by the user (shown at the bottom of the guide, undoable).
    pub corrections: Vec<Correction>,
    /// Investments held with nothing to declare.
    pub holds_livrets: bool,
    pub holds_pea: bool,
    pub holds_life_insurance: bool,
}

// ------------------------------------------------------------------ detection

/// Foreign institutions (form 3916), even with a French IBAN:
/// when in doubt, declaring costs nothing, forgetting costs €1,500 per account.
const FOREIGN_BANKS: &[&str] = &[
    "REVOLUT",
    "N26",
    "TRADE REPUBLIC",
    "DEGIRO",
    "INTERACTIVE BROKERS",
    "IBKR",
    "WISE",
    "TRANSFERWISE",
    "BUNQ",
    "PAYPAL",
    "SCALABLE",
    "ETORO",
    "FREEDOM24",
    "XTB",
    "VIVID",
    "LIGHTYEAR",
    "TRADING 212",
    "TRADING212",
    "CHASE",
    "UBS",
];

/// Foreign crypto platforms (form 3916-bis). A personal wallet
/// (Ledger, Metamask…) is not declared.
const FOREIGN_CRYPTO: &[&str] = &[
    "COINBASE",
    "BINANCE",
    "KRAKEN",
    "BITPANDA",
    "CRYPTO.COM",
    "CRYPTO COM",
    "BYBIT",
    "KUCOIN",
    "BITSTAMP",
    "OKX",
    "GEMINI",
    "BITVAVO",
    "BITGET",
    "NEXO",
    "YOUNG PLATFORM",
    "BITFINEX",
    "REVOLUT",
];

fn has_word(label: &str, words: &[&str]) -> bool {
    let l = format!(" {} ", normalize(label));
    words
        .iter()
        .any(|w| l.contains(&format!(" {w} ")) || (w.len() > 5 && l.contains(w)))
}

/// Account held by a foreign institution (3916).
pub fn is_foreign_bank(institution: &str, name: &str) -> bool {
    has_word(institution, FOREIGN_BANKS) || has_word(name, FOREIGN_BANKS)
}

/// Insurers outside France (mostly Luxembourg): their life-insurance and
/// capitalisation contracts go on form 3916 too.
const FOREIGN_INSURERS: &[&str] = &[
    "LUXEMBOURG",
    "LUX VIE",
    "LOMBARD INTERNATIONAL",
    "LA MONDIALE EUROPARTNER",
    "ONELIFE",
    "WEALINS",
    "VITIS LIFE",
    "UTMOST",
];

/// Account or contract to declare as held abroad: the person's answer when there is
/// one, otherwise a guess from the institution, the name and the currency.
pub fn held_abroad(account: &crate::model::Account, answer: Option<bool>) -> bool {
    answer.unwrap_or_else(|| {
        let (institution, name) = (&account.institution, &account.name);
        is_foreign_bank(institution, name)
            || is_foreign_currency(&account.currency)
            || (account.kind == crate::model::AccountKind::LifeInsurance
                && (has_word(institution, FOREIGN_INSURERS) || has_word(name, FOREIGN_INSURERS)))
    })
}

/// Fine per foreign crypto account left out (CGI art. 1736 X): doubled when those
/// accounts were worth more than €50,000 at any time of the year.
pub fn crypto_fine_per_account(peak_cents: Option<Cents>) -> Cents {
    if peak_cents.is_some_and(|v| v > 50_000_00) {
        1_500_00
    } else {
        750_00
    }
}

/// Account held in a currency other than the euro: strong hint of a foreign
/// account (form 3916), to declare when in doubt.
pub fn is_foreign_currency(currency: &str) -> bool {
    let c = currency.trim();
    !c.is_empty() && !c.eq_ignore_ascii_case("EUR")
}

/// Foreign crypto platform (3916-bis).
pub fn is_foreign_crypto(platform: &str) -> bool {
    has_word(platform, FOREIGN_CRYPTO)
}

/// Donations to an organisation helping people in difficulty (75%).
const AID_CHARITIES: &[&str] = &[
    "RESTOS DU COEUR",
    "RESTAURANTS DU COEUR",
    "SECOURS POPULAIRE",
    "SECOURS CATHOLIQUE",
    "ABBE PIERRE",
    "EMMAUS",
    "BANQUE ALIMENTAIRE",
    "BANQUES ALIMENTAIRES",
    "CROIX ROUGE",
    "ARMEE DU SALUT",
    "PETITS FRERES DES PAUVRES",
];

pub fn is_aid_charity(label: &str) -> bool {
    has_word(label, AID_CHARITIES)
}

/// Employing someone at home (cleaning, tutoring, in-home childcare).
const HOME_HELP: &[&str] = &[
    "CESU",
    "O2 CARE",
    "SHIVA",
    "AXEOO",
    "ADHAP",
    "ACADOMIA",
    "COMPLETUDE",
    "ANACOURS",
    "WECANDOO",
    "DOMIDOM",
    "ADMR",
    "GENERALE DES SERVICES",
    "APEF",
    "FAMILY SPHERE",
    "KANGOUROU KIDS",
    "YOOPIES",
];

pub fn is_home_help(label: &str) -> bool {
    has_word(label, HOME_HELP)
}

/// Out-of-home childcare: nursery, childminder (Pajemploi), daycare.
const CHILDCARE: &[&str] = &[
    "CRECHE",
    "MICRO CRECHE",
    "MICROCRECHE",
    "PAJEMPLOI",
    "PEOPLE AND BABY",
    "PEOPLE BABY",
    "BABILOU",
    "PETITS CHAPERONS",
    "ASSISTANTE MATERNELLE",
    "ASS MATERNELLE",
    "GARDERIE",
    "HALTE GARDERIE",
    "MULTI ACCUEIL",
];

pub fn is_childcare(label: &str) -> bool {
    has_word(label, CHILDCARE)
}

/// Union dues (66% tax credit): union names with no other common meaning,
/// matched as whole words.
const UNIONS: &[&str] = &[
    "CFDT",
    "CGT",
    "FORCE OUVRIERE",
    "UNSA",
    "CFE CGC",
    "CFTC",
    "SNES",
    "SNUIPP",
    "FSU",
    "SGEN",
    "COTISATION SYNDICALE",
    "COTIS SYNDICALE",
    "ADHESION SYNDICALE",
];

/// Union names that are also common words ("Autoroutes du Sud",
/// "épargne solidaire"): counted only together with a word mentioning a union.
const UNIONS_AMBIGUOUS: &[&str] = &["SUD", "SOLIDAIRES", "FO"];
const UNION_CONTEXT: &[&str] = &["SYNDICAT", "SYNDICALE", "SYNDICAL", "SYNDICAUX"];

/// Labels that are never union dues: tolls, condominium management
/// (syndic de copropriété), card or health-insurance fees…
const NOT_UNION: &[&str] = &[
    "AUTOROUTE",
    "PEAGE",
    "COPROPRIETE",
    "COPROPRIETAIRES",
    "COPRO",
    "SYNDIC",
    "CARTE",
    "MUTUELLE",
    "ASSURANCE",
    "BANQUE",
    "CREDIT",
    "CAISSE",
    "PACKAGE",
    "FRAIS",
];

fn any_word(l: &str, words: &[&str]) -> bool {
    words.iter().any(|w| matches_words(l, w))
}

pub fn is_union_dues(label: &str) -> bool {
    let l = format!(" {} ", normalize(label));
    if any_word(&l, NOT_UNION) {
        return false;
    }
    any_word(&l, UNIONS) || (any_word(&l, UNIONS_AMBIGUOUS) && any_word(&l, UNION_CONTEXT))
}

/// Categories that cannot be a donation, home help, childcare, maintenance
/// or union dues: a toll categorised as Transport is never counted,
/// whatever its label.
fn unrelated(cat: &OpCategory) -> bool {
    use ExpenseKind as E;
    match cat {
        OpCategory::Internal | OpCategory::Savings => true,
        OpCategory::Expense(k) => matches!(
            k,
            E::Transport
                | E::Groceries
                | E::Restaurants
                | E::Shopping
                | E::Energy
                | E::Telecom
                | E::Holidays
                | E::Leisure
                | E::Mortgage
                | E::ConsumerCredit
                | E::Taxes
                | E::Urssaf
        ),
        _ => false,
    }
}

/// Guide box in which to count a transaction of the year, based on its full
/// label, its direction and its category. A transaction corrected by the user
/// follows their choice (see `Correction`), not this function.
pub fn detect(label: &str, amount_cents: Cents, cat: &OpCategory) -> Option<Bucket> {
    if unrelated(cat) {
        return None;
    }
    if amount_cents > 0 {
        return is_alimony(label).then_some(Bucket::AlimonyReceived);
    }
    if amount_cents == 0 {
        return None;
    }
    if is_union_dues(label) {
        Some(Bucket::UnionDues)
    } else if is_alimony(label) {
        Some(Bucket::AlimonyPaid)
    } else if is_childcare(label) {
        Some(Bucket::Childcare)
    } else if is_home_help(label) {
        Some(Bucket::HomeHelp)
    } else if *cat == OpCategory::Expense(ExpenseKind::Donations) {
        Some(Bucket::Donations)
    } else {
        None
    }
}

/// Maintenance (pension alimentaire) paid or received.
pub fn is_alimony(label: &str) -> bool {
    let l = normalize(label);
    l.contains("PENSION ALIM") || l.contains("PENS ALIM") || l.contains("PENSION ALIMENTAIRE")
}

// ------------------------------------------------------------------ computations

/// Tax actually due with a different number of parts (child detached from the household).
fn net_tax_with_parts(e: &TaxEstimate, taxable: Cents, parts: f64, single_parent: bool) -> Cents {
    let h = tax::Household {
        parts: parts.max(e.household().base_parts()),
        couple: e.couple,
        single_parent,
        year: e.income_year,
        extra: e.extra,
    };
    let t = (tax::compute_effective(taxable.max(0), e.effective_rate_extra_cents, h).tax_cents
        - e.reductions_cents.max(0))
    .max(0);
    if t < per::RECOVERY_THRESHOLD_CENTS {
        0
    } else {
        t
    }
}

/// Extra tax if some income is added to taxable income.
fn extra_tax(e: &TaxEstimate, added: Cents) -> Cents {
    e.net_tax_at(e.taxable_cents + added.max(0)) - e.net_tax_at(e.taxable_cents)
}

/// Usable tax reduction: never more than the remaining tax (non-refundable).
fn usable_reduction(e: &TaxEstimate, reduction: Cents) -> Cents {
    reduction.clamp(0, e.net_tax_at(e.taxable_cents))
}

/// 10% allowance on a salary (annual taxable net).
fn pro_allowance(salaries: Cents, income_year: i32) -> Cents {
    tax::salary_allowance(salaries, income_year)
}

/// Kilometres per day (one way, 218 working days) in a 5 CV car whose
/// expenses equal an amount (current mileage allowance scale).
pub fn km_per_day_for(amount_cents: Cents) -> u32 {
    let a = amount_cents as f64 / 100.0;
    let yearly = if a <= 5_000.0 * 0.636 {
        a / 0.636
    } else {
        ((a - 1_395.0) / 0.357).min(20_000.0)
    };
    (yearly / 218.0 / 2.0).round().max(1.0) as u32
}

/// Home help expense cap (excluding first year and disability):
/// €12,000, plus €1,500 per dependent child and per declarant over 65
/// on 31 December, €15,000 at most.
pub fn home_help_cap(inp: &Inputs) -> Cents {
    let end = NaiveDate::from_ymd_opt(inp.year, 12, 31).expect("date");
    let kids = inp.children.iter().filter(|c| c.counted).count() as Cents;
    let seniors = inp
        .declarants
        .iter()
        .filter(|d| age_at(d.birth_date, end).is_some_and(|a| a >= 65))
        .count() as Cents;
    (HOME_HELP_BASE_CENTS + (kids + seniors) * HOME_HELP_STEP_CENTS).min(HOME_HELP_MAX_CENTS)
}

fn age_at(birth: Option<NaiveDate>, d: NaiveDate) -> Option<i32> {
    let b = birth?;
    let mut a = d.year() - b.year();
    if (d.month(), d.day()) < (b.month(), b.day()) {
        a -= 1;
    }
    Some(a)
}

fn euros(c: Cents) -> String {
    super::euros(c)
}

/// A declarant's box: the first for declarant 1, the second for declarant 2.
fn code(i: usize, d1: &str, d2: &str) -> String {
    if i == 0 { d1.into() } else { d2.into() }
}

/// Micro-business revenue box (2042 C PRO).
pub fn micro_case(regime: Regime, liberatoire: bool, declarant: usize) -> &'static str {
    let i = declarant.min(1);
    match (regime, liberatoire) {
        (Regime::MicroSales, false) => ["5KO", "5LO"][i],
        (Regime::MicroSales, true) => ["5TA", "5UA"][i],
        (Regime::MicroServices, false) => ["5KP", "5LP"][i],
        (Regime::MicroServices, true) => ["5TB", "5UB"][i],
        (_, false) => ["5HQ", "5IQ"][i],
        (_, true) => ["5TE", "5UE"][i],
    }
}

struct Builder<'a> {
    inp: &'a Inputs,
    items: Vec<Item>,
    /// Chained total: amounts deducted from the income, then reductions.
    deducted: Cents,
    reductions: Cents,
}

impl Builder<'_> {
    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        id: impl Into<String>,
        help: &'static str,
        group: Group,
        form: &'static str,
        title: impl Into<String>,
        detail: impl Into<String>,
        cases: Vec<Case>,
        gain: Option<Cents>,
        link: Option<Link>,
    ) {
        self.items.push(Item {
            id: id.into(),
            help,
            group,
            form,
            title: title.into(),
            action: String::new(),
            detail: detail.into(),
            cases,
            gain_cents: gain.filter(|g| *g > 0),
            gain_kind: None,
            social_gain_cents: 0,
            detaches_child: false,
            fine_cents: None,
            link,
            done: false,
            uncertain: false,
            ops: vec![],
        });
    }

    fn who(&self, i: usize) -> String {
        if self.inp.declarants.len() > 1 {
            self.inp.declarants[i].name.clone()
        } else {
            String::new()
        }
    }
}

fn case(code: impl Into<String>, who: impl Into<String>, amount: Option<Cents>) -> Case {
    Case {
        code: code.into(),
        who: who.into(),
        amount_cents: amount,
    }
}

/// What the whole return can save, in the order of the tax computation:
/// deductions lower the income, reductions only what is left of the tax, then
/// credits, refundable but limited by the global cap. Never the plain sum.
fn total_gain(b: &Builder, capped_credits: Cents) -> Cents {
    let gain = |it: &Item| it.gain_cents.unwrap_or(0);
    let known = b.items.iter().filter(|i| !i.uncertain);
    let (mut credits, mut separate, mut parts) = (0, 0, 0);
    for it in known {
        match it.help {
            "emploi_domicile" | "garde_enfant" | "syndicat" => credits += gain(it),
            // Flat-tax options: on investment income, outside the scale income.
            "option_bareme" | "crypto_3cn" => separate += gain(it),
            // Detaching an adult child changes the parts, not only the income.
            "enfant_majeur" if it.detaches_child => parts += gain(it),
            _ => {}
        }
    }
    let over_cap = (capped_credits - crate::rules::TAX_BREAKS_CAP).max(0);
    let credits = (credits - over_cap).max(0);
    let Some(e) = b.inp.estimate.as_ref() else {
        return credits;
    };
    let before = e.net_tax_at(e.taxable_cents);
    let after = e.net_tax_at((e.taxable_cents - b.deducted).max(0));
    let after = (after - parts - b.reductions).max(0);
    // Social contributions saved on rents (actual-cost regime) come on top.
    let social: Cents = b
        .items
        .iter()
        .filter(|i| i.help == "foncier_option_reel")
        .map(|i| i.social_gain_cents)
        .sum();
    (before - after) + social + credits + separate
}

/// Builds the guide.
pub fn guide(inp: &Inputs) -> Guide {
    let year = inp.year;
    let today = inp
        .today
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(year + 1, 1, 1).expect("date"));
    let end = NaiveDate::from_ymd_opt(year, 12, 31).expect("date");
    let partial_year = today <= end;
    let e = inp.estimate.as_ref();
    let mut b = Builder {
        inp,
        items: vec![],
        deducted: 0,
        reductions: 0,
    };
    // The screen header already says the year isn't over.
    let so_far = "";

    // --- Self-employed income (micro): nothing is prefilled.
    for (i, d) in inp.declarants.iter().enumerate() {
        for m in d.micro.iter().filter(|m| m.revenue_cents > 0) {
            let c = micro_case(m.regime, m.liberatoire, i);
            let flat_tax_note = if m.liberatoire {
                " Avec le versement libératoire, l'impôt est déjà payé à l'URSSAF, mais le chiffre d'affaires se déclare quand même : il compte pour le taux des autres revenus du foyer."
            } else {
                ""
            };
            b.push(
                format!("micro:{}:{}", d.person_id, c),
                "micro",
                Group::DontForget,
                "2042 C PRO",
                format!("Chiffre d'affaires de « {} »", m.activity),
                format!("{} HT encaissés en {year} d'après tes factures{so_far}. On déclare le chiffre d'affaires, pas le bénéfice : l'abattement est appliqué par les impôts.{flat_tax_note}", euros(m.revenue_cents)),
                vec![case(c, b.who(i), Some(m.revenue_cents))],
                None,
                Some(Link::Freelance),
            );
        }
        if d.real_regime {
            b.push(
                format!("reel:{}", d.person_id),
                "reel",
                Group::DontForget,
                "2042 C PRO",
                "Bénéfice de ton activité au réel",
                "Au réel, le bénéfice vient de ta déclaration professionnelle (2031 ou 2035), souvent faite par ton comptable : reporte-le sur la 2042 C PRO.",
                vec![],
                None,
                Some(Link::Freelance),
            );
        }
    }

    // --- PER: the deduction only exists if you declare it.
    let per_payers: Vec<(usize, &Declarant)> = inp
        .declarants
        .iter()
        .enumerate()
        .filter(|(_, d)| d.per_paid_cents > 0)
        .collect();
    if !per_payers.is_empty() {
        // Deductible contributions: capped (ceiling from the notice if known, otherwise
        // each person's estimated ceiling, shared between spouses); nothing after 70.
        let young: Vec<&(usize, &Declarant)> = per_payers
            .iter()
            .filter(|(_, d)| !d.per_too_old && !d.per_turns_70)
            .collect();
        let paid: Cents = young.iter().map(|(_, d)| d.per_paid_cents).sum();
        let ceilings: Option<Cents> = inp.declarants.iter().map(|d| d.per_ceiling_cents).sum();
        let room =
            e.and_then(|e| e.per_room_for(year))
                .or(if inp.cohabiting { None } else { ceilings });
        let deductible = if inp.cohabiting {
            young
                .iter()
                .map(|(_, d)| {
                    d.per_ceiling_cents
                        .map_or(d.per_paid_cents, |c| d.per_paid_cents.min(c))
                })
                .sum()
        } else {
            room.map_or(paid, |r| paid.min(r))
        };
        let gain = e.map(|e| e.saving(deductible));
        b.deducted += deductible;
        let cases = per_payers
            .iter()
            .filter(|(_, d)| !d.per_too_old)
            .map(|(i, d)| {
                case(
                    code(*i, "6NS", "6NT"),
                    b.who(*i),
                    (!d.per_turns_70).then_some(d.per_paid_cents),
                )
            })
            .collect();
        let mut detail = format!(
            "{} versés sur ton PER en {year}{so_far}. Ce n'est pas toujours prérempli : sans cette case, pas de déduction. Au-delà de ton plafond (voir ton avis), l'excédent n'est pas déduit.",
            euros(per_payers.iter().map(|(_, d)| d.per_paid_cents).sum())
        );
        let old: Vec<&str> = per_payers
            .iter()
            .filter(|(_, d)| d.per_too_old)
            .map(|(_, d)| d.name.as_str())
            .collect();
        if !old.is_empty() {
            detail.push_str(&format!(" Versements faits à partir de 70 ans ({}) : plus déductibles depuis 2026. En échange, ils ne seront pas imposés à la sortie, seuls leurs gains le seront.", old.join(", ")));
        }
        for (_, d) in per_payers.iter().filter(|(_, d)| d.per_turns_70) {
            detail.push_str(&format!(" {} a eu 70 ans en {year} : seuls les versements faits avant son anniversaire sont déductibles, reporte-les d'après l'attestation de l'assureur.", d.name));
        }
        b.push(
            "per",
            "per",
            Group::Save,
            "2042",
            "Versements sur ton PER",
            detail,
            cases,
            gain,
            Some(Link::Plan),
        );
        // Pooling: one spouse exceeds their ceiling, the other has headroom.
        if inp.declarants.len() == 2 && !inp.cohabiting {
            let over = inp
                .declarants
                .iter()
                .any(|d| d.per_ceiling_cents.is_some_and(|c| d.per_paid_cents > c));
            let room = inp
                .declarants
                .iter()
                .any(|d| d.per_ceiling_cents.is_some_and(|c| d.per_paid_cents < c));
            if over && room {
                b.push(
                    "per_mutualisation",
                    "per_mutualisation",
                    Group::Save,
                    "2042",
                    "Partager vos plafonds PER",
                    "L'un de vous a versé plus que son plafond, l'autre a de la marge : cochez la case 6QR pour que l'excédent reste déductible. Vérifie les plafonds sur votre avis d'impôt.",
                    vec![case("6QR", "", None)],
                    None,
                    Some(Link::TaxNotice),
                );
            }
        }
    }

    // --- Maintenance paid.
    if inp.alimony.total_cents > 0 {
        // Only adult children outside the tax household: capped per child (F2).
        let paid = inp.alimony.total_cents;
        let adult =
            |c: &&Child| !c.counted && age_at(c.birth_date, end).is_some_and(|a| a >= 18);
        let adults = inp.children.iter().filter(adult).count() as Cents;
        let minor_elsewhere = inp.children.iter().any(|c| {
            !c.in_household && age_at(c.birth_date, end).is_some_and(|a| a < 18)
        });
        let deductible = if adults > 0 && !minor_elsewhere {
            paid.min(adults * crate::rules::income_tax(year).adult_child_cents)
        } else {
            paid
        };
        b.deducted += deductible;
        b.push(
            "pension_alimentaire",
            "pension_alimentaire",
            Group::DontForget,
            "2042",
            "Pension alimentaire versée",
            format!(
                "{} de virements « pension alimentaire » repérés en {year}{so_far}. Pour un enfant majeur : case 6EL (au plus {} par enfant). Pour un enfant mineur ou un ex-conjoint : case 6GU. Pas de déduction pour un enfant rattaché à ta déclaration ni en résidence alternée. Garde les justificatifs.",
                euros(inp.alimony.total_cents),
                euros(crate::rules::income_tax(year).adult_child_cents)
            ),
            vec![case("6EL / 6GU", "", Some(inp.alimony.total_cents))],
            e.map(|e| e.saving(deductible)),
            Some(Link::Operations),
        );
    }

    // --- Adult children: attach to the household or deduct maintenance.
    let lodging = crate::rules::income_tax(year).adult_child_lodging_cents;
    // Finance act for 2027, art. 159 (F3085): no housing benefit for a student
    // over 20 attached to (or supported by) a well-off household.
    let benefit_note = |age: i32| {
        let well_off = e.is_some_and(|e| {
            e.taxable_cents as f64 / e.parts.max(1.0) > STUDENT_BENEFIT_INCOME_CENTS as f64
        });
        if year >= 2026 && age >= 20 && well_off {
            format!(
                " S'il est étudiant et touche une aide au logement, il la perdrait dans les deux cas à partir de septembre 2027 (revenu de référence au-dessus de {} par part, décret attendu).",
                euros(STUDENT_BENEFIT_INCOME_CENTS)
            )
        } else {
            String::new()
        }
    };
    for c in &inp.children {
        let Some(age) = age_at(c.birth_date, end) else {
            continue;
        };
        if !(18..=25).contains(&age) {
            continue;
        }
        if c.counted && c.in_household {
            // Attached: compare with detaching + flat lodging amount.
            if let Some(e) = e {
                let kids_counted = inp.children.iter().filter(|k| k.counted).count();
                let mut delta = if kids_counted > 2 { 1.0 } else { 0.5 };
                // Single parent for whom this was the last dependent child: box T goes away too.
                let still_single_parent = e.single_parent && kids_counted > 1;
                if e.single_parent && !still_single_parent {
                    delta += 0.5;
                }
                let deduction = lodging;
                let now = e.net_tax_at(e.taxable_cents);
                let alt = net_tax_with_parts(
                    e,
                    e.taxable_cents - deduction,
                    e.parts - delta,
                    still_single_parent,
                );
                let gain = now - alt;
                if gain > 50_00 {
                    b.push(
                        format!("enfant_majeur:{}", c.person_id),
                        "enfant_majeur",
                        Group::Save,
                        "2042",
                        format!("{} : déduire une pension plutôt que le rattacher", c.name),
                        format!(
                            "{} a {age} ans. Le rattacher te donne une demi-part ; ne pas le rattacher et déduire {} ({}, montant des revenus {year}) ferait baisser ton impôt d'environ {}. Il déclare alors cette somme : à comparer avec ses revenus, souvent trop faibles pour être imposés chez un étudiant.{}",
                            c.name,
                            euros(deduction),
                            "forfait pour un enfant logé et nourri chez toi toute l'année, sans justificatif",
                            euros(gain),
                            benefit_note(age)
                        ),
                        vec![case("6EL", c.name.clone(), Some(deduction))],
                        Some(gain),
                        Some(Link::Family),
                    );
                    b.items.last_mut().expect("pushed").detaches_child = true;
                }
            }
        } else if c.in_household && age >= 21 {
            b.deducted += lodging;
            b.push(
                format!("enfant_majeur:{}", c.person_id),
                "enfant_majeur",
                Group::Save,
                "2042",
                format!("{} : pension pour un enfant majeur", c.name),
                format!(
                    "{} a {age} ans et vit chez toi : tu peux déduire {} de forfait (logement et nourriture, montant des revenus {year}), sans justificatif, s'il n'est pas rattaché à ta déclaration et n'a pas de ressources suffisantes ; au prorata des mois s'il n'a vécu chez toi qu'une partie de l'année, le double s'il est marié ou pacsé. Étudiant de moins de 25 ans, il peut aussi demander à être rattaché.{}",
                    c.name,
                    euros(lodging),
                    benefit_note(age)
                ),
                vec![case("6EL", c.name.clone(), Some(lodging))],
                e.map(|e| e.saving(lodging)),
                Some(Link::Family),
            );
        }
    }

    // --- School fees (reduction): dependent children by age. Abolished by the
    // finance act for 2027, from 2026 income (F9).
    let mut school: Vec<Case> = vec![];
    let mut school_total = 0;
    for c in inp.children.iter().filter(|c| c.counted && year <= 2025) {
        let Some(age) = age_at(c.birth_date, end) else {
            continue;
        };
        let (code, amount) = match age {
            11..=14 => ("7EA", 61_00),
            15..=17 => ("7EC", 153_00),
            18..=25 => ("7EF", 183_00),
            _ => continue,
        };
        school_total += amount;
        school.push(case(code, c.name.clone(), None));
    }
    if !school.is_empty() {
        b.reductions += school_total;
        b.push(
            "scolarite",
            "scolarite",
            Group::Save,
            "2042 RICI",
            "Frais de scolarité de tes enfants",
            format!(
                "D'après leur âge, tes enfants sont sans doute au collège, au lycée ou dans le supérieur : {} de réduction en tout. Chaque case attend un nombre d'enfants, pas un montant. Vérifie le niveau de chacun au 31 décembre {year}. La loi de finances 2027 supprime cette réduction pour la suite.",
                euros(school_total)
            ),
            school,
            e.map(|e| usable_reduction(e, school_total)),
            Some(Link::Family),
        );
    } else if year == 2026
        && inp.children.iter().any(|c| {
            c.counted && age_at(c.birth_date, end).is_some_and(|a| (11..=25).contains(&a))
        })
    {
        // F9 says the reduction is gone but not from which income year, and the
        // 2027 forms are not out: said on screen, no saving counted.
        b.push(
            "scolarite_fin",
            "scolarite",
            Group::Save,
            "2042 RICI",
            "Frais de scolarité : réduction supprimée, à confirmer",
            "La loi de finances 2027 supprime la réduction pour les enfants au collège, au lycée ou dans le supérieur. Thunes ne la compte plus dès les revenus 2026 ; l'année exacte reste à confirmer. Si ta déclaration propose encore les cases 7EA, 7EC ou 7EF, remplis-les.",
            vec![],
            None,
            Some(Link::Family),
        );
        b.items.last_mut().expect("pushed").uncertain = true;
    }

    // Home help and childcare share the global cap on tax breaks (F31179).
    let mut credits = 0;
    if inp.home_help.total_cents > 0 {
        let cap = home_help_cap(inp);
        let credit = inp.home_help.total_cents.min(cap) / 2;
        credits += credit;
        b.push(
            "emploi_domicile",
            "emploi_domicile",
            Group::Save,
            "2042 RICI",
            "Emploi à domicile (ménage, soutien scolaire, garde)",
            if inp.home_help_advance {
                format!(
                    "{} prélevés en {year}{so_far} ({}). Avec l'avance immédiate, tu n'as payé que la moitié et le crédit est déjà touché : ne corrige pas le montant prérempli en 7DB, il contient le total, et l'avance est déduite à part.",
                    euros(inp.home_help.total_cents),
                    inp.home_help.labels.join(", ")
                )
            } else {
                format!(
                    "Au moins {} repérés en {year}{so_far} ({}). Crédit d'impôt de 50 % des dépenses retenues dans la limite de {}, remboursé même si tu ne paies pas d'impôt. Reporte le total de l'attestation fiscale (salaires et cotisations), moins les aides (CESU préfinancé, APA), puis détaille-le par type de service (ménage, jardinage, soutien scolaire…) comme le demande l'annexe. Premier emploi direct d'un salarié cette année : coche aussi 7DQ, la limite monte de 3 000 €.",
                    euros(inp.home_help.total_cents),
                    inp.home_help.labels.join(", "),
                    euros(cap)
                )
            },
            vec![case("7DB", "", None)],
            (!inp.home_help_advance).then_some(credit),
            Some(Link::Operations),
        );
    }

    // --- Out-of-home childcare for a child under 6 (tax credit).
    let jan1 = NaiveDate::from_ymd_opt(year, 1, 1).expect("date");
    let _ = jan1;
    let young: Vec<&Child> = inp
        .children
        .iter()
        .filter(|c| c.in_household && c.birth_date.is_some_and(|d| d.year() >= year - 6))
        .collect();
    if inp.childcare.total_cents > 0 && !young.is_empty() {
        let cap = CHILDCARE_CAP_CENTS * young.len() as Cents;
        let base = inp.childcare.total_cents.min(cap);
        credits += base / 2;
        let codes = ["7GA", "7GB", "7GC"];
        let cases = young
            .iter()
            .take(3)
            .enumerate()
            .map(|(i, c)| case(codes[i], c.name.clone(), None))
            .collect();
        b.push(
            "garde_enfant",
            "garde_enfant",
            Group::Save,
            "2042 RICI",
            "Crèche ou assistante maternelle",
            format!(
                "{} payés en {year}{so_far} ({}), pour un enfant né en {} ou après. Crédit de 50 % des frais retenus dans la limite de {} par enfant (hors repas), remboursé même sans impôt. Une case par enfant, d'après l'attestation de la crèche ou de Pajemploi, moins le complément de libre choix (CMG) de la CAF. En garde alternée : cases 7GE à 7GG. Une nounou à domicile relève plutôt de l'emploi à domicile.",
                euros(inp.childcare.total_cents),
                inp.childcare.labels.join(", "),
                year - 6,
                euros(CHILDCARE_CAP_CENTS)
            ),
            cases,
            Some(base / 2),
            Some(Link::Operations),
        );
    }

    if credits > crate::rules::TAX_BREAKS_CAP
        && let Some(it) = b.items.iter_mut().rev().find(|i| {
            matches!(i.help, "emploi_domicile" | "garde_enfant")
        })
    {
        it.detail.push_str(&format!(
            " Emploi à domicile et garde d'enfants ne peuvent pas dépasser {} d'avantage à eux deux : le total en tient compte.",
            euros(crate::rules::TAX_BREAKS_CAP)
        ));
    }

    // --- Donations (reduction).
    if inp.donations.total_cents > 0 {
        let aid = inp.aid_donations_cents.clamp(0, inp.donations.total_cents);
        let aid75 = aid.min(AID_DONATION_CAP_CENTS);
        let rest = inp.donations.total_cents - aid75;
        let rest_cap = e.map_or(Cents::MAX, |e| e.taxable_cents / 5);
        let reduction = (aid75 as f64 * 0.75 + rest.min(rest_cap) as f64 * 0.66).round() as Cents;
        b.reductions += reduction;
        let mut cases = vec![];
        if aid75 > 0 {
            cases.push(case("7UD", "", Some(aid75)));
        }
        if rest > 0 {
            cases.push(case("7UF", "", Some(rest)));
        }
        b.push(
            "dons",
            "dons",
            Group::Save,
            "2042 RICI",
            "Dons aux associations",
            format!(
                "{} de dons repérés en {year}{so_far} ({}). Réduction de 66 % (75 % jusqu'à {} pour l'aide aux personnes en difficulté), dans la limite de ton impôt : elle n'est pas remboursée. Au-delà de 20 % de ton revenu imposable, l'excédent est reporté sur 5 ans. Garde les reçus fiscaux.",
                euros(inp.donations.total_cents),
                inp.donations.labels.join(", "),
                euros(AID_DONATION_CAP_CENTS)
            ),
            cases,
            e.map(|e| usable_reduction(e, reduction)),
            Some(Link::Operations),
        );
    }

    // --- Rents (unfurnished letting).
    if inp.rents_cents > 0 {
        let rents = inp.rents_cents;
        let charges: Cents = inp
            .rentals
            .iter()
            .map(|r| r.interest_cents + r.insurance_cents + 20_00)
            .sum();
        let source = if inp.rents_from_budget {
            "d'après ton budget"
        } else {
            "encaissés d'après tes relevés"
        };
        if rents > MICRO_FONCIER_CAP_CENTS {
            b.push(
                "foncier_reel",
                "foncier_reel",
                Group::DontForget,
                "2044",
                "Loyers : régime réel obligatoire",
                format!(
                    "{} de loyers {source} en {year}{so_far} : au-delà de 15 000 €, la déclaration 2044 est obligatoire. Tu y déduis les intérêts d'emprunt ({} connus), l'assurance, la taxe foncière, les travaux et les frais de gestion. Location vide seulement : en meublé, c'est la 2042 C PRO.",
                    euros(rents),
                    euros(inp.rentals.iter().map(|r| r.interest_cents + r.insurance_cents).sum())
                ),
                vec![case("2044 ligne 211", "", Some(rents)), case("4BA", "", None)],
                None,
                Some(Link::Realty),
            );
        } else {
            let micro_taxable = (rents as f64 * 0.7).round() as Cents;
            let real_taxable = (rents - charges).max(0);
            let diff = micro_taxable - real_taxable;
            b.push(
                "foncier_micro",
                "foncier_micro",
                Group::DontForget,
                "2042",
                "Loyers de ta location",
                format!("{} de loyers {source} en {year}{so_far}. Retire les provisions pour charges payées par le locataire si elles sont comprises. Au micro-foncier, 30 % sont retirés d'office pour les frais. Location vide seulement : un logement loué meublé se déclare sur la 2042 C PRO, rubrique des locations meublées non professionnelles.", euros(rents)),
                vec![case("4BE", "", Some(rents))],
                None,
                Some(Link::Passive),
            );
            if diff > 0 && charges as f64 > rents as f64 * 0.3 {
                let interest: Cents = inp
                    .rentals
                    .iter()
                    .map(|r| r.interest_cents + r.insurance_cents)
                    .sum();
                // Loss: the gain below only counts the tax avoided this year.
                let deficit = if charges > rents {
                    format!(
                        " Tes charges dépassent même tes loyers de {} : la part due à l'emprunt ({}) se déduit de tes loyers des 10 années suivantes ; celle due aux autres charges se déduit de tes autres revenus, jusqu'à 10 700 € par an.",
                        euros(charges - rents),
                        euros((interest - rents).max(0))
                    )
                } else {
                    String::new()
                };
                b.deducted += diff;
                let gain =
                    e.map(|e| e.saving(diff) + (diff as f64 * LAND_SOCIAL_RATE).round() as Cents);
                b.push(
                    "foncier_option_reel",
                    "foncier_option_reel",
                    Group::Save,
                    "2044",
                    "Loyers : le régime réel serait plus intéressant",
                    format!(
                        "Tes intérêts et ton assurance d'emprunt, plus le forfait de 20 € de frais de gestion ({}), dépassent déjà les 30 % du micro-foncier ({}). Au réel (déclaration 2044), tu ajoutes aussi la taxe foncière et les travaux.{deficit} Attention : ce choix t'engage pour 3 ans.",
                        euros(charges),
                        euros(rents - micro_taxable)
                    ),
                    vec![case("2044", "", None)],
                    gain,
                    Some(Link::Realty),
                );
                b.items.last_mut().expect("pushed").social_gain_cents =
                    (diff as f64 * LAND_SOCIAL_RATE).round() as Cents;
            }
        }
    }

    // --- Dividends and coupons.
    let dividends = inp.dividends_fr_cents + inp.dividends_foreign_cents;
    if inp.dividends_foreign_cents > 0 {
        b.push(
            "dividendes_etranger",
            "dividendes_etranger",
            Group::DontForget,
            "2042",
            "Dividendes d'un courtier étranger",
            format!(
                "{} de dividendes et coupons bruts en {year}{so_far} sur un compte-titres étranger : rien n'est prérempli. Reporte le brut en 2DC (dividendes) ou en 2TR (intérêts, coupons). Mets en 2CK seulement l'acompte de 12,8 % que tu as payé toi-même (formulaire 2778-DIV). L'impôt retenu à l'étranger se récupère en crédit d'impôt (formulaire 2047, puis case 2AB).",
                euros(inp.dividends_foreign_cents)
            ),
            vec![case("2DC", "", Some(inp.dividends_foreign_cents)), case("2AB", "", None)],
            None,
            Some(Link::Accounts),
        );
    }
    if inp.dividends_fr_cents > 0 {
        b.push(
            "dividendes",
            "dividendes",
            Group::Check,
            "2042",
            "Dividendes de ton compte-titres",
            format!("{} bruts en {year}{so_far}. Ta banque les déclare (imprimé fiscal unique, en février) : vérifie le prérempli en 2DC et 2CK.", euros(inp.dividends_fr_cents)),
            vec![case("2DC", "", Some(inp.dividends_fr_cents)), case("2CK", "", None)],
            None,
            Some(Link::Passive),
        );
    }
    if dividends > 0
        && let Some(e) = e
    {
        // Opting for the progressive scale: 40% allowance and 6.8 % of CSG
        // deductible from the year's income (F2329), vs 12.8% flat tax.
        let flat = (dividends as f64 * PFU_IR_RATE).round() as Cents;
        let scale_tax = extra_tax(e, (dividends as f64 * (0.6 - DEDUCTIBLE_CSG_RATE)).round() as Cents);
        let gain = flat - scale_tax;
        if gain > 20_00 {
            b.push(
                    "option_bareme",
                    "option_bareme",
                    Group::Save,
                    "2042",
                    "Option pour le barème sur tes dividendes",
                    format!(
                        "Avec ta tranche, tes dividendes seraient moins imposés au barème (abattement de 40 %, 6,8 % de CSG déductible) qu'à la flat tax de 12,8 % : environ {} d'impôt au lieu de {}. Calcul fait sur les seuls dividendes : l'option vaut pour tous les revenus de placement du foyer de l'année (intérêts, coupons et plus-values compris, cryptos à part), et elle relève ton revenu fiscal de référence. Vérifie avec le simulateur des impôts avant de cocher. Pour les revenus 2027 et suivants, tu pourras y renoncer par réclamation.",
                        euros(scale_tax),
                        euros(flat)
                    ),
                    vec![case("2OP", "", None)],
                    Some(gain),
                    Some(Link::Passive),
                );
        }
    }

    // --- Crypto.
    if let Some(c) = inp.crypto.as_ref().filter(|c| c.disposals > 0) {
        let mut cases = vec![];
        if c.gain_cents > 0 {
            cases.push(case("3AN", "", Some(c.gain_cents)));
        }
        if c.loss_cents > 0 {
            cases.push(case("3BN", "", Some(c.loss_cents)));
        }
        let detail = if c.exempt {
            format!(
                "{} vente(s) contre des euros en {year}, pour 305 € ou moins en tout pour le foyer : pas d'impôt. Le formulaire 2086 se joint quand même à la déclaration, même sous ce seuil.",
                c.disposals
            )
        } else {
            format!(
                "{} vente(s) contre des euros en {year}{so_far}. Thunes a préparé chaque ligne du formulaire 2086 ; reporte le total en 3AN (gain) ou 3BN (perte).",
                c.disposals
            )
        };
        b.push(
            "crypto_2086",
            "crypto_2086",
            Group::DontForget,
            "2086",
            "Ventes de cryptos",
            detail,
            cases,
            None,
            Some(Link::CryptoTax),
        );
        if c.gain_cents > 0
            && !c.exempt
            && let Some(e) = e
        {
            let flat = (c.gain_cents as f64 * PFU_IR_RATE).round() as Cents;
            let gain = flat - extra_tax(e, c.gain_cents);
            if gain > 20_00 {
                b.push(
                        "crypto_3cn",
                        "crypto_3cn",
                        Group::Save,
                        "2042 C",
                        "Option pour le barème sur tes cryptos",
                        "Avec ta tranche, ta plus-value crypto serait moins imposée au barème qu'à 12,8 %. Cette option, à part de celle des dividendes, se coche en case 3CN. Elle vaut pour toutes les ventes de cryptos du foyer de l'année et ne peut plus être retirée une fois la déclaration faite.",
                        vec![case("3CN", "", None)],
                        Some(gain),
                        Some(Link::CryptoTax),
                    );
            }
        }
    }
    if !inp.crypto_platforms.is_empty() {
        let n = inp.crypto_platforms.len() as Cents;
        let fine = crypto_fine_per_account(inp.crypto_foreign_peak_cents);
        let amount = if fine > 750_00 {
            "1 500 € par compte, car tes comptes crypto à l'étranger ont dépassé 50 000 € dans l'année"
        } else {
            "750 € par compte (1 500 € si l'ensemble a dépassé 50 000 € dans l'année)"
        };
        b.push(
            "crypto_3916bis",
            "crypto_3916bis",
            Group::DontForget,
            "3916-bis",
            "Comptes crypto à l'étranger",
            format!(
                "Un formulaire 3916-bis par plateforme ({}), même sans vente et même vide, et la case 8UU cochée. L'oubli coûte {amount}.",
                inp.crypto_platforms.join(", ")
            ),
            vec![case("8UU", "", None)],
            None,
            Some(Link::CryptoTax),
        );
        if let Some(last) = b.items.last_mut() {
            last.fine_cents = Some(fine * n);
        }
    }

    // --- Foreign bank accounts.
    if !inp.foreign_accounts.is_empty() {
        let names: Vec<String> = inp
            .foreign_accounts
            .iter()
            .map(|a| {
                if a.institution.is_empty() {
                    a.name.clone()
                } else {
                    a.institution.clone()
                }
            })
            .collect();
        let mut uniq = names.clone();
        uniq.sort();
        uniq.dedup();
        b.push(
            "comptes_etranger",
            "comptes_etranger",
            Group::DontForget,
            "3916",
            "Comptes et contrats à l'étranger",
            format!(
                "{} : un formulaire 3916 par compte ou contrat d'assurance vie ouvert, utilisé ou fermé en {year}, même à zéro, et la case 8UU cochée. Avec un IBAN français, le compte est peut-être tenu par une succursale en France : vérifie ton contrat. En cas de doute, le déclarer ne coûte rien, l'oubli coûte 1 500 € par compte. Leurs intérêts et dividendes ne sont pas préremplis.",
                uniq.join(", ")
            ),
            vec![case("8UU", "", None)],
            None,
            Some(Link::Accounts),
        );
        if let Some(last) = b.items.last_mut() {
            last.fine_cents = Some(1_500_00 * inp.foreign_accounts.len() as Cents);
        }
    }

    // --- Maintenance received: taxable, not prefilled.
    if inp.alimony_received.total_cents > 0 {
        b.push(
            "pension_recue",
            "pension_recue",
            Group::DontForget,
            "2042",
            "Pension alimentaire reçue",
            format!(
                "{} de virements « pension alimentaire » reçus en {year}{so_far}. Elle est imposable chez celui qui la reçoit (sauf pension pour un enfant mineur reçue au nom de l'enfant, à déclarer avec lui) et n'est pas préremplie.",
                euros(inp.alimony_received.total_cents)
            ),
            vec![case("1AO", b.who(0), Some(inp.alimony_received.total_cents))],
            None,
            Some(Link::Operations),
        );
    }

    // --- Interest on foreign accounts.
    if inp.foreign_interest_cents > 0 {
        b.push(
            "interets_etranger",
            "interets_etranger",
            Group::DontForget,
            "2042",
            "Intérêts d'un compte à l'étranger",
            format!(
                "{} d'intérêts crédités en {year}{so_far} sur un compte étranger : rien n'est prérempli. Reporte-les en 2TR, et l'acompte de 12,8 % en 2CK seulement si tu l'as payé toi-même (formulaire 2778).",
                euros(inp.foreign_interest_cents)
            ),
            vec![case("2TR", "", Some(inp.foreign_interest_cents))],
            None,
            Some(Link::Accounts),
        );
    }

    // --- Capital gains on a foreign securities account.
    if inp.foreign_sales > 0 {
        let (text, cases) = match inp.foreign_gain_cents {
            Some(g) => (
                format!(
                    "{} vente(s) de titres en {year} sur un compte-titres étranger : la plus ou moins-value n'est pas préremplie. Thunes la calcule au prix moyen pondéré d'achat, frais compris : {}. Reporte-la sur le formulaire 2074, puis en {}.",
                    inp.foreign_sales,
                    if g >= 0 { "gain" } else { "perte" },
                    if g >= 0 { "3VG" } else { "3VH" }
                ),
                vec![case(if g >= 0 { "3VG" } else { "3VH" }, "", Some(g.abs()))],
            ),
            None => (
                format!(
                    "{} vente(s) de titres en {year} sur un compte-titres étranger : la plus ou moins-value n'est pas préremplie. Thunes ne connaît pas tous les achats : importe les avis d'opéré pour qu'il la calcule, ou calcule-la au prix moyen pondéré d'achat (formulaire 2074) et reporte-la en 3VG (gain) ou 3VH (perte).",
                    inp.foreign_sales
                ),
                vec![case("3VG / 3VH", "", None)],
            ),
        };
        let text = if inp.foreign_gain_cents.is_some() && !inp.foreign_gain_shared.is_empty() {
            format!(
                "{text} À vérifier : {} figure aussi sur un autre de tes comptes-titres. Thunes calcule un prix moyen par compte ; calculé sur tous tes comptes, le résultat peut être différent.",
                inp.foreign_gain_shared.join(", ")
            )
        } else {
            text
        };
        b.push(
            "plus_values_etranger",
            "plus_values_etranger",
            Group::DontForget,
            "2042",
            "Ventes sur un compte-titres étranger",
            text,
            cases,
            None,
            Some(Link::Accounts),
        );
    }

    // --- Union dues (credit, not combinable with actual expenses).
    if inp.union_dues.total_cents > 0 {
        // The limit is 1 % of the member's own salary. Who paid is unknown when
        // both spouses work: the higher salary, and both boxes.
        let paid: Vec<(usize, Cents)> = inp
            .declarants
            .iter()
            .enumerate()
            .filter_map(|(i, d)| Some((i, d.salaries_cents.filter(|s| *s > 0)?)))
            .collect();
        let base = match paid.iter().map(|(_, s)| *s).max() {
            Some(s) => inp.union_dues.total_cents.min(s / 100),
            None => inp.union_dues.total_cents,
        };
        let cases = match paid.as_slice() {
            [(i, _)] => vec![case(
                code(*i, "7AC", "7AE"),
                b.who(*i),
                Some(inp.union_dues.total_cents),
            )],
            _ if inp.declarants.len() > 1 => {
                vec![case("7AC / 7AE", "", Some(inp.union_dues.total_cents))]
            }
            _ => vec![case("7AC", b.who(0), Some(inp.union_dues.total_cents))],
        };
        b.push(
            "syndicat",
            "syndicat",
            Group::Save,
            "2042 RICI",
            "Cotisations syndicales",
            format!(
                "{} de cotisations repérées en {year}{so_far} ({}). Crédit d'impôt de 66 %, dans la limite de 1 % du salaire ou de la pension de l'adhérent, remboursé même sans impôt. Case 7AC pour le déclarant 1, 7AE pour le déclarant 2. Pas cumulable avec les frais réels.",
                euros(inp.union_dues.total_cents),
                inp.union_dues.labels.join(", ")
            ),
            cases,
            Some((base as f64 * 0.66).round() as Cents),
            Some(Link::Operations),
        );
    }

    // --- Actual expenses: to compare with the 10% allowance.
    for (i, d) in inp.declarants.iter().enumerate() {
        let Some(s) = d.salaries_cents.filter(|s| *s > 0) else {
            continue;
        };
        let annual = if d.payslip_months > 0 && d.payslip_months < 12 {
            s * 12 / d.payslip_months as Cents
        } else {
            s
        };
        let allowance = pro_allowance(annual, inp.year);
        let km = km_per_day_for(allowance);
        b.push(
            format!("frais_reels:{}", d.person_id),
            "frais_reels",
            Group::Consider,
            "2042",
            if inp.declarants.len() > 1 { format!("{} fait plus de {km} km pour aller travailler ?", d.name) } else { format!("Tu fais plus de {km} km pour aller travailler ?") },
            format!(
                "Les impôts retirent d'office {} de frais (10 % du salaire). Les frais réels ne gagnent que s'ils dépassent ce montant : avec les seuls trajets en voiture de 5 CV, il faut environ {} km aller par jour (218 jours). Les repas pris hors de chez toi, la double résidence ou un déménagement pour un nouvel emploi s'y ajoutent. Sinon, ne fais rien.{}",
                euros(allowance),
                km,
                if km > 40 { " Au-delà de 40 km aller, il faut justifier la distance." } else { "" }
            ),
            vec![case(code(i, "1AK", "1BK"), b.who(i), None)],
            None,
            None,
        );
    }

    // --- Prefilled, to check.
    for (i, d) in inp.declarants.iter().enumerate() {
        let Some(s) = d.salaries_cents.filter(|s| *s > 0) else {
            continue;
        };
        let complete = d.payslip_months >= 12;
        b.push(
            format!("salaires:{}", d.person_id),
            "salaires",
            Group::Check,
            "2042",
            if inp.declarants.len() > 1 { format!("Salaires de {}", d.name) } else { "Tes salaires".into() },
            if complete {
                format!("Tes bulletins {year} donnent {} de net imposable : le montant prérempli doit être le même, à quelques euros près.", euros(s))
            } else {
                format!("{} de net imposable sur {} mois de bulletins {year}. Le cumul figure sur le bulletin de décembre : compare-le au prérempli.", euros(s), d.payslip_months)
            },
            vec![case(code(i, "1AJ", "1BJ"), b.who(i), complete.then_some(s))],
            None,
            Some(Link::Payslips),
        );
    }
    for (i, d) in inp.declarants.iter().enumerate().filter(|(_, d)| d.pension) {
        b.push(
            format!("pensions:{}", d.person_id),
            "pensions",
            Group::Check,
            "2042",
            if inp.declarants.len() > 1 { format!("Retraite de {}", d.name) } else { "Ta retraite".into() },
            "Les caisses déclarent ta pension : compare avec leur relevé fiscal annuel (envoyé en février), retraites complémentaires et pensions étrangères comprises.",
            vec![case(code(i, "1AS", "1BS"), b.who(i), None)],
            None,
            Some(Link::Retirement),
        );
    }
    if inp.single_parent {
        b.push(
            "case_t",
            "case_t",
            Group::Check,
            "2042",
            "Parent isolé : case T",
            "Tu vis seul(e) avec tes enfants : la case T donne une demi-part de plus. Elle est interdite en concubinage.",
            vec![case("T", "", None)],
            None,
            Some(Link::Family),
        );
    }
    if inp.cohabiting {
        b.push(
            "concubins",
            "concubins",
            Group::Check,
            "2042",
            "En concubinage : deux déclarations",
            "Chacun déclare ses revenus. Chaque enfant est rattaché à un seul de vous deux : comparez les deux, ce n'est pas toujours le plus imposé qui y gagne le plus.",
            vec![],
            None,
            Some(Link::Family),
        );
    }

    for it in &mut b.items {
        it.action = action_for(it, inp);
        it.gain_kind = it.gain_cents.map(|_| match it.help {
            "emploi_domicile" | "garde_enfant" | "syndicat" => GainKind::Credit,
            "dons" | "scolarite" => GainKind::Reduction,
            _ => GainKind::Deduction,
        });
    }
    let total_gain_cents = total_gain(&b, credits);
    let mut nothing = vec![];
    if inp.holds_livrets {
        nothing.push("Livret A, LDDS, LEP : intérêts exonérés".to_owned());
    }
    if inp.holds_pea {
        nothing.push("PEA : rien tant que tu ne retires pas".to_owned());
    }
    if inp.holds_life_insurance {
        nothing.push("Assurance vie : rien sans rachat".to_owned());
    }
    let mut items = b.items;
    items.sort_by_key(|i| i.group);
    for it in &mut items {
        if let Some(bk) = Bucket::from_item_id(&it.id) {
            it.ops = inp.spent(bk).ops.clone();
        }
    }
    Guide {
        year,
        filing_year: year + 1,
        partial_year,
        items,
        total_gain_cents,
        nothing_to_declare: nothing,
        tax_known: e.is_some(),
        corrections: inp.corrections.clone(),
    }
}

impl Inputs {
    /// Expenses (or maintenance received) counted in a box.
    pub fn spent(&self, b: Bucket) -> &Spent {
        match b {
            Bucket::Donations => &self.donations,
            Bucket::HomeHelp => &self.home_help,
            Bucket::Childcare => &self.childcare,
            Bucket::AlimonyPaid => &self.alimony,
            Bucket::AlimonyReceived => &self.alimony_received,
            Bucket::UnionDues => &self.union_dues,
        }
    }

    pub fn spent_mut(&mut self, b: Bucket) -> &mut Spent {
        match b {
            Bucket::Donations => &mut self.donations,
            Bucket::HomeHelp => &mut self.home_help,
            Bucket::Childcare => &mut self.childcare,
            Bucket::AlimonyPaid => &mut self.alimony,
            Bucket::AlimonyReceived => &mut self.alimony_received,
            Bucket::UnionDues => &mut self.union_dues,
        }
    }
}

fn amount(it: &Item, code: &str) -> Option<Cents> {
    it.cases
        .iter()
        .find(|c| c.code == code)
        .and_then(|c| c.amount_cents)
}

fn first_amount(it: &Item) -> String {
    it.cases
        .iter()
        .find_map(|c| c.amount_cents)
        .map_or_else(String::new, euros)
}

/// Boxes of an item, "6NS et 6NT".
fn codes(it: &Item) -> String {
    let v: Vec<&str> = it.cases.iter().map(|c| c.code.as_str()).collect();
    super::join_fr(&v)
}

/// One-sentence instruction, from the item's boxes and amounts.
fn action_for(it: &Item, inp: &Inputs) -> String {
    let who = |it: &Item| {
        it.cases
            .first()
            .map(|c| c.who.clone())
            .filter(|w| !w.is_empty())
            .map_or_else(String::new, |w| format!(" ({w})"))
    };
    match it.help {
        "micro" => format!("Reporte {} en case {}{} : ce que tu as encaissé, hors taxes. Pas le bénéfice.", first_amount(it), codes(it), who(it)),
        "reel" => "Reporte le bénéfice de ta déclaration professionnelle (2031 ou 2035) sur l'annexe des indépendants.".into(),
        "per" if it.cases.is_empty() => "Rien à déclarer : tes versements faits après 70 ans ne sont plus déductibles.".into(),
        "per" => format!("Reporte tes versements (attestation de février) en case {}.", codes(it)),
        "per_mutualisation" => "Coche la case 6QR pour partager vos plafonds.".into(),
        "pension_alimentaire" => format!("Reporte {} en case 6EL (enfant majeur) ou 6GU (enfant mineur, ex-conjoint).", first_amount(it)),
        "enfant_majeur" => format!("Compare : déduire {} en case 6EL peut rapporter plus que la demi-part.", first_amount(it)),
        "scolarite" if it.cases.is_empty() => "Rien à reporter, sauf si les cases 7EA, 7EC ou 7EF figurent encore sur ta déclaration.".into(),
        "scolarite" => format!("Indique le nombre d'enfants dans chaque case ({}) : pas un montant.", codes(it)),
        "emploi_domicile" if inp.home_help_advance => "Garde le montant prérempli en case 7DB : il contient déjà le total.".into(),
        "emploi_domicile" => format!("Reporte le total de ton attestation fiscale (reçue en février) en case 7DB. Thunes a repéré {} pour l'instant.", euros(inp.home_help.total_cents)),
        "garde_enfant" => format!("Reporte les frais de l'attestation, moins l'aide de la CAF, en case {} (une par enfant).", codes(it)),
        "dons" => {
            let parts: Vec<String> = it.cases.iter().filter_map(|c| c.amount_cents.map(|a| format!("{} en {}", euros(a), c.code))).collect();
            format!("Reporte {}. Garde tes reçus.", super::join_fr(&parts.iter().map(String::as_str).collect::<Vec<_>>()))
        }
        "foncier_reel" => format!("Remplis l'annexe 2044 avec {} de loyers et tes charges.", first_amount(it)),
        "foncier_micro" => format!("Reporte {} de loyers, hors charges payées par ton locataire, en case 4BE.", first_amount(it)),
        "foncier_option_reel" => "Compare avec le réel (annexe 2044) : tes charges dépassent les 30 % retirés d'office.".into(),
        "dividendes_etranger" => format!("Reporte {} bruts en case 2DC : ton courtier étranger ne le fait pas.", first_amount(it)),
        "dividendes" => format!("Vérifie que la case 2DC affiche {} (relevé de ta banque en février).", first_amount(it)),
        "option_bareme" => "Coche la case 2OP si le simulateur des impôts le confirme.".into(),
        "crypto_2086" if inp.crypto.as_ref().is_some_and(|c| c.exempt) => "Rien à payer (305 € de ventes ou moins), mais joins quand même le formulaire 2086 préparé par Thunes.".into(),
        "crypto_2086" => match (amount(it, "3AN"), amount(it, "3BN")) {
            (Some(g), _) => format!("Reporte {} en case 3AN et joins le formulaire 2086 préparé par Thunes.", euros(g)),
            (None, Some(l)) => format!("Reporte {} en case 3BN et joins le formulaire 2086 préparé par Thunes.", euros(l)),
            _ => "Joins le formulaire 2086 préparé par Thunes.".into(),
        },
        "crypto_3cn" => "Coche la case 3CN : ta plus-value crypto sera imposée à ta tranche.".into(),
        "crypto_3916bis" => {
            let n = inp.crypto_platforms.len();
            let names = inp.crypto_platforms.join(", ");
            if n > 1 {
                format!("Déclare tes {n} comptes ({names}) sur le formulaire 3916-bis, même vides, puis coche la case 8UU.")
            } else {
                format!("Déclare ton compte ({names}) sur le formulaire 3916-bis, même vide, puis coche la case 8UU.")
            }
        }
        "comptes_etranger" => {
            let n = inp.foreign_accounts.len();
            if n > 1 {
                format!("Déclare tes {n} comptes sur le formulaire 3916, même vides, puis coche la case 8UU.")
            } else {
                "Déclare ton compte sur le formulaire 3916, même vide, puis coche la case 8UU.".into()
            }
        }
        "pension_recue" => format!("Reporte {} en case 1AO : rien n'est prérempli.", first_amount(it)),
        "interets_etranger" => format!("Reporte {} d'intérêts en case 2TR.", first_amount(it)),
        "plus_values_etranger" => "Calcule ta plus-value et reporte-la en case 3VG (ou 3VH si perte).".into(),
        "syndicat" => format!("Reporte {} en case 7AC, sauf si tu choisis les frais réels.", first_amount(it)),
        "frais_reels" => format!("Seulement si oui : tes frais réels (case {}) dépassent sans doute ce que les impôts retirent d'office. Sinon, rien à faire.", codes(it)),
        "salaires" => match it.cases.first().and_then(|c| c.amount_cents) {
            Some(a) => format!("Vérifie que la case {} affiche {} (bulletin de décembre).", codes(it), euros(a)),
            None => format!("Vérifie la case {} avec le cumul net imposable de ton bulletin de décembre.", codes(it)),
        },
        "pensions" => format!("Vérifie la case {} avec le relevé fiscal de ta caisse de retraite (février).", codes(it)),
        "case_t" => "Vérifie que la case T est cochée.".into(),
        "concubins" => "Chacun sa déclaration ; rattachez chaque enfant à un seul de vous deux.".into(),
        _ => String::new(),
    }
}

/// Income year the guide prepares: until the end of June, the current return
/// (previous year); afterwards, the current year, to prepare.
pub fn guide_year(today: NaiveDate) -> i32 {
    if today.month() <= 6 {
        today.year() - 1
    } else {
        today.year()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::salary::{TaxHousehold, estimate_tax};

    fn est(adults: u32, children: u32, taxable: Cents) -> TaxEstimate {
        estimate_tax(
            &TaxHousehold {
                income_year: 2025,
                adults,
                children,
                lives_alone: false,
                taxable_cents: taxable,
                widowed: false,
                effective_rate_extra_cents: 0,
            },
            None,
        )
        .unwrap()
    }

    fn me(per: Cents) -> Declarant {
        Declarant {
            person_id: 1,
            name: "Robin".into(),
            salaries_cents: Some(40_000_00),
            payslip_months: 12,
            per_paid_cents: per,
            ..Default::default()
        }
    }

    fn base() -> Inputs {
        Inputs {
            year: 2026,
            today: NaiveDate::from_ymd_opt(2026, 12, 6),
            estimate: Some(est(1, 0, 36_000_00)),
            declarants: vec![me(0)],
            ..Default::default()
        }
    }

    fn item<'a>(g: &'a Guide, id: &str) -> Option<&'a Item> {
        g.items.iter().find(|i| i.id == id)
    }

    #[test]
    fn prepared_year() {
        assert_eq!(
            guide_year(NaiveDate::from_ymd_opt(2026, 12, 6).unwrap()),
            2026
        );
        assert_eq!(
            guide_year(NaiveDate::from_ymd_opt(2027, 4, 15).unwrap()),
            2026
        );
    }

    #[test]
    fn per_saving_from_the_engine() {
        let mut inp = base();
        inp.declarants = vec![me(3_000_00)];
        let g = guide(&inp);
        let per = item(&g, "per").unwrap();
        assert_eq!(per.cases[0].code, "6NS");
        assert_eq!(per.cases[0].amount_cents, Some(3_000_00));
        // €36,000 for one part: 30% bracket, €3,000 deducted ≈ €900
        assert_eq!(
            per.gain_cents,
            inp.estimate.as_ref().map(|e| e.saving(3_000_00))
        );
        assert!((per.gain_cents.unwrap() - 900_00).abs() < 5_00);
        assert!(g.partial_year);
    }

    #[test]
    fn foreign_sales_get_their_gain() {
        let mut inp = base();
        inp.foreign_sales = 2;
        inp.foreign_gain_cents = Some(-750_00);
        let g = guide(&inp);
        let it = item(&g, "plus_values_etranger").unwrap();
        assert_eq!(it.cases[0].code, "3VH");
        assert_eq!(it.cases[0].amount_cents, Some(750_00));
        assert!(!it.detail.contains("À vérifier"));
        // The same security on another securities account: the per-account figure is to check.
        inp.foreign_gain_shared = vec!["CW8".into()];
        let g = guide(&inp);
        let detail = &item(&g, "plus_values_etranger").unwrap().detail;
        assert!(detail.contains("À vérifier : CW8"), "{detail}");
        inp.foreign_gain_cents = None;
        let g = guide(&inp);
        assert_eq!(item(&g, "plus_values_etranger").unwrap().cases[0].amount_cents, None);
    }

    #[test]
    fn per_capped() {
        let mut inp = base();
        let mut d = me(20_000_00);
        d.per_ceiling_cents = Some(5_000_00);
        inp.declarants = vec![d];
        let g = guide(&inp);
        assert_eq!(
            item(&g, "per").unwrap().gain_cents,
            inp.estimate.as_ref().map(|e| e.saving(5_000_00))
        );
    }

    #[test]
    fn single_parent_detaching_last_child_removes_box_t() {
        let mut inp = base();
        let mut e = estimate_tax(
            &TaxHousehold {
                income_year: 2025,
                adults: 1,
                children: 1,
                lives_alone: true,
                taxable_cents: 60_000_00,
                widowed: false,
                effective_rate_extra_cents: 0,
            },
            None,
        )
        .unwrap();
        e.per_room_cents = None;
        inp.estimate = Some(e);
        inp.children = vec![Child {
            person_id: 5,
            name: "Lou".into(),
            birth_date: NaiveDate::from_ymd_opt(2007, 2, 1),
            counted: true,
            in_household: true,
        }];
        // Without box T, detaching costs €4,262 of benefit vs ≈ €1,220 of deduction: nothing to suggest.
        assert!(item(&guide(&inp), "enfant_majeur:5").is_none());
    }

    #[test]
    fn per_after_70_not_deductible() {
        let mut inp = base();
        let mut d = me(3_000_00);
        d.per_too_old = true;
        inp.declarants = vec![d];
        let per = guide(&inp)
            .items
            .into_iter()
            .find(|i| i.id == "per")
            .unwrap();
        assert_eq!(per.gain_cents, None);
        assert!(per.cases.is_empty());
        assert!(per.detail.contains("seuls leurs gains"));
    }

    #[test]
    fn micro_boxes() {
        assert_eq!(micro_case(Regime::MicroBnc, false, 0), "5HQ");
        assert_eq!(micro_case(Regime::MicroCipav, true, 1), "5UE");
        assert_eq!(micro_case(Regime::MicroServices, true, 0), "5TB");
        assert_eq!(micro_case(Regime::MicroSales, false, 1), "5LO");
        let mut inp = base();
        inp.declarants[0].micro = vec![Micro {
            activity: "Studio".into(),
            regime: Regime::MicroBnc,
            liberatoire: true,
            revenue_cents: 20_000_00,
        }];
        let g = guide(&inp);
        let m = g.items.iter().find(|i| i.id.starts_with("micro:")).unwrap();
        assert_eq!(m.group, Group::DontForget);
        assert_eq!(m.cases[0].code, "5TE");
        assert!(m.detail.contains("quand même"));
    }

    #[test]
    fn reduction_capped_at_tax_credit_in_full() {
        // Non-taxable household: donations save nothing, home help does.
        let mut inp = base();
        inp.estimate = Some(est(1, 0, 12_000_00));
        inp.donations = Spent {
            total_cents: 500_00,
            count: 2,
            labels: vec!["UNICEF".into()],
            ..Default::default()
        };
        inp.home_help = Spent {
            total_cents: 2_000_00,
            count: 10,
            labels: vec!["CESU".into()],
            ..Default::default()
        };
        let g = guide(&inp);
        assert_eq!(item(&g, "dons").unwrap().gain_cents, None);
        assert_eq!(
            item(&g, "emploi_domicile").unwrap().gain_cents,
            Some(1_000_00)
        );
        // Immediate advance: credit already received, prefilled amount to keep.
        inp.home_help_advance = true;
        let g = guide(&inp);
        assert_eq!(item(&g, "emploi_domicile").unwrap().gain_cents, None);
        assert_eq!(
            item(&g, "emploi_domicile").unwrap().cases[0].amount_cents,
            None
        );
    }

    #[test]
    fn donations_at_75_percent() {
        let mut inp = base();
        inp.donations = Spent {
            total_cents: 1_000_00,
            count: 2,
            labels: vec![],
            ..Default::default()
        };
        inp.aid_donations_cents = 400_00;
        let g = guide(&inp);
        let d = item(&g, "dons").unwrap();
        assert_eq!(
            d.cases.iter().map(|c| c.code.as_str()).collect::<Vec<_>>(),
            vec!["7UD", "7UF"]
        );
        assert_eq!(d.gain_cents, Some(300_00 + 396_00));
    }

    #[test]
    fn childcare_under_6() {
        let mut inp = base();
        inp.children = vec![Child {
            person_id: 2,
            name: "Léo".into(),
            birth_date: NaiveDate::from_ymd_opt(2023, 3, 1),
            counted: true,
            in_household: true,
        }];
        inp.childcare = Spent {
            total_cents: 5_000_00,
            count: 12,
            labels: vec!["Crèche".into()],
            ..Default::default()
        };
        let g = guide(&inp);
        let c = item(&g, "garde_enfant").unwrap();
        assert_eq!(c.gain_cents, Some(1_750_00));
        assert_eq!(c.cases[0].code, "7GA");
    }

    #[test]
    fn school_fees_by_age() {
        let mut inp = base();
        inp.children = vec![
            Child {
                person_id: 2,
                name: "A".into(),
                birth_date: NaiveDate::from_ymd_opt(2013, 5, 1),
                counted: true,
                in_household: true,
            },
            Child {
                person_id: 3,
                name: "B".into(),
                birth_date: NaiveDate::from_ymd_opt(2010, 5, 1),
                counted: true,
                in_household: true,
            },
            Child {
                person_id: 4,
                name: "C".into(),
                birth_date: NaiveDate::from_ymd_opt(2020, 5, 1),
                counted: true,
                in_household: true,
            },
        ];
        // Abolished from 2026 income (F9): no saving, but the unconfirmed year is said.
        assert!(item(&guide(&inp), "scolarite").is_none());
        assert_eq!(guide(&inp).total_gain_cents, 0);
        let g26 = guide(&inp);
        let gone = item(&g26, "scolarite_fin").unwrap();
        assert!(gone.uncertain && gone.gain_cents.is_none() && gone.cases.is_empty());
        assert!(gone.title.contains("à confirmer"));
        inp.year = 2025;
        inp.today = NaiveDate::from_ymd_opt(2026, 4, 1);
        inp.children[0].birth_date = NaiveDate::from_ymd_opt(2012, 5, 1);
        inp.children[1].birth_date = NaiveDate::from_ymd_opt(2009, 5, 1);
        let g = guide(&inp);
        let s = item(&g, "scolarite").unwrap();
        assert_eq!(
            s.cases.iter().map(|c| c.code.as_str()).collect::<Vec<_>>(),
            vec!["7EA", "7EC"]
        );
        assert!(s.cases.iter().all(|c| c.amount_cents.is_none()));
        assert_eq!(s.gain_cents, Some(214_00));
        assert!(!s.uncertain);
        assert_eq!(g.total_gain_cents, 214_00);
    }

    fn spent(total_cents: Cents) -> Spent {
        Spent {
            total_cents,
            count: 1,
            ..Default::default()
        }
    }

    /// €500 of donations and €2,000 on a PER can't save more than the tax.
    #[test]
    fn total_never_exceeds_the_tax() {
        let mut inp = base();
        let taxable = (15_000..30_000)
            .map(|t| t * 100)
            .find(|t| est(1, 0, *t).net_tax_cents >= 300_00)
            .unwrap();
        let e = est(1, 0, taxable);
        let tax = e.net_tax_cents;
        assert!(tax < 320_00, "{tax}");
        inp.estimate = Some(e);
        inp.declarants = vec![me(2_000_00)];
        inp.donations = spent(500_00);
        let g = guide(&inp);
        let sum: Cents = g.items.iter().filter_map(|i| i.gain_cents).sum();
        assert!(sum > tax, "{sum}");
        assert_eq!(g.total_gain_cents, tax);
        // Credits are refunded on top.
        inp.home_help = spent(1_000_00);
        assert_eq!(guide(&inp).total_gain_cents, tax + 500_00);
    }

    /// Global cap on tax breaks: €10,000 for 2026 income (F31179).
    #[test]
    fn home_help_and_childcare_share_the_global_cap() {
        let mut inp = base();
        inp.children = (0..3)
            .map(|i| Child {
                person_id: 10 + i,
                name: "E".into(),
                birth_date: NaiveDate::from_ymd_opt(2023, 1, 1),
                counted: true,
                in_household: true,
            })
            .collect();
        inp.home_help = spent(15_000_00);
        inp.childcare = spent(10_500_00);
        let g = guide(&inp);
        assert_eq!(item(&g, "emploi_domicile").unwrap().gain_cents, Some(7_500_00));
        assert_eq!(item(&g, "garde_enfant").unwrap().gain_cents, Some(5_250_00));
        assert_eq!(g.total_gain_cents, 10_000_00);
        assert!(item(&g, "garde_enfant").unwrap().detail.contains("avantage à eux deux"));
    }

    #[test]
    fn alimony_to_an_adult_child_is_capped() {
        let mut inp = base();
        inp.estimate = Some(est(1, 0, 60_000_00));
        inp.children = vec![Child {
            person_id: 2,
            name: "A".into(),
            birth_date: NaiveDate::from_ymd_opt(2002, 5, 1),
            counted: false,
            in_household: false,
        }];
        inp.alimony = spent(12_000_00);
        let g = guide(&inp);
        let expected = inp.estimate.as_ref().unwrap().saving(7_006_00);
        assert_eq!(item(&g, "pension_alimentaire").unwrap().gain_cents, Some(expected));
        // No adult child known: a former spouse or a minor, no such cap.
        inp.children.clear();
        let all = inp.estimate.as_ref().unwrap().saving(12_000_00);
        let g = guide(&inp);
        assert_eq!(item(&g, "pension_alimentaire").unwrap().gain_cents, Some(all));
    }

    #[test]
    fn union_dues_go_to_the_member_who_works() {
        let mut inp = base();
        let mut other = me(0);
        other.person_id = 2;
        inp.declarants[0].salaries_cents = None;
        inp.declarants.push(other);
        inp.union_dues = spent(600_00);
        let s = guide(&inp);
        let s = item(&s, "syndicat").unwrap();
        assert_eq!(s.cases[0].code, "7AE");
        // 66 % of 1 % of €40,000.
        assert_eq!(s.gain_cents, Some(264_00));
        // Both work: 1 % of one salary, not of the household's.
        inp.declarants[0].salaries_cents = Some(30_000_00);
        let g = guide(&inp);
        let s = item(&g, "syndicat").unwrap();
        assert_eq!(s.cases[0].code, "7AC / 7AE");
        assert_eq!(s.gain_cents, Some(264_00));
    }

    /// The notice's PER ceiling is for one year of contributions only.
    #[test]
    fn notice_ceiling_of_another_year_is_ignored() {
        let mut inp = base();
        let mut d = me(20_000_00);
        d.per_ceiling_cents = Some(4_806_00);
        inp.declarants = vec![d];
        let mut e = est(1, 0, 60_000_00);
        e.per_room_cents = Some(8_610_00);
        e.per_room_year = 2025;
        inp.estimate = Some(e.clone());
        let gain = |inp: &Inputs| item(&guide(inp), "per").unwrap().gain_cents;
        assert_eq!(gain(&inp), Some(e.saving(4_806_00)));
        inp.estimate.as_mut().unwrap().per_room_year = 2026;
        assert_eq!(gain(&inp), Some(e.saving(8_610_00)));
    }

    #[test]
    fn home_help_increased_after_65() {
        // Brochure IR 2026 p. 238: +€1,500 per dependent child and per household
        // member over 65 on 31 December, €15,000 at most.
        let mut inp = base();
        assert_eq!(home_help_cap(&inp), 12_000_00);
        inp.declarants[0].birth_date = NaiveDate::from_ymd_opt(1961, 12, 31);
        assert_eq!(home_help_cap(&inp), 13_500_00);
        inp.declarants[0].birth_date = NaiveDate::from_ymd_opt(1962, 1, 1);
        assert_eq!(home_help_cap(&inp), 12_000_00, "64 years old on 31/12/2026");
        inp.declarants[0].birth_date = NaiveDate::from_ymd_opt(1950, 1, 1);
        inp.children = (0..3)
            .map(|i| Child {
                person_id: 10 + i,
                name: "E".into(),
                birth_date: NaiveDate::from_ymd_opt(2015, 1, 1),
                counted: true,
                in_household: true,
            })
            .collect();
        assert_eq!(home_help_cap(&inp), 15_000_00);
        inp.home_help = Spent {
            total_cents: 20_000_00,
            count: 12,
            labels: vec!["CESU".into()],
            ..Default::default()
        };
        let g = guide(&inp);
        assert_eq!(
            item(&g, "emploi_domicile").unwrap().gain_cents,
            Some(7_500_00)
        );
    }

    #[test]
    fn crypto_under_305_euros_attach_the_2086() {
        // Brochure IR 2026 p. 149: the 2086 is attached even below the €305 threshold.
        let mut inp = base();
        inp.crypto = Some(CryptoYear {
            gain_cents: 50_00,
            loss_cents: 0,
            disposals: 1,
            exempt: true,
        });
        let g = guide(&inp);
        let c = item(&g, "crypto_2086").unwrap();
        assert!(c.detail.contains("se joint quand même"), "{}", c.detail);
        assert!(c.action.contains("2086"), "{}", c.action);
        assert!(item(&g, "crypto_3cn").is_none());
    }

    #[test]
    fn scale_option_only_if_it_wins() {
        // 11% bracket: 60% × 11% = 6.6% < 12.8%
        let mut inp = base();
        inp.estimate = Some(est(1, 0, 22_000_00));
        inp.dividends_fr_cents = 2_000_00;
        assert!(item(&guide(&inp), "option_bareme").is_some());
        // 30% bracket: 18% > 12.8%
        inp.estimate = Some(est(1, 0, 50_000_00));
        assert!(item(&guide(&inp), "option_bareme").is_none());
        assert_eq!(
            item(&guide(&inp), "dividendes").unwrap().group,
            Group::Check
        );
    }

    #[test]
    fn rental_real_regime_if_high_interest() {
        let mut inp = base();
        inp.rents_cents = 9_600_00;
        inp.rentals = vec![Rental {
            name: "Studio".into(),
            interest_cents: 4_000_00,
            insurance_cents: 300_00,
        }];
        let g = guide(&inp);
        assert_eq!(
            item(&g, "foncier_micro").unwrap().cases[0].amount_cents,
            Some(9_600_00)
        );
        let r = item(&g, "foncier_option_reel").unwrap();
        // €6,720 taxable under micro vs €5,280 under réel: €1,440 × (30% + 17.2%)
        assert!(
            (r.gain_cents.unwrap() - 680_00).abs() < 10_00,
            "{:?}",
            r.gain_cents
        );
        // €11,000 of interest and insurance for €9,600 of rent: a loss of €1,420
        // (with the €20 flat fee), carried over.
        inp.rentals[0].interest_cents = 10_700_00;
        let detail = item(&guide(&inp), "foncier_option_reel")
            .unwrap()
            .detail
            .replace('\u{202f}', " ");
        assert!(detail.contains("1 420 €"), "{detail}");
        assert!(detail.contains("10 années suivantes"), "{detail}");
        inp.rents_cents = 20_000_00;
        assert_eq!(
            item(&guide(&inp), "foncier_reel").unwrap().group,
            Group::DontForget
        );
    }

    #[test]
    fn foreign_accounts_and_fines() {
        assert!(is_foreign_bank("Trade Republic", ""));
        assert!(is_foreign_bank("", "Compte Revolut"));
        assert!(!is_foreign_bank("BoursoBank", "Compte joint"));
        assert!(is_foreign_currency("USD"));
        assert!(!is_foreign_currency("EUR"));
        assert!(!is_foreign_currency(""));
        assert!(is_foreign_crypto("coinbase"));
        assert!(!is_foreign_crypto("Ledger"));
        assert!(is_foreign_crypto("Revolut"));
        let mut inp = base();
        inp.foreign_accounts = vec![ForeignAccount {
            account_id: Some(3),
            name: "Revolut".into(),
            institution: "Revolut".into(),
        }];
        inp.crypto_platforms = vec!["Coinbase".into(), "Binance".into()];
        let g = guide(&inp);
        assert_eq!(
            item(&g, "comptes_etranger").unwrap().fine_cents,
            Some(1_500_00)
        );
        assert_eq!(
            item(&g, "crypto_3916bis").unwrap().fine_cents,
            Some(1_500_00)
        );
        // €80,000 on one foreign platform: €1,500 for that account.
        inp.crypto_platforms.truncate(1);
        inp.crypto_foreign_peak_cents = Some(80_000_00);
        let g = guide(&inp);
        let it = item(&g, "crypto_3916bis").unwrap();
        assert_eq!(it.fine_cents, Some(1_500_00));
        assert!(it.detail.contains("50 000"));
        assert_eq!(crypto_fine_per_account(Some(50_000_00)), 750_00);
    }

    #[test]
    fn contracts_held_abroad() {
        use crate::model::{Account, AccountKind};
        let account = |kind, institution: &str| Account {
            id: 1,
            name: "Contrat".into(),
            institution: institution.into(),
            kind,
            currency: "EUR".into(),
            created_at: String::new(),
            archived: false,
            link_id: None,
        };
        let av = account(AccountKind::LifeInsurance, "Generali Luxembourg");
        assert!(held_abroad(&av, None));
        assert!(!held_abroad(&av, Some(false)));
        assert!(!held_abroad(&account(AccountKind::LifeInsurance, "Spirica"), None));
        assert!(held_abroad(&account(AccountKind::LifeInsurance, "Spirica"), Some(true)));
    }

    #[test]
    fn adult_child_detached_if_more_advantageous() {
        // Highly taxed couple, a 19-year-old child attached: half-part capped
        // at €1,807 vs €4,075 deducted at 41% (≈ €1,670): attaching wins.
        let mut inp = base();
        inp.estimate = Some(est(2, 1, 150_000_00));
        inp.children = vec![Child {
            person_id: 5,
            name: "Lou".into(),
            birth_date: NaiveDate::from_ymd_opt(2007, 2, 1),
            counted: true,
            in_household: true,
        }];
        assert!(item(&guide(&inp), "enfant_majeur:5").is_none());
        // 23-year-old child at home, not counted: flat amount suggested, saving quantified.
        inp.children[0].birth_date = NaiveDate::from_ymd_opt(2003, 2, 1);
        inp.children[0].counted = false;
        let g = guide(&inp);
        let it = item(&g, "enfant_majeur:5").unwrap();
        assert!(it.gain_cents.unwrap() > 1_000_00);
    }

    #[test]
    fn label_detection() {
        assert!(is_home_help("PRLV URSSAF CESU 1234"));
        assert!(is_childcare("VIR MICRO-CRECHE LES LUTINS"));
        assert!(is_childcare("PAJEMPLOI SALAIRE"));
        assert!(is_aid_charity("DON RESTOS DU COEUR"));
        assert!(is_alimony("VIR PENSION ALIMENTAIRE MARS"));
        assert!(!is_home_help("CARREFOUR"));
    }

    #[test]
    fn unions_without_false_positives() {
        // Toll: "Sud" is not the SUD union.
        assert!(!is_union_dues("PRLV SEPA AUTOROUTES DU SUD LA"));
        assert!(!is_union_dues("AUTOROUTES DU SUD DE LA FRANCE"));
        assert!(!is_union_dues("CB PEAGE SUD OUEST"));
        assert!(!is_union_dues("PRLV CREDIT AGRICOLE SUD RHONE ALPES"));
        assert!(!is_union_dues("COTISATION CARTE CGT"));
        assert!(!is_union_dues("PRLV SYNDIC FONCIA CFDT"));
        assert!(!is_union_dues(
            "SYNDICAT DES COPROPRIETAIRES RESIDENCE DU SUD"
        ));
        assert!(!is_union_dues("VIR EPARGNE SOLIDAIRE"));
        assert!(!is_union_dues("VIR FO DUPONT"));
        assert!(!is_union_dues("CB SUDOKU MAG"));
        // Real unions.
        assert!(is_union_dues("PRLV SEPA CFDT COTISATION"));
        assert!(is_union_dues("PRLV CGT UD 75"));
        assert!(is_union_dues("PRLV SEPA SYNDICAT SUD EDUCATION"));
        assert!(is_union_dues("UNION SYNDICALE SOLIDAIRES"));
        assert!(is_union_dues("PRLV FO SYNDICAT DES CADRES"));
        assert!(is_union_dues("COTISATION SYNDICALE 2026"));
    }

    #[test]
    fn category_takes_precedence_over_label() {
        use crate::finance::profile::ExpenseKind as E;
        let transport = OpCategory::Expense(E::Transport);
        // Even with a union label, a transaction categorised as Transport doesn't count.
        assert_eq!(detect("PRLV CFDT", -12_00, &transport), None);
        assert_eq!(
            detect("PRLV CFDT", -12_00, &OpCategory::Unknown),
            Some(Bucket::UnionDues)
        );
        assert_eq!(
            detect(
                "PRLV SEPA AUTOROUTES DU SUD LA",
                -30_00,
                &OpCategory::Unknown
            ),
            None
        );
        assert_eq!(
            detect("DON UNICEF", -50_00, &OpCategory::Expense(E::Donations)),
            Some(Bucket::Donations)
        );
        assert_eq!(
            detect("VIR PENSION ALIMENTAIRE", 300_00, &OpCategory::Unknown),
            Some(Bucket::AlimonyReceived)
        );
        assert_eq!(
            detect("PRLV URSSAF CESU", -80_00, &OpCategory::Internal),
            None
        );
        for b in Bucket::ALL {
            assert_eq!(Bucket::from_item_id(b.item_id()), Some(b));
        }
    }

    #[test]
    fn transactions_attached_to_the_line() {
        let mut inp = base();
        inp.union_dues = Spent {
            total_cents: 120_00,
            count: 1,
            labels: vec!["CFDT".into()],
            ops: vec![OpRef {
                id: 7,
                date: NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
                label: "PRLV CFDT".into(),
                amount_cents: 120_00,
                by_user: false,
            }],
        };
        let g = guide(&inp);
        assert_eq!(item(&g, "syndicat").unwrap().ops[0].id, 7);
        assert!(item(&g, "frais_reels:1").unwrap().ops.is_empty());
    }

    #[test]
    fn actual_expenses_threshold() {
        let g = guide(&base());
        let f = item(&g, "frais_reels:1").unwrap();
        assert!(f.detail.contains("17 km"), "{}", f.detail);
        assert!(km_per_day_for(4_000_00) > 10);
        assert_eq!(
            item(&g, "salaires:1").unwrap().cases[0].amount_cents,
            Some(40_000_00)
        );
    }
}
