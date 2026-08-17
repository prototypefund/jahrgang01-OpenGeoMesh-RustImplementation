// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use ed25519_dalek::SecretKey;
use ocm_server_axum::http_signatures::OcmSigningKey;
use rand::distr::Alphanumeric;
use rand::distr::SampleString;
use rand_core::OsRng;
use std::io::ErrorKind;
use tokio::fs::File;
use tokio::fs::OpenOptions;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;

use std::fmt::Display;
use std::path::PathBuf;

// pub type SecretKey = [u8; 32];

#[derive(Debug)]
pub enum SecretKeyError {
    IO(std::io::Error),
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
                "Failed to get secret key from '{CONFIG_PATH}{SECRET_KEY_FOLDER}': {error}"
            ),
        }
    }
}

// TODO proper config file location
pub(crate) const CONFIG_PATH: &str = ".config/ocm-server-axum/";

pub(crate) const SECRET_KEY_FOLDER: &str = "signing_keys/";

pub enum AlgorithmName {
    Ed25519,
}

impl AlgorithmName {
    fn key_file_path(&self) -> PathBuf {
        PathBuf::from(
            CONFIG_PATH.to_string()
                + SECRET_KEY_FOLDER
                + match self {
                    AlgorithmName::Ed25519 => "id_ed25519",
                },
        )
    }
}

pub async fn get_or_create_secret_key() -> Result<OcmSigningKey, SecretKeyError> {
    // TODO check restricted read permissions
    let secret_key_path = AlgorithmName::Ed25519.key_file_path();

    match File::open(&secret_key_path).await {
        Ok(file) => Ok(read_secret_key_from_file(file).await?),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            Ok(generate_secret_key_and_write_to_file(&secret_key_path).await?)
        }
        Err(e) => Err(e)?,
    }
}

pub(crate) async fn generate_secret_key_and_write_to_file(
    path: &PathBuf,
) -> Result<OcmSigningKey, SecretKeyError> {
    // TODO config folder should be created with 700 mask
    tokio::fs::create_dir_all(path.parent().unwrap()).await?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        // make sure only the owner may read/write the private key!
        .mode(0o600)
        .open(path)
        .await?;
    let secret_key = create_ed25519_secret_key()?;
    file.write_all(&secret_key).await?;
    Ok(OcmSigningKey::ED25519(
        Alphanumeric.sample_string(&mut rand::rng(), 5),
        secret_key.into(),
    ))
}

fn create_ed25519_secret_key() -> Result<SecretKey, SecretKeyError> {
    let signing_key = ed25519_dalek::SigningKey::generate(&mut OsRng);
    Ok(signing_key.to_bytes())
}

pub(crate) async fn read_secret_key_from_file(
    mut file: File,
) -> Result<OcmSigningKey, SecretKeyError> {
    let mut buffer = vec![];
    file.read_to_end(&mut buffer).await?;

    Ok(OcmSigningKey::ED25519(
        Alphanumeric.sample_string(&mut rand::rng(), 5),
        buffer,
    ))
}
