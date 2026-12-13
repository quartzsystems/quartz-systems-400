// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The security headers on HTTP Server Administration's responses as the serving loop
//! writes them (`docs/WEB_STYLE.md`, "Security headers").

mod common;

use common::Browser;
use httpadmin::{BRAND, PRODUCT};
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
            PRODUCT.url("/instances"),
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
            let head = served_head(&b.admin, path, *cookie, secure);
            assert!(
                head.starts_with(&format!("HTTP/1.1 {status}")),
                "{what}: {head}"
            );
            let bad = header_problems(&head, secure, None);
            assert!(bad.is_empty(), "{what} (TLS {secure}): {bad:?}\n{head}");
        }
    }
    // Pages are never stored; static assets keep their caching.
    let page = served_head(&b.admin, &PRODUCT.url("/instances"), Some(&c), false);
    assert!(page.contains("Cache-Control: no-store\r\n"), "{page}");
    let css = served_head(&b.admin, BRAND.css_path, None, false);
    assert!(css.contains("Cache-Control: max-age=3600\r\n"), "{css}");
}
