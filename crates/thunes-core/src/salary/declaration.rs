//! Guide de la déclaration de revenus : les cases à ne pas oublier, celles qui
//! peuvent faire gagner de l'argent et celles, préremplies, à vérifier.
//!
//! Tout part des données déjà dans Thunes (bulletins, factures, PER, loyers,
//! dividendes, cryptos, comptes, opérations, foyer). Les gains sont chiffrés
//! avec le moteur d'impôt unique (`TaxEstimate`, barème, décote, plafonnement,
//! réductions) : jamais « tranche × montant ».
//!
//! Règles et cases vérifiées pour la déclaration du printemps 2027 (revenus
//! 2026) : audit thunes/audits/audit-metier-declaration.md, puis relecture sur
//! les sources officielles (brochure pratique IR 2026 d'impots.gouv.fr,
//! formulaires 2042, 2042 C, 2042 C PRO, 2042 RICI, 2044 et 3916 millésime
//! 2026, BOFiP, service-public.gouv.fr ; 06/12/2026) :
//! thunes/audits/verification-sources-officielles.md. Le barème des revenus
//! 2026 n'étant pas encore voté (le PLF 2027 propose +2,1 %), les gains sont
//! estimés avec les règles et montants en vigueur, ce que l'écran signale.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use super::{TaxEstimate, per, tax};
use crate::finance::categorize::{OpCategory, matches_words, normalize};
use crate::finance::profile::ExpenseKind;
use crate::freelance::Regime;
use crate::model::Cents;

// Montants des revenus 2025 (brochure pratique IR 2026, impots.gouv.fr), les
// derniers votés : ceux des revenus 2026 seront fixés par la loi de finances 2027.

/// Plafond de la pension déductible versée à un enfant majeur (brochure IR 2026, p. 228).
pub const ADULT_CHILD_PENSION_CAP_CENTS: Cents = 6_855_00;
/// Forfait de logement et nourriture d'un enfant majeur hébergé toute l'année,
/// sans justificatif ; doublé s'il est marié ou pacsé, au prorata des mois sinon
/// (brochure IR 2026, p. 228).
pub const ADULT_CHILD_LODGING_CENTS: Cents = 4_075_00;
/// Dons aux organismes d'aide aux personnes en difficulté : 75 % jusqu'à 2 000 €
/// (LF 2026 art. 28, dons faits depuis le 14/10/2025 ; brochure IR 2026, nouveautés).
pub const AID_DONATION_CAP_CENTS: Cents = 2_000_00;
/// Emploi à domicile : 12 000 € + 1 500 € par enfant à charge et par membre du
/// foyer de plus de 65 ans au 31 décembre, 15 000 € au plus (brochure IR 2026,
/// p. 238). La première année d'emploi direct (case 7DQ) : 15 000 € + 1 500 €,
/// 18 000 € au plus ; 20 000 € avec une carte d'invalidité.
pub const HOME_HELP_BASE_CENTS: Cents = 12_000_00;
pub const HOME_HELP_STEP_CENTS: Cents = 1_500_00;
pub const HOME_HELP_MAX_CENTS: Cents = 15_000_00;
/// Garde hors du domicile d'un enfant de moins de 6 ans au 1er janvier : 3 500 €
/// par enfant, 1 750 € en résidence alternée (brochure IR 2026, 2042 RICI).
pub const CHILDCARE_CAP_CENTS: Cents = 3_500_00;
/// Micro-foncier : loyers bruts jusqu'à 15 000 €, abattement de 30 % (formulaire 2042, case 4BE).
pub const MICRO_FONCIER_CAP_CENTS: Cents = 15_000_00;
/// Prélèvements sociaux sur les revenus fonciers : 17,2 %, les revenus fonciers
/// restant à 9,2 % de CSG (LFSS 2026 art. 12 ; brochure IR 2026, nouveautés).
pub const LAND_SOCIAL_RATE: f64 = 0.172;
/// Impôt sur le revenu du prélèvement forfaitaire unique.
pub const PFU_IR_RATE: f64 = 0.128;

/// Groupe d'une case dans le guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// Rien n'est prérempli : sans action, c'est oublié (ou une amende).
    Oublier,
    /// Une case ou une option qui fait baisser l'impôt.
    Gagner,
    /// Prérempli par l'administration : à contrôler.
    Verifier,
    /// Seulement si la situation le justifie (frais réels) : pas une case à cocher.
    Regarder,
}

/// Nature du gain : un crédit est versé même sans impôt, une réduction ne
/// dépasse jamais l'impôt, une déduction baisse le revenu imposable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GainKind {
    Credit,
    Reduction,
    Deduction,
}

/// Une case (ou une ligne d'un formulaire) avec son montant, si Thunes le connaît.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Case {
    pub code: String,
    /// À qui elle se rapporte (prénom), vide pour le foyer.
    pub who: String,
    pub amount_cents: Option<Cents>,
}

/// Écran de Thunes qui donne ou corrige l'information.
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
    /// Identifiant stable (sert aux cases cochées et à l'aide `DECLARATION_HELP`).
    pub id: String,
    /// Clé de l'aide contextuelle (plusieurs items peuvent partager la même).
    pub help: &'static str,
    pub group: Group,
    /// Formulaire : « 2042 », « 2042 C », « 2042 C PRO », « 2044 », « 2086 », « 3916 »…
    pub form: &'static str,
    pub title: String,
    /// Consigne d'une phrase : quoi reporter, où (montrée d'emblée).
    pub action: String,
    /// Précisions personnalisées (montrées dans « Détails ») ; la règle
    /// générale est dans l'aide contextuelle.
    pub detail: String,
    pub cases: Vec<Case>,
    /// Impôt en moins estimé (crédit, réduction ou déduction), si chiffrable.
    pub gain_cents: Option<Cents>,
    pub gain_kind: Option<GainKind>,
    /// Montant à risque si on oublie (amende par compte non déclaré).
    pub fine_cents: Option<Cents>,
    pub link: Option<Link>,
    /// Cochée par l'utilisateur (« c'est fait »), pour l'année du guide.
    pub done: bool,
    /// Règle pas encore confirmée pour l'année : gain hors du total.
    pub uncertain: bool,
    /// Opérations comptées dans ce montant (repérées ou ajoutées par toi),
    /// pour pouvoir en retirer une ou la mettre dans une autre case.
    pub ops: Vec<OpRef>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Guide {
    /// Année des revenus déclarés.
    pub year: i32,
    /// Année de la déclaration (printemps).
    pub filing_year: i32,
    /// L'année n'est pas finie : montants arrêtés à aujourd'hui ou estimés.
    pub partial_year: bool,
    pub items: Vec<Item>,
    /// Somme des gains chiffrés.
    pub total_gain_cents: Cents,
    /// Rien à déclarer pour ces placements (rassurant, sans case).
    pub nothing_to_declare: Vec<String>,
    /// Impôt connu (avis ou estimation) : sans lui, pas de gain chiffré.
    pub tax_known: bool,
    /// Opérations que tu as retirées d'une case ou mises dans une autre.
    pub corrections: Vec<Correction>,
}

// ------------------------------------------------------------------ entrées

#[derive(Debug, Clone, PartialEq)]
pub struct Micro {
    pub activity: String,
    pub regime: Regime,
    pub liberatoire: bool,
    /// Chiffre d'affaires HT encaissé dans l'année.
    pub ca_cents: Cents,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Declarant {
    pub person_id: i64,
    pub name: String,
    /// Net imposable cumulé des bulletins de l'année, et nombre de mois connus.
    pub salaries_cents: Option<Cents>,
    pub payslip_months: u32,
    /// Retraité (pension connue) : case 1AS à vérifier.
    pub pension: bool,
    /// Versements PER de l'année, et plafond estimé restant avant ces versements.
    pub per_paid_cents: Cents,
    pub per_ceiling_cents: Option<Cents>,
    /// 70 ans avant le 1er janvier de l'année : versements PER non déductibles (LF 2026).
    pub per_too_old: bool,
    /// 70 ans fêtés pendant l'année : seuls les versements d'avant l'anniversaire comptent.
    pub per_turns_70: bool,
    /// Date de naissance (majoration du plafond de l'emploi à domicile après 65 ans).
    pub birth_date: Option<NaiveDate>,
    pub micro: Vec<Micro>,
    /// Activité au réel (pas de case micro, déclaration professionnelle).
    pub real_regime: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Child {
    pub person_id: i64,
    pub name: String,
    pub birth_date: Option<NaiveDate>,
    /// Compté à charge dans les parts du foyer (moins de 21 ans, au foyer).
    pub counted: bool,
    pub in_household: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rental {
    pub name: String,
    /// Intérêts et assurance de l'emprunt payés dans l'année (part du périmètre).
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
    pub cessions: usize,
    pub exempt: bool,
}

/// Dépense repérée dans les opérations de l'année.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Spent {
    pub total_cents: Cents,
    pub count: u32,
    /// Bénéficiaires repérés (libellés courts), pour le détail.
    pub labels: Vec<String>,
    /// Opérations comptées (montrées sous la ligne du guide).
    pub ops: Vec<OpRef>,
}

/// Opération de l'année comptée dans une case du guide.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OpRef {
    pub id: i64,
    pub date: NaiveDate,
    pub label: String,
    /// Montant compté (part du périmètre), toujours positif.
    pub amount_cents: Cents,
    /// Mise dans cette case par toi, pas repérée par Thunes.
    pub by_user: bool,
}

/// Case du guide alimentée par des opérations bancaires. Les noms sérialisés
/// sont les identifiants des lignes du guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bucket {
    Dons,
    EmploiDomicile,
    GardeEnfant,
    PensionAlimentaire,
    PensionRecue,
    Syndicat,
}

impl Bucket {
    pub const ALL: [Self; 6] = [
        Self::Dons,
        Self::EmploiDomicile,
        Self::GardeEnfant,
        Self::PensionAlimentaire,
        Self::PensionRecue,
        Self::Syndicat,
    ];

    /// Identifiant de la ligne du guide.
    pub fn item_id(self) -> &'static str {
        match self {
            Self::Dons => "dons",
            Self::EmploiDomicile => "emploi_domicile",
            Self::GardeEnfant => "garde_enfant",
            Self::PensionAlimentaire => "pension_alimentaire",
            Self::PensionRecue => "pension_recue",
            Self::Syndicat => "syndicat",
        }
    }

    pub fn from_item_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.item_id() == id)
    }

    /// Argent reçu (pension) plutôt que dépensé.
    pub fn is_income(self) -> bool {
        self == Self::PensionRecue
    }
}

/// Opération corrigée par toi : retirée de la case où Thunes l'avait mise
/// (`chosen` vide) ou mise dans une autre case.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Correction {
    pub op: OpRef,
    /// Case où Thunes l'avait repérée, s'il l'avait repérée.
    pub detected: Option<Bucket>,
    /// Case choisie par toi ; vide = comptée nulle part.
    pub chosen: Option<Bucket>,
}

#[derive(Debug, Clone, Default)]
pub struct Inputs {
    pub year: i32,
    pub today: Option<NaiveDate>,
    pub estimate: Option<TaxEstimate>,
    /// Déclarant 1 (« Moi ») puis déclarant 2 éventuel.
    pub declarants: Vec<Declarant>,
    pub children: Vec<Child>,
    /// En concubinage : chacun sa déclaration.
    pub concubins: bool,
    /// Parent isolé (case T) d'après le foyer ou l'avis.
    pub single_parent: bool,
    /// Loyers bruts encaissés dans l'année (location nue) et biens loués.
    pub rents_cents: Cents,
    pub rents_from_budget: bool,
    pub rentals: Vec<Rental>,
    /// Dividendes et coupons bruts de l'année sur compte-titres, banques françaises / étrangères.
    pub dividends_fr_cents: Cents,
    pub dividends_foreign_cents: Cents,
    pub crypto: Option<CryptoYear>,
    pub foreign_accounts: Vec<ForeignAccount>,
    pub crypto_platforms: Vec<String>,
    pub donations: Spent,
    /// Part des dons faite à des organismes d'aide aux personnes en difficulté (75 %).
    pub aid_donations_cents: Cents,
    pub home_help: Spent,
    /// L'avance immédiate du crédit d'impôt est utilisée (prélèvements à moitié prix).
    pub home_help_advance: bool,
    pub childcare: Spent,
    pub alimony: Spent,
    /// Pension alimentaire reçue (imposable, case 1AO).
    pub alimony_received: Spent,
    /// Cotisations syndicales payées.
    pub union_dues: Spent,
    /// Intérêts crédités sur des comptes étrangers (2TR, rien de prérempli).
    pub foreign_interest_cents: Cents,
    /// Ventes de titres sur un compte-titres étranger (3VG à calculer soi-même).
    pub foreign_sales: u32,
    /// Opérations corrigées par toi (montrées en bas du guide, annulables).
    pub corrections: Vec<Correction>,
    /// Placements détenus sans rien à déclarer.
    pub holds_livrets: bool,
    pub holds_pea: bool,
    pub holds_life_insurance: bool,
}

// ------------------------------------------------------------------ repérage

/// Établissements étrangers (formulaire 3916), même avec un IBAN français :
/// en cas de doute, déclarer ne coûte rien, l'oubli coûte 1 500 € par compte.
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

/// Plateformes crypto étrangères (formulaire 3916-bis). Un portefeuille
/// personnel (Ledger, Metamask…) ne se déclare pas.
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
];

fn has_word(label: &str, words: &[&str]) -> bool {
    let l = format!(" {} ", normalize(label));
    words
        .iter()
        .any(|w| l.contains(&format!(" {w} ")) || (w.len() > 5 && l.contains(w)))
}

/// Compte tenu par un établissement étranger (3916).
pub fn is_foreign_bank(institution: &str, name: &str) -> bool {
    has_word(institution, FOREIGN_BANKS) || has_word(name, FOREIGN_BANKS)
}

/// Compte tenu dans une autre devise que l'euro : indice fort d'un compte à
/// l'étranger (formulaire 3916), à déclarer en cas de doute.
pub fn is_foreign_currency(currency: &str) -> bool {
    let c = currency.trim();
    !c.is_empty() && !c.eq_ignore_ascii_case("EUR")
}

/// Plateforme crypto étrangère (3916-bis).
pub fn is_foreign_crypto(platform: &str) -> bool {
    has_word(platform, FOREIGN_CRYPTO)
}

/// Dons à un organisme d'aide aux personnes en difficulté (75 %).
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

/// Emploi d'un salarié à domicile (ménage, soutien scolaire, garde à domicile).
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

/// Garde hors du domicile : crèche, assistante maternelle (Pajemploi), garderie.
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

/// Cotisations syndicales (crédit d'impôt de 66 %) : noms de syndicats sans
/// autre sens courant, cherchés en mots entiers.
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

/// Noms de syndicats qui sont aussi des mots courants (« Autoroutes du Sud »,
/// « épargne solidaire ») : comptés seulement avec un mot qui parle de syndicat.
const UNIONS_AMBIGUOUS: &[&str] = &["SUD", "SOLIDAIRES", "FO"];
const UNION_CONTEXT: &[&str] = &["SYNDICAT", "SYNDICALE", "SYNDICAL", "SYNDICAUX"];

/// Libellés qui ne sont jamais une cotisation syndicale : péages, syndic de
/// copropriété, cotisation de carte ou de mutuelle…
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

/// Catégories qui ne peuvent pas être un don, un emploi à domicile, une garde
/// d'enfant, une pension ou une cotisation syndicale : un péage classé
/// Transport n'est jamais compté, quel que soit son libellé.
fn unrelated(cat: &OpCategory) -> bool {
    use ExpenseKind as E;
    match cat {
        OpCategory::Interne | OpCategory::Epargne => true,
        OpCategory::Depense(k) => matches!(
            k,
            E::Transport
                | E::Alimentation
                | E::Restaurants
                | E::Shopping
                | E::Energie
                | E::Telecom
                | E::Vacances
                | E::Loisirs
                | E::CreditImmo
                | E::CreditConso
                | E::Impots
                | E::Urssaf
        ),
        _ => false,
    }
}

/// Case du guide où compter une opération de l'année, d'après son libellé
/// complet, son sens et sa catégorie. Une opération corrigée par toi suit ton
/// choix (voir `Correction`), pas cette fonction.
pub fn detect(label: &str, amount_cents: Cents, cat: &OpCategory) -> Option<Bucket> {
    if unrelated(cat) {
        return None;
    }
    if amount_cents > 0 {
        return is_alimony(label).then_some(Bucket::PensionRecue);
    }
    if amount_cents == 0 {
        return None;
    }
    if is_union_dues(label) {
        Some(Bucket::Syndicat)
    } else if is_alimony(label) {
        Some(Bucket::PensionAlimentaire)
    } else if is_childcare(label) {
        Some(Bucket::GardeEnfant)
    } else if is_home_help(label) {
        Some(Bucket::EmploiDomicile)
    } else if *cat == OpCategory::Depense(ExpenseKind::Dons) {
        Some(Bucket::Dons)
    } else {
        None
    }
}

/// Pension alimentaire versée ou reçue.
pub fn is_alimony(label: &str) -> bool {
    let l = normalize(label);
    l.contains("PENSION ALIM") || l.contains("PENS ALIM") || l.contains("PENSION ALIMENTAIRE")
}

// ------------------------------------------------------------------ calculs

/// Impôt réellement dû avec un autre nombre de parts (enfant détaché du foyer).
fn net_tax_with_parts(e: &TaxEstimate, taxable: Cents, parts: f64, single_parent: bool) -> Cents {
    let h = tax::Household {
        parts: parts.max(e.household().base_parts()),
        couple: e.couple,
        single_parent,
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

/// Impôt en plus si un revenu s'ajoute au revenu imposable.
fn extra_tax(e: &TaxEstimate, added: Cents) -> Cents {
    e.net_tax_at(e.taxable_cents + added.max(0)) - e.net_tax_at(e.taxable_cents)
}

/// Réduction d'impôt utilisable : jamais plus que l'impôt restant (non remboursable).
fn usable_reduction(e: &TaxEstimate, reduction: Cents) -> Cents {
    reduction.clamp(0, e.net_tax_at(e.taxable_cents))
}

/// Abattement de 10 % d'un salaire (net imposable annuel).
fn pro_allowance(salaries: Cents) -> Cents {
    (salaries / 10).clamp(tax::PRO_ALLOWANCE_FLOOR_CENTS, tax::PRO_ALLOWANCE_CAP_CENTS)
}

/// Kilomètres par jour (aller simple, 218 jours travaillés) en voiture de 5 CV
/// dont les frais égalent un montant (barème kilométrique en vigueur).
pub fn km_per_day_for(amount_cents: Cents) -> u32 {
    let a = amount_cents as f64 / 100.0;
    let yearly = if a <= 5_000.0 * 0.636 {
        a / 0.636
    } else {
        ((a - 1_395.0) / 0.357).min(20_000.0)
    };
    (yearly / 218.0 / 2.0).round().max(1.0) as u32
}

/// Limite des dépenses d'emploi à domicile (hors première année et invalidité) :
/// 12 000 €, plus 1 500 € par enfant à charge et par déclarant de plus de 65 ans
/// au 31 décembre, 15 000 € au plus.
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

/// Case d'un déclarant : la première pour le déclarant 1, la seconde pour le 2.
fn code(i: usize, d1: &str, d2: &str) -> String {
    if i == 0 { d1.into() } else { d2.into() }
}

/// Case du chiffre d'affaires micro (2042 C PRO).
pub fn micro_case(regime: Regime, liberatoire: bool, declarant: usize) -> &'static str {
    let i = declarant.min(1);
    match (regime, liberatoire) {
        (Regime::MicroVente, false) => ["5KO", "5LO"][i],
        (Regime::MicroVente, true) => ["5TA", "5UA"][i],
        (Regime::MicroServices, false) => ["5KP", "5LP"][i],
        (Regime::MicroServices, true) => ["5TB", "5UB"][i],
        (_, false) => ["5HQ", "5IQ"][i],
        (_, true) => ["5TE", "5UE"][i],
    }
}

struct Builder<'a> {
    inp: &'a Inputs,
    items: Vec<Item>,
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

/// Construit le guide.
pub fn guide(inp: &Inputs) -> Guide {
    let year = inp.year;
    let today = inp
        .today
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(year + 1, 1, 1).expect("date"));
    let end = NaiveDate::from_ymd_opt(year, 12, 31).expect("date");
    let partial_year = today <= end;
    let e = inp.estimate.as_ref();
    let mut b = Builder { inp, items: vec![] };
    // L'en-tête de l'écran dit déjà que l'année n'est pas finie.
    let so_far = "";

    // --- Revenus d'indépendant (micro) : rien n'est prérempli.
    for (i, d) in inp.declarants.iter().enumerate() {
        for m in d.micro.iter().filter(|m| m.ca_cents > 0) {
            let c = micro_case(m.regime, m.liberatoire, i);
            let lib = if m.liberatoire {
                " Avec le versement libératoire, l'impôt est déjà payé à l'URSSAF, mais le chiffre d'affaires se déclare quand même : il compte pour le taux des autres revenus du foyer."
            } else {
                ""
            };
            b.push(
                format!("micro:{}:{}", d.person_id, c),
                "micro",
                Group::Oublier,
                "2042 C PRO",
                format!("Chiffre d'affaires de « {} »", m.activity),
                format!("{} HT encaissés en {year} d'après tes factures{so_far}. On déclare le chiffre d'affaires, pas le bénéfice : l'abattement est appliqué par les impôts.{lib}", euros(m.ca_cents)),
                vec![case(c, b.who(i), Some(m.ca_cents))],
                None,
                Some(Link::Freelance),
            );
        }
        if d.real_regime {
            b.push(
                format!("reel:{}", d.person_id),
                "reel",
                Group::Oublier,
                "2042 C PRO",
                "Bénéfice de ton activité au réel",
                "Au réel, le bénéfice vient de ta déclaration professionnelle (2031 ou 2035), souvent faite par ton comptable : reporte-le sur la 2042 C PRO.",
                vec![],
                None,
                Some(Link::Freelance),
            );
        }
    }

    // --- PER : la déduction n'existe que si on la déclare.
    let per_payers: Vec<(usize, &Declarant)> = inp
        .declarants
        .iter()
        .enumerate()
        .filter(|(_, d)| d.per_paid_cents > 0)
        .collect();
    if !per_payers.is_empty() {
        // Versements déductibles : plafonnés (plafond de l'avis s'il est connu, sinon
        // plafond estimé de chacun, partagé entre époux) ; rien après 70 ans.
        let young: Vec<&(usize, &Declarant)> = per_payers
            .iter()
            .filter(|(_, d)| !d.per_too_old && !d.per_turns_70)
            .collect();
        let paid: Cents = young.iter().map(|(_, d)| d.per_paid_cents).sum();
        let ceilings: Option<Cents> = inp.declarants.iter().map(|d| d.per_ceiling_cents).sum();
        let room = e
            .and_then(|e| e.per_room_cents)
            .or(if inp.concubins { None } else { ceilings });
        let deductible = if inp.concubins {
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
            Group::Gagner,
            "2042",
            "Versements sur ton PER",
            detail,
            cases,
            gain,
            Some(Link::Plan),
        );
        // Mutualisation : un conjoint dépasse son plafond, l'autre a de la marge.
        if inp.declarants.len() == 2 && !inp.concubins {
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
                    Group::Gagner,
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

    // --- Pension alimentaire versée.
    if inp.alimony.total_cents > 0 {
        b.push(
            "pension_alimentaire",
            "pension_alimentaire",
            Group::Oublier,
            "2042",
            "Pension alimentaire versée",
            format!(
                "{} de virements « pension alimentaire » repérés en {year}{so_far}. Pour un enfant majeur : case 6EL (au plus {} par enfant). Pour un enfant mineur ou un ex-conjoint : case 6GU. Pas de déduction pour un enfant rattaché à ta déclaration ni en résidence alternée. Garde les justificatifs.",
                euros(inp.alimony.total_cents),
                euros(ADULT_CHILD_PENSION_CAP_CENTS)
            ),
            vec![case("6EL / 6GU", "", Some(inp.alimony.total_cents))],
            e.map(|e| e.saving(inp.alimony.total_cents)),
            Some(Link::Operations),
        );
    }

    // --- Enfants majeurs : rattacher ou déduire une pension.
    for c in &inp.children {
        let Some(age) = age_at(c.birth_date, end) else {
            continue;
        };
        if !(18..=25).contains(&age) {
            continue;
        }
        if c.counted && c.in_household {
            // Rattaché : comparer avec le détachement + forfait de logement.
            if let Some(e) = e {
                let kids_counted = inp.children.iter().filter(|k| k.counted).count();
                let mut delta = if kids_counted > 2 { 1.0 } else { 0.5 };
                // Parent isolé dont c'était le dernier enfant à charge : la case T disparaît aussi.
                let still_single_parent = e.single_parent && kids_counted > 1;
                if e.single_parent && !still_single_parent {
                    delta += 0.5;
                }
                let deduction = ADULT_CHILD_LODGING_CENTS;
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
                        Group::Gagner,
                        "2042",
                        format!("{} : déduire une pension plutôt que le rattacher", c.name),
                        format!(
                            "{} a {age} ans. Le rattacher te donne une demi-part ; ne pas le rattacher et déduire {} ({}, montant des revenus 2025) ferait baisser ton impôt d'environ {}. Il déclare alors cette somme : à comparer avec ses revenus, souvent trop faibles pour être imposés chez un étudiant.",
                            c.name,
                            euros(deduction),
                            "forfait pour un enfant logé et nourri chez toi toute l'année, sans justificatif",
                            euros(gain)
                        ),
                        vec![case("6EL", c.name.clone(), Some(deduction))],
                        Some(gain),
                        Some(Link::Family),
                    );
                }
            }
        } else if c.in_household && age >= 21 {
            b.push(
                format!("enfant_majeur:{}", c.person_id),
                "enfant_majeur",
                Group::Gagner,
                "2042",
                format!("{} : pension pour un enfant majeur", c.name),
                format!(
                    "{} a {age} ans et vit chez toi : tu peux déduire {} de forfait (logement et nourriture, montant des revenus 2025), sans justificatif, s'il n'est pas rattaché à ta déclaration et n'a pas de ressources suffisantes ; au prorata des mois s'il n'a vécu chez toi qu'une partie de l'année, le double s'il est marié ou pacsé. Étudiant de moins de 25 ans, il peut aussi demander à être rattaché.",
                    c.name,
                    euros(ADULT_CHILD_LODGING_CENTS)
                ),
                vec![case("6EL", c.name.clone(), Some(ADULT_CHILD_LODGING_CENTS))],
                e.map(|e| e.saving(ADULT_CHILD_LODGING_CENTS)),
                Some(Link::Family),
            );
        }
    }

    // --- Frais de scolarité (réduction) : enfants à charge selon leur âge.
    let mut school: Vec<Case> = vec![];
    let mut school_total = 0;
    for c in inp.children.iter().filter(|c| c.counted) {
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
        b.push(
            "scolarite",
            "scolarite",
            Group::Gagner,
            "2042 RICI",
            "Frais de scolarité de tes enfants",
            format!(
                "D'après leur âge, tes enfants sont sans doute au collège, au lycée ou dans le supérieur : {} de réduction en tout. Chaque case attend un nombre d'enfants, pas un montant. Vérifie le niveau de chacun au 31 décembre {year}. La loi de finances 2026 a gardé cette réduction ; celle de 2027 pourrait encore la changer.",
                euros(school_total)
            ),
            school,
            e.map(|e| usable_reduction(e, school_total)),
            Some(Link::Family),
        );
    }

    // --- Emploi à domicile (crédit d'impôt).
    if inp.home_help.total_cents > 0 {
        let cap = home_help_cap(inp);
        let credit = inp.home_help.total_cents.min(cap) / 2;
        b.push(
            "emploi_domicile",
            "emploi_domicile",
            Group::Gagner,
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

    // --- Garde hors domicile d'un enfant de moins de 6 ans (crédit d'impôt).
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
            Group::Gagner,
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

    // --- Dons (réduction).
    if inp.donations.total_cents > 0 {
        let aid = inp.aid_donations_cents.clamp(0, inp.donations.total_cents);
        let aid75 = aid.min(AID_DONATION_CAP_CENTS);
        let rest = inp.donations.total_cents - aid75;
        let rest_cap = e.map_or(Cents::MAX, |e| e.taxable_cents / 5);
        let reduction = (aid75 as f64 * 0.75 + rest.min(rest_cap) as f64 * 0.66).round() as Cents;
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
            Group::Gagner,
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

    // --- Loyers (location nue).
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
                Group::Oublier,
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
                Group::Oublier,
                "2042",
                "Loyers de ta location",
                format!("{} de loyers {source} en {year}{so_far}. Retire les provisions pour charges payées par le locataire si elles sont comprises. Au micro-foncier, 30 % sont retirés d'office pour les frais. Location vide seulement : un logement loué meublé se déclare sur la 2042 C PRO (case 5NI pour une location longue durée).", euros(rents)),
                vec![case("4BE", "", Some(rents))],
                None,
                Some(Link::Passive),
            );
            if diff > 0 && charges as f64 > rents as f64 * 0.3 {
                let gain =
                    e.map(|e| e.saving(diff) + (diff as f64 * LAND_SOCIAL_RATE).round() as Cents);
                b.push(
                    "foncier_option_reel",
                    "foncier_option_reel",
                    Group::Gagner,
                    "2044",
                    "Loyers : le régime réel serait plus intéressant",
                    format!(
                        "Tes intérêts et ton assurance d'emprunt, plus le forfait de 20 € de frais de gestion ({}), dépassent déjà les 30 % du micro-foncier ({}). Au réel (déclaration 2044), tu ajoutes aussi la taxe foncière et les travaux. Attention : ce choix t'engage pour 3 ans.",
                        euros(charges),
                        euros(rents - micro_taxable)
                    ),
                    vec![case("2044", "", None)],
                    gain,
                    Some(Link::Realty),
                );
            }
        }
    }

    // --- Dividendes et coupons.
    let dividends = inp.dividends_fr_cents + inp.dividends_foreign_cents;
    if inp.dividends_foreign_cents > 0 {
        b.push(
            "dividendes_etranger",
            "dividendes_etranger",
            Group::Oublier,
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
            Group::Verifier,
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
        // Option pour le barème : 40 % d'abattement, contre 12,8 % de flat tax.
        let flat = (dividends as f64 * PFU_IR_RATE).round() as Cents;
        let bareme = extra_tax(e, (dividends as f64 * 0.6).round() as Cents);
        let gain = flat - bareme;
        if gain > 20_00 {
            b.push(
                    "option_bareme",
                    "option_bareme",
                    Group::Gagner,
                    "2042",
                    "Option pour le barème sur tes dividendes",
                    format!(
                        "Avec ta tranche, tes dividendes seraient moins imposés au barème (abattement de 40 %) qu'à la flat tax de 12,8 % : environ {} d'impôt au lieu de {}. Calcul fait sur les seuls dividendes : l'option vaut pour tous les revenus de placement du foyer de l'année (intérêts, coupons et plus-values compris, cryptos à part), et elle relève ton revenu fiscal de référence. En plus, 6,8 % de CSG deviennent déductibles l'année suivante. Vérifie avec le simulateur des impôts avant de cocher ; depuis la loi de finances 2026, l'option n'est plus irrévocable.",
                        euros(bareme),
                        euros(flat)
                    ),
                    vec![case("2OP", "", None)],
                    Some(gain),
                    Some(Link::Passive),
                );
        }
    }

    // --- Cryptos.
    if let Some(c) = inp.crypto.as_ref().filter(|c| c.cessions > 0) {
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
                c.cessions
            )
        } else {
            format!(
                "{} vente(s) contre des euros en {year}{so_far}. Thunes a préparé chaque ligne du formulaire 2086 ; reporte le total en 3AN (gain) ou 3BN (perte).",
                c.cessions
            )
        };
        b.push(
            "crypto_2086",
            "crypto_2086",
            Group::Oublier,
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
                        Group::Gagner,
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
        b.push(
            "crypto_3916bis",
            "crypto_3916bis",
            Group::Oublier,
            "3916-bis",
            "Comptes crypto à l'étranger",
            format!(
                "Un formulaire 3916-bis par plateforme ({}), même sans vente et même vide, et la case 8UU cochée. L'oubli coûte 750 € par compte.",
                inp.crypto_platforms.join(", ")
            ),
            vec![case("8UU", "", None)],
            None,
            Some(Link::CryptoTax),
        );
        if let Some(last) = b.items.last_mut() {
            last.fine_cents = Some(750_00 * n);
        }
    }

    // --- Comptes bancaires à l'étranger.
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
            Group::Oublier,
            "3916",
            "Comptes ouverts à l'étranger",
            format!(
                "{} : un formulaire 3916 par compte ouvert, utilisé ou fermé en {year}, même à zéro, et la case 8UU cochée. Même avec un IBAN français, déclare-le en cas de doute : ça ne coûte rien, l'oubli coûte 1 500 € par compte. Leurs intérêts et dividendes ne sont pas préremplis.",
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

    // --- Pension alimentaire reçue : imposable, pas préremplie.
    if inp.alimony_received.total_cents > 0 {
        b.push(
            "pension_recue",
            "pension_recue",
            Group::Oublier,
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

    // --- Intérêts des comptes étrangers.
    if inp.foreign_interest_cents > 0 {
        b.push(
            "interets_etranger",
            "interets_etranger",
            Group::Oublier,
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

    // --- Plus-values d'un compte-titres étranger.
    if inp.foreign_sales > 0 {
        b.push(
            "plus_values_etranger",
            "plus_values_etranger",
            Group::Oublier,
            "2042",
            "Ventes sur un compte-titres étranger",
            format!(
                "{} vente(s) de titres en {year} sur un compte-titres étranger : la plus ou moins-value n'est pas préremplie. Calcule-la au prix moyen d'achat (formulaire 2074 si besoin) et reporte-la en 3VG (gain) ou 3VH (perte).",
                inp.foreign_sales
            ),
            vec![case("3VG / 3VH", "", None)],
            None,
            Some(Link::Accounts),
        );
    }

    // --- Cotisations syndicales (crédit, pas cumulable avec les frais réels).
    if inp.union_dues.total_cents > 0 {
        let salaries: Cents = inp.declarants.iter().filter_map(|d| d.salaries_cents).sum();
        let base = if salaries > 0 {
            inp.union_dues.total_cents.min(salaries / 100)
        } else {
            inp.union_dues.total_cents
        };
        b.push(
            "syndicat",
            "syndicat",
            Group::Gagner,
            "2042 RICI",
            "Cotisations syndicales",
            format!(
                "{} de cotisations repérées en {year}{so_far} ({}). Crédit d'impôt de 66 %, dans la limite de 1 % des salaires et pensions, remboursé même sans impôt. Case 7AC pour le déclarant 1, 7AE pour le déclarant 2. Pas cumulable avec les frais réels.",
                euros(inp.union_dues.total_cents),
                inp.union_dues.labels.join(", ")
            ),
            vec![case("7AC", b.who(0), Some(inp.union_dues.total_cents))],
            Some((base as f64 * 0.66).round() as Cents),
            Some(Link::Operations),
        );
    }

    // --- Frais réels : à comparer avec l'abattement de 10 %.
    for (i, d) in inp.declarants.iter().enumerate() {
        let Some(s) = d.salaries_cents.filter(|s| *s > 0) else {
            continue;
        };
        let annual = if d.payslip_months > 0 && d.payslip_months < 12 {
            s * 12 / d.payslip_months as Cents
        } else {
            s
        };
        let allowance = pro_allowance(annual);
        let km = km_per_day_for(allowance);
        b.push(
            format!("frais_reels:{}", d.person_id),
            "frais_reels",
            Group::Regarder,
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

    // --- Prérempli à vérifier.
    for (i, d) in inp.declarants.iter().enumerate() {
        let Some(s) = d.salaries_cents.filter(|s| *s > 0) else {
            continue;
        };
        let complete = d.payslip_months >= 12;
        b.push(
            format!("salaires:{}", d.person_id),
            "salaires",
            Group::Verifier,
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
            Group::Verifier,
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
            Group::Verifier,
            "2042",
            "Parent isolé : case T",
            "Tu vis seul(e) avec tes enfants : la case T donne une demi-part de plus. Elle est interdite en concubinage.",
            vec![case("T", "", None)],
            None,
            Some(Link::Family),
        );
    }
    if inp.concubins {
        b.push(
            "concubins",
            "concubins",
            Group::Verifier,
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
    let total_gain_cents = b
        .items
        .iter()
        .filter(|i| !i.uncertain)
        .filter_map(|i| i.gain_cents)
        .sum();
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
    /// Dépenses (ou pension reçue) comptées dans une case.
    pub fn spent(&self, b: Bucket) -> &Spent {
        match b {
            Bucket::Dons => &self.donations,
            Bucket::EmploiDomicile => &self.home_help,
            Bucket::GardeEnfant => &self.childcare,
            Bucket::PensionAlimentaire => &self.alimony,
            Bucket::PensionRecue => &self.alimony_received,
            Bucket::Syndicat => &self.union_dues,
        }
    }

    pub fn spent_mut(&mut self, b: Bucket) -> &mut Spent {
        match b {
            Bucket::Dons => &mut self.donations,
            Bucket::EmploiDomicile => &mut self.home_help,
            Bucket::GardeEnfant => &mut self.childcare,
            Bucket::PensionAlimentaire => &mut self.alimony,
            Bucket::PensionRecue => &mut self.alimony_received,
            Bucket::Syndicat => &mut self.union_dues,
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

/// Cases d'un item, « 6NS et 6NT ».
fn codes(it: &Item) -> String {
    let v: Vec<&str> = it.cases.iter().map(|c| c.code.as_str()).collect();
    super::join_fr(&v)
}

/// Consigne d'une phrase, à partir des cases et des montants de l'item.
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
            format!("Déclare tes {n} compte{} ({}) sur le formulaire 3916-bis, même vides, puis coche la case 8UU.", if n > 1 { "s" } else { "" }, inp.crypto_platforms.join(", "))
        }
        "comptes_etranger" => {
            let n = inp.foreign_accounts.len();
            format!("Déclare tes {n} compte{} sur le formulaire 3916, même vides, puis coche la case 8UU.", if n > 1 { "s" } else { "" })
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

/// Année des revenus que le guide prépare : jusqu'à fin juin, la déclaration
/// en cours (année précédente) ; ensuite, l'année en cours, à préparer.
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
                adults,
                children,
                lives_alone: false,
                taxable_cents: taxable,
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
    fn annee_preparee() {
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
    fn per_gain_par_le_moteur() {
        let mut inp = base();
        inp.declarants = vec![me(3_000_00)];
        let g = guide(&inp);
        let per = item(&g, "per").unwrap();
        assert_eq!(per.cases[0].code, "6NS");
        assert_eq!(per.cases[0].amount_cents, Some(3_000_00));
        // 36 000 € pour une part : tranche à 30 %, 3 000 € déduits ≈ 900 €
        assert_eq!(
            per.gain_cents,
            inp.estimate.as_ref().map(|e| e.saving(3_000_00))
        );
        assert!((per.gain_cents.unwrap() - 900_00).abs() < 5_00);
        assert!(g.partial_year);
    }

    #[test]
    fn per_plafonne() {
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
    fn parent_isole_detacher_le_dernier_enfant_retire_la_case_t() {
        let mut inp = base();
        let mut e = estimate_tax(
            &TaxHousehold {
                adults: 1,
                children: 1,
                lives_alone: true,
                taxable_cents: 60_000_00,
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
        // Sans case T, détacher coûte 4 262 € d'avantage contre ≈ 1 220 € de déduction : rien à proposer.
        assert!(item(&guide(&inp), "enfant_majeur:5").is_none());
    }

    #[test]
    fn per_apres_70_ans_non_deductible() {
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
    fn cases_micro() {
        assert_eq!(micro_case(Regime::MicroBnc, false, 0), "5HQ");
        assert_eq!(micro_case(Regime::MicroCipav, true, 1), "5UE");
        assert_eq!(micro_case(Regime::MicroServices, true, 0), "5TB");
        assert_eq!(micro_case(Regime::MicroVente, false, 1), "5LO");
        let mut inp = base();
        inp.declarants[0].micro = vec![Micro {
            activity: "Studio".into(),
            regime: Regime::MicroBnc,
            liberatoire: true,
            ca_cents: 20_000_00,
        }];
        let g = guide(&inp);
        let m = g.items.iter().find(|i| i.id.starts_with("micro:")).unwrap();
        assert_eq!(m.group, Group::Oublier);
        assert_eq!(m.cases[0].code, "5TE");
        assert!(m.detail.contains("quand même"));
    }

    #[test]
    fn reduction_plafonnee_a_l_impot_credit_entier() {
        // Foyer non imposable : les dons ne rapportent rien, l'emploi à domicile si.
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
        // Avance immédiate : crédit déjà touché, montant prérempli à garder.
        inp.home_help_advance = true;
        let g = guide(&inp);
        assert_eq!(item(&g, "emploi_domicile").unwrap().gain_cents, None);
        assert_eq!(
            item(&g, "emploi_domicile").unwrap().cases[0].amount_cents,
            None
        );
    }

    #[test]
    fn dons_a_75_pour_cent() {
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
    fn garde_enfant_moins_de_6_ans() {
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
    fn scolarite_selon_l_age() {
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
        let g = guide(&inp);
        let s = item(&g, "scolarite").unwrap();
        assert_eq!(
            s.cases.iter().map(|c| c.code.as_str()).collect::<Vec<_>>(),
            vec!["7EA", "7EC"]
        );
        assert!(s.cases.iter().all(|c| c.amount_cents.is_none()));
        assert_eq!(s.gain_cents, Some(214_00));
        // Réduction maintenue par la LF 2026 (brochure IR 2026) : comptée dans le total.
        assert!(!s.uncertain);
        assert_eq!(g.total_gain_cents, 214_00);
    }

    #[test]
    fn emploi_domicile_majore_apres_65_ans() {
        // Brochure IR 2026 p. 238 : +1 500 € par enfant à charge et par membre du
        // foyer de plus de 65 ans au 31 décembre, 15 000 € au plus.
        let mut inp = base();
        assert_eq!(home_help_cap(&inp), 12_000_00);
        inp.declarants[0].birth_date = NaiveDate::from_ymd_opt(1961, 12, 31);
        assert_eq!(home_help_cap(&inp), 13_500_00);
        inp.declarants[0].birth_date = NaiveDate::from_ymd_opt(1962, 1, 1);
        assert_eq!(home_help_cap(&inp), 12_000_00, "64 ans au 31/12/2026");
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
    fn crypto_sous_305_euros_joindre_la_2086() {
        // Brochure IR 2026 p. 149 : la 2086 se joint même sous le seuil de 305 €.
        let mut inp = base();
        inp.crypto = Some(CryptoYear {
            gain_cents: 50_00,
            loss_cents: 0,
            cessions: 1,
            exempt: true,
        });
        let g = guide(&inp);
        let c = item(&g, "crypto_2086").unwrap();
        assert!(c.detail.contains("se joint quand même"), "{}", c.detail);
        assert!(c.action.contains("2086"), "{}", c.action);
        assert!(item(&g, "crypto_3cn").is_none());
    }

    #[test]
    fn option_bareme_seulement_si_gagnante() {
        // Tranche à 11 % : 60 % × 11 % = 6,6 % < 12,8 %
        let mut inp = base();
        inp.estimate = Some(est(1, 0, 22_000_00));
        inp.dividends_fr_cents = 2_000_00;
        assert!(item(&guide(&inp), "option_bareme").is_some());
        // Tranche à 30 % : 18 % > 12,8 %
        inp.estimate = Some(est(1, 0, 50_000_00));
        assert!(item(&guide(&inp), "option_bareme").is_none());
        assert_eq!(
            item(&guide(&inp), "dividendes").unwrap().group,
            Group::Verifier
        );
    }

    #[test]
    fn foncier_reel_si_interets_eleves() {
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
        // 6 720 € imposables au micro contre 5 280 € au réel : 1 440 € × (30 % + 17,2 %)
        assert!(
            (r.gain_cents.unwrap() - 680_00).abs() < 10_00,
            "{:?}",
            r.gain_cents
        );
        inp.rents_cents = 20_000_00;
        assert_eq!(
            item(&guide(&inp), "foncier_reel").unwrap().group,
            Group::Oublier
        );
    }

    #[test]
    fn comptes_etrangers_et_amendes() {
        assert!(is_foreign_bank("Trade Republic", ""));
        assert!(is_foreign_bank("", "Compte Revolut"));
        assert!(!is_foreign_bank("BoursoBank", "Compte joint"));
        assert!(is_foreign_currency("USD"));
        assert!(!is_foreign_currency("EUR"));
        assert!(!is_foreign_currency(""));
        assert!(is_foreign_crypto("coinbase"));
        assert!(!is_foreign_crypto("Ledger"));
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
    }

    #[test]
    fn enfant_majeur_detache_si_plus_avantageux() {
        // Couple très imposé, un enfant de 19 ans rattaché : demi-part plafonnée
        // à 1 807 € contre 4 075 € déduits à 41 % (≈ 1 670 €) : le rattachement gagne.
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
        // Enfant de 23 ans au foyer, non compté : forfait proposé, gain chiffré.
        inp.children[0].birth_date = NaiveDate::from_ymd_opt(2003, 2, 1);
        inp.children[0].counted = false;
        let g = guide(&inp);
        let it = item(&g, "enfant_majeur:5").unwrap();
        assert!(it.gain_cents.unwrap() > 1_000_00);
    }

    #[test]
    fn reperage_des_libelles() {
        assert!(is_home_help("PRLV URSSAF CESU 1234"));
        assert!(is_childcare("VIR MICRO-CRECHE LES LUTINS"));
        assert!(is_childcare("PAJEMPLOI SALAIRE"));
        assert!(is_aid_charity("DON RESTOS DU COEUR"));
        assert!(is_alimony("VIR PENSION ALIMENTAIRE MARS"));
        assert!(!is_home_help("CARREFOUR"));
    }

    #[test]
    fn syndicats_sans_faux_positifs() {
        // Péage : « Sud » n'est pas le syndicat SUD.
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
        // Vrais syndicats.
        assert!(is_union_dues("PRLV SEPA CFDT COTISATION"));
        assert!(is_union_dues("PRLV CGT UD 75"));
        assert!(is_union_dues("PRLV SEPA SYNDICAT SUD EDUCATION"));
        assert!(is_union_dues("UNION SYNDICALE SOLIDAIRES"));
        assert!(is_union_dues("PRLV FO SYNDICAT DES CADRES"));
        assert!(is_union_dues("COTISATION SYNDICALE 2026"));
    }

    #[test]
    fn categorie_prime_sur_le_libelle() {
        use crate::finance::profile::ExpenseKind as E;
        let transport = OpCategory::Depense(E::Transport);
        // Même avec un libellé de syndicat, une opération classée Transport ne compte pas.
        assert_eq!(detect("PRLV CFDT", -12_00, &transport), None);
        assert_eq!(
            detect("PRLV CFDT", -12_00, &OpCategory::Inconnu),
            Some(Bucket::Syndicat)
        );
        assert_eq!(
            detect(
                "PRLV SEPA AUTOROUTES DU SUD LA",
                -30_00,
                &OpCategory::Inconnu
            ),
            None
        );
        assert_eq!(
            detect("DON UNICEF", -50_00, &OpCategory::Depense(E::Dons)),
            Some(Bucket::Dons)
        );
        assert_eq!(
            detect("VIR PENSION ALIMENTAIRE", 300_00, &OpCategory::Inconnu),
            Some(Bucket::PensionRecue)
        );
        assert_eq!(
            detect("PRLV URSSAF CESU", -80_00, &OpCategory::Interne),
            None
        );
        for b in Bucket::ALL {
            assert_eq!(Bucket::from_item_id(b.item_id()), Some(b));
        }
    }

    #[test]
    fn operations_rattachees_a_la_ligne() {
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
    fn frais_reels_seuil() {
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
