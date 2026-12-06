//! Banques via Enable Banking (agrégateur agréé, accès DSP2).
//!
//! Gratuit pour ses propres comptes en mode « restricted production ».
//! Parcours :
//! 1. l'utilisateur crée une application sur enablebanking.com et colle ici
//!    son identifiant et sa clé privée (.pem) ;
//! 2. `start_auth` renvoie l'URL de la banque, où il se connecte ;
//! 3. la banque redirige vers l'URL de l'application avec `?code=…` : il colle
//!    cette URL, et `create_session` ouvre la session (valable ~180 jours) ;
//! 4. `balances` lit les soldes à chaque synchronisation ;
//! 5. `transactions` lit les opérations : tout l'historique disponible
//!    (stratégie « longest ») la première fois, puis les derniers jours.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use thunes_core::model::AccountKind;

use crate::error::{Result, SyncError, parse_cents, read_json};
use crate::jwt::{self, SigningKey};

const SERVICE: &str = "Enable Banking";
pub const API_ORIGIN: &str = "https://api.enablebanking.com";

/// Ce qui est stocké (chiffré) pour une connexion bancaire.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    pub app_id: String,
    pub private_key: String,
    pub aspsp_name: String,
    pub aspsp_country: String,
    /// Durée maximale du consentement accordée par la banque, en secondes.
    #[serde(default)]
    pub aspsp_max_consent: Option<i64>,
    /// URL de retour enregistrée dans l'application Enable Banking.
    #[serde(default)]
    pub redirect_url: String,
    /// État aléatoire de l'autorisation en cours (protection CSRF).
    #[serde(default)]
    pub pending_state: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub valid_until: Option<String>,
    #[serde(default)]
    pub accounts: Vec<BankAccount>,
    /// Historique des opérations déjà récupéré, par compte (uid).
    #[serde(default)]
    pub history: std::collections::BTreeMap<String, HistoryState>,
    /// Choix explicites de l'utilisateur, par compte (uid) : `true` = suivi,
    /// `false` = ignoré. Sans choix, les cartes sont ignorées et le reste suivi.
    #[serde(default)]
    pub follow: std::collections::BTreeMap<String, bool>,
}

impl Config {
    /// Le compte distant doit-il être synchronisé ?
    pub fn is_followed(&self, account: &BankAccount) -> bool {
        self.follow
            .get(&account.uid)
            .copied()
            .unwrap_or(!account.is_card())
    }
}

/// Où en est la récupération des opérations d'un compte.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HistoryState {
    /// Tout l'historique disponible a été demandé au moins une fois.
    #[serde(default)]
    pub full_done: bool,
    /// Opération la plus ancienne obtenue de la banque.
    #[serde(default)]
    pub oldest: Option<NaiveDate>,
    /// Opération comptabilisée la plus récente obtenue.
    #[serde(default)]
    pub newest: Option<NaiveDate>,
    /// Dernière récupération complète (horodatage RFC 3339).
    #[serde(default)]
    pub full_at: Option<String>,
    /// « Tout l'historique » demandé mais pas encore obtenu (fermeture de
    /// l'application, banque injoignable…) : la prochaine synchro le redemande.
    #[serde(default)]
    pub full_pending: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BankAccount {
    pub uid: String,
    pub name: String,
    pub iban: Option<String>,
    pub currency: Option<String>,
    pub cash_account_type: Option<String>,
    /// Autres informations transmises (produit, détails, identifiant non IBAN),
    /// utiles pour reconnaître une carte.
    #[serde(default)]
    pub details: String,
}

impl BankAccount {
    /// Carte bancaire (débit différé) présentée comme un compte par la banque.
    /// Indices : type DSP2 « CARD », mots « carte », « Visa »…, numéro de carte masqué.
    pub fn is_card(&self) -> bool {
        if self.cash_account_type.as_deref() == Some("CARD") {
            return true;
        }
        let text = format!("{} {}", self.name, self.details).to_lowercase();
        let words: Vec<&str> = text
            .split(|c: char| !c.is_alphanumeric() && c != '*')
            .filter(|w| !w.is_empty())
            .collect();
        const CARD_WORDS: [&str; 9] = [
            "carte",
            "cartes",
            "card",
            "cb",
            "visa",
            "mastercard",
            "amex",
            "maestro",
            "electron",
        ];
        if words.iter().any(|w| CARD_WORDS.contains(w)) {
            return true;
        }
        // numéro masqué : 4974 **** **** 1234, 4974XXXXXXXX1234…
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        compact
            .split(|c: char| !(c.is_ascii_digit() || c == '*' || c == 'x'))
            .any(|chunk| {
                let masked = chunk.chars().filter(|c| *c == '*' || *c == 'x').count();
                let digits = chunk.chars().filter(|c| c.is_ascii_digit()).count();
                chunk.len() >= 12 && masked >= 4 && digits >= 4
            })
    }

    /// Libellé lisible : nom du produit, ou fin d'IBAN.
    pub fn display_name(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.trim().to_string();
        }
        match &self.iban {
            Some(iban) if iban.len() > 4 => format!("Compte …{}", &iban[iban.len() - 4..]),
            _ => "Compte bancaire".into(),
        }
    }

    /// Devine le type d'enveloppe à partir du libellé et du type DSP2.
    /// On compare des mots entiers : « cel » ne doit pas reconnaître « Excellence ».
    pub fn guess_kind(&self) -> AccountKind {
        let n = self
            .name
            .to_lowercase()
            .replace(['-', '\'', '’', '.', '_'], " ");
        let words: Vec<&str> = n
            .split_whitespace()
            .filter(|w| !matches!(*w, "d" | "de" | "du" | "l"))
            .collect();
        let word = |w: &str| words.contains(&w);
        let phrase = |p: &str| format!(" {} ", words.join(" ")).contains(&format!(" {p} "));
        if phrase("livret a") || word("livreta") {
            AccountKind::LivretA
        } else if word("ldd") || word("ldds") || phrase("développement durable") {
            AccountKind::Ldds
        } else if word("lep") || phrase("épargne populaire") || phrase("epargne populaire") {
            AccountKind::Lep
        } else if phrase("livret jeune") {
            AccountKind::LivretJeune
        } else if word("pel") || phrase("plan épargne logement") || phrase("plan epargne logement")
        {
            AccountKind::Pel
        } else if word("cel")
            || phrase("compte épargne logement")
            || phrase("compte epargne logement")
        {
            AccountKind::Cel
        } else if phrase("pea pme") {
            AccountKind::PeaPme
        } else if word("pea") {
            AccountKind::Pea
        } else if word("titres") || word("cto") {
            AccountKind::Cto
        } else if phrase("assurance vie") || phrase("assurance-vie") {
            AccountKind::AssuranceVie
        } else if word("per") || word("perin") || word("retraite") {
            AccountKind::Per
        } else if word("livret")
            || word("épargne")
            || word("epargne")
            || self.cash_account_type.as_deref() == Some("SVGS")
        {
            AccountKind::AutreLivret
        } else {
            AccountKind::CompteCourant
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Aspsp {
    pub name: String,
    pub country: String,
    #[serde(default)]
    pub logo: Option<String>,
    /// Durée maximale du consentement, en secondes.
    #[serde(default)]
    pub maximum_consent_validity: Option<i64>,
    #[serde(default)]
    pub psu_types: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Application {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub redirect_urls: Vec<String>,
    #[serde(default)]
    pub active: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
struct AuthResponse {
    url: String,
}

#[derive(Debug, Clone, Deserialize)]
struct AccountId {
    #[serde(default)]
    iban: Option<String>,
    #[serde(default)]
    other: Option<OtherId>,
}

#[derive(Debug, Clone, Deserialize)]
struct OtherId {
    #[serde(default)]
    identification: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct SessionAccountObj {
    uid: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    product: Option<String>,
    #[serde(default)]
    details: Option<String>,
    #[serde(default)]
    account_id: Option<AccountId>,
    #[serde(default)]
    currency: Option<String>,
    #[serde(default)]
    cash_account_type: Option<String>,
}

/// Selon les versions de l'API, les comptes d'une session sont des objets ou de simples uid.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum SessionAccount {
    Obj(SessionAccountObj),
    Uid(String),
}

#[derive(Debug, Clone, Deserialize)]
struct Access {
    #[serde(default)]
    valid_until: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct SessionResponse {
    session_id: String,
    #[serde(default)]
    accounts: Vec<SessionAccount>,
    #[serde(default)]
    access: Option<Access>,
}

#[derive(Debug, Clone)]
pub struct Session {
    pub session_id: String,
    pub valid_until: Option<String>,
    pub accounts: Vec<BankAccount>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BalanceAmount {
    pub currency: String,
    pub amount: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Balance {
    pub balance_amount: BalanceAmount,
    pub balance_type: String,
    #[serde(default)]
    pub reference_date: Option<String>,
}

#[derive(Deserialize)]
struct BalancesResponse {
    #[serde(default)]
    balances: Vec<Balance>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct Party {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct BankTxCode {
    #[serde(default)]
    description: Option<String>,
}

/// Opération telle que renvoyée par l'API (tous les champs sont facultatifs
/// selon les banques).
#[derive(Debug, Clone, Deserialize)]
pub struct RawTransaction {
    #[serde(default)]
    entry_reference: Option<String>,
    #[serde(default)]
    transaction_id: Option<String>,
    transaction_amount: BalanceAmount,
    #[serde(default)]
    creditor: Option<Party>,
    #[serde(default)]
    debtor: Option<Party>,
    #[serde(default)]
    bank_transaction_code: Option<BankTxCode>,
    /// « CRDT » (crédit) ou « DBIT » (débit).
    #[serde(default)]
    credit_debit_indicator: Option<String>,
    /// « BOOK » (comptabilisée), « PDNG » (à venir)…
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    booking_date: Option<String>,
    #[serde(default)]
    value_date: Option<String>,
    #[serde(default)]
    transaction_date: Option<String>,
    #[serde(default)]
    remittance_information: Option<Vec<String>>,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Deserialize)]
struct TransactionsPage {
    #[serde(default)]
    transactions: Vec<RawTransaction>,
    #[serde(default)]
    continuation_key: Option<String>,
}

/// Opération comptabilisée, normalisée (montant signé en centimes).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transaction {
    /// Identifiant stable fourni par la banque, s'il existe.
    pub external_id: Option<String>,
    pub date: NaiveDate,
    pub value_date: Option<NaiveDate>,
    pub label: String,
    /// Contrepartie (bénéficiaire d'un débit, émetteur d'un crédit).
    pub counterparty: Option<String>,
    pub amount_cents: i64,
    pub currency: String,
}

fn parse_day(s: &Option<String>) -> Option<NaiveDate> {
    let s = s.as_deref()?.trim();
    NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()
}

impl RawTransaction {
    /// Normalise ; `None` pour une opération non comptabilisée ou illisible.
    pub fn normalize(&self) -> Option<Transaction> {
        if let Some(st) = self.status.as_deref()
            && st != "BOOK"
        {
            return None;
        }
        let raw = parse_cents(&self.transaction_amount.amount)?;
        // L'API donne un montant positif et le sens à part ; certaines banques
        // signent déjà le montant : on respecte alors le signe fourni.
        let amount_cents = match self.credit_debit_indicator.as_deref() {
            Some("DBIT") => -raw.abs(),
            Some("CRDT") => raw.abs(),
            _ => raw,
        };
        let date = parse_day(&self.booking_date)
            .or_else(|| parse_day(&self.transaction_date))
            .or_else(|| parse_day(&self.value_date))?;
        let counterparty = if amount_cents < 0 {
            &self.creditor
        } else {
            &self.debtor
        }
        .as_ref()
        .and_then(|p| p.name.clone())
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());
        let mut parts: Vec<String> = self
            .remittance_information
            .iter()
            .flatten()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|l| !l.is_empty())
            .collect();
        parts.dedup();
        let mut label = parts.join(" ");
        if label.is_empty() {
            label = counterparty
                .clone()
                .or_else(|| self.note.clone())
                .or_else(|| {
                    self.bank_transaction_code
                        .as_ref()
                        .and_then(|c| c.description.clone())
                })
                .unwrap_or_else(|| "Opération".into());
        }
        let external_id = self
            .entry_reference
            .clone()
            .or_else(|| self.transaction_id.clone())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Some(Transaction {
            external_id,
            date,
            value_date: parse_day(&self.value_date),
            label: label.chars().take(300).collect(),
            counterparty,
            amount_cents,
            currency: self.transaction_amount.currency.to_uppercase(),
        })
    }
}

/// Résultat d'une récupération d'opérations.
#[derive(Debug, Clone, Default)]
pub struct Fetched {
    pub transactions: Vec<Transaction>,
    /// Pages lues.
    pub pages: usize,
    /// Arrêt au plafond de pages : l'historique est peut-être incomplet.
    pub truncated: bool,
}

/// Plafond de sécurité contre une pagination qui ne finirait jamais.
pub const MAX_PAGES: usize = 1_000;

/// Choisit le solde le plus représentatif : comptable clôturé, puis
/// comptable intrajournalier, puis prévisionnel, puis disponible.
pub fn pick_balance(balances: &[Balance]) -> Option<(i64, String)> {
    const PREFERENCE: [&str; 6] = ["CLBD", "ITBD", "XPCD", "CLAV", "ITAV", "OPBD"];
    let rank = |t: &str| {
        PREFERENCE
            .iter()
            .position(|p| *p == t)
            .unwrap_or(PREFERENCE.len())
    };
    balances
        .iter()
        .filter(|b| parse_cents(&b.balance_amount.amount).is_some())
        .min_by_key(|b| rank(&b.balance_type))
        .map(|b| {
            (
                parse_cents(&b.balance_amount.amount).expect("filtré"),
                b.balance_amount.currency.to_uppercase(),
            )
        })
}

/// Extrait le code d'autorisation de l'URL de retour collée par l'utilisateur.
pub fn code_from_redirect(redirected: &str, expected_state: Option<&str>) -> Result<String> {
    let url = url::Url::parse(redirected.trim())
        .map_err(|_| SyncError::Invalid("colle l'adresse complète de la page de retour".into()))?;
    let get = |k: &str| {
        url.query_pairs()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.into_owned())
    };
    if let Some(err) = get("error") {
        let desc = get("error_description").unwrap_or_default();
        return Err(SyncError::Invalid(format!(
            "la banque a refusé l'accès : {err} {desc}"
        )));
    }
    if let (Some(expected), Some(state)) = (expected_state, get("state"))
        && expected != state
    {
        return Err(SyncError::Invalid(
            "cette adresse ne correspond pas à la demande en cours : relance la connexion".into(),
        ));
    }
    get("code")
        .ok_or_else(|| SyncError::Invalid("aucun code d'autorisation dans cette adresse".into()))
}

pub struct Client {
    http: reqwest::Client,
    origin: String,
    app_id: String,
    key: SigningKey,
}

impl Client {
    pub fn new(app_id: &str, private_key: &str) -> Result<Self> {
        Self::with_origin(app_id, private_key, API_ORIGIN)
    }

    pub fn with_origin(app_id: &str, private_key: &str, origin: &str) -> Result<Self> {
        let app_id = app_id.trim().to_string();
        if app_id.is_empty() {
            return Err(SyncError::Invalid(
                "l'identifiant d'application est obligatoire".into(),
            ));
        }
        Ok(Self {
            http: crate::http_client(),
            origin: origin.trim_end_matches('/').to_string(),
            app_id,
            key: SigningKey::rsa(private_key)?,
        })
    }

    fn bearer(&self) -> Result<String> {
        let iat = Utc::now().timestamp();
        let claims = json!({
            "iss": "enablebanking.com",
            "aud": "api.enablebanking.com",
            "iat": iat,
            "exp": iat + 3600,
        });
        jwt::encode(&self.key, json!({ "kid": self.app_id }), &claims)
    }

    async fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T> {
        let req = self
            .http
            .get(format!("{}{path}", self.origin))
            .bearer_auth(self.bearer()?)
            .query(query);
        read_json(SERVICE, req.send().await).await
    }

    async fn post<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<T> {
        let req = self
            .http
            .post(format!("{}{path}", self.origin))
            .bearer_auth(self.bearer()?)
            .json(body);
        read_json(SERVICE, req.send().await).await
    }

    /// Vérifie la clé et renvoie la configuration de l'application (URL de retour…).
    pub async fn application(&self) -> Result<Application> {
        self.get("/application", &[]).await
    }

    /// Banques disponibles dans un pays.
    pub async fn aspsps(&self, country: &str) -> Result<Vec<Aspsp>> {
        #[derive(Deserialize)]
        struct R {
            aspsps: Vec<Aspsp>,
        }
        let mut list = self
            .get::<R>("/aspsps", &[("country", country)])
            .await?
            .aspsps;
        list.retain(|a| a.psu_types.is_empty() || a.psu_types.iter().any(|t| t == "personal"));
        list.sort_by_key(|a| a.name.to_lowercase());
        Ok(list)
    }

    /// Démarre l'autorisation : renvoie l'URL de connexion à la banque.
    pub async fn start_auth(
        &self,
        aspsp: &Aspsp,
        redirect_url: &str,
        state: &str,
    ) -> Result<String> {
        if !redirect_url.starts_with("https://") && !redirect_url.starts_with("http://") {
            return Err(SyncError::Invalid(
                "ajoute une URL de retour à ton application Enable Banking".into(),
            ));
        }
        let max = aspsp.maximum_consent_validity.unwrap_or(90 * 86_400);
        // Un peu de marge pour ne pas dépasser la limite de la banque.
        let validity = Duration::seconds((max - 3_600).clamp(86_400, 180 * 86_400));
        let valid_until: DateTime<Utc> = Utc::now() + validity;
        let body = json!({
            "access": { "valid_until": valid_until.to_rfc3339() },
            "aspsp": { "name": aspsp.name, "country": aspsp.country },
            "state": state,
            "redirect_url": redirect_url,
            "psu_type": "personal",
        });
        Ok(self.post::<AuthResponse>("/auth", &body).await?.url)
    }

    /// Ouvre la session à partir du code d'autorisation.
    pub async fn create_session(&self, code: &str) -> Result<Session> {
        let r: SessionResponse = self.post("/sessions", &json!({ "code": code })).await?;
        let accounts = r
            .accounts
            .into_iter()
            .map(|a| match a {
                SessionAccount::Uid(uid) => BankAccount {
                    uid,
                    name: String::new(),
                    iban: None,
                    currency: None,
                    cash_account_type: None,
                    details: String::new(),
                },
                SessionAccount::Obj(o) => {
                    let (iban, other) = match o.account_id {
                        Some(i) => (i.iban, i.other.and_then(|x| x.identification)),
                        None => (None, None),
                    };
                    let details = [o.product.clone(), o.details.clone(), other]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" ");
                    BankAccount {
                        uid: o.uid,
                        name: o.name.or(o.product).or(o.details).unwrap_or_default(),
                        iban,
                        currency: o.currency,
                        cash_account_type: o.cash_account_type,
                        details,
                    }
                }
            })
            .collect();
        Ok(Session {
            session_id: r.session_id,
            valid_until: r.access.and_then(|a| a.valid_until),
            accounts,
        })
    }

    /// Opérations comptabilisées d'un compte, toutes pages lues.
    ///
    /// - `since = None` : tout l'historique que la banque accepte de fournir
    ///   (stratégie « longest » d'Enable Banking) ;
    /// - `since = Some(d)` : depuis cette date (stratégie par défaut).
    ///
    /// Une page vide peut porter une clé de suite : on continue tant qu'il y en a une,
    /// en renvoyant exactement les mêmes paramètres.
    pub async fn transactions(
        &self,
        account_uid: &str,
        since: Option<NaiveDate>,
    ) -> Result<Fetched> {
        let path = format!("/accounts/{account_uid}/transactions");
        let since_s = since.map(|d| d.format("%Y-%m-%d").to_string());
        let mut out = Fetched::default();
        let mut key: Option<String> = None;
        loop {
            let mut q: Vec<(&str, &str)> = Vec::new();
            match &since_s {
                Some(d) => q.push(("date_from", d)),
                None => q.push(("strategy", "longest")),
            }
            if let Some(k) = &key {
                q.push(("continuation_key", k));
            }
            let page: TransactionsPage = self.get(&path, &q).await?;
            out.pages += 1;
            out.transactions.extend(
                page.transactions
                    .iter()
                    .filter_map(RawTransaction::normalize),
            );
            match page.continuation_key.filter(|k| !k.is_empty()) {
                Some(next) if Some(&next) != key.as_ref() => {
                    if out.pages >= MAX_PAGES {
                        out.truncated = true;
                        break;
                    }
                    key = Some(next);
                }
                _ => break,
            }
        }
        Ok(out)
    }

    pub async fn balances(&self, account_uid: &str) -> Result<Vec<Balance>> {
        Ok(self
            .get::<BalancesResponse>(&format!("/accounts/{account_uid}/balances"), &[])
            .await?
            .balances)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jwt::tests::test_rsa_pem;

    fn bal(t: &str, amount: &str) -> Balance {
        Balance {
            balance_amount: BalanceAmount {
                currency: "EUR".into(),
                amount: amount.into(),
            },
            balance_type: t.into(),
            reference_date: None,
        }
    }

    #[test]
    fn picks_booked_balance_first() {
        let b = [
            bal("ITAV", "90.00"),
            bal("CLBD", "100.50"),
            bal("XPCD", "80"),
        ];
        assert_eq!(pick_balance(&b), Some((10_050, "EUR".into())));
        assert_eq!(
            pick_balance(&[bal("OTHR", "12")]),
            Some((1_200, "EUR".into()))
        );
        assert_eq!(pick_balance(&[]), None);
    }

    #[test]
    fn guesses_account_kinds() {
        let acc = |name: &str, t: Option<&str>| BankAccount {
            uid: "u".into(),
            name: name.into(),
            iban: None,
            currency: None,
            cash_account_type: t.map(Into::into),
            details: String::new(),
        };
        assert_eq!(acc("Livret A", None).guess_kind(), AccountKind::LivretA);
        assert_eq!(acc("LDDS", None).guess_kind(), AccountKind::Ldds);
        assert_eq!(
            acc("Compte de dépôt", Some("CACC")).guess_kind(),
            AccountKind::CompteCourant
        );
        assert_eq!(
            acc("Livret Bourso+", None).guess_kind(),
            AccountKind::AutreLivret
        );
        assert_eq!(acc("", Some("SVGS")).guess_kind(), AccountKind::AutreLivret);
        assert_eq!(
            acc("Plan d'épargne logement", None).guess_kind(),
            AccountKind::Pel
        );
        assert_eq!(
            acc("Compte d'épargne logement", None).guess_kind(),
            AccountKind::Cel
        );
        assert_eq!(
            acc("Compte Excellence", Some("CACC")).guess_kind(),
            AccountKind::CompteCourant
        );
        assert_eq!(
            acc("Livret d'Épargne Populaire", None).guess_kind(),
            AccountKind::Lep
        );
        assert_eq!(
            acc("Compte Marcel Vie", Some("CACC")).guess_kind(),
            AccountKind::CompteCourant
        );
    }

    #[test]
    fn recognizes_cards() {
        let acc = |name: &str, details: &str, t: Option<&str>| BankAccount {
            uid: "u".into(),
            name: name.into(),
            iban: None,
            currency: None,
            cash_account_type: t.map(Into::into),
            details: details.into(),
        };
        assert!(acc("Compte courant", "", Some("CARD")).is_card());
        assert!(acc("VISA PREMIER", "", Some("CACC")).is_card());
        assert!(acc("Carte Ultim", "", None).is_card());
        assert!(acc("M. Robin", "Visa Classic", None).is_card());
        assert!(acc("", "4974 **** **** 1234", None).is_card());
        assert!(acc("Débit différé", "4974XXXXXXXX1234", None).is_card());
        assert!(!acc("Compte de dépôt", "", Some("CACC")).is_card());
        assert!(!acc("Livret A", "", Some("SVGS")).is_card());
        assert!(!acc("Compte Excellence", "FR7630001007941234567890185", None).is_card());
        assert!(!acc("Boursorama Banque", "", None).is_card());
    }

    #[test]
    fn cards_are_ignored_unless_followed() {
        let mut cfg = Config::default();
        let card = BankAccount {
            uid: "c".into(),
            name: "Visa Premier".into(),
            iban: None,
            currency: None,
            cash_account_type: None,
            details: String::new(),
        };
        let current = BankAccount {
            uid: "a".into(),
            name: "Compte de dépôt".into(),
            ..card.clone()
        };
        assert!(!cfg.is_followed(&card));
        assert!(cfg.is_followed(&current));
        cfg.follow.insert("c".into(), true);
        cfg.follow.insert("a".into(), false);
        assert!(cfg.is_followed(&card));
        assert!(!cfg.is_followed(&current));
        // anciennes configurations, sans les nouveaux champs
        let old: Config = serde_json::from_str(r#"{"app_id":"x","private_key":"k","aspsp_name":"B","aspsp_country":"FR","accounts":[{"uid":"u","name":"n","iban":null,"currency":null,"cash_account_type":null}]}"#).unwrap();
        assert!(old.follow.is_empty());
        assert_eq!(old.accounts[0].details, "");
    }

    #[test]
    fn display_name_falls_back_to_iban() {
        let a = BankAccount {
            uid: "u".into(),
            name: " ".into(),
            iban: Some("FR7630004000031234567890143".into()),
            currency: None,
            cash_account_type: None,
            details: String::new(),
        };
        assert_eq!(a.display_name(), "Compte …0143");
    }

    #[test]
    fn extracts_code_from_redirect() {
        let url = "https://example.org/callback?state=abc&code=XYZ-123";
        assert_eq!(code_from_redirect(url, Some("abc")).unwrap(), "XYZ-123");
        assert!(code_from_redirect(url, Some("other")).is_err());
        assert!(code_from_redirect("https://example.org/cb?error=access_denied", None).is_err());
        assert!(code_from_redirect("pas une url", None).is_err());
        assert!(code_from_redirect("https://example.org/cb?state=abc", Some("abc")).is_err());
    }

    #[test]
    fn normalizes_transactions() {
        let raw: Vec<RawTransaction> = serde_json::from_str(r#"[
            {"entry_reference":"E1","transaction_amount":{"currency":"EUR","amount":"42.50"},
             "creditor":{"name":"EDF"},"credit_debit_indicator":"DBIT","status":"BOOK",
             "booking_date":"2026-11-03","value_date":"2026-11-02",
             "remittance_information":["PRLV SEPA EDF", "  ECH 03/11  "]},
            {"transaction_amount":{"currency":"eur","amount":"2500"},"debtor":{"name":"ACME SAS"},
             "credit_debit_indicator":"CRDT","booking_date":"2026-11-28"},
            {"transaction_amount":{"currency":"EUR","amount":"10"},"credit_debit_indicator":"DBIT",
             "status":"PDNG","booking_date":"2026-12-01"},
            {"transaction_amount":{"currency":"EUR","amount":"-7.20"},"transaction_date":"2026-11-30T10:00:00Z"}
        ]"#).unwrap();
        let t: Vec<Transaction> = raw.iter().filter_map(RawTransaction::normalize).collect();
        assert_eq!(t.len(), 3, "l'opération à venir est écartée");
        assert_eq!(t[0].amount_cents, -4250);
        assert_eq!(t[0].label, "PRLV SEPA EDF ECH 03/11");
        assert_eq!(t[0].counterparty.as_deref(), Some("EDF"));
        assert_eq!(t[0].external_id.as_deref(), Some("E1"));
        assert_eq!(t[0].value_date, NaiveDate::from_ymd_opt(2026, 11, 2));
        assert_eq!(
            (
                t[1].amount_cents,
                t[1].label.as_str(),
                t[1].currency.as_str()
            ),
            (250000, "ACME SAS", "EUR")
        );
        assert_eq!(t[2].amount_cents, -720);
        assert_eq!(t[2].date, NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
    }

    #[tokio::test]
    async fn paginates_full_history() {
        let mut server = mockito::Server::new_async().await;
        let first = server
            .mock("GET", "/accounts/acc-1/transactions")
            .match_query(mockito::Matcher::Regex("^strategy=longest$".into()))
            .with_body(r#"{"transactions":[
                {"entry_reference":"a","transaction_amount":{"currency":"EUR","amount":"1"},"credit_debit_indicator":"DBIT","booking_date":"2025-01-02"}
            ],"continuation_key":"k1"}"#)
            .create_async()
            .await;
        // Page vide mais avec une clé : il faut continuer.
        let second = server
            .mock("GET", "/accounts/acc-1/transactions")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("strategy".into(), "longest".into()),
                mockito::Matcher::UrlEncoded("continuation_key".into(), "k1".into()),
            ]))
            .with_body(r#"{"transactions":[],"continuation_key":"k2"}"#)
            .create_async()
            .await;
        let third = server
            .mock("GET", "/accounts/acc-1/transactions")
            .match_query(mockito::Matcher::UrlEncoded("continuation_key".into(), "k2".into()))
            .with_body(r#"{"transactions":[
                {"entry_reference":"b","transaction_amount":{"currency":"EUR","amount":"2"},"credit_debit_indicator":"CRDT","booking_date":"2023-06-30"}
            ],"continuation_key":null}"#)
            .create_async()
            .await;
        let recent = server
            .mock("GET", "/accounts/acc-1/transactions")
            .match_query(mockito::Matcher::UrlEncoded(
                "date_from".into(),
                "2026-11-20".into(),
            ))
            .with_body(r#"{"transactions":[]}"#)
            .create_async()
            .await;

        let c = Client::with_origin("app-id", &test_rsa_pem(), &server.url()).unwrap();
        let f = c.transactions("acc-1", None).await.unwrap();
        assert_eq!(f.pages, 3);
        assert!(!f.truncated);
        assert_eq!(
            f.transactions
                .iter()
                .map(|t| t.amount_cents)
                .collect::<Vec<_>>(),
            [-100, 200]
        );
        first.assert_async().await;
        second.assert_async().await;
        third.assert_async().await;

        let f = c
            .transactions("acc-1", NaiveDate::from_ymd_opt(2026, 11, 20))
            .await
            .unwrap();
        assert!(f.transactions.is_empty());
        recent.assert_async().await;
    }

    #[tokio::test]
    async fn full_flow_against_mock() {
        let mut server = mockito::Server::new_async().await;
        let bearer = mockito::Matcher::Regex("^Bearer .+\\..+\\..+$".into());
        server
            .mock("GET", "/aspsps")
            .match_query(mockito::Matcher::UrlEncoded("country".into(), "FR".into()))
            .match_header("authorization", bearer.clone())
            .with_body(r#"{"aspsps":[
                {"name":"La Banque Postale","country":"FR","maximum_consent_validity":15552000,"psu_types":["personal","business"]},
                {"name":"Boursorama","country":"FR","psu_types":["personal"]},
                {"name":"Pro Only","country":"FR","psu_types":["business"]}
            ]}"#)
            .create_async()
            .await;
        let auth = server
            .mock("POST", "/auth")
            .match_body(mockito::Matcher::PartialJsonString(
                r#"{"aspsp":{"name":"Boursorama","country":"FR"},"state":"s1","redirect_url":"https://ex.org/cb","psu_type":"personal"}"#.into(),
            ))
            .with_body(r#"{"url":"https://bank.example/login","authorization_id":"a1"}"#)
            .create_async()
            .await;
        server
            .mock("POST", "/sessions")
            .match_body(mockito::Matcher::Json(json!({"code":"C0DE"})))
            .with_body(r#"{"session_id":"sess","access":{"valid_until":"2027-06-01T00:00:00Z"},"accounts":[
                {"uid":"acc-1","name":"Livret A","account_id":{"iban":"FR761111"},"currency":"EUR","cash_account_type":"SVGS"},
                {"uid":"acc-2","product":"Compte bancaire","currency":"EUR","cash_account_type":"CACC"}
            ]}"#)
            .create_async()
            .await;
        server
            .mock("GET", "/accounts/acc-1/balances")
            .with_body(r#"{"balances":[
                {"name":"Booked","balance_amount":{"currency":"EUR","amount":"22950.00"},"balance_type":"CLBD","reference_date":"2026-12-02"},
                {"name":"Available","balance_amount":{"currency":"EUR","amount":"22950.00"},"balance_type":"ITAV"}
            ]}"#)
            .create_async()
            .await;
        server
            .mock("GET", "/accounts/acc-2/balances")
            .with_status(401)
            .with_body(r#"{"code":401,"message":"Session expired","error":"EXPIRED_SESSION"}"#)
            .create_async()
            .await;

        let c = Client::with_origin("app-id", &test_rsa_pem(), &server.url()).unwrap();
        let banks = c.aspsps("FR").await.unwrap();
        assert_eq!(
            banks.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(),
            ["Boursorama", "La Banque Postale"]
        );

        let url = c
            .start_auth(&banks[0], "https://ex.org/cb", "s1")
            .await
            .unwrap();
        assert_eq!(url, "https://bank.example/login");
        auth.assert_async().await;

        let s = c.create_session("C0DE").await.unwrap();
        assert_eq!(s.session_id, "sess");
        assert_eq!(s.accounts[0].iban.as_deref(), Some("FR761111"));
        assert_eq!(s.accounts[1].name, "Compte bancaire");
        assert_eq!(s.accounts[0].guess_kind(), AccountKind::LivretA);

        let b = c.balances("acc-1").await.unwrap();
        assert_eq!(pick_balance(&b), Some((2_295_000, "EUR".into())));
        assert!(matches!(c.balances("acc-2").await, Err(SyncError::Expired)));
    }
}
