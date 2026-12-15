// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A handler of a streamed body that answers before reading it all:
//! the client has the answer at once, the rest is read and dropped, and
//! the connection goes on, or closes when the rest is too large.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use qsweb::http::{DISCARD_MAX, Handler, Peer, Request, Response};

struct Early;

impl Handler for Early {
    fn handle(&self, req: &Request, _: &Peer) -> Response {
        Response::html(200, format!("page {}", req.path))
    }

    fn server(&self) -> String {
        "Early/1".into()
    }

    fn streams(&self, req: &Request, _: &Peer) -> bool {
        req.method == "PUT"
    }

    /// Reads 4 bytes, then refuses.
    fn handle_stream(&self, req: &Request, body: &mut dyn Read, _: &Peer) -> Response {
        let mut b = [0u8; 4];
        body.read_exact(&mut b).expect("the first bytes");
        Response::html(413, format!("refused {}", req.path))
    }
}

/// A server of one connection, guarded or not; its read timeout 30 s.
fn server(guarded: bool) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = l.local_addr().expect("address").port();
    std::thread::spawn(move || {
        let (mut s, addr) = l.accept().expect("accept");
        s.set_read_timeout(Some(Duration::from_secs(30))).ok();
        let peer = Peer {
            addr,
            secure: false,
        };
        if guarded {
            let h: Arc<dyn Handler> = Arc::new(Early);
            qsweb::http::serve_guarded(&mut s, &peer, &h);
        } else {
            qsweb::http::serve(&mut s, &peer, &Early);
        }
    });
    port
}

/// One response's status line, headers and body.
fn response(r: &mut BufReader<TcpStream>) -> (String, String, String) {
    let mut status = String::new();
    r.read_line(&mut status).expect("status line");
    let mut head = String::new();
    let mut len = 0;
    loop {
        let mut h = String::new();
        r.read_line(&mut h).expect("header");
        if h.trim().is_empty() {
            break;
        }
        if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            len = v.trim().parse().expect("length");
        }
        head.push_str(&h);
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body).expect("body");
    (
        status.trim().to_string(),
        head,
        String::from_utf8(body).expect("text"),
    )
}

#[test]
fn an_early_answer_then_the_next_request() {
    for guarded in [false, true] {
        let mut c = TcpStream::connect(("127.0.0.1", server(guarded))).expect("connect");
        c.set_read_timeout(Some(Duration::from_secs(10))).ok();
        c.write_all(b"PUT /up HTTP/1.1\r\nContent-Length: 100000\r\n\r\n0123456789")
            .expect("send");
        // The answer comes while the client sends nothing more.
        let began = Instant::now();
        let mut r = BufReader::new(c.try_clone().expect("clone"));
        let (status, head, body) = response(&mut r);
        assert!(began.elapsed() < Duration::from_secs(5), "{guarded}");
        assert_eq!(
            (status.as_str(), body.as_str()),
            ("HTTP/1.1 413 Content Too Large", "refused /up")
        );
        assert!(head.contains("Connection: keep-alive"), "{head}");
        // The rest is read and dropped; the next request is answered.
        c.write_all(&vec![b'x'; 100_000 - 10]).expect("rest");
        c.write_all(b"GET /next HTTP/1.1\r\n\r\n").expect("next");
        let (status, _, body) = response(&mut r);
        assert_eq!(
            (status.as_str(), body.as_str()),
            ("HTTP/1.1 200 OK", "page /next")
        );
    }
}

#[test]
fn a_rest_too_large_closes() {
    for guarded in [false, true] {
        let mut c = TcpStream::connect(("127.0.0.1", server(guarded))).expect("connect");
        c.set_read_timeout(Some(Duration::from_secs(10))).ok();
        let head = format!(
            "PUT /big HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            DISCARD_MAX * 4
        );
        c.write_all(head.as_bytes()).expect("send");
        c.write_all(b"0123").expect("send");
        let began = Instant::now();
        let mut r = BufReader::new(c.try_clone().expect("clone"));
        let (status, head, body) = response(&mut r);
        assert!(began.elapsed() < Duration::from_secs(5), "{guarded}");
        assert!(
            status.contains("413") && body == "refused /big",
            "{status} {body}"
        );
        assert!(head.contains("Connection: close"), "{head}");
        // The client goes on sending; the server reads some and closes.
        let piece = vec![b'x'; 64 * 1024];
        let mut sent = 0u64;
        while sent < DISCARD_MAX * 4 {
            if c.write_all(&piece).is_err() {
                break;
            }
            sent += piece.len() as u64;
        }
        assert!(sent < DISCARD_MAX * 4, "the server read it all");
        let mut more = Vec::new();
        let _ = r.read_to_end(&mut more);
        assert!(more.is_empty(), "{}", String::from_utf8_lossy(&more));
    }
}
