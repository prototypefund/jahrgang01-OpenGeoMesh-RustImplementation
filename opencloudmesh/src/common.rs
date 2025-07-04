use http::Uri;
use serde_json::Value;


pub trait HttpClient {
    fn get(
        &self,
        url: &Uri,
    ) -> impl std::future::Future<Output = Result<String, String>> + std::marker::Send + std::marker::Sized;
    fn post(
        &self,
        url: &Uri,
        body: Value,
    ) -> impl std::future::Future<Output = Result<String, String>> + std::marker::Send + std::marker::Sized;
}
