//! Set mode: a tiny LAN-only server so phones on set WiFi can push
//! continuity stills + quick takes straight into the live database.
//! No internet, no accounts. Token-gated; stays running in the background
//! while the user logs on the laptop, emitting live Tauri events on activity.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};

use axum::{
    extract::{DefaultBodyLimit, Multipart, Query, State},
    http::{header, StatusCode},
    response::{Html, IntoResponse, Json},
    routing::{get, post},
    Router,
};
use tauri::{AppHandle, Emitter};

#[derive(Clone, serde::Serialize)]
struct LanIp {
    name: String,
    ip: String,
}

#[derive(Clone)]
pub struct SetMode {
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    running: bool,
    port: u16,
    token: String,
    ip: String,
    ips: Vec<LanIp>,
    scene_id: Option<i64>,
    rev: u64,
    handle: Option<tauri::async_runtime::JoinHandle<()>>,
}

fn is_usable_lan_v4(ip: Ipv4Addr) -> bool {
    !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified() && !ip.is_multicast()
}

fn iface_score(name: &str, ip: Ipv4Addr) -> i32 {
    let low = name.to_lowercase();
    let mut s = 0;
    // Deprioritize VPN / virtual / container interfaces
    for bad in ["utun", "tun", "tap", "tailscale", "wg", "docker", "br-", "veth", "vmnet", "vbox", "awdl", "llw", "bridge"] {
        if low.contains(bad) {
            s -= 100;
        }
    }
    // Prefer typical WiFi / Ethernet interfaces
    if low == "en0" || low.contains("wi-fi") || low.contains("wifi") || low.starts_with("wl") {
        s += 40;
    } else if low.starts_with("en") || low.starts_with("eth") {
        s += 20;
    }
    let o = ip.octets();
    // 192.168.x.x (home/set router / hotspot) > 10.x.x.x > 172.16-31.x.x > CGNAT/Tailscale 100.64.x.x
    if o[0] == 192 && o[1] == 168 {
        s += 30;
    } else if o[0] == 10 {
        s += 20;
    } else if o[0] == 172 && (16..=31).contains(&o[1]) {
        s += 15;
    } else if o[0] == 100 && (64..=127).contains(&o[1]) {
        s -= 80; // Tailscale / CGNAT
    }
    s
}

fn detect_lan_ips() -> Vec<LanIp> {
    let mut found: Vec<(i32, LanIp)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Ok(ifas) = local_ip_address::list_afinet_netifas() {
        for (name, addr) in ifas {
            if let IpAddr::V4(v4) = addr {
                if is_usable_lan_v4(v4) {
                    let ip_s = v4.to_string();
                    if seen.insert(ip_s.clone()) {
                        found.push((iface_score(&name, v4), LanIp { name, ip: ip_s }));
                    }
                }
            }
        }
    }
    if found.is_empty() {
        if let Ok(IpAddr::V4(v4)) = local_ip_address::local_ip() {
            found.push((0, LanIp { name: "LAN".into(), ip: v4.to_string() }));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.ip.cmp(&b.1.ip)));
    found.into_iter().map(|(_, x)| x).collect()
}

fn sanitize_token(raw: Option<String>) -> String {
    if let Some(t) = raw {
        let clean: String = t.chars().filter(|c| c.is_ascii_alphanumeric()).take(16).collect();
        if clean.len() >= 6 {
            return clean;
        }
    }
    new_token()
}

impl SetMode {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                running: false,
                port: 0,
                token: String::new(),
                ip: String::new(),
                ips: Vec::new(),
                scene_id: None,
                rev: 1,
                handle: None,
            })),
        }
    }

    fn authed(&self, q: &HashMap<String, String>) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.running && q.get("token").map(|t| t == &inner.token).unwrap_or(false)
    }

    fn bump_rev(&self) {
        let mut inner = self.inner.lock().unwrap();
        inner.rev = inner.rev.saturating_add(1);
    }

    pub async fn start(
        &self,
        app: &AppHandle,
        scene_id: Option<i64>,
        port: Option<u16>,
        token_opt: Option<String>,
    ) -> Result<serde_json::Value, String> {
        let desired_token = sanitize_token(token_opt);
        let ips = detect_lan_ips();
        let primary_ip = ips
            .first()
            .map(|x| x.ip.clone())
            .ok_or_else(|| "no WiFi / LAN network detected".to_string())?;

        // If already running with the same token and port, reuse the live server
        // so connected phones never drop when reopening the QR dialog.
        {
            let mut inner = self.inner.lock().unwrap();
            if inner.running && inner.token == desired_token {
                inner.ips = ips.clone();
                if !ips.iter().any(|x| x.ip == inner.ip) {
                    inner.ip = primary_ip.clone();
                }
                if scene_id.is_some() && inner.scene_id != scene_id {
                    inner.scene_id = scene_id;
                    inner.rev = inner.rev.saturating_add(1);
                }
                let url = format!("http://{}:{}/?token={}", inner.ip, inner.port, inner.token);
                return Ok(serde_json::json!({
                    "url": url,
                    "token": inner.token,
                    "port": inner.port,
                    "ip": inner.ip,
                    "ips": inner.ips,
                }));
            }
        }

        self.stop();
        let base = port.unwrap_or(17831).clamp(1024, 65520);
        let mut bound_port = 0u16;
        let mut listener = None;
        for p in base..base.saturating_add(15) {
            if let Ok(l) = tokio::net::TcpListener::bind(format!("0.0.0.0:{p}")).await {
                bound_port = p;
                listener = Some(l);
                break;
            }
        }
        let listener = listener.ok_or(format!("no free port near {base} for set mode"))?;
        {
            let mut inner = self.inner.lock().unwrap();
            inner.running = true;
            inner.port = bound_port;
            inner.token = desired_token.clone();
            inner.ip = primary_ip.clone();
            inner.ips = ips.clone();
            inner.scene_id = scene_id;
            inner.rev = inner.rev.saturating_add(1);
        }
        let ctx = Ctx { app: app.clone(), set: self.clone() };
        let router = Router::new()
            .route("/", get(snap_page))
            .route("/manifest.json", get(pwa_manifest))
            .route("/icon.svg", get(pwa_icon))
            .route("/api/context", get(api_context))
            .route("/api/poll", get(api_poll))
            .route("/api/scene", post(api_scene))
            .route("/api/take", post(api_take))
            .route("/api/photo", post(api_photo))
            .route("/api/photo/caption", post(api_photo_caption))
            .layer(DefaultBodyLimit::disable())
            .with_state(ctx);
        let handle = tauri::async_runtime::spawn(async move {
            let _ = axum::serve(listener, router.into_make_service()).await;
        });
        {
            let mut inner = self.inner.lock().unwrap();
            inner.handle = Some(handle);
        }
        let url = format!("http://{primary_ip}:{bound_port}/?token={desired_token}");
        Ok(serde_json::json!({
            "url": url,
            "token": desired_token,
            "port": bound_port,
            "ip": primary_ip,
            "ips": ips,
        }))
    }

    pub fn stop(&self) {
        let mut inner = self.inner.lock().unwrap();
        if let Some(h) = inner.handle.take() {
            h.abort();
        }
        inner.running = false;
    }

    pub fn set_scene(&self, scene_id: Option<i64>) {
        let mut inner = self.inner.lock().unwrap();
        if inner.running && inner.scene_id != scene_id {
            inner.scene_id = scene_id;
            inner.rev = inner.rev.saturating_add(1);
        }
    }

    pub fn info(&self, app: &AppHandle) -> serde_json::Value {
        let inner = self.inner.lock().unwrap();
        let (number, title) = inner
            .scene_id
            .and_then(|id| crate::db::fetch_scenes_for(app, id))
            .map(|s| (s.number, s.title))
            .unwrap_or_default();
        let url = if inner.running {
            format!("http://{}:{}/?token={}", inner.ip, inner.port, inner.token)
        } else {
            String::new()
        };
        serde_json::json!({
            "running": inner.running,
            "port": inner.port,
            "ip": inner.ip,
            "ips": inner.ips,
            "url": url,
            "scene_id": inner.scene_id,
            "scene_number": number,
            "scene_title": title,
            "rev": inner.rev,
        })
    }

    pub fn qr(&self, _app: &AppHandle, ip_override: Option<String>) -> Result<String, String> {
        let url = {
            let mut inner = self.inner.lock().unwrap();
            if !inner.running {
                return Err("set mode is not running".into());
            }
            if let Some(ip) = ip_override {
                let clean = ip.trim().to_string();
                if !clean.is_empty() {
                    inner.ip = clean;
                }
            }
            if inner.ip.is_empty() {
                inner.ip = detect_lan_ips()
                    .first()
                    .map(|x| x.ip.clone())
                    .ok_or_else(|| "no WiFi / LAN IP available".to_string())?;
            }
            format!("http://{}:{}/?token={}", inner.ip, inner.port, inner.token)
        };
        qrcode::QrCode::new(url.as_bytes())
            .map_err(|e| e.to_string())
            .map(|c| {
                c.render::<qrcode::render::svg::Color>()
                    .min_dimensions(220, 220)
                    .build()
            })
    }
}

fn new_token() -> String {
    const A: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    let mut s = String::with_capacity(8);
    for _ in 0..8 {
        s.push(A[rand::random::<u64>() as usize % A.len()] as char);
    }
    s
}

#[derive(Clone)]
struct Ctx {
    app: AppHandle,
    set: SetMode,
}

fn now_tc() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

// Phone screens show these raw - strip the rusqlite prefix.
fn user_err(e: rusqlite::Error) -> String {
    match e {
        rusqlite::Error::InvalidParameterName(s) => s,
        other => other.to_string(),
    }
}

async fn snap_page(State(ctx): State<Ctx>, Query(q): Query<HashMap<String, String>>) -> impl IntoResponse {
    if !ctx.set.authed(&q) {
        return (
            StatusCode::FORBIDDEN,
            Html("<!DOCTYPE html><meta name=viewport content='width=device-width,initial-scale=1'><body style='background:#11100f;color:#efeae2;font:16px/1.5 -apple-system,system-ui,sans-serif;padding:28px;text-align:center'><h2>Session link expired</h2><p style='color:#948d82'>Scan the current QR code in Slate Log to reconnect.</p></body>".to_string()),
        );
    }
    let token = q.get("token").cloned().unwrap_or_default();
    (StatusCode::OK, Html(SNAP_HTML.replace("__TOKEN__", &token)))
}

async fn pwa_manifest(Query(q): Query<HashMap<String, String>>) -> impl IntoResponse {
    let token = q.get("token").cloned().unwrap_or_default();
    let start_url = if token.is_empty() { "/".to_string() } else { format!("/?token={token}") };
    let body = serde_json::json!({
        "name": "Slate Log Set Mode",
        "short_name": "Slate Snap",
        "start_url": start_url,
        "display": "standalone",
        "background_color": "#11100f",
        "theme_color": "#11100f",
        "icons": [{ "src": "/icon.svg", "sizes": "any", "type": "image/svg+xml" }]
    });
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/manifest+json")],
        body.to_string(),
    )
}

async fn pwa_icon() -> impl IntoResponse {
    const SVG: &str = r###"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128"><rect width="128" height="128" rx="28" fill="#1a1917"/><rect x="18" y="24" width="92" height="22" rx="6" fill="#b03f2e"/><path d="M32 24l12 22M58 24l12 22M84 24l12 22" stroke="#1a1917" stroke-width="6"/><rect x="18" y="52" width="92" height="52" rx="8" fill="#2a2723" stroke="#413c36" stroke-width="3"/><text x="64" y="88" fill="#efeae2" font-family="system-ui,sans-serif" font-weight="800" font-size="30" text-anchor="middle">SL</text></svg>"###;
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "image/svg+xml")],
        SVG,
    )
}

async fn api_poll(State(ctx): State<Ctx>, Query(q): Query<HashMap<String, String>>) -> impl IntoResponse {
    if !ctx.set.authed(&q) {
        return (StatusCode::FORBIDDEN, Json(serde_json::json!({ "error": "bad token" })));
    }
    let (rev, scene_id) = {
        let inner = ctx.set.inner.lock().unwrap();
        (inner.rev, inner.scene_id)
    };
    (StatusCode::OK, Json(serde_json::json!({ "rev": rev, "scene_id": scene_id })))
}

async fn api_context(State(ctx): State<Ctx>, Query(q): Query<HashMap<String, String>>) -> impl IntoResponse {
    if !ctx.set.authed(&q) {
        return (StatusCode::FORBIDDEN, Json(serde_json::json!({ "error": "bad token" })));
    }
    let projects = match crate::db::fetch_projects(&ctx.app) {
        Ok(p) => p,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({ "error": e.to_string() }))),
    };
    let (scene_id, rev) = {
        let inner = ctx.set.inner.lock().unwrap();
        (inner.scene_id, inner.rev)
    };
    // Scene list comes from the active scene's own project (or the first project).
    let scene = scene_id.and_then(|id| crate::db::fetch_scenes_for(&ctx.app, id));
    let project_id = scene.as_ref().map(|s| s.project_id).or_else(|| projects.first().map(|p| p.id));
    let (scenes, setups) = match project_id {
        Some(pid) => {
            let scenes = crate::db::fetch_scenes(&ctx.app, pid).unwrap_or_default();
            let setups = scene
                .as_ref()
                .map(|s| crate::db::fetch_setups(&ctx.app, s.id).unwrap_or_default())
                .unwrap_or_default();
            (scenes, setups)
        }
        None => (vec![], vec![]),
    };
    let film = project_id
        .and_then(|pid| projects.iter().find(|p| p.id == pid))
        .or_else(|| projects.first())
        .map(|p| p.film_name.clone())
        .unwrap_or_default();
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "rev": rev,
            "film": film,
            "scene": scene,
            "scenes": scenes.iter().map(|s| serde_json::json!({ "id": s.id, "number": s.number, "title": s.title })).collect::<Vec<_>>(),
            "setups": setups.iter().map(|u| serde_json::json!({ "id": u.id, "name": u.name })).collect::<Vec<_>>(),
        })),
    )
}

async fn api_scene(State(ctx): State<Ctx>, Query(q): Query<HashMap<String, String>>, Json(body): Json<serde_json::Value>) -> impl IntoResponse {
    if !ctx.set.authed(&q) {
        return (StatusCode::FORBIDDEN, Json(serde_json::json!({ "error": "bad token" })));
    }
    let id = body.get("scene_id").and_then(|v| v.as_i64());
    match id {
        Some(sid) if crate::db::fetch_scenes_for(&ctx.app, sid).is_some() => {
            ctx.set.set_scene(Some(sid));
            let _ = ctx.app.emit("set-activity", serde_json::json!({ "kind": "scene", "scene_id": sid }));
            (StatusCode::OK, Json(serde_json::json!({ "ok": true })))
        }
        _ => (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "error": "unknown scene" }))),
    }
}

async fn api_take(State(ctx): State<Ctx>, Query(q): Query<HashMap<String, String>>, Json(body): Json<serde_json::Value>) -> impl IntoResponse {
    if !ctx.set.authed(&q) {
        return (StatusCode::FORBIDDEN, Json(serde_json::json!({ "error": "bad token" })));
    }
    let scene_id = match ctx.set.inner.lock().unwrap().scene_id {
        Some(id) => id,
        None => return (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "error": "no scene selected" }))),
    };
    let scene = match crate::db::fetch_scenes_for(&ctx.app, scene_id) {
        Some(s) => s,
        None => return (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "error": "unknown scene" }))),
    };
    let rating = body.get("rating").and_then(|v| v.as_str()).unwrap_or("Good").to_string();
    if !["Bad", "Maybe", "Good"].contains(&rating.as_str()) {
        return (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "error": "bad rating" })));
    }
    let setup_id = body.get("setup_id").and_then(|v| v.as_i64());
    let take = crate::db::NewTake {
        scene_id,
        tc_in: now_tc(),
        cam: body.get("cam").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        lens: body.get("lens").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        rating: rating.clone(),
        int_ext: scene.int_ext.clone(),
        day: scene.day,
        duration_sec: 0.0,
        cam_file: String::new(),
        audio_file: String::new(),
        setup_id,
        tags: String::new(),
        note: body.get("note").and_then(|v| v.as_str()).unwrap_or("").to_string(),
    };
    let take = crate::db::NewTake {
        cam: if take.cam.is_empty() { scene.camera_default.clone() } else { take.cam },
        lens: if take.lens.is_empty() { "35mm".to_string() } else { take.lens },
        ..take
    };
    match crate::db::insert_take(&ctx.app, take) {
        Ok(t) => {
            ctx.set.bump_rev();
            let _ = ctx.app.emit(
                "set-activity",
                serde_json::json!({
                    "kind": "take",
                    "scene_id": scene_id,
                    "scene_number": scene.number,
                    "take_no": t.take_no,
                    "rating": rating,
                }),
            );
            (StatusCode::OK, Json(serde_json::json!({ "ok": true, "take_no": t.take_no })))
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "error": user_err(e) }))),
    }
}

async fn api_photo(State(ctx): State<Ctx>, Query(q): Query<HashMap<String, String>>, mut mp: Multipart) -> impl IntoResponse {
    if !ctx.set.authed(&q) {
        return (StatusCode::FORBIDDEN, Json(serde_json::json!({ "error": "bad token" })));
    }
    let scene_id = match ctx.set.inner.lock().unwrap().scene_id {
        Some(id) => id,
        None => return (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "error": "no scene selected" }))),
    };
    let scene_num = crate::db::fetch_scenes_for(&ctx.app, scene_id)
        .map(|s| s.number)
        .unwrap_or_default();
    let mut bytes: Option<Vec<u8>> = None;
    let mut filename = String::from("snap.jpg");
    let mut caption = String::new();
    let mut setup_id: Option<i64> = None;
    while let Ok(Some(field)) = mp.next_field().await {
        match field.name().unwrap_or("").to_string().as_str() {
            "image" => {
                if let Some(n) = field.file_name().map(|s| s.to_string()) {
                    filename = n;
                }
                match field.bytes().await {
                    Ok(b) => bytes = Some(b.to_vec()),
                    Err(e) => return (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "error": e.to_string() }))),
                }
            }
            "caption" => {
                caption = field.text().await.unwrap_or_default();
            }
            "setup_id" => {
                let v = field.text().await.unwrap_or_default();
                setup_id = v.parse::<i64>().ok();
            }
            _ => {}
        }
    }
    let bytes = match bytes {
        Some(b) if !b.is_empty() && b.len() < 25_000_000 => b,
        _ => return (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "error": "no image received" }))),
    };
    let tmp = std::env::temp_dir().join(format!("slate-snap-{}.tmp", chrono::Local::now().format("%Y%m%d%H%M%S%f")));
    if std::fs::write(&tmp, &bytes).is_err() {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({ "error": "could not stage upload" })));
    }
    let _ = filename;
    let res = crate::db::import_photo(&ctx.app, scene_id, setup_id, tmp.clone());
    let _ = std::fs::remove_file(&tmp);
    match res {
        Ok(p) => {
            if !caption.trim().is_empty() {
                let _ = crate::db::update_photo_caption(&ctx.app, p.id, caption.trim().to_string());
            }
            ctx.set.bump_rev();
            let _ = ctx.app.emit(
                "set-activity",
                serde_json::json!({
                    "kind": "photo",
                    "id": p.id,
                    "scene_id": scene_id,
                    "scene_number": scene_num,
                }),
            );
            (StatusCode::OK, Json(serde_json::json!({ "ok": true, "id": p.id })))
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "error": user_err(e) }))),
    }
}

async fn api_photo_caption(
    State(ctx): State<Ctx>,
    Query(q): Query<HashMap<String, String>>,
    Json(body): Json<serde_json::Value>,
) -> impl IntoResponse {
    if !ctx.set.authed(&q) {
        return (StatusCode::FORBIDDEN, Json(serde_json::json!({ "error": "bad token" })));
    }
    let id = match body.get("id").and_then(|v| v.as_i64()) {
        Some(v) => v,
        None => return (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "error": "missing photo id" }))),
    };
    let caption = body.get("caption").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    match crate::db::update_photo_caption(&ctx.app, id, caption) {
        Ok(_) => {
            let _ = ctx.app.emit("set-activity", serde_json::json!({ "kind": "caption", "id": id }));
            (StatusCode::OK, Json(serde_json::json!({ "ok": true })))
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "error": user_err(e) }))),
    }
}

// ---------- Tauri commands ----------

#[tauri::command]
pub async fn set_start(
    app: AppHandle,
    set: tauri::State<'_, SetMode>,
    scene_id: Option<i64>,
    port: Option<u16>,
    token: Option<String>,
) -> Result<serde_json::Value, String> {
    set.start(&app, scene_id, port, token).await
}

#[tauri::command]
pub fn set_stop(set: tauri::State<SetMode>) -> Result<(), String> {
    set.stop();
    Ok(())
}

#[tauri::command]
pub fn set_scene(set: tauri::State<SetMode>, scene_id: Option<i64>) -> Result<(), String> {
    set.set_scene(scene_id);
    Ok(())
}

#[tauri::command]
pub fn set_info(app: AppHandle, set: tauri::State<SetMode>) -> Result<serde_json::Value, String> {
    Ok(set.info(&app))
}

#[tauri::command]
pub fn set_qr(app: AppHandle, set: tauri::State<SetMode>, ip: Option<String>) -> Result<String, String> {
    set.qr(&app, ip)
}

// ---------- Phone page (single self-contained file, PWA-capable, no external assets) ----------

const SNAP_HTML: &str = r###"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no, viewport-fit=cover">
<meta name="theme-color" content="#11100f">
<meta name="apple-mobile-web-app-capable" content="yes">
<meta name="apple-mobile-web-app-status-bar-style" content="black-translucent">
<link rel="manifest" href="/manifest.json?token=__TOKEN__">
<link rel="icon" type="image/svg+xml" href="/icon.svg">
<link rel="apple-touch-icon" href="/icon.svg">
<title>Slate Log - Set snap</title>
<style>
*{box-sizing:border-box;-webkit-tap-highlight-color:transparent}
body{margin:0;background:#11100f;color:#efeae2;font:16px/1.45 -apple-system,system-ui,sans-serif;padding:14px 16px calc(24px + env(safe-area-inset-bottom));max-width:540px;margin:0 auto}
.hdr{display:flex;justify-content:space-between;align-items:center;gap:8px;margin-bottom:10px}
.brand{font-size:19px;font-weight:800;letter-spacing:.05em}.brand span{color:#cf5c49}
.live{display:inline-flex;align-items:center;gap:6px;font-size:12px;font-weight:600;color:#b9db9a;background:rgba(123,160,91,.16);border:1px solid #5c7d41;padding:3px 10px;border-radius:999px}
.live.off{color:#e26d5a;background:rgba(226,109,90,.14);border-color:#8c2f22}
.dot{width:7px;height:7px;border-radius:50%;background:currentColor}
.sub{color:#b5aea2;font-size:13px;margin-bottom:12px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.card{background:#1a1917;border:1px solid #2d2a26;border-radius:14px;padding:14px;margin-bottom:12px}
label{display:block;font-size:12px;font-weight:600;color:#948d82;margin:8px 0 4px}
label:first-child{margin-top:0}
select,input,textarea{width:100%;background:#141311;border:1px solid #2d2a26;color:#efeae2;border-radius:10px;padding:11px 12px;font-size:16px}
.row2{display:grid;grid-template-columns:1fr 1fr;gap:10px}
.snap-actions{display:grid;grid-template-columns:1fr auto;gap:8px;margin-top:10px}
#shutter{display:flex;align-items:center;justify-content:center;gap:10px;width:100%;padding:20px 16px;font-size:20px;font-weight:800;color:#fff;background:#b03f2e;border:none;border-radius:14px;cursor:pointer}
#shutter:active{transform:scale(.985);background:#993425}
#gallery{padding:0 16px;font-size:14px;font-weight:700;color:#efeae2;background:#22201d;border:1px solid #413c36;border-radius:14px;cursor:pointer}
#gallery:active{background:#2c2925}
.toggle-row{display:flex;align-items:center;justify-content:space-between;margin-top:10px;font-size:13px;color:#b5aea2}
.toggle-row input{width:20px;height:20px;accent-color:#b03f2e;margin:0}
.last-bar{display:none;align-items:center;gap:10px;margin-top:10px;padding:8px;background:#141311;border:1px solid #2d2a26;border-radius:10px}
.last-bar.show{display:flex}
.last-bar img{width:54px;height:40px;object-fit:cover;border-radius:6px;flex-shrink:0;background:#000}
.last-bar input{padding:8px 10px;font-size:14px;flex:1}
.last-bar button{padding:8px 12px;font-size:13px;font-weight:700;border-radius:8px;border:none;background:#355025;color:#f3f9ee;cursor:pointer;white-space:nowrap}
.seg{display:flex;margin-top:4px}
.seg button{flex:1;background:#141311;border:1px solid #2d2a26;margin-left:-1px;color:#b5aea2;padding:13px 8px;font-size:15px;font-weight:700;cursor:pointer}
.seg button:first-child{margin-left:0;border-radius:10px 0 0 10px}.seg button:last-child{border-radius:0 10px 10px 0}
.seg button[data-v="Bad"].on{background:rgba(160,152,141,.18);border-color:#6f685e;color:#efeae2;z-index:2;position:relative}
.seg button[data-v="Maybe"].on{background:rgba(201,161,59,.18);border-color:#8d7127;color:#e7c76e;z-index:2;position:relative}
.seg button[data-v="Good"].on{background:#355025;border-color:#5c7d41;color:#f3f9ee;z-index:2;position:relative}
.btn{display:block;width:100%;padding:14px;margin-top:10px;font-size:16px;font-weight:700;border-radius:12px;border:1px solid #2d2a26;background:#22201d;color:#efeae2;cursor:pointer}
.btn.primary{background:#b03f2e;border-color:#b03f2e;color:#fff}
.btn.primary:active{background:#993425}
#manual-upload{display:none}
#manual-upload.show{display:block}
#msg{position:sticky;bottom:10px;text-align:center;min-height:22px;font-size:14px;font-weight:600;padding:8px 12px;border-radius:10px;opacity:0;transition:opacity .15s;background:#22201d;border:1px solid #413c36}
#msg.show{opacity:1}
</style>
</head>
<body>
<div class="hdr">
  <div class="brand">SLATE <span>LOG</span></div>
  <div class="live" id="conn"><span class="dot"></span><span id="conn-txt">Connected</span></div>
</div>
<div class="sub" id="film">Connecting…</div>

<div class="card">
  <div class="row2">
    <div><label for="scene">Scene</label><select id="scene"></select></div>
    <div><label for="setup">Setup</label><select id="setup"></select></div>
  </div>
  <div class="snap-actions">
    <button id="shutter" type="button"><svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M23 19a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4l2-3h6l2 3h4a2 2 0 0 1 2 2z"/><circle cx="12" cy="13" r="4"/></svg>SNAP STILL</button>
    <button id="gallery" type="button" title="Pick one or more photos from gallery">+ Photos</button>
  </div>
  <input type="file" id="file-cam" accept="image/*" capture="environment" style="display:none">
  <input type="file" id="file-gal" accept="image/*" multiple style="display:none">
  <label class="toggle-row"><span>Auto-upload right after snap</span><input type="checkbox" id="autoupload" checked></label>
  <button class="btn primary" id="manual-upload" type="button">Upload selected still</button>
  <div class="last-bar" id="last-bar">
    <img id="last-thumb" alt="Last uploaded still">
    <input id="last-cap" placeholder="Optional caption…" autocomplete="off">
    <button id="save-cap" type="button">Save</button>
  </div>
</div>

<div class="card">
  <label>Quick take</label>
  <div class="seg" id="rating"><button type="button" data-v="Bad">Bad</button><button type="button" data-v="Maybe">Maybe</button><button type="button" data-v="Good" class="on">Good</button></div>
  <div class="row2">
    <div><label for="cam">Camera</label><input id="cam" placeholder="A" autocomplete="off"></div>
    <div><label for="lens">Lens</label><input id="lens" placeholder="35mm" autocomplete="off"></div>
  </div>
  <label for="note">Note</label>
  <input id="note" placeholder="What happened…" autocomplete="off">
  <button class="btn primary" id="logtake" type="button">Log take</button>
</div>

<div id="msg"></div>
<script>
const TOKEN="__TOKEN__";
let rating="Good", lastRev=0, lastPhotoId=null, pendingFiles=[], busy=false;
const $=(id)=>document.getElementById(id);
let msgT=null;
const say=(m,ok)=>{
  const e=$("msg");e.textContent=m;e.style.color=ok===false?"#e26d5a":"#b9db9a";e.classList.add("show");
  clearTimeout(msgT);msgT=setTimeout(()=>e.classList.remove("show"),3200);
};
const setConn=(ok)=>{
  const c=$("conn"),t=$("conn-txt");
  c.classList.toggle("off",!ok);t.textContent=ok?"Live":"Offline";
};
// Remember camera, lens & auto-upload preference on this phone
try{
  if(localStorage.getItem("sl-cam"))$("cam").value=localStorage.getItem("sl-cam");
  if(localStorage.getItem("sl-lens"))$("lens").value=localStorage.getItem("sl-lens");
  if(localStorage.getItem("sl-auto")==="0")$("autoupload").checked=false;
}catch{}
$("cam").onchange=()=>{try{localStorage.setItem("sl-cam",$("cam").value);}catch{}};
$("lens").onchange=()=>{try{localStorage.setItem("sl-lens",$("lens").value);}catch{}};
$("autoupload").onchange=()=>{try{localStorage.setItem("sl-auto",$("autoupload").checked?"1":"0");}catch{}};

document.querySelectorAll("#rating button").forEach(b=>{
  b.onclick=()=>{document.querySelectorAll("#rating button").forEach(x=>x.classList.remove("on"));b.classList.add("on");rating=b.dataset.v;};
});

async function loadCtx(){
  const r=await fetch("api/context?token="+encodeURIComponent(TOKEN));
  const j=await r.json();
  if(j.error){setConn(false);say(j.error,false);return;}
  setConn(true);
  lastRev=j.rev||0;
  $("film").textContent=(j.film||"Slate Log")+(j.scene?(" · Sc "+j.scene.number+" "+(j.scene.title||"")):"");
  const ss=$("scene");ss.innerHTML="";
  (j.scenes||[]).forEach(s=>{
    const o=document.createElement("option");o.value=s.id;o.textContent=s.number+" · "+(s.title||"");
    if(j.scene&&s.id===j.scene.id)o.selected=true;ss.appendChild(o);
  });
  const prevSu=$("setup").value;
  const su=$("setup");su.innerHTML="";
  const n0=document.createElement("option");n0.value="";n0.textContent="Whole scene";su.appendChild(n0);
  (j.setups||[]).forEach(u=>{const o=document.createElement("option");o.value=u.id;o.textContent=u.name;su.appendChild(o);});
  if(prevSu)su.value=prevSu;
}

async function poll(){
  try{
    const r=await fetch("api/poll?token="+encodeURIComponent(TOKEN));
    if(!r.ok){setConn(false);return;}
    const j=await r.json();
    setConn(true);
    if(j.rev&&j.rev!==lastRev){await loadCtx();}
  }catch{setConn(false);}
}

$("scene").onchange=async()=>{
  const id=parseInt($("scene").value);
  await fetch("api/scene?token="+encodeURIComponent(TOKEN),{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({scene_id:id})});
  await loadCtx();
};

async function uploadFiles(files){
  if(!files||!files.length||busy)return;
  busy=true;
  const su=$("setup").value;
  let okCount=0, lastUrl=null;
  for(let i=0;i<files.length;i++){
    const f=files[i];
    say(files.length>1?`Uploading ${i+1}/${files.length}…`:"Uploading still…");
    const fd=new FormData();
    fd.append("image",f,f.name||"snap.jpg");
    if(su)fd.append("setup_id",su);
    try{
      const r=await fetch("api/photo?token="+encodeURIComponent(TOKEN),{method:"POST",body:fd});
      const j=await r.json();
      if(j.ok){okCount++;lastPhotoId=j.id;lastUrl=URL.createObjectURL(f);}
      else say(j.error||"Upload failed",false);
    }catch{setConn(false);say("Network error — check WiFi",false);}
  }
  busy=false;
  pendingFiles=[];
  $("manual-upload").classList.remove("show");
  $("file-cam").value="";$("file-gal").value="";
  if(okCount>0){
    if(lastUrl){$("last-thumb").src=lastUrl;$("last-cap").value="";$("last-bar").classList.add("show");}
    say(okCount>1?`${okCount} stills uploaded ✓`:"Still uploaded ✓");
  }
}

function handlePick(input){
  const files=Array.from(input.files||[]);
  if(!files.length)return;
  if($("autoupload").checked){uploadFiles(files);}
  else{
    pendingFiles=files;
    $("manual-upload").textContent=files.length>1?`Upload ${files.length} stills`:"Upload selected still";
    $("manual-upload").classList.add("show");
  }
}

$("shutter").onclick=()=>$("file-cam").click();
$("gallery").onclick=()=>$("file-gal").click();
$("file-cam").onchange=()=>handlePick($("file-cam"));
$("file-gal").onchange=()=>handlePick($("file-gal"));
$("manual-upload").onclick=()=>uploadFiles(pendingFiles);

$("save-cap").onclick=async()=>{
  if(!lastPhotoId)return;
  try{
    const r=await fetch("api/photo/caption?token="+encodeURIComponent(TOKEN),{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({id:lastPhotoId,caption:$("last-cap").value})});
    const j=await r.json();
    if(j.ok){say("Caption saved ✓");$("last-cap").blur();}
    else say(j.error||"Save failed",false);
  }catch{say("Network error",false);}
};

$("logtake").onclick=async()=>{
  const su=$("setup").value;
  try{
    const r=await fetch("api/take?token="+encodeURIComponent(TOKEN),{method:"POST",headers:{"Content-Type":"application/json"},
      body:JSON.stringify({rating,note:$("note").value,cam:$("cam").value,lens:$("lens").value,setup_id:su===""?null:parseInt(su)})});
    const j=await r.json();
    if(j.ok){say("Take "+String(j.take_no).padStart(2,"0")+" · "+rating+" logged ✓");$("note").value="";}
    else say(j.error||"Log failed",false);
  }catch{setConn(false);say("Network error",false);}
};

loadCtx().catch(()=>{setConn(false);say("Cannot reach Slate Log — same WiFi?",false);});
setInterval(poll,2000);
document.addEventListener("visibilitychange",()=>{if(!document.hidden)poll();});
</script>
</body>
</html>"###;
