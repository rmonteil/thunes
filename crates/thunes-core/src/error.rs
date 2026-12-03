use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("mot de passe incorrect")]
    WrongPassword,
    #[error("le coffre n'est pas encore créé")]
    VaultMissing,
    #[error("le coffre existe déjà")]
    VaultExists,
    #[error("le mot de passe doit contenir au moins {0} caractères")]
    PasswordTooShort(usize),
    #[error("{0}")]
    Invalid(String),
    #[error("élément introuvable")]
    NotFound,
    #[error("erreur de base de données : {0}")]
    Db(#[from] rusqlite::Error),
    #[error("erreur d'entrée/sortie : {0}")]
    Io(#[from] std::io::Error),
    #[error("erreur de chiffrement : {0}")]
    Crypto(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Les erreurs traversent la frontière Tauri sous forme de message lisible.
impl Serialize for Error {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}
