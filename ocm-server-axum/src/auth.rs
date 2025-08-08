use axum::body::Body;
use axum::response::IntoResponse;
use base64::Engine;
use base64::engine::general_purpose;
use http::HeaderValue;
use http::StatusCode;
use http::header;

use axum::extract::Request;
use axum::extract::State;
use axum::middleware::Next;
use axum::response::Response;
use htpasswd_verify::Htpasswd;
use opencloudmesh::drivers::users::User;
use std::sync::Arc;

pub async fn htpasswd_basic_auth(
    State(htpasswd_verify): State<Arc<Htpasswd<'static>>>,
    mut req: Request,
    next: Next,
) -> Result<Response, Response> {
    match extract_basic_credentials(&req) {
        Some((username, password)) if htpasswd_verify.check(&username, &password) => {
            req.extensions_mut().insert(User {
                id: username.clone(),
                name: username,
            });

            Ok(next.run(req).await)
        }
        _ => Err((
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, HeaderValue::from_static("Basic"))],
            Body::empty(),
        )
            .into_response()),
    }
}

fn extract_basic_credentials(req: &Request) -> Option<(String, String)> {
    req.headers()
        .get(header::AUTHORIZATION)
        .and_then(|auth| auth.to_str().ok())
        .and_then(|auth| auth.strip_prefix("Basic "))
        .and_then(|auth| general_purpose::STANDARD.decode(auth).ok())
        .and_then(|auth| String::from_utf8(auth).ok())
        .and_then(|auth| {
            auth.split_once(':')
                .to_owned()
                .map(|(u, p)| (u.to_string(), p.to_string()))
        })
}
