use serde_json::Value;


pub trait HttpClient {
    fn get(
        &self,
        url: &str,
    ) -> impl std::future::Future<Output = Result<String, String>> + std::marker::Send + std::marker::Sized;
    fn post(
        &self,
        url: &str,
        body: Value,
    ) -> impl std::future::Future<Output = Result<String, String>> + std::marker::Send + std::marker::Sized;
}
