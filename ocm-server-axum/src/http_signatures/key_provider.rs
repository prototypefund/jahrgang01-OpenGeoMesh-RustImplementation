use ed25519_dalek::pkcs8::DecodePrivateKey;
use ed25519_dalek::pkcs8::EncodePrivateKey;
use jsonwebtoken::signature::rand_core::OsRng;
use tokio::fs::File;
use tokio::fs::OpenOptions;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;

use std::io::ErrorKind;

use std::fmt::Display;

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

impl Display for SecretKeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SecretKeyError::IO(error) => write!(
                f,
                "Failed to get secret key from '{CONFIG_PATH}{SECRET_KEY_FILE}': {error}"
            ),
            SecretKeyError::InvalidKey(error) => write!(
                f,
                "Invalid secret key in '{CONFIG_PATH}{SECRET_KEY_FILE}': {error}"
            ),
        }
    }
}

// TODO proper config file location
pub(crate) const CONFIG_PATH: &str = ".config/ocm-server-axum/";

pub(crate) const SECRET_KEY_FILE: &str = "secret_key";

pub async fn get_or_create_secret_key() -> Result<ed25519_dalek::SigningKey, SecretKeyError> {
    // TODO check restricted read permissions
    let secret_key_path = CONFIG_PATH.to_string() + SECRET_KEY_FILE;

    match File::open(&secret_key_path).await {
        Ok(file) => Ok(read_secret_key_from_file(file).await?),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            Ok(generate_secret_key_and_write_to_file(&secret_key_path).await?)
        }
        Err(e) => Err(e)?,
    }
}

pub(crate) async fn generate_secret_key_and_write_to_file(
    path: &str,
) -> Result<ed25519_dalek::SigningKey, SecretKeyError> {
    // TODO config folder should be created with 700 mask
    tokio::fs::create_dir_all(CONFIG_PATH).await?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        // make sure only the owner may read/write the private key!
        .mode(0o600)
        .open(path)
        .await?;
    let signing_key = ed25519_dalek::SigningKey::generate(&mut OsRng);
    file.write_all(
        signing_key
            .to_pkcs8_der()
            .map_err(|e| SecretKeyError::InvalidKey(e.to_string()))?
            .as_bytes(),
    )
    .await?;
    Ok(signing_key)
}

pub(crate) async fn read_secret_key_from_file(
    mut file: File,
) -> Result<ed25519_dalek::SigningKey, SecretKeyError> {
    let mut buffer = vec![];
    file.read_to_end(&mut buffer).await?;
    ed25519_dalek::SigningKey::from_pkcs8_der(&buffer)
        .map_err(|e| SecretKeyError::InvalidKey(e.to_string()))
}
