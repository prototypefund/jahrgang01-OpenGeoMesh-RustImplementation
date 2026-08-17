// SPDX-FileCopyrighcratetText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use axum::body::Bytes;
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use ed25519_dalek::pkcs8::spki::der::Encode;
use http::HeaderValue;
use http::Request;
use http::header::DATE;
use httpsig_hyper::ContentDigest;
use httpsig_hyper::ContentDigestType;
use httpsig_hyper::MessageSignatureReq;
use httpsig_hyper::prelude::*;
use jsonwebtoken::jwk::AlgorithmParameters;
use jsonwebtoken::jwk::CommonParameters;
use jsonwebtoken::jwk::Jwk;
use jsonwebtoken::jwk::KeyAlgorithm;
use rsa::RsaPublicKey;
use rsa::pkcs8::EncodePrivateKey;
use rsa::traits::PublicKeyParts;

mod key_resolver;
pub mod validation_layer;


#[derive(Clone)]
pub enum OcmSigningKey {
    RSA(String, Vec<u8>),
    ED25519(String, Vec<u8>),
}

// manual Debug Implementation for OcmSigningKey which does not expose secret key material
impl std::fmt::Debug for OcmSigningKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RSA(arg0, _) => f.debug_tuple("RSA").field(arg0).finish(),
            Self::ED25519(arg0, _) => f.debug_tuple("ED25519").field(arg0).finish(),
        }
    }
}

#[derive(Debug)]
pub enum SecretKeyError {
    IO(std::io::Error),
    InvalidKey(String),
}

impl OcmSigningKey {
    pub fn new(algorithm_name: &str, key_id: String, bytes: Vec<u8>) -> Result<Self, &'static str> {
        match algorithm_name {
            "rsa" => Ok(Self::RSA(key_id, bytes)),
            "ed25519" => Ok(Self::ED25519(key_id, bytes)),
            _ => Err("Unsupported algorithm_name, exptected one of 'rsa', 'ed25519'"),
        }
    }

    pub fn key_id(&self) -> &str {
        match self {
            OcmSigningKey::RSA(key_id, _) => key_id,
            OcmSigningKey::ED25519(key_id, _) => key_id,
        }
    }

    pub fn with_key_id(self, new_key_id: String) -> Self {
        match self {
            OcmSigningKey::RSA(_, bytes) => OcmSigningKey::RSA(new_key_id, bytes),
            OcmSigningKey::ED25519(_, bytes) => OcmSigningKey::ED25519(new_key_id, bytes),
        }
    }
}

impl TryFrom<SecretKey> for OcmSigningKey {
    type Error = SecretKeyError;

    fn try_from(value: SecretKey) -> Result<Self, Self::Error> {
        let key_id = SigningKey::key_id(&value);
        match value {
            SecretKey::Ed25519(secret_key) => Ok(Self::ED25519(key_id, secret_key.to_der().unwrap())),
            SecretKey::RsaV1_5Sha256(signing_key) => Ok(Self::RSA(
                key_id,
                signing_key
                    .to_pkcs8_der()
                    .unwrap()
                    .to_bytes()
                    .to_der()
                    .unwrap(),
            )),
            SecretKey::RsaPssSha512(_)
            | SecretKey::EcdsaP384Sha384(_)
            | SecretKey::EcdsaP256Sha256(_) => Err(SecretKeyError::InvalidKey(
                "Unsupported Algorithm".to_string(),
            )),
        }
    }
}

impl TryFrom<&OcmSigningKey> for SecretKey {
    type Error = SecretKeyError;

    fn try_from(value: &OcmSigningKey) -> Result<Self, Self::Error> {
        match value {
            OcmSigningKey::RSA(_, items) => {
                SecretKey::from_bytes(&AlgorithmName::RsaV1_5Sha256, items)
            }
            OcmSigningKey::ED25519(_, items) => {
                SecretKey::from_bytes(&AlgorithmName::Ed25519, items)
            }
        }
        .map_err(|e| SecretKeyError::InvalidKey(e.to_string()))
    }
}

impl From<&OcmSigningKey> for Jwk {
    fn from(value: &OcmSigningKey) -> Self {
        let key_id = Some(value.key_id().to_string());
        let secret_key: SecretKey = value.try_into().unwrap();
        let public_key = secret_key.public_key();
        match public_key {
            httpsig_hyper::prelude::PublicKey::EcdsaP256Sha256(_) => unimplemented!(),
            httpsig_hyper::prelude::PublicKey::EcdsaP384Sha384(_) => unimplemented!(),
            httpsig_hyper::prelude::PublicKey::Ed25519(public_key) => Jwk {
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
            },
            httpsig_hyper::prelude::PublicKey::RsaV1_5Sha256(verifying_key) => {
                let rsa_public_key: &RsaPublicKey = verifying_key.as_ref();
                Jwk {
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
                }
            }
            httpsig_hyper::prelude::PublicKey::RsaPssSha512(verifying_key) => {
                let rsa_public_key: &RsaPublicKey = verifying_key.as_ref();
                Jwk {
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
                }
            }
        }
    }
}

// TODO: const convert to HttpMessageComponentId when language feature is stabilized
const COVERED_COMPONENTS: &[&str] = &[
    "@method",
    "@target-uri",
    "content-digest",
    "content-length",
    "date",
];

/// Adds a http-signature to the given request.
///
/// The sender also needs to expose the public key used to generate the signature.
/// The receiver can then validate the signature and therefore the origin of
/// the request.
///
/// Note: Signed requests prove the identity of the sender but do not
/// encrypt nor affect its payload.
pub async fn with_http_signature<S, B>(req: Request<B>, key_id: &str, key: &S) -> Request<B>
where
    S: SigningKey + Send + Sync,
    B: http_body::Body + Send + Sync + From<Bytes>,
    <B as http_body::Body>::Data: Send,
{
    // build signature params that indicates objects to be signed
    let covered_components = COVERED_COMPONENTS
        .iter()
        .map(|v| message_component::HttpMessageComponentId::try_from(*v))
        .collect::<Result<Vec<_>, _>>()
        // this will never fail as the COVERED_COMPONENTS list is fixed
        .unwrap();
    // this will never fail as the COVERED_COMPONENTS list is fixed
    let mut signature_params = HttpSignatureParams::try_new(&covered_components).unwrap();

    // set signing/verifying key information, alg and keyid with ed25519
    signature_params.set_key_info(key);
    // overwrite keyid from key with id from param
    signature_params.set_keyid(key_id);

    let cd_type = ContentDigestType::Sha256;
    let (mut parts, body) = req.into_parts();
    let (body_bytes, digest): (Bytes, String) = body
        .into_bytes_with_digest(&cd_type)
        .await
        .map_err(|_| ())
        .unwrap();
    parts.headers.insert(
        "content-digest",
        HeaderValue::from_str(&format!("{cd_type}=:{digest}:"))
            .expect("Failed to add message digest as Header. This should never happen"),
    );
    parts
        .headers
        .insert("content-length", body_bytes.len().into());
    parts.headers.insert(
        "host",
        HeaderValue::from_str(parts.uri.authority().map(|a| a.as_str()).unwrap_or(""))
            .expect("Failed to add host as header. This should never happen"),
    );

    let now = time_format::now().expect("Failed to get time");
    parts
        .headers
        .entry(DATE)
        .or_insert(HeaderValue::from_str(&time_format::format_iso8601_utc(now).unwrap()).unwrap());
    let mut req = Request::from_parts(parts, body_bytes.into());

    // set signature with custom signature name
    req.set_message_signature(&signature_params, key, Some("ocm"))
        .await
        .unwrap();

    if let Some(sig_value) = req.headers_mut().get_mut("signature") {
        let value = sig_value.to_str().unwrap().to_string();
        let (sig, value) = value.split_once("=").unwrap();
        *sig_value = format!("{sig}=:{value}:").try_into().unwrap();
    };

    req
}
