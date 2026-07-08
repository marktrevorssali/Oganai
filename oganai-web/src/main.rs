use anyhow::Result;
use serde::Serialize;
use std::fs::read_to_string;
// use std::io::Read;
// use std::path::PathBuf;
use std::thread;
use tiny_http::{Header, Response, Server};
use urlencoding::decode;

fn param(q: &str, key: &str) -> Option<String> {
    for part in q.split('&') {
        if let Some((k, v)) = part.split_once('=') {
            if k == key {
                return Some(decode(v).ok()?.into_owned());
            }
        }
    }
    None
}

#[derive(Serialize)]
struct SimpleRes<T> {
    ok: bool,
    data: T,
}

fn serve_index() -> Result<Response<std::io::Cursor<Vec<u8>>>> {
    let html = read_to_string("oganai-web/static/index.html")?;
    let res = Response::from_string(html).with_header(Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..]).unwrap());
    Ok(res)
}

fn main() -> Result<()> {
    let server = Server::http("127.0.0.1:7878").map_err(|e| anyhow::anyhow!(e))?;
    println!("Oganai web dashboard running at http://127.0.0.1:7878/");
    for request in server.incoming_requests() {
        let url = request.url().to_string();
        let method = request.method().as_str().to_string();
        thread::spawn(move || {
            let res = handle_request(&url, &method, request);
            if let Err(e) = res {
                eprintln!("Request error: {}", e);
            }
        });
    }
    Ok(())
}

fn handle_request(req_url: &str, method: &str, mut request: tiny_http::Request) -> Result<()> {
    // strip leading /
    let path = req_url.trim_start_matches('/');
    if path.is_empty() {
        let res = serve_index()?;
        request.respond(res)?;
        return Ok(());
    }

    if path.starts_with("static/") {
        let local = &path[7..];
        let content = read_to_string(format!("oganai-web/static/{}", local))?;
        let mime = if local.ends_with(".js") { "application/javascript" } else { "text/css" };
        request.respond(Response::from_string(content).with_header(Header::from_bytes(&b"Content-Type"[..], mime.as_bytes()).unwrap()))?;
        return Ok(());
    }

    if path.starts_with("api/") {
        let q = if let Some(idx) = path.find('?') { &path[idx+1..] } else { "" };
        if path.starts_with("api/rules") {
            if let Some(db) = param(q, "db") {
                let rules = oganai_core::list_rules(db)?;
                let body = serde_json::to_string(&SimpleRes { ok: true, data: rules })?;
                request.respond(Response::from_string(body))?;
                return Ok(());
            }
        }
        if path.starts_with("api/propose") {
            if let Some(db) = param(q, "db") {
                let props = oganai_core::propose_moves(db)?;
                let body = serde_json::to_string(&SimpleRes { ok: true, data: props })?;
                request.respond(Response::from_string(body))?;
                return Ok(());
            }
        }
        if path.starts_with("api/dedup") {
            if let Some(db) = param(q, "db") {
                let groups = oganai_core::detect_duplicates(db)?;
                let body = serde_json::to_string(&SimpleRes { ok: true, data: groups })?;
                request.respond(Response::from_string(body))?;
                return Ok(());
            }
        }
        if path.starts_with("api/dormant") {
            if let Some(db) = param(q, "db") {
                let days: i64 = param(q, "days").and_then(|s| s.parse().ok()).unwrap_or(180);
                let limit: usize = param(q, "limit").and_then(|s| s.parse().ok()).unwrap_or(50);
                let items = oganai_core::dormant_files(db, days, limit)?;
                let body = serde_json::to_string(&SimpleRes { ok: true, data: items })?;
                request.respond(Response::from_string(body))?;
                return Ok(());
            }
        }
        if path.starts_with("api/quarantine/list") {
            let items = oganai_core::list_quarantine()?;
            let body = serde_json::to_string(&SimpleRes { ok: true, data: items })?;
            request.respond(Response::from_string(body))?;
            return Ok(());
        }
        if path.starts_with("api/quarantine/undo") && method == "POST" {
            let mut body = String::new();
            request.as_reader().read_to_string(&mut body).ok();
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
                if let Some(id) = v.get("id").and_then(|x| x.as_i64()) {
                    oganai_core::undo_quarantine(id)?;
                    let body = serde_json::to_string(&SimpleRes { ok: true, data: format!("restored {}", id) })?;
                    request.respond(Response::from_string(body))?;
                    return Ok(());
                }
            }
        }
    }

    request.respond(Response::from_string("Not Found").with_status_code(404))?;
    Ok(())
}