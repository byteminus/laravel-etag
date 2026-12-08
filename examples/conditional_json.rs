use http::header::{CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use http::{HeaderMap, HeaderValue, Method, Response, StatusCode};
use laravel_etag::conditional_read;

fn main() {
    let mut headers = HeaderMap::new();
    headers.insert(IF_NONE_MATCH, HeaderValue::from_static("W/\"catalog-v1\""));

    let selected = Response::builder()
        .header(CONTENT_TYPE, "application/json")
        .header(ETAG, "W/\"catalog-v1\"")
        .body(r#"{"items":[]}"#)
        .unwrap();

    let response = conditional_read(&Method::GET, &headers, selected);
    assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
    assert!(response.body().is_empty());
    println!("{}", response.status());
}
