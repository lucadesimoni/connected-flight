// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! Web view, JSON API and the Iridium SBD webhook.
//!
//! | Route | Auth | |
//! |---|---|---|
//! | `GET /` | viewer | all boxes: last contact, last position, last health |
//! | `GET /box?id=…` | viewer | map (track), files and events of one box |
//! | `GET /api/boxes`, `/api/track?box=&limit=`, `/api/events?box=&limit=`, `/api/files?box=` | viewer | JSON |
//! | `GET /file?box=&id=` | admin | download a received file |
//! | `POST /sbd?token=…` | webhook token | Iridium service-provider delivery |
//!
//! Who is a viewer or an admin (`auth`):
//! * user accounts (`--users-file`): HTTP Basic, role from the file;
//! * the view token (`?token=` or `Authorization: Bearer`): viewer, for
//!   scripts;
//! * neither configured: everyone is admin (development only; bind to
//!   localhost or the tunnel then).
//!
//! The webhook always needs its own token. Put a TLS reverse proxy in front
//! for anything public (Basic auth sends the password with every request).

use crate::auth::{self, Role, User};
use crate::store::Store;
use cfb_core::urlenc;
use serde_json::Value;
use std::io::Read;
use std::sync::{Arc, Mutex};
use tiny_http::{Header, Method, Response, Server};

#[derive(Default)]
pub struct WebConfig {
    pub view_token: Option<String>,
    pub webhook_token: Option<String>,
    pub users: Vec<User>,
}

pub struct Reply {
    pub code: u16,
    pub content_type: &'static str,
    pub body: String,
    /// Binary body (file download); `body` is ignored when set.
    pub bin: Option<Vec<u8>>,
    pub headers: Vec<(&'static str, String)>,
}

impl Reply {
    fn new(code: u16, content_type: &'static str, body: String) -> Self {
        Reply { code, content_type, body, bin: None, headers: Vec::new() }
    }
}

/// Role of the caller, or None (not authenticated).
fn role_of(cfg: &WebConfig, authorization: Option<&str>, query_token: &str) -> Option<Role> {
    if cfg.view_token.is_none() && cfg.users.is_empty() {
        return Some(Role::Admin);
    }
    if let Some(h) = authorization {
        if let Some(u) = auth::check_basic(&cfg.users, h) {
            return Some(u.role);
        }
    }
    let token = authorization.and_then(|h| h.strip_prefix("Bearer ")).unwrap_or(query_token);
    cfg.view_token.as_deref().is_some_and(|t| token_eq(token, t)).then_some(Role::Viewer)
}

const MAX_BODY: u64 = 16 * 1024;

fn esc(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            '\'' => "&#39;".into(),
            c => c.to_string(),
        })
        .collect()
}

fn token_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut d = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        d |= (*a.get(i).unwrap_or(&0) ^ *b.get(i).unwrap_or(&0)) as usize;
    }
    d == 0 && !b.is_empty()
}

fn fmt_time(unix: i64) -> String {
    // UTC, without a date library: days since epoch -> civil date.
    let (days, secs) = (unix.div_euclid(86_400), unix.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z", secs / 3600, secs / 60 % 60, secs % 60)
}

const STYLE: &str = "body{font:15px system-ui,sans-serif;margin:16px;max-width:1100px;color:#111;background:#fafafa}\
table{border-collapse:collapse;width:100%}td,th{border-bottom:1px solid #ddd;padding:4px 6px;text-align:left;vertical-align:top}\
#map{height:420px;margin:12px 0;border:1px solid #ccc}a{color:#05c}";

fn overview(store: &Store, q: &str) -> rusqlite::Result<String> {
    let mut rows = String::new();
    for b in store.boxes()? {
        let id = b["box"].as_str().unwrap_or("");
        let pos = &b["last_position"];
        let pos_txt = if pos.is_null() {
            "–".to_string()
        } else {
            format!(
                "{:.5}, {:.5} · {} ft · {} kt{}",
                pos["lat"].as_f64().unwrap_or(0.0),
                pos["lon"].as_f64().unwrap_or(0.0),
                pos["alt_ft"],
                pos["gs_kt"],
                if pos["airborne"].as_bool() == Some(true) { " · airborne" } else { "" }
            )
        };
        rows.push_str(&format!(
            "<tr><td><a href=\"/box?id={}{q}\">{}</a></td><td>{}</td><td>{}</td><td>{}</td><td>{} ({} dup)</td><td>{}</td></tr>",
            urlenc_component(id),
            esc(id),
            fmt_time(b["last_rx"].as_i64().unwrap_or(0)),
            esc(&pos_txt),
            esc(b["last_health"].as_str().unwrap_or("–")),
            b["frames"],
            b["duplicates"],
            esc(b["bearers"].as_str().unwrap_or("")),
        ));
    }
    Ok(format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<meta http-equiv=\"refresh\" content=\"30\"><title>CFB ground</title><style>{STYLE}</style></head><body>\
<h1>Connected Flight Box – fleet</h1><table><tr><th>Box</th><th>Last contact</th><th>Last position</th><th>Last health</th>\
<th>Frames</th><th>Links</th></tr>{rows}</table></body></html>"
    ))
}

fn urlenc_component(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// A received file: from disk (files directory) or from the database.
fn download(store: &Store, box_id: &str, file_id: i64) -> rusqlite::Result<Reply> {
    let row = store.files(box_id)?.into_iter().find(|f| f["id"].as_i64() == Some(file_id) && f["status"] == "complete");
    let Some(f) = row else { return Ok(Reply::new(404, "text/plain", "no such file".into())) };
    let name = f["name"].as_str().unwrap_or("file").to_string();
    let data = match f["path"].as_str() {
        Some(p) => std::fs::read(p).ok(),
        None => store.file_data(box_id, file_id)?.map(|(_, d)| d),
    };
    let Some(data) = data else { return Ok(Reply::new(410, "text/plain", "file content no longer available".into())) };
    let mut r = Reply::new(200, "application/octet-stream", String::new());
    r.bin = Some(data);
    // Names are restricted to [A-Za-z0-9._-] (filexfer), safe in a header.
    r.headers.push(("Content-Disposition", format!("attachment; filename=\"{name}\"")));
    Ok(r)
}

fn box_page(store: &Store, id: &str, q: &str, role: Role) -> rusqlite::Result<String> {
    let track = store.track(id, 5000)?;
    let events = store.events(id, 300)?;
    let mut files = String::new();
    for f in store.files(id)? {
        let name = esc(f["name"].as_str().unwrap_or(""));
        let fid = f["id"].as_i64().unwrap_or(0);
        let link = if role == Role::Admin && f["status"] == "complete" {
            format!("<a href=\"/file?box={}&id={fid}{q}\">{name}</a>", urlenc_component(id))
        } else {
            name
        };
        files.push_str(&format!(
            "<tr><td>{}</td><td>{link}</td><td>{}</td><td>{}</td></tr>",
            fmt_time(f["time"].as_i64().unwrap_or(0)),
            f["size"],
            esc(f["status"].as_str().unwrap_or(""))
        ));
    }
    let pts: Vec<Value> = track.iter().map(|p| serde_json::json!([p["lat"], p["lon"]])).collect();
    // JSON inside <script>: escape '<' so data can't close the script tag.
    let pts_js = serde_json::to_string(&pts).unwrap_or_else(|_| "[]".into()).replace('<', "\\u003c");
    let mut ev = String::new();
    for e in &events {
        ev.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            fmt_time(e["time"].as_i64().unwrap_or(0)),
            esc(e["type"].as_str().unwrap_or("")),
            esc(e["bearer"].as_str().unwrap_or("")),
            esc(e["body"].as_str().unwrap_or(""))
        ));
    }
    Ok(format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>CFB {id_e}</title><style>{STYLE}</style>\
<link rel=\"stylesheet\" href=\"https://cdnjs.cloudflare.com/ajax/libs/leaflet/1.9.4/leaflet.min.css\">\
<script src=\"https://cdnjs.cloudflare.com/ajax/libs/leaflet/1.9.4/leaflet.min.js\"></script></head><body>\
<p><a href=\"/?{qs}\">← fleet</a></p><h1>{id_e}</h1><p>{n} positions (newest 5000)</p><div id=\"map\"></div>\
<script>var pts={pts_js};if(window.L&&pts.length){{var m=L.map('map');\
L.tileLayer('https://tile.openstreetmap.org/{{z}}/{{x}}/{{y}}.png',{{maxZoom:18,attribution:'&copy; OpenStreetMap contributors'}}).addTo(m);\
var l=L.polyline(pts,{{color:'#c03'}}).addTo(m);L.circleMarker(pts[pts.length-1],{{radius:6}}).addTo(m);m.fitBounds(l.getBounds(),{{maxZoom:13}});}}\
else{{document.getElementById('map').textContent=pts.length?'map library not loaded (offline?)':'no positions yet';}}</script>\
<h2>Files</h2><table><tr><th>Received</th><th>Name</th><th>Bytes</th><th>Status</th></tr>{files}</table>\
<h2>Events (newest first)</h2><table><tr><th>Time</th><th>Type</th><th>Link</th><th>Content</th></tr>{ev}</table></body></html>",
        id_e = esc(id),
        qs = q.trim_start_matches('&'),
        n = track.len(),
    ))
}

/// Request handling without I/O (testable).
pub fn handle(store: &Store, cfg: &WebConfig, method: &Method, url: &str, authorization: Option<&str>, body: &str) -> Reply {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let qf = urlenc::parse_form(query);
    let html = |code, body| Reply::new(code, "text/html; charset=utf-8", body);
    let json = |v: Value| Reply::new(200, "application/json", v.to_string());

    if (method, path) == (&Method::Post, "/sbd") {
        let ok = cfg.webhook_token.as_deref().is_some_and(|t| token_eq(urlenc::get(&qf, "token"), t));
        if !ok {
            return html(403, "forbidden".into());
        }
        let form = urlenc::parse_form(body);
        return match crate::receive::sbd_webhook(store, &form) {
            Ok(n) => Reply::new(200, "text/plain", format!("OK {n}")),
            // 200 with an error note: a 4xx would make the provider retry
            // a message that will never parse.
            Err(e) => Reply::new(200, "text/plain", format!("IGNORED {e}")),
        };
    }

    let Some(role) = role_of(cfg, authorization, urlenc::get(&qf, "token")) else {
        let mut r = html(401, "login or token required".into());
        if !cfg.users.is_empty() {
            r.headers.push(("WWW-Authenticate", "Basic realm=\"cfb-ground\", charset=\"UTF-8\"".into()));
        }
        return r;
    };
    // Keep the view token on generated links (token logins only).
    let q = match &cfg.view_token {
        Some(t) if token_eq(urlenc::get(&qf, "token"), t) => format!("&token={}", urlenc_component(t)),
        _ => String::new(),
    };
    let limit = urlenc::get(&qf, "limit").parse::<i64>().unwrap_or(1000).clamp(1, 20_000);
    let r = match (method, path) {
        (Method::Get, "/") => overview(store, &q).map(|b| html(200, b)),
        (Method::Get, "/box") => box_page(store, urlenc::get(&qf, "id"), &q, role).map(|b| html(200, b)),
        (Method::Get, "/api/files") => store.files(urlenc::get(&qf, "box")).map(|v| json(Value::Array(v))),
        (Method::Get, "/file") if role < Role::Admin => Ok(html(403, "admin role required for downloads".into())),
        (Method::Get, "/file") => download(store, urlenc::get(&qf, "box"), urlenc::get(&qf, "id").parse().unwrap_or(-1)),
        (Method::Get, "/api/boxes") => store.boxes().map(|v| json(Value::Array(v))),
        (Method::Get, "/api/track") => store.track(urlenc::get(&qf, "box"), limit).map(|v| json(Value::Array(v))),
        (Method::Get, "/api/events") => store.events(urlenc::get(&qf, "box"), limit).map(|v| json(Value::Array(v))),
        _ => Ok(html(404, "not found".into())),
    };
    r.unwrap_or_else(|e| html(500, format!("database error: {}", esc(&e.to_string()))))
}

pub fn serve(server: Server, store: Arc<Mutex<Store>>, cfg: WebConfig) {
    for mut req in server.incoming_requests() {
        let mut body = String::new();
        let _ = req.as_reader().take(MAX_BODY).read_to_string(&mut body);
        let authz = req.headers().iter().find(|h| h.field.equiv("Authorization")).map(|h| h.value.as_str().to_string());
        let r = {
            let s = store.lock().unwrap();
            handle(&s, &cfg, req.method(), req.url(), authz.as_deref(), &body)
        };
        if r.code == 401 && authz.is_some() {
            std::thread::sleep(std::time::Duration::from_secs(1)); // slow down guessing
        }
        let mut resp = match r.bin {
            Some(b) => Response::from_data(b),
            None => Response::from_string(r.body),
        };
        for (k, v) in &r.headers {
            if let Ok(h) = Header::from_bytes(*k, v.as_bytes()) {
                resp.add_header(h);
            }
        }
        let resp = resp
            .with_status_code(r.code)
            .with_header(Header::from_bytes("Content-Type", r.content_type).unwrap())
            .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap())
            .with_header(Header::from_bytes("X-Content-Type-Options", "nosniff").unwrap());
        let _ = req.respond(resp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Origin;
    use cfb_core::frame::{Frame, MsgType};
    use cfb_core::PositionReport;

    fn store() -> Store {
        let s = Store::open(":memory:").unwrap();
        let o = Origin { box_id: "box-2".into(), bearer: "wifi".into(), rx_unix: 1_794_000_000 };
        let p = PositionReport { lat_deg: 47.0, lon_deg: 8.3, alt_ft: 1400, gs_kt: 0, track_deg: 0.0, vs_fpm: 0, airborne: false, emergency: false };
        s.insert(&o, &Frame { msg_type: MsgType::Position, seq: 1, time: 10, payload: p.encode().to_vec() }).unwrap();
        s.insert(&o, &Frame { msg_type: MsgType::Text, seq: 2, time: 11, payload: b"<script>x</script>".to_vec() }).unwrap();
        s
    }

    #[test]
    fn pages_render_and_escape() {
        let s = store();
        let cfg = WebConfig::default();
        let r = handle(&s, &cfg, &Method::Get, "/", None, "");
        assert_eq!(r.code, 200);
        assert!(r.body.contains("box-2") && r.body.contains("47.00000, 8.30000"));
        let r = handle(&s, &cfg, &Method::Get, "/box?id=box-2", None, "");
        assert!(r.body.contains("[[47.0,8.3]]"), "track embedded");
        assert!(r.body.contains("&lt;script&gt;x&lt;/script&gt;") && !r.body.contains("<script>x"));
        let r = handle(&s, &cfg, &Method::Get, "/api/track?box=box-2&limit=5", None, "");
        assert_eq!(r.content_type, "application/json");
        assert_eq!(serde_json::from_str::<Value>(&r.body).unwrap().as_array().unwrap().len(), 1);
        assert_eq!(handle(&s, &cfg, &Method::Get, "/nope", None, "").code, 404);
    }

    #[test]
    fn view_token_enforced_and_kept_on_links() {
        let s = store();
        let cfg = WebConfig { view_token: Some("viewtok1".into()), ..Default::default() };
        assert_eq!(handle(&s, &cfg, &Method::Get, "/", None, "").code, 401);
        assert_eq!(handle(&s, &cfg, &Method::Get, "/?token=wrong", None, "").code, 401);
        let r = handle(&s, &cfg, &Method::Get, "/?token=viewtok1", None, "");
        assert_eq!(r.code, 200);
        assert!(r.body.contains("/box?id=box-2&token=viewtok1"));
        assert_eq!(handle(&s, &cfg, &Method::Get, "/api/boxes", Some("Bearer viewtok1"), "").code, 200);
    }

    #[test]
    fn webhook_needs_its_own_token() {
        let s = store();
        let body = "imei=300234010753370&data=00";
        let no_tok = WebConfig::default();
        assert_eq!(handle(&s, &no_tok, &Method::Post, "/sbd", None, body).code, 403, "fail closed");
        let cfg = WebConfig { webhook_token: Some("hooktok1".into()), ..Default::default() };
        assert_eq!(handle(&s, &cfg, &Method::Post, "/sbd?token=bad", None, body).code, 403);
        let r = handle(&s, &cfg, &Method::Post, "/sbd?token=hooktok1", None, body);
        assert_eq!(r.code, 200);
        assert!(r.body.starts_with("IGNORED"), "unparseable payload acknowledged, not stored: {}", r.body);
    }

    #[test]
    fn utc_formatting() {
        assert_eq!(fmt_time(0), "1970-01-01 00:00:00Z");
        assert_eq!(fmt_time(1_794_139_361), "2026-11-08 12:02:41Z");
        assert_eq!(fmt_time(951_782_400), "2000-02-29 00:00:00Z");
    }

    #[test]
    fn user_roles_control_downloads() {
        let s = store();
        let o = Origin { box_id: "box-2".into(), bearer: "wifi".into(), rx_unix: 1_794_000_100 };
        for (i, p) in cfb_core::filexfer::split(9, "f.bin", b"DATA", 100).unwrap().into_iter().enumerate() {
            s.insert(&o, &Frame { msg_type: MsgType::FileChunk, seq: 50 + i as u16, time: 20, payload: p }).unwrap();
        }
        // users: admin "ops" / viewer "crew", passwords below (10 000 iterations for speed).
        let line = |n: &str, r: &str, pw: &str| {
            let salt = [3u8; 16];
            let h: String = auth::pbkdf2(pw.as_bytes(), &salt, 10_000).iter().map(|b| format!("{b:02x}")).collect();
            format!("{n}:{r}:10000:{}:{h}", "03".repeat(16))
        };
        let users = auth::parse_users(&format!("{}\n{}", line("ops", "admin", "admin password 1"), line("crew", "viewer", "viewer password 1"))).unwrap();
        let cfg = WebConfig { users, view_token: Some("viewtok1".into()), ..Default::default() };
        let basic = |u: &str, p: &str| {
            // base64 of "user:password" via the decoder's inverse (test helper)
            const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let b = format!("{u}:{p}").into_bytes();
            let mut s = String::from("Basic ");
            for c in b.chunks(3) {
                let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
                for i in 0..4 {
                    s.push(if i <= c.len() { T[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
                }
            }
            s
        };
        let r = handle(&s, &cfg, &Method::Get, "/", None, "");
        assert_eq!(r.code, 401);
        assert!(r.headers.iter().any(|(k, _)| *k == "WWW-Authenticate"));
        assert_eq!(handle(&s, &cfg, &Method::Get, "/", Some(&basic("crew", "wrong")), "").code, 401);
        let viewer = basic("crew", "viewer password 1");
        let admin = basic("ops", "admin password 1");
        let page = handle(&s, &cfg, &Method::Get, "/box?id=box-2", Some(&viewer), "");
        assert!(page.body.contains("f.bin") && !page.body.contains("/file?"), "viewer sees the file, no link");
        assert_eq!(handle(&s, &cfg, &Method::Get, "/file?box=box-2&id=9", Some(&viewer), "").code, 403);
        assert_eq!(handle(&s, &cfg, &Method::Get, "/file?box=box-2&id=9", Some("Bearer viewtok1"), "").code, 403, "token = viewer");
        assert!(handle(&s, &cfg, &Method::Get, "/box?id=box-2", Some(&admin), "").body.contains("/file?box=box-2&id=9"));
        let d = handle(&s, &cfg, &Method::Get, "/file?box=box-2&id=9", Some(&admin), "");
        assert_eq!((d.code, d.bin.as_deref()), (200, Some(&b"DATA"[..])));
        assert!(d.headers.iter().any(|(k, v)| *k == "Content-Disposition" && v.contains("f.bin")));
        assert_eq!(handle(&s, &cfg, &Method::Get, "/file?box=box-2&id=1", Some(&admin), "").code, 404);
        let api = handle(&s, &cfg, &Method::Get, "/api/files?box=box-2", Some(&viewer), "");
        assert!(api.body.contains("\"name\":\"f.bin\""));
    }
}
