# Laravel ETag

Laravel ETag adds conditional HTTP reads to Laravel Rust and Axum handlers.
Keep your cache policy and representation selection in the application, then
return a bodyless `304 Not Modified` when the client's validator matches.

## Install

Add the tagged GitHub source to your application's `Cargo.toml`.

```toml
[dependencies]
laravel-etag = { git = "https://github.com/byteminus/laravel-etag.git", tag = "v1.0.0" }
```

## Laravel Rust

Call the helper after authentication, authorization and representation
selection. The helper works with the native Laravel Rust handler request and
response types, which use HTTP types shared with Axum. No service registration
is required.

```rust
use laravel::http::header::{CACHE_CONTROL, ETAG};
use laravel::prelude::*;
use laravel_etag::conditional_read;

pub async fn catalog(request: Request) -> Response {
    let response = (
        [(ETAG, "W/\"catalog-json-v1\""), (CACHE_CONTROL, "private, max-age=60")],
        Json(serde_json::json!({ "items": [] })),
    ).into_response();
    conditional_read(&request.method(), request.headers(), response)
}
```

Register `catalog` as a GET handler in your Laravel Rust route file. For
example, `route.get("/catalog", catalog);`. The sample uses `serde_json`.
For dynamic data, change the tag when the selected representation changes.
Account for variants such as media type, locale and tenant, and use an
appropriate `Vary` header and cache policy. Use weak validators when one tag
identifies semantically equivalent encodings of the representation.

The helper applies weak `If-None-Match` comparison to tagged GET and HEAD
responses with status 200. It accepts wildcard validators and lists across
repeated header fields. On a match it preserves cache metadata, clears the
body, and removes body-framing headers. Malformed conditions leave the original
response intact. For a custom body type, its default value must be empty.

Write preconditions, range requests and last-modified timestamps belong to the
application's wider HTTP response handling. The helper leaves requests with
`If-Match` or `If-Unmodified-Since` for that handling.

## Run the example

```sh
cargo run --example conditional_json
cargo test --all-targets
```

[MIT license](LICENSE). Independent community package.


See the package documentation for Laravel Rust integration. This release documents compatibility with the Laravel Rust 0.2 API.
