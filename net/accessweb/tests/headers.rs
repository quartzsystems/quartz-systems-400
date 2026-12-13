// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The security headers on Access for Web's responses as the serving loop
//! writes them (`docs/WEB_STYLE.md`, "Security headers").

mod common;

use accessweb::{BRAND, PRODUCT};
use common::Browser;
use qsweb::golden::{header_problems, served_head};

fn cookie(b: &Browser) -> String {
    format!("QS400SID={}", b.cookie.clone().expect("signed on"))
}

/// A signed-on page, the sign-on page, an error page and a static
/// asset, over plain HTTP and over TLS.
#[test]
fn every_response_carries_the_headers() {
    let b = Browser::signed_on();
    let c = cookie(&b);
    let cases = [
        (
            "signed-on page",
            PRODUCT.url("/home"),
            Some(c.as_str()),
            "200",
        ),
        ("sign-on page", PRODUCT.url("/signon"), None, "200"),
        (
            "error page",
            PRODUCT.url("/no/such/page"),
            Some(c.as_str()),
            "404",
        ),
        ("stylesheet", BRAND.css_path.to_string(), None, "200"),
        ("script", BRAND.nav_path.to_string(), None, "200"),
    ];
    for secure in [false, true] {
        for (what, path, cookie, status) in &cases {
            let head = served_head(&b.app, path, *cookie, secure);
            assert!(
                head.starts_with(&format!("HTTP/1.1 {status}")),
                "{what}: {head}"
            );
            let bad = header_problems(&head, secure, None);
            assert!(bad.is_empty(), "{what} (TLS {secure}): {bad:?}\n{head}");
        }
    }
    // Pages are never stored; static assets keep their caching.
    let page = served_head(&b.app, &PRODUCT.url("/home"), Some(&c), false);
    assert!(page.contains("Cache-Control: no-store\r\n"), "{page}");
    let css = served_head(&b.app, BRAND.css_path, None, false);
    assert!(css.contains("Cache-Control: max-age=3600\r\n"), "{css}");
}

/// A user's stored file opened inline keeps its own sandbox policy.
#[test]
fn sandboxed_open_keeps_its_policy() {
    let b = Browser::signed_on();
    let head = served_head(
        &b.app,
        &PRODUCT.url("/files/open?path=/home/TESTUSER/notes.txt"),
        Some(&cookie(&b)),
        true,
    );
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    let bad = header_problems(&head, true, Some("sandbox"));
    assert!(bad.is_empty(), "{bad:?}\n{head}");
    assert!(
        head.contains("Cache-Control: private, no-cache\r\n"),
        "{head}"
    );
    assert_eq!(
        head.matches("Content-Security-Policy:").count(),
        1,
        "{head}"
    );
}
