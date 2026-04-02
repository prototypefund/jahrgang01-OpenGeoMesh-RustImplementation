// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use httpsig_hyper::prelude::PublicKey;
use httpsig_hyper::prelude::SecretKey;
use jsonwebtoken::jwk::AlgorithmParameters;
use jsonwebtoken::jwk::CommonParameters;
use jsonwebtoken::jwk::Jwk;
use jsonwebtoken::jwk::KeyAlgorithm;
use jsonwebtoken::signature::rand_core::OsRng;
use rsa::RsaPrivateKey;
use rsa::RsaPublicKey;
use rsa::pkcs8::der::zeroize::Zeroizing;
use rsa::traits::PublicKeyParts;
use std::io::ErrorKind;
use tokio::fs::File;
use tokio::fs::OpenOptions;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;

use std::fmt::Display;
use std::path::PathBuf;

#[derive(Debug)]
pub enum SecretKeyError {
    IO(std::io::Error),
    InvalidKey(String),
}

impl From<std::io::Error> for SecretKeyError {
    fn from(value: std::io::Error) -> Self {
        Self::IO(value)
    }
}

impl From<rsa::pkcs1::Error> for SecretKeyError {
    fn from(value: rsa::pkcs1::Error) -> Self {
        Self::InvalidKey(value.to_string())
    }
}

impl Display for SecretKeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SecretKeyError::IO(error) => write!(
                f,
                "Failed to get secret key from '{CONFIG_PATH}{SECRET_KEY_FOLDER}': {error}"
            ),
            SecretKeyError::InvalidKey(error) => write!(
                f,
                "Invalid secret key in '{CONFIG_PATH}{SECRET_KEY_FOLDER}': {error}"
            ),
        }
    }
}

// TODO proper config file location
pub(crate) const CONFIG_PATH: &str = ".config/ocm-server-axum/";

pub(crate) const SECRET_KEY_FOLDER: &str = "signing_keys/";

pub enum AlgorithmName {
    Ed25519,
    Rsa,
}

impl From<&AlgorithmName> for httpsig_hyper::prelude::AlgorithmName {
    fn from(value: &AlgorithmName) -> Self {
        match value {
            AlgorithmName::Ed25519 => httpsig_hyper::prelude::AlgorithmName::Ed25519,
            // make sure this is the correct variant for OCM compatibility
            AlgorithmName::Rsa => httpsig_hyper::prelude::AlgorithmName::RsaV1_5Sha256,
        }
    }
}

impl AlgorithmName {
    fn key_file_path(&self) -> PathBuf {
        PathBuf::from(
            CONFIG_PATH.to_string()
                + SECRET_KEY_FOLDER
                + match self {
                    AlgorithmName::Ed25519 => "id_ed25519",
                    AlgorithmName::Rsa => "id_rsa",
                },
        )
    }
}

pub async fn get_or_create_secret_key(
    algorithm_name: &AlgorithmName,
) -> Result<SecretKey, SecretKeyError> {
    // TODO check restricted read permissions
    let secret_key_path = algorithm_name.key_file_path();

    match File::open(&secret_key_path).await {
        Ok(file) => Ok(read_secret_key_from_file(algorithm_name, file).await?),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            Ok(generate_secret_key_and_write_to_file(algorithm_name, &secret_key_path).await?)
        }
        Err(e) => Err(e)?,
    }
}

pub fn get_public_key_pem(public_key: &PublicKey) -> Result<String, SecretKeyError> {
    use rsa::pkcs8::EncodePublicKey;
    match public_key {
        httpsig_hyper::prelude::PublicKey::EcdsaP256Sha256(_) => unimplemented!(),
        httpsig_hyper::prelude::PublicKey::EcdsaP384Sha384(_) => unimplemented!(),
        httpsig_hyper::prelude::PublicKey::Ed25519(public_key) => Ok(public_key.to_pem()),
        httpsig_hyper::prelude::PublicKey::RsaV1_5Sha256(verifying_key) => {
            let rsa_public_key: &RsaPublicKey = verifying_key.as_ref();
            Ok(rsa_public_key.to_public_key_pem(rsa::pkcs1::LineEnding::LF).unwrap())
        }
        httpsig_hyper::prelude::PublicKey::RsaPssSha512(verifying_key) => {
            let rsa_public_key: &RsaPublicKey = verifying_key.as_ref();
            Ok(rsa_public_key.to_public_key_pem(rsa::pkcs1::LineEnding::LF).unwrap())
        }
    }
}

pub fn get_public_key_jwk(
    public_key: &PublicKey,
    key_id: Option<String>,
) -> Result<Jwk, SecretKeyError> {
    match public_key {
        httpsig_hyper::prelude::PublicKey::EcdsaP256Sha256(_) => unimplemented!(),
        httpsig_hyper::prelude::PublicKey::EcdsaP384Sha384(_) => unimplemented!(),
        httpsig_hyper::prelude::PublicKey::Ed25519(public_key) => Ok(Jwk {
            common: CommonParameters {
                public_key_use: Some(jsonwebtoken::jwk::PublicKeyUse::Signature),
                key_algorithm: Some(KeyAlgorithm::EdDSA),
                key_id,
                ..Default::default()
            },
            algorithm: AlgorithmParameters::OctetKeyPair(
                jsonwebtoken::jwk::OctetKeyPairParameters {
                    key_type: jsonwebtoken::jwk::OctetKeyPairType::OctetKeyPair,
                    curve: jsonwebtoken::jwk::EllipticCurve::Ed25519,
                    x: BASE64_URL_SAFE_NO_PAD.encode(public_key.as_slice()),
                },
            ),
        }),
        httpsig_hyper::prelude::PublicKey::RsaV1_5Sha256(verifying_key) => {
            let rsa_public_key: &RsaPublicKey = verifying_key.as_ref();
            Ok(Jwk {
                common: CommonParameters {
                    public_key_use: Some(jsonwebtoken::jwk::PublicKeyUse::Signature),
                    key_algorithm: Some(KeyAlgorithm::RS256),
                    key_id,
                    ..Default::default()
                },
                algorithm: AlgorithmParameters::RSA(jsonwebtoken::jwk::RSAKeyParameters {
                    key_type: jsonwebtoken::jwk::RSAKeyType::RSA,
                    n: BASE64_URL_SAFE_NO_PAD.encode(rsa_public_key.n_bytes()),
                    e: BASE64_URL_SAFE_NO_PAD.encode(rsa_public_key.e_bytes()),
                }),
            })
        }
        httpsig_hyper::prelude::PublicKey::RsaPssSha512(verifying_key) => {
            let rsa_public_key: &RsaPublicKey = verifying_key.as_ref();
            Ok(Jwk {
                common: CommonParameters {
                    public_key_use: Some(jsonwebtoken::jwk::PublicKeyUse::Signature),
                    key_algorithm: Some(KeyAlgorithm::RS512),
                    key_id,
                    ..Default::default()
                },
                algorithm: AlgorithmParameters::RSA(jsonwebtoken::jwk::RSAKeyParameters {
                    key_type: jsonwebtoken::jwk::RSAKeyType::RSA,
                    n: BASE64_URL_SAFE_NO_PAD.encode(rsa_public_key.n_bytes()),
                    e: BASE64_URL_SAFE_NO_PAD.encode(rsa_public_key.e_bytes()),
                }),
            })
        }
    }
}

pub(crate) async fn generate_secret_key_and_write_to_file(
    algorithm_name: &AlgorithmName,
    path: &PathBuf,
) -> Result<SecretKey, SecretKeyError> {
    // TODO config folder should be created with 700 mask
    tokio::fs::create_dir_all(path.parent().unwrap()).await?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        // make sure only the owner may read/write the private key!
        .mode(0o600)
        .open(path)
        .await?;
    let secret_key = create_secret_key_bytes(algorithm_name)?;
    file.write_all(&secret_key).await?;
    let signing_key = SecretKey::from_bytes(&algorithm_name.into(), &secret_key).unwrap();
    Ok(signing_key)
}

fn create_secret_key_bytes(
    algorithm_name: &AlgorithmName,
) -> Result<Zeroizing<Vec<u8>>, SecretKeyError> {
    let secret_key = match algorithm_name {
        AlgorithmName::Ed25519 => create_ed25519_secret_key()?,
        AlgorithmName::Rsa => create_rsa_secret_key()?,
    };
    Ok(secret_key)
}

fn create_ed25519_secret_key() -> Result<Zeroizing<Vec<u8>>, SecretKeyError> {
    let signing_key = ed25519_dalek::SigningKey::generate(&mut OsRng);
    Ok(Zeroizing::new(signing_key.to_bytes().to_vec()))
}

fn create_rsa_secret_key() -> Result<Zeroizing<Vec<u8>>, SecretKeyError> {
    use rsa::pkcs1::EncodeRsaPrivateKey;
    let private_key = RsaPrivateKey::new(&mut rand::rng(), 4096).unwrap();
    Ok(private_key
        .to_pkcs1_der()
        .map_err(|e| SecretKeyError::InvalidKey(e.to_string()))?
        .to_bytes())
}

pub(crate) async fn read_secret_key_from_file(
    algorithm_name: &AlgorithmName,
    mut file: File,
) -> Result<SecretKey, SecretKeyError> {
    let mut buffer = vec![];
    file.read_to_end(&mut buffer).await?;

    SecretKey::from_bytes(&algorithm_name.into(), &buffer)
        .map_err(|e| SecretKeyError::InvalidKey(e.to_string()))
}
