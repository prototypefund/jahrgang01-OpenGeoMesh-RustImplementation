// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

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
use std::fs::read_to_string;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::task::Context;
use std::task::Poll;
use tower::Layer;
use tower::Service;

#[derive(Clone)]
pub struct HtpasswdLayer {
    htpasswd: Arc<Htpasswd<'static>>,
}

impl HtpasswdLayer {
    pub fn new<P>(path: P) -> Self
    where
        P: AsRef<Path>,
    {
        let htpasswd_data = read_to_string(path).expect("failed to read htpasswd file");

        Self {
            htpasswd: Arc::new(Htpasswd::new_owned(&htpasswd_data)),
        }
    }
}

#[derive(Clone)]
pub struct HtpasswdService<S>
where
    S: Clone,
{
    inner: S,
    htpasswd: Arc<Htpasswd<'static>>,
}

impl<S> Layer<S> for HtpasswdLayer
where
    S: Clone,
{
    type Service = HtpasswdService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        HtpasswdService {
            inner,
            htpasswd: self.htpasswd.clone(),
        }
    }
}

impl<S> Service<Request> for HtpasswdService<S>
where
    S: Service<Request, Response = http::Response<axum::body::Body>> + Clone + Send + Sync + 'static,
    S::Future: Send
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, mut req: Request) -> Self::Future {
        match extract_basic_credentials(&req) {
            Some((username, password)) if self.htpasswd.check(&username, &password) => {
                let extensions = req.extensions_mut();
                extensions.insert(User {
                    id: username.clone(),
                    name: username,
                });
                let mut this = self.clone();
                Box::pin(async move { this.inner.call(req).await })
            }
            _ => Box::pin(async {
                Ok(Response::builder()
                    .status(StatusCode::UNAUTHORIZED)
                    .header(header::WWW_AUTHENTICATE, HeaderValue::from_static("Basic"))
                    .body(axum::body::Body::empty())
                    .unwrap())
            }),
        }
    }
}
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
