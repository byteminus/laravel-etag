//! Conditional reads for Laravel Rust and Axum responses.
//!
//! Select the representation and set its ETag first, then call
//! [`conditional_read`] to evaluate the client's validator.

#![forbid(unsafe_code)]

use http::header::{
    CONTENT_LENGTH, ETAG, IF_MATCH, IF_NONE_MATCH, IF_UNMODIFIED_SINCE, TRAILER, TRANSFER_ENCODING,
};
use http::{HeaderMap, Method, Response, StatusCode};

/// Replaces a matching 200 GET or HEAD response with a bodyless 304 response.
///
/// The response must already have exactly one valid ETag. Request validators
/// use HTTP weak comparison, so a strong and weak tag with the same opaque
/// value match. Wildcard conditions match any eligible tagged representation.
///
/// Select and authorize the response before calling this function. Evaluate
/// write preconditions separately. A request with an If-Match or
/// If-Unmodified-Since condition is passed through so the caller's precondition
/// pipeline can determine the response.
pub fn conditional_read<B: Default>(
    method: &Method,
    request_headers: &HeaderMap,
    mut response: Response<B>,
) -> Response<B> {
    if !matches!(*method, Method::GET | Method::HEAD)
        || response.status() != StatusCode::OK
        || request_headers.contains_key(IF_MATCH)
        || request_headers.contains_key(IF_UNMODIFIED_SINCE)
    {
        return response;
    }

    let mut response_tags = response.headers().get_all(ETAG).iter();
    let Some(tag) = response_tags.next() else {
        return response;
    };

    if response_tags.next().is_some() {
        return response;
    }

    let Some((opaque, [])) = parse_tag(trim_ows(tag.as_bytes())) else {
        return response;
    };

    if !matches_condition(request_headers, opaque) {
        return response;
    }

    *response.status_mut() = StatusCode::NOT_MODIFIED;
    *response.body_mut() = B::default();
    response.headers_mut().remove(CONTENT_LENGTH);
    response.headers_mut().remove(TRANSFER_ENCODING);
    response.headers_mut().remove(TRAILER);
    response
}

fn matches_condition(headers: &HeaderMap, expected: &[u8]) -> bool {
    let validators = headers.get_all(IF_NONE_MATCH);
    let mut values = validators.iter();
    let Some(first) = values.next() else {
        return false;
    };

    if trim_ows(first.as_bytes()) == b"*" {
        return values.next().is_none();
    }

    let mut matched = false;
    for value in std::iter::once(first).chain(values) {
        let mut remaining = trim_ows(value.as_bytes());
        while !remaining.is_empty() {
            if let Some(after_comma) = remaining.strip_prefix(b",") {
                remaining = trim_ows(after_comma);
                continue;
            }

            let Some((tag, rest)) = parse_tag(remaining) else {
                return false;
            };
            matched |= tag == expected;
            remaining = trim_ows(rest);
            if !remaining.is_empty() && !remaining.starts_with(b",") {
                return false;
            }
        }
    }

    matched
}

fn parse_tag(value: &[u8]) -> Option<(&[u8], &[u8])> {
    let value = value.strip_prefix(b"W/").unwrap_or(value);
    let value = value.strip_prefix(b"\"")?;
    let closing_quote = value.iter().position(|&byte| byte == b'"')?;
    let (opaque, trailing) = value.split_at(closing_quote);

    // RFC 9110 etagc: visible ASCII excluding quotes, plus obs-text.
    opaque
        .iter()
        .all(|&byte| matches!(byte, 0x21 | 0x23..=0x7e | 0x80..=0xff))
        .then_some((opaque, &trailing[1..]))
}

fn trim_ows(mut bytes: &[u8]) -> &[u8] {
    while matches!(bytes.first(), Some(b' ' | b'\t')) {
        bytes = &bytes[1..];
    }
    while matches!(bytes.last(), Some(b' ' | b'\t')) {
        bytes = &bytes[..bytes.len() - 1];
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::header::{CACHE_CONTROL, VARY};
    use http::HeaderValue;

    fn apply(
        method: Method,
        conditions: &[&'static str],
        status: StatusCode,
    ) -> Response<&'static str> {
        let mut headers = HeaderMap::new();
        for value in conditions {
            headers.append(IF_NONE_MATCH, HeaderValue::from_static(value));
        }
        conditional_read(&method, &headers, response(status))
    }

    fn response(status: StatusCode) -> Response<&'static str> {
        Response::builder()
            .status(status)
            .header(ETAG, "\"v1,json\"")
            .header(CACHE_CONTROL, "private, max-age=30")
            .header(VARY, "Accept")
            .header(CONTENT_LENGTH, "7")
            .body("example")
            .unwrap()
    }

    #[test]
    fn sends_304_and_preserves_cache_metadata() {
        let response = apply(
            Method::GET,
            &["\"old\"", "W/\"v1,json\", \"later\""],
            StatusCode::OK,
        );
        assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(*response.body(), "");
        assert_eq!(response.headers()[ETAG], "\"v1,json\"");
        assert_eq!(response.headers()[CACHE_CONTROL], "private, max-age=30");
        assert_eq!(response.headers()[VARY], "Accept");
        assert!(!response.headers().contains_key(CONTENT_LENGTH));
    }

    #[test]
    fn matches_head_and_wildcard() {
        let response = apply(Method::HEAD, &[" * "], StatusCode::OK);
        assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
    }

    #[test]
    fn passes_through_non_matching_or_invalid_conditions() {
        for conditions in [
            &[][..],
            &["\"other\""],
            &["\"V1,json\""],
            &["\"v1,json\" \"other\""],
            &["\"v1,json\"", "garbage"],
            &["*", "\"v1,json\""],
            &["*, \"v1,json\""],
        ] {
            let response = apply(Method::GET, conditions, StatusCode::OK);
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(*response.body(), "example");
        }
    }

    #[test]
    fn passes_through_unsafe_methods_and_non_ok_responses() {
        let post = apply(Method::POST, &["*"], StatusCode::OK);
        let forbidden = apply(Method::GET, &["*"], StatusCode::FORBIDDEN);
        assert_eq!(post.status(), StatusCode::OK);
        assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn leaves_earlier_preconditions_to_the_caller() {
        for header in [IF_MATCH, IF_UNMODIFIED_SINCE] {
            let mut headers = HeaderMap::new();
            headers.insert(IF_NONE_MATCH, HeaderValue::from_static("*"));
            headers.insert(header, HeaderValue::from_static("precondition"));
            let response = conditional_read(&Method::GET, &headers, response(StatusCode::OK));
            assert_eq!(response.status(), StatusCode::OK);
        }
    }

    #[test]
    fn skips_untagged_and_duplicate_tag_responses() {
        let mut headers = HeaderMap::new();
        headers.insert(IF_NONE_MATCH, HeaderValue::from_static("*"));
        let untagged = conditional_read(&Method::GET, &headers, Response::new("hello"));
        let mut duplicate = response(StatusCode::OK);
        duplicate
            .headers_mut()
            .append(ETAG, HeaderValue::from_static("\"another\""));
        let duplicate = conditional_read(&Method::GET, &headers, duplicate);
        assert_eq!(untagged.status(), StatusCode::OK);
        assert_eq!(duplicate.status(), StatusCode::OK);
    }
}
