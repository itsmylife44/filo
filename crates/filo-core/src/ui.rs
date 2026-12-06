use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};

use anyhow::Result;
use serde_json::{json, Value};

use crate::store::Store;
use crate::{export, search};

const INDEX_HTML: &str = include_str!("../../../ui/index.html");

/// An HTTP response produced by [`route`].
pub struct Response {
    /// HTTP status code.
    pub status: u16,
    /// Content-Type header value.
    pub content_type: &'static str,
    /// Response body.
    pub body: String,
}

fn json_resp(status: u16, v: Value) -> Response {
    Response {
        status,
        content_type: "application/json; charset=utf-8",
        body: v.to_string(),
    }
}

/// Route a request path to a response: `/` (SPA), `/api/context`, `/api/search`.
pub fn route(store: &Store, path: &str) -> Response {
    let (p, query) = path.split_once('?').unwrap_or((path, ""));
    match p {
        "/" => Response {
            status: 200,
            content_type: "text/html; charset=utf-8",
            body: INDEX_HTML.to_string(),
        },
        "/api/context" => match build_context(store) {
            Ok(v) => json_resp(200, v),
            Err(e) => json_resp(500, json!({ "error": e.to_string() })),
        },
        "/api/search" => {
            let q = query_param(query, "q");
            match search::open_index(store).and_then(|conn| search::search(&conn, &q, 10)) {
                Ok(hits) => json_resp(200, json!({ "query": q, "results": hits })),
                Err(e) => json_resp(500, json!({ "error": e.to_string() })),
            }
        }
        _ => Response {
            status: 404,
            content_type: "text/plain; charset=utf-8",
            body: "not found".to_string(),
        },
    }
}

fn build_context(store: &Store) -> Result<Value> {
    let manifest = store.manifest()?;
    let handoff = export::gather(store)?;
    let events = store.recent_events(24)?;
    Ok(json!({
        "project": manifest.project,
        "handoff": handoff,
        "events": events,
        "archives": store.archives()?.len(),
    }))
}

fn query_param(query: &str, key: &str) -> String {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return url_decode(v);
            }
        }
    }
    String::new()
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push((h * 16 + l) as u8);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Serve the offline UI on 127.0.0.1:`port` until interrupted (read-only).
pub fn serve(store: &Store, port: u16) -> Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let addr = listener.local_addr()?;
    println!(
        "filo: UI serving {} at http://{} (Ctrl-C to stop)",
        store.filo_dir().display(),
        addr
    );
    for stream in listener.incoming() {
        let mut stream = match stream {
            Ok(s) => s,
            Err(_) => continue,
        };
        let _ = handle_conn(store, &mut stream);
    }
    Ok(())
}

const MAX_HEADER_BYTES: u64 = 8192;

fn handle_conn(store: &Store, stream: &mut TcpStream) -> Result<()> {
    stream.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream.try_clone()?).take(MAX_HEADER_BYTES);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    if !request_line.ends_with('\n') {
        stream.write_all(
            b"HTTP/1.1 431 Request Header Fields Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )?;
        return Ok(());
    }
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
    }
    let path = request_line.split_whitespace().nth(1).unwrap_or("/");
    let resp = route(store, path);
    let status_text = match resp.status {
        200 => "OK",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "OK",
    };
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        resp.status,
        status_text,
        resp.content_type,
        resp.body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(resp.body.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_decoding() {
        assert_eq!(url_decode("sqlite%20index"), "sqlite index");
        assert_eq!(url_decode("a+b"), "a b");
        assert_eq!(url_decode("caf%C3%A9"), "café");
        assert_eq!(url_decode("bad%zz"), "bad%zz");
    }

    #[test]
    fn query_parsing() {
        assert_eq!(query_param("q=hello%20world&limit=3", "q"), "hello world");
        assert_eq!(query_param("limit=3", "q"), "");
    }
}
