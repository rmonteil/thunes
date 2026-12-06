//! Signature de jetons JWT pour les API Coinbase (ES256 / EdDSA) et
//! Enable Banking (RS256). Implémentation minimale et sans magie : on ne
//! fait que signer, jamais vérifier des jetons reçus.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde_json::Value;

use crate::error::{Result, SyncError};

/// Clé privée de signature, chargée depuis le format fourni par le service.
pub enum SigningKey {
    Es256(p256::ecdsa::SigningKey),
    EdDsa(ed25519_dalek::SigningKey),
    Rs256(Box<rsa::RsaPrivateKey>),
}

impl SigningKey {
    /// Clé Coinbase : PEM EC (« BEGIN EC PRIVATE KEY » ou PKCS#8) pour ES256,
    /// ou clé Ed25519 brute encodée en base64 (32 ou 64 octets).
    pub fn coinbase(secret: &str) -> Result<Self> {
        let secret = secret.trim().replace("\\n", "\n");
        if secret.starts_with("-----BEGIN") {
            use p256::pkcs8::DecodePrivateKey;
            if let Ok(k) = p256::SecretKey::from_sec1_pem(&secret) {
                return Ok(Self::Es256(k.into()));
            }
            return p256::ecdsa::SigningKey::from_pkcs8_pem(&secret)
                .map(Self::Es256)
                .map_err(|_| {
                    SyncError::Key("clé PEM Coinbase illisible (attendu : clé EC P-256)".into())
                });
        }
        let compact: String = secret.split_whitespace().collect();
        let raw = STANDARD
            .decode(compact)
            .map_err(|_| SyncError::Key("la clé privée n'est ni du PEM ni du base64".into()))?;
        if raw.len() != 32 && raw.len() != 64 {
            return Err(SyncError::Key(format!(
                "clé Ed25519 : 32 ou 64 octets attendus, {} reçus",
                raw.len()
            )));
        }
        let seed: [u8; 32] = raw[..32].try_into().expect("longueur vérifiée");
        Ok(Self::EdDsa(ed25519_dalek::SigningKey::from_bytes(&seed)))
    }

    /// Clé Enable Banking : PEM RSA (PKCS#8 « BEGIN PRIVATE KEY » ou PKCS#1).
    pub fn rsa(pem: &str) -> Result<Self> {
        use rsa::pkcs1::DecodeRsaPrivateKey;
        use rsa::pkcs8::DecodePrivateKey;
        let pem = pem.trim();
        rsa::RsaPrivateKey::from_pkcs8_pem(pem)
            .or_else(|_| rsa::RsaPrivateKey::from_pkcs1_pem(pem))
            .map(|k| Self::Rs256(Box::new(k)))
            .map_err(|_| SyncError::Key("clé privée RSA illisible (fichier .pem attendu)".into()))
    }

    pub fn alg(&self) -> &'static str {
        match self {
            Self::Es256(_) => "ES256",
            Self::EdDsa(_) => "EdDSA",
            Self::Rs256(_) => "RS256",
        }
    }

    fn sign(&self, message: &[u8]) -> Result<Vec<u8>> {
        Ok(match self {
            Self::Es256(k) => {
                use p256::ecdsa::signature::Signer;
                let sig: p256::ecdsa::Signature = k.sign(message);
                sig.to_bytes().to_vec() // r || s, 64 octets, comme l'exige JWS
            }
            Self::EdDsa(k) => {
                use ed25519_dalek::Signer;
                k.sign(message).to_bytes().to_vec()
            }
            Self::Rs256(k) => {
                use rsa::signature::{SignatureEncoding, Signer};
                let signer = rsa::pkcs1v15::SigningKey::<sha2::Sha256>::new((**k).clone());
                signer
                    .try_sign(message)
                    .map_err(|e| SyncError::Key(e.to_string()))?
                    .to_vec()
            }
        })
    }
}

/// Construit et signe un JWT compact. `header` reçoit automatiquement `alg` et `typ`.
pub fn encode(key: &SigningKey, mut header: Value, claims: &Value) -> Result<String> {
    header["alg"] = key.alg().into();
    header["typ"] = "JWT".into();
    let h = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header).expect("JSON valide"));
    let c = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).expect("JSON valide"));
    let signing_input = format!("{h}.{c}");
    let sig = key.sign(signing_input.as_bytes())?;
    Ok(format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(sig)))
}

/// Nonce aléatoire en hexadécimal (32 caractères).
pub fn nonce() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("générateur aléatoire du système");
    hex::encode(b)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    fn parts(token: &str) -> (Value, Value, Vec<u8>, String) {
        let mut it = token.split('.');
        let (h, c, s) = (it.next().unwrap(), it.next().unwrap(), it.next().unwrap());
        assert!(it.next().is_none());
        (
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(h).unwrap()).unwrap(),
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(c).unwrap()).unwrap(),
            URL_SAFE_NO_PAD.decode(s).unwrap(),
            format!("{h}.{c}"),
        )
    }

    pub fn test_ec_pem() -> String {
        use p256::pkcs8::LineEnding;
        let k = p256::SecretKey::random(&mut rand_core::OsRng);
        k.to_sec1_pem(LineEnding::LF).unwrap().to_string()
    }

    pub fn test_rsa_pem() -> String {
        use rsa::pkcs8::{EncodePrivateKey, LineEnding};
        let k = rsa::RsaPrivateKey::new(&mut rand_core::OsRng, 2048).unwrap();
        k.to_pkcs8_pem(LineEnding::LF).unwrap().to_string()
    }

    #[test]
    fn es256_from_sec1_pem_verifies() {
        use p256::ecdsa::signature::Verifier;
        let pem = test_ec_pem();
        let key = SigningKey::coinbase(&pem).unwrap();
        let token = encode(&key, json!({"kid": "k"}), &json!({"sub": "k"})).unwrap();
        let (h, c, sig, input) = parts(&token);
        assert_eq!(h["alg"], "ES256");
        assert_eq!(h["kid"], "k");
        assert_eq!(c["sub"], "k");
        let SigningKey::Es256(sk) = key else { panic!() };
        let sig = p256::ecdsa::Signature::from_slice(&sig).unwrap();
        sk.verifying_key().verify(input.as_bytes(), &sig).unwrap();
    }

    #[test]
    fn es256_accepts_escaped_newlines() {
        let pem = test_ec_pem().replace('\n', "\\n");
        assert!(matches!(
            SigningKey::coinbase(&pem).unwrap(),
            SigningKey::Es256(_)
        ));
    }

    #[test]
    fn eddsa_from_base64_verifies() {
        use ed25519_dalek::Verifier;
        let seed = [7u8; 32];
        let sk = ed25519_dalek::SigningKey::from_bytes(&seed);
        let mut raw = seed.to_vec();
        raw.extend_from_slice(sk.verifying_key().as_bytes()); // format 64 octets de Coinbase
        let key = SigningKey::coinbase(&STANDARD.encode(&raw)).unwrap();
        let token = encode(&key, json!({}), &json!({})).unwrap();
        let (h, _, sig, input) = parts(&token);
        assert_eq!(h["alg"], "EdDSA");
        let sig = ed25519_dalek::Signature::from_slice(&sig).unwrap();
        sk.verifying_key().verify(input.as_bytes(), &sig).unwrap();
    }

    #[test]
    fn rs256_verifies() {
        use rsa::signature::Verifier;
        let key = SigningKey::rsa(&test_rsa_pem()).unwrap();
        let token = encode(&key, json!({"kid": "app"}), &json!({"iss": "x"})).unwrap();
        let (h, _, sig, input) = parts(&token);
        assert_eq!(h["alg"], "RS256");
        let SigningKey::Rs256(k) = key else { panic!() };
        let vk = rsa::pkcs1v15::VerifyingKey::<sha2::Sha256>::new(k.to_public_key());
        let sig = rsa::pkcs1v15::Signature::try_from(sig.as_slice()).unwrap();
        vk.verify(input.as_bytes(), &sig).unwrap();
    }

    #[test]
    fn rejects_garbage_keys() {
        assert!(SigningKey::coinbase("pas une clé").is_err());
        assert!(SigningKey::coinbase(&STANDARD.encode([1u8; 10])).is_err());
        assert!(
            SigningKey::rsa("-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----")
                .is_err()
        );
    }
}
