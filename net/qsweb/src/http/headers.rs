// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The security headers every response of the serving loop carries
//! (`docs/WEB_STYLE.md`, "Security headers"). A header the handler set
//! itself is kept: Access for Web's sandboxed downloads keep their
//! `Content-Security-Policy: sandbox`, static assets their caching.

use super::Response;

/// The content policy: no inline script anywhere, no framing. Inline
/// `style=` attributes remain in the pages (docs/SECURITY.md §12.3).
pub const CSP: &str = "default-src 'self'; script-src 'self'; \
     style-src 'self' 'unsafe-inline'; connect-src 'self'; object-src 'none'; \
     base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// HSTS, sent over TLS only.
pub const HSTS: &str = "max-age=31536000";

/// Add the headers `resp` lacks; `secure` is a TLS connection.
pub fn apply(resp: &mut Response, secure: bool) {
    let mut set = |name: &str, value: &str| {
        if resp.header(name).is_none() {
            resp.headers.push((name.into(), value.into()));
        }
    };
    set("X-Frame-Options", "DENY");
    set("X-Content-Type-Options", "nosniff");
    set("Referrer-Policy", "no-referrer");
    set("Content-Security-Policy", CSP);
    // Pages, redirects and downloads are never stored; static assets
    // say how long they keep.
    set("Cache-Control", "no-store");
    if secure {
        set("Strict-Transport-Security", HSTS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_what_is_missing() {
        let mut r = Response::html(200, String::new());
        apply(&mut r, false);
        assert_eq!(r.header("x-frame-options"), Some("DENY"));
        assert_eq!(r.header("X-Content-Type-Options"), Some("nosniff"));
        assert_eq!(r.header("Referrer-Policy"), Some("no-referrer"));
        assert_eq!(r.header("Content-Security-Policy"), Some(CSP));
        assert_eq!(r.header("Cache-Control"), Some("no-store"));
        assert!(r.header("Strict-Transport-Security").is_none());
        assert_eq!(
            r.headers
                .iter()
                .filter(|(k, _)| k == "Cache-Control")
                .count(),
            1
        );
        let mut r = Response::new(200, "text/plain", Vec::new())
            .with("Content-Security-Policy", "sandbox")
            .with("Cache-Control", "max-age=3600");
        apply(&mut r, true);
        assert_eq!(r.header("Content-Security-Policy"), Some("sandbox"));
        assert_eq!(r.header("Cache-Control"), Some("max-age=3600"));
        assert_eq!(r.header("Strict-Transport-Security"), Some(HSTS));
    }
}
