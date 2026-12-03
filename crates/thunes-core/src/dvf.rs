//! Prix du marché immobilier à partir des « Demandes de valeurs foncières »
//! (DVF géolocalisées, publiées par Etalab à partir des données de la DGFiP).
//!
//! Les fichiers bruts (un par département et par année) listent chaque vente.
//! On n'en garde que des statistiques agrégées : prix médian au m² par
//! commune (et pour tout le département), par type de bien et par année.
//! Ces statistiques sont stockées dans le coffre chiffré ; les fichiers bruts
//! ne sont jamais conservés.
//!
//! Format attendu : CSV avec ligne d'en-tête. Les colonnes sont retrouvées par
//! leur nom, pas par leur position, pour résister aux évolutions du format.
//! Une vente (`id_mutation`) peut occuper plusieurs lignes : une par lot ou
//! par parcelle, avec la valeur foncière répétée sur chacune.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Adresse de téléchargement d'un fichier départemental.
pub fn department_url(year: i32, departement: &str) -> String {
    format!(
        "https://files.data.gouv.fr/geo-dvf/latest/csv/{year}/departements/{departement}.csv.gz"
    )
}

/// Type de logement suivi par l'indice de prix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HousingType {
    Appartement,
    Maison,
}

impl HousingType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Appartement => "appartement",
            Self::Maison => "maison",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "appartement" | "Appartement" => Some(Self::Appartement),
            "maison" | "Maison" => Some(Self::Maison),
            _ => None,
        }
    }
}

/// Échelle géographique d'une statistique.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Commune,
    Departement,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Commune => "commune",
            Self::Departement => "departement",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "commune" => Some(Self::Commune),
            "departement" => Some(Self::Departement),
            _ => None,
        }
    }
}

/// Prix au m² observés sur une année, pour une zone et un type de logement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriceStat {
    pub level: Level,
    /// Code INSEE de la commune, ou code du département.
    pub code: String,
    pub name: String,
    pub housing: HousingType,
    pub year: i32,
    /// Nombre de ventes retenues.
    pub sales: u32,
    pub median_m2: f64,
    pub q1_m2: f64,
    pub q3_m2: f64,
}

/// Code du département d'une commune (« 2A » pour la Corse-du-Sud, « 974 » pour La Réunion…).
pub fn departement_of(commune_code: &str) -> Option<String> {
    let c = commune_code.trim();
    if c.len() != 5 || !c.is_ascii() {
        return None;
    }
    if c.starts_with("97") || c.starts_with("98") {
        Some(c[..3].to_string())
    } else {
        Some(c[..2].to_string())
    }
}

/// Vérifie qu'un code de département a une forme plausible.
pub fn normalize_departement(input: &str) -> Result<String> {
    let d = input.trim().to_uppercase();
    let ok = match d.len() {
        1 => d.chars().all(|c| c.is_ascii_digit()),
        2 => d == "2A" || d == "2B" || d.chars().all(|c| c.is_ascii_digit()),
        3 => d.starts_with("97") && d.chars().all(|c| c.is_ascii_digit()),
        _ => false,
    };
    if !ok {
        return Err(Error::Invalid(format!(
            "code de département invalide : « {input} »"
        )));
    }
    Ok(if d.len() == 1 { format!("0{d}") } else { d })
}

// Filtres anti-aberrations : on écarte les ventes peu représentatives.
const MIN_SURFACE: f64 = 9.0;
const MAX_SURFACE: f64 = 1_000.0;
const MIN_PRICE_M2: f64 = 300.0;
const MAX_PRICE_M2: f64 = 40_000.0;

#[derive(Default)]
struct Mutation {
    year: i32,
    commune: String,
    commune_name: String,
    departement: String,
    is_sale: bool,
    price: f64,
    /// Logements (hors dépendances) présents dans la vente.
    housing: Vec<(HousingType, f64)>,
    /// Présence d'un local d'activité : prix non comparable.
    has_business: bool,
}

/// Accumulateur : on lui donne un ou plusieurs fichiers, il en sort les statistiques.
#[derive(Default)]
pub struct Aggregator {
    // (niveau, code, type, année) -> prix au m²
    samples: HashMap<(Level, String, HousingType, i32), Vec<f64>>,
    names: HashMap<(Level, String), String>,
}

impl Aggregator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Lit un fichier CSV DVF (déjà décompressé).
    pub fn add_csv(&mut self, reader: impl Read) -> Result<()> {
        let mut rdr = csv::ReaderBuilder::new().flexible(true).from_reader(reader);
        let headers = rdr.headers().map_err(csv_err)?.clone();
        let col = |name: &str| {
            headers.iter().position(|h| h == name).ok_or_else(|| {
                Error::Invalid(format!(
                    "fichier DVF inattendu : colonne « {name} » absente"
                ))
            })
        };
        let c_id = col("id_mutation")?;
        let c_date = col("date_mutation")?;
        let c_nature = col("nature_mutation")?;
        let c_value = col("valeur_fonciere")?;
        let c_commune = col("code_commune")?;
        let c_commune_name = col("nom_commune")?;
        let c_dep = col("code_departement")?;
        let c_type = col("type_local")?;
        let c_surface = col("surface_reelle_bati")?;

        let mut mutations: HashMap<String, Mutation> = HashMap::new();
        let mut record = csv::StringRecord::new();
        while rdr.read_record(&mut record).map_err(csv_err)? {
            let get = |i: usize| record.get(i).unwrap_or("").trim();
            let id = get(c_id);
            if id.is_empty() {
                continue;
            }
            let m = mutations.entry(id.to_string()).or_insert_with(|| Mutation {
                year: get(c_date)
                    .get(..4)
                    .and_then(|y| y.parse().ok())
                    .unwrap_or(0),
                commune: get(c_commune).to_string(),
                commune_name: get(c_commune_name).to_string(),
                departement: get(c_dep).to_string(),
                is_sale: get(c_nature) == "Vente",
                price: get(c_value).replace(',', ".").parse().unwrap_or(0.0),
                ..Default::default()
            });
            match get(c_type) {
                t @ ("Appartement" | "Maison") => {
                    let surface: f64 = get(c_surface).replace(',', ".").parse().unwrap_or(0.0);
                    m.housing
                        .push((HousingType::parse(t).expect("type connu"), surface));
                }
                "Local industriel. commercial ou assimilé" => m.has_business = true,
                _ => {} // dépendances, parcelles nues : n'empêchent pas la comparaison
            }
        }

        for m in mutations.into_values() {
            // Une seule vente d'un seul logement : sinon le prix au m² ne veut rien dire.
            if !m.is_sale || m.has_business || m.housing.len() != 1 || m.year == 0 {
                continue;
            }
            let (housing, surface) = m.housing[0];
            if !(MIN_SURFACE..=MAX_SURFACE).contains(&surface) || m.price <= 0.0 {
                continue;
            }
            let m2 = m.price / surface;
            if !(MIN_PRICE_M2..=MAX_PRICE_M2).contains(&m2) {
                continue;
            }
            for (level, code, name) in [
                (Level::Commune, m.commune, m.commune_name),
                (Level::Departement, m.departement.clone(), m.departement),
            ] {
                if code.is_empty() {
                    continue;
                }
                self.names.entry((level, code.clone())).or_insert(name);
                self.samples
                    .entry((level, code, housing, m.year))
                    .or_default()
                    .push(m2);
            }
        }
        Ok(())
    }

    /// Statistiques finales (médiane et quartiles). Les zones avec trop peu de
    /// ventes sont gardées : c'est au moment de l'estimation qu'on décide si
    /// l'échantillon est suffisant.
    pub fn finish(self) -> Vec<PriceStat> {
        let mut out: BTreeMap<(Level, String, HousingType, i32), PriceStat> = BTreeMap::new();
        for ((level, code, housing, year), mut v) in self.samples {
            v.sort_by(|a, b| a.total_cmp(b));
            let name = self
                .names
                .get(&(level, code.clone()))
                .cloned()
                .unwrap_or_default();
            let stat = PriceStat {
                level,
                code: code.clone(),
                name,
                housing,
                year,
                sales: v.len() as u32,
                median_m2: quantile(&v, 0.5),
                q1_m2: quantile(&v, 0.25),
                q3_m2: quantile(&v, 0.75),
            };
            out.insert((level, code, housing, year), stat);
        }
        out.into_values().collect()
    }
}

/// Quantile par interpolation linéaire sur un échantillon trié.
pub fn quantile(sorted: &[f64], q: f64) -> f64 {
    match sorted.len() {
        0 => 0.0,
        1 => sorted[0],
        n => {
            let pos = q * (n - 1) as f64;
            let lo = pos.floor() as usize;
            let hi = pos.ceil() as usize;
            sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64)
        }
    }
}

fn csv_err(e: csv::Error) -> Error {
    Error::Invalid(format!("fichier DVF illisible : {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "id_mutation,date_mutation,numero_disposition,nature_mutation,valeur_fonciere,adresse_numero,code_postal,code_commune,nom_commune,code_departement,id_parcelle,type_local,surface_reelle_bati,nombre_pieces_principales,surface_terrain";

    fn csv(rows: &[&str]) -> String {
        let mut s = HEADER.to_string();
        for r in rows {
            s.push('\n');
            s.push_str(r);
        }
        s
    }

    #[test]
    fn aggregates_single_dwelling_sales() {
        let data = csv(&[
            // appartement 50 m² à 150 000 € = 3 000 €/m², avec une cave (dépendance)
            "2024-1,2024-03-01,1,Vente,150000,1,35000,35238,Rennes,35,p1,Appartement,50,2,",
            "2024-1,2024-03-01,1,Vente,150000,1,35000,35238,Rennes,35,p1,Dépendance,,0,",
            // appartement 40 m² à 160 000 € = 4 000 €/m²
            "2024-2,2024-05-01,1,Vente,160000.00,1,35000,35238,Rennes,35,p2,Appartement,40,2,",
            // maison 100 m² à 250 000 € avec terrain (ligne sans local)
            "2024-3,2024-06-01,1,Vente,250000,1,35000,35238,Rennes,35,p3,Maison,100,4,500",
            "2024-3,2024-06-01,1,Vente,250000,1,35000,35238,Rennes,35,p4,,,,800",
            // ignorés : deux logements dans la même vente, échange, local commercial
            "2024-4,2024-06-01,1,Vente,300000,1,35000,35238,Rennes,35,p5,Appartement,30,1,",
            "2024-4,2024-06-01,1,Vente,300000,1,35000,35238,Rennes,35,p5,Appartement,35,1,",
            "2024-5,2024-06-01,1,Echange,100000,1,35000,35238,Rennes,35,p6,Appartement,30,1,",
            "2024-6,2024-06-01,1,Vente,500000,1,35000,35238,Rennes,35,p7,Maison,100,4,",
            "2024-6,2024-06-01,1,Vente,500000,1,35000,35238,Rennes,35,p7,Local industriel. commercial ou assimilé,200,0,",
            // autre commune du département
            "2024-7,2024-07-01,1,Vente,100000,1,35400,35288,Saint-Malo,35,p8,Appartement,20,1,",
        ]);
        let mut agg = Aggregator::new();
        agg.add_csv(data.as_bytes()).unwrap();
        let stats = agg.finish();

        let find = |level, code: &str, housing| {
            stats
                .iter()
                .find(|s| s.level == level && s.code == code && s.housing == housing)
                .unwrap()
        };
        let rennes = find(Level::Commune, "35238", HousingType::Appartement);
        assert_eq!(rennes.name, "Rennes");
        assert_eq!(rennes.year, 2024);
        assert_eq!(rennes.sales, 2);
        assert!((rennes.median_m2 - 3_500.0).abs() < 1e-9);

        let maison = find(Level::Commune, "35238", HousingType::Maison);
        assert_eq!(maison.sales, 1);
        assert!((maison.median_m2 - 2_500.0).abs() < 1e-9);

        let dep = find(Level::Departement, "35", HousingType::Appartement);
        assert_eq!(dep.sales, 3);
        assert!((dep.median_m2 - 4_000.0).abs() < 1e-9); // 3000, 4000, 5000
    }

    #[test]
    fn rejects_unknown_format() {
        let mut agg = Aggregator::new();
        assert!(matches!(
            agg.add_csv("a,b\n1,2".as_bytes()),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn departement_codes() {
        assert_eq!(departement_of("35238").as_deref(), Some("35"));
        assert_eq!(departement_of("2A004").as_deref(), Some("2A"));
        assert_eq!(departement_of("97411").as_deref(), Some("974"));
        assert_eq!(normalize_departement(" 2a ").unwrap(), "2A");
        assert_eq!(normalize_departement("1").unwrap(), "01");
        assert!(normalize_departement("123").is_err());
        assert!(normalize_departement("../x").is_err());
    }

    #[test]
    fn quantiles() {
        let v = [1.0, 2.0, 3.0, 4.0];
        assert_eq!(quantile(&v, 0.5), 2.5);
        assert_eq!(quantile(&v, 0.0), 1.0);
        assert_eq!(quantile(&[], 0.5), 0.0);
    }
}
