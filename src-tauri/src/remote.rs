use crate::ai_engine;
use crate::drivers;
use crate::state::{AppState, EffectStyle, LightMode, MoodKind, RgbColor, SongPhase};
use crate::zero_hour::ZeroHourPreset;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use mdns_sd::{ServiceDaemon, ServiceInfo};
use parking_lot::{Mutex, RwLock};
use qrcode::render::svg;
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, watch};
use tracing::{info, warn};
use uuid::Uuid;

pub const DEFAULT_REMOTE_PORT: u16 = 3777;
pub const DEFAULT_REMOTE_HOSTNAME: &str = "lumaflow";

const REMOTE_UI_HTML: &str = include_str!("remote_ui.html");

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteSettings {
    /// Strict opt-in: defaults to `false` so no TCP port or mDNS service opens at startup.
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_remote_port")]
    pub port: u16,
    #[serde(default = "default_remote_hostname")]
    pub hostname: String,
    /// Numeric PIN (4–8 digits). Empty until first enable, when a random 6-digit PIN is generated.
    #[serde(default)]
    pub pin: String,
}

fn default_remote_port() -> u16 {
    DEFAULT_REMOTE_PORT
}

fn default_remote_hostname() -> String {
    DEFAULT_REMOTE_HOSTNAME.to_string()
}

impl Default for RemoteSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_REMOTE_PORT,
            hostname: DEFAULT_REMOTE_HOSTNAME.to_string(),
            pin: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteInfo {
    pub enabled: bool,
    pub running: bool,
    pub port: u16,
    pub hostname: String,
    pub pin: String,
    pub mdns_url: String,
    pub ip_url: Option<String>,
    pub local_ip: Option<String>,
    pub qr_svg: String,
    pub connected_clients: usize,
    pub last_error: Option<String>,
}

/// Validates a custom or generated PIN: strictly 4..=8 ASCII digits.
pub fn validate_pin(pin: &str) -> Result<String, String> {
    let trimmed = pin.trim();
    if trimmed.len() < 4 || trimmed.len() > 8 {
        return Err("PIN musí mít 4 až 8 číslic / PIN must be 4 to 8 digits.".to_string());
    }
    if !trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Err("PIN smí obsahovat pouze číslice (0–9) / PIN must contain digits only.".to_string());
    }
    Ok(trimmed.to_string())
}

/// Sanitizes an mDNS host label (lowercase alphanumeric & hyphens, no trailing `.local`).
pub fn sanitize_hostname(raw: &str) -> String {
    let stripped = raw
        .trim()
        .to_ascii_lowercase()
        .trim_end_matches('.')
        .trim_end_matches(".local")
        .to_string();

    let cleaned: String = stripped
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        DEFAULT_REMOTE_HOSTNAME.to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

/// Generates a random 6-digit numeric PIN using OS-backed UUID v4 entropy.
pub fn generate_random_pin() -> String {
    let bytes = *Uuid::new_v4().as_bytes();
    let num = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) % 1_000_000;
    format!("{num:06}")
}

/// Determines the primary outbound LAN IPv4 address using a non-transmitting UDP connect trick.
pub fn detect_local_ipv4() -> Option<Ipv4Addr> {
    let probes = ["1.1.1.1:80", "8.8.8.8:80", "192.168.1.1:80", "10.0.0.1:80"];
    for target in probes {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(target).is_ok() {
                if let Ok(SocketAddr::V4(v4)) = sock.local_addr() {
                    let ip = *v4.ip();
                    if !ip.is_loopback() && !ip.is_unspecified() {
                        return Some(ip);
                    }
                }
            }
        }
    }
    None
}

/// Renders an editorial high-contrast QR SVG for the given URL.
pub fn render_qr_svg(url: &str) -> String {
    match QrCode::new(url.as_bytes()) {
        Ok(code) => code
            .render::<svg::Color>()
            .min_dimensions(184, 184)
            .dark_color(svg::Color("#08090c"))
            .light_color(svg::Color("#f4f3ef"))
            .quiet_zone(true)
            .build(),
        Err(_) => String::new(),
    }
}

/// Auth & session store shared across all HTTP/WebSocket handlers.
pub struct RemoteAuthStore {
    pin: RwLock<String>,
    epoch: AtomicU64,
    tokens: RwLock<HashMap<String, u64>>,
    invalidated_tx: broadcast::Sender<u64>,
}

impl RemoteAuthStore {
    pub fn new(initial_pin: String) -> Self {
        let (invalidated_tx, _) = broadcast::channel(16);
        Self {
            pin: RwLock::new(initial_pin),
            epoch: AtomicU64::new(1),
            tokens: RwLock::new(HashMap::new()),
            invalidated_tx,
        }
    }

    pub fn current_pin(&self) -> String {
        self.pin.read().clone()
    }

    pub fn current_epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// Updates the PIN and immediately revokes every existing session token and WebSocket.
    pub fn set_pin_and_revoke(&self, new_pin: String) {
        *self.pin.write() = new_pin;
        let next_epoch = self.epoch.fetch_add(1, Ordering::AcqRel) + 1;
        self.tokens.write().clear();
        let _ = self.invalidated_tx.send(next_epoch);
    }

    /// Revokes all tokens/sessions without changing the PIN (used when stopping remote server).
    pub fn revoke_all(&self) {
        let next_epoch = self.epoch.fetch_add(1, Ordering::AcqRel) + 1;
        self.tokens.write().clear();
        let _ = self.invalidated_tx.send(next_epoch);
    }

    pub fn verify_pin_and_issue_token(&self, candidate: &str) -> Option<String> {
        let expected = self.pin.read();
        if expected.is_empty() || !constant_time_eq(expected.as_bytes(), candidate.trim().as_bytes()) {
            return None;
        }
        let epoch = self.current_epoch();
        let token = Uuid::new_v4().to_string();
        let mut guard = self.tokens.write();
        // Bound token map size in case of repeated logins
        if guard.len() > 64 {
            guard.retain(|_, ep| *ep == epoch);
        }
        guard.insert(token.clone(), epoch);
        Some(token)
    }

    pub fn is_authorized(&self, pin_opt: Option<&str>, token_opt: Option<&str>) -> bool {
        if let Some(pin) = pin_opt {
            let expected = self.pin.read();
            if !expected.is_empty() && constant_time_eq(expected.as_bytes(), pin.trim().as_bytes())
            {
                return true;
            }
        }
        if let Some(token) = token_opt {
            let epoch = self.current_epoch();
            if let Some(tok_epoch) = self.tokens.read().get(token.trim()) {
                if *tok_epoch == epoch {
                    return true;
                }
            }
        }
        false
    }

    pub fn subscribe_invalidation(&self) -> broadcast::Receiver<u64> {
        self.invalidated_tx.subscribe()
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

struct MdnsRegistration {
    daemon: ServiceDaemon,
    fullname: String,
}

impl MdnsRegistration {
    fn stop(self) {
        if let Ok(rx) = self.daemon.unregister(&self.fullname) {
            // Brief wait so the mDNS goodbye packet (TTL=0) flushes cleanly on the LAN
            let _ = rx.recv_timeout(Duration::from_millis(250));
        }
        let _ = self.daemon.shutdown();
    }
}

struct RunningServer {
    port: u16,
    hostname: String,
    shutdown_tx: watch::Sender<bool>,
    mdns: Option<MdnsRegistration>,
    server_task: tauri::async_runtime::JoinHandle<()>,
}

/// Manages the lifecycle of the opt-in LAN HTTP/WS server and mDNS responder.
pub struct RemoteController {
    auth: Arc<RemoteAuthStore>,
    running: Mutex<Option<RunningServer>>,
    connected_clients: Arc<AtomicUsize>,
    last_error: RwLock<Option<String>>,
}

impl RemoteController {
    pub fn new(initial_pin: String) -> Arc<Self> {
        Arc::new(Self {
            auth: Arc::new(RemoteAuthStore::new(initial_pin)),
            running: Mutex::new(None),
            connected_clients: Arc::new(AtomicUsize::new(0)),
            last_error: RwLock::new(None),
        })
    }

    /// Starts, restarts, or immediately stops the LAN server & mDNS service based on `settings`.
    pub async fn apply_settings(
        &self,
        settings: &RemoteSettings,
        app_state: Arc<AppState>,
        app_handle: AppHandle,
    ) -> Result<(), String> {
        // Keep PIN synchronized; if it changed, revoke existing mobile tokens immediately
        let prev_pin = self.auth.current_pin();
        if prev_pin != settings.pin {
            self.auth.set_pin_and_revoke(settings.pin.clone());
        }

        if !settings.enabled {
            self.stop_async().await;
            *self.last_error.write() = None;
            return Ok(());
        }

        let target_host = sanitize_hostname(&settings.hostname);
        let target_port = settings.port.max(1024);

        // If already running with identical port & hostname, nothing to restart
        {
            let guard = self.running.lock();
            if let Some(ref active) = *guard {
                if active.port == target_port && active.hostname == target_host {
                    return Ok(());
                }
            }
        }

        // Stop any previous instance before binding new port/hostname
        self.stop_async().await;

        let bind_addr = SocketAddr::from(([0, 0, 0, 0], target_port));
        let listener = match TcpListener::bind(bind_addr).await {
            Ok(l) => l,
            Err(e) => {
                let msg = format!("Nelze otevřít port {target_port}: {e}");
                *self.last_error.write() = Some(msg.clone());
                return Err(msg);
            }
        };

        // Publish mDNS `_http._tcp.local.` with `<hostname>.local.`
        let mdns = start_mdns_responder(&target_host, target_port);

        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let ctx = Arc::new(ServerContext {
            app_state: Arc::clone(&app_state),
            app_handle,
            auth: Arc::clone(&self.auth),
            connected_clients: Arc::clone(&self.connected_clients),
            shutdown_rx: shutdown_tx.subscribe(),
        });

        let router = Router::new()
            .route("/", get(handle_index))
            .route("/api/auth", post(handle_auth))
            .route("/api/state", get(handle_get_state))
            .route("/api/control", post(handle_post_control))
            .route("/ws", get(handle_ws))
            .with_state(ctx);

        let server_task = tauri::async_runtime::spawn(async move {
            let result = axum::serve(listener, router)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.wait_for(|v| *v).await;
                })
                .await;
            if let Err(e) = result {
                warn!("LAN remote HTTP server terminated with error: {e}");
            }
            info!("LAN remote HTTP server stopped and port released");
        });

        *self.last_error.write() = None;
        *self.running.lock() = Some(RunningServer {
            port: target_port,
            hostname: target_host.clone(),
            shutdown_tx,
            mdns,
            server_task,
        });

        info!("LAN remote started on http://{target_host}.local:{target_port}");
        Ok(())
    }

    pub fn update_pin(&self, new_pin: String) {
        self.auth.set_pin_and_revoke(new_pin);
    }

    /// Immediately stops the HTTP/WS server, sends mDNS goodbye packet, and releases the TCP port.
    pub async fn stop_async(&self) {
        let active = self.running.lock().take();
        if let Some(srv) = active {
            self.auth.revoke_all();
            let _ = srv.shutdown_tx.send(true);
            if let Some(mdns) = srv.mdns {
                let _ = tokio::task::spawn_blocking(move || mdns.stop()).await;
            }
            // Wait briefly for graceful shutdown so TCP port is immediately free
            let _ = tokio::time::timeout(Duration::from_millis(600), srv.server_task).await;
            self.connected_clients.store(0, Ordering::Relaxed);
            info!("LAN remote opt-out completed (port {} closed, mDNS stopped)", srv.port);
        }
    }

    /// Synchronous shutdown hook for `RunEvent::Exit` / `ExitRequested`.
    pub fn shutdown_sync(&self) {
        let active = self.running.lock().take();
        if let Some(srv) = active {
            self.auth.revoke_all();
            let _ = srv.shutdown_tx.send(true);
            if let Some(mdns) = srv.mdns {
                mdns.stop();
            }
            srv.server_task.abort();
            self.connected_clients.store(0, Ordering::Relaxed);
        }
    }

    pub fn info(&self, settings: &RemoteSettings) -> RemoteInfo {
        let hostname = sanitize_hostname(&settings.hostname);
        let port = settings.port.max(1024);
        let mdns_url = format!("http://{hostname}.local:{port}");
        let local_ip = detect_local_ipv4();
        let ip_url = local_ip.map(|ip| format!("http://{ip}:{port}"));
        let running = self.running.lock().is_some();
        let qr_svg = if settings.enabled {
            render_qr_svg(&mdns_url)
        } else {
            String::new()
        };

        RemoteInfo {
            enabled: settings.enabled,
            running,
            port,
            hostname,
            pin: settings.pin.clone(),
            mdns_url,
            ip_url,
            local_ip: local_ip.map(|ip| ip.to_string()),
            qr_svg,
            connected_clients: self.connected_clients.load(Ordering::Relaxed),
            last_error: self.last_error.read().clone(),
        }
    }
}

fn start_mdns_responder(hostname: &str, port: u16) -> Option<MdnsRegistration> {
    let daemon = match ServiceDaemon::new() {
        Ok(d) => d,
        Err(e) => {
            warn!("Failed starting mDNS daemon: {e}");
            return None;
        }
    };

    let host_fqdn = format!("{hostname}.local.");
    let ip_str = detect_local_ipv4()
        .map(|ip| IpAddr::V4(ip).to_string())
        .unwrap_or_default();

    let props = [("app", "LumaFlow"), ("path", "/")];
    let info_res = if ip_str.is_empty() {
        ServiceInfo::new("_http._tcp.local.", "LumaFlow", &host_fqdn, (), port, &props[..])
            .map(|si| si.enable_addr_auto())
    } else {
        ServiceInfo::new(
            "_http._tcp.local.",
            "LumaFlow",
            &host_fqdn,
            ip_str.as_str(),
            port,
            &props[..],
        )
    };

    match info_res {
        Ok(service_info) => {
            let fullname = service_info.get_fullname().to_string();
            if let Err(e) = daemon.register(service_info) {
                warn!("Failed registering mDNS service {host_fqdn}: {e}");
                let _ = daemon.shutdown();
                None
            } else {
                info!("mDNS published _http._tcp.local. -> {host_fqdn}:{port}");
                Some(MdnsRegistration { daemon, fullname })
            }
        }
        Err(e) => {
            warn!("Failed building mDNS ServiceInfo: {e}");
            let _ = daemon.shutdown();
            None
        }
    }
}

struct ServerContext {
    app_state: Arc<AppState>,
    app_handle: AppHandle,
    auth: Arc<RemoteAuthStore>,
    connected_clients: Arc<AtomicUsize>,
    shutdown_rx: watch::Receiver<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RemoteNowPlaying {
    title: String,
    artist: String,
    is_playing: bool,
    has_session: bool,
    song_phase: SongPhase,
    bpm: f32,
    profile_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RemoteStatePayload {
    #[serde(rename = "type")]
    kind: String,
    language: String,
    sync_enabled: bool,
    global_mode: LightMode,
    mood_override: Option<MoodKind>,
    active_mood: MoodKind,
    effect_style: EffectStyle,
    global_brightness: f32,
    palette_only: bool,
    beat_blackout: bool,
    accent_hex: String,
    zero_hour_state: String,
    zero_hour_enabled: bool,
    zero_hour_seconds_remaining: i64,
    zero_hour_preset: ZeroHourPreset,
    now_playing: RemoteNowPlaying,
}

fn rgb_to_hex(c: RgbColor) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

fn build_remote_state(app_state: &AppState) -> RemoteStatePayload {
    let cfg = app_state.config.read().clone();
    let media = app_state.media.read().clone();
    let mood = app_state.mood.read().clone();
    let zh = app_state.zero_hour.current_status(&cfg.zero_hour_config);

    let accent = mood
        .palette
        .first()
        .or_else(|| media.dominant_palette.first())
        .copied()
        .unwrap_or(RgbColor::new(56, 189, 248));

    let lang = match cfg.language.as_deref() {
        Some("cs") => "cs".to_string(),
        Some("en") => "en".to_string(),
        _ => "en".to_string(),
    };

    RemoteStatePayload {
        kind: "state".to_string(),
        language: lang,
        sync_enabled: cfg.sync_enabled,
        global_mode: cfg.global_mode,
        mood_override: cfg.mood_override,
        active_mood: mood.mood,
        effect_style: cfg.effect_style,
        global_brightness: cfg.global_brightness,
        palette_only: cfg.palette_only,
        beat_blackout: cfg.beat_blackout,
        accent_hex: rgb_to_hex(accent),
        zero_hour_state: zh.state,
        zero_hour_enabled: zh.enabled,
        zero_hour_seconds_remaining: zh.seconds_remaining,
        zero_hour_preset: zh.preset,
        now_playing: RemoteNowPlaying {
            title: media.title,
            artist: media.artist,
            is_playing: media.is_playing,
            has_session: media.has_session,
            song_phase: mood.song_phase,
            bpm: mood.estimated_bpm,
            profile_mode: mood.profile_mode,
        },
    }
}

#[derive(Debug, Deserialize)]
struct AuthRequest {
    pin: String,
}

#[derive(Debug, Serialize)]
struct AuthResponse {
    token: String,
}

#[derive(Debug, Deserialize)]
struct WsAuthQuery {
    token: Option<String>,
    pin: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RemoteControlPatch {
    sync_enabled: Option<bool>,
    /// Convenience mobile preset: "standard" | "party"
    preset_mode: Option<String>,
    global_mode: Option<LightMode>,
    /// Double-option so `null` clears mood override back to Auto AI, while omitted leaves unchanged
    #[serde(default, deserialize_with = "deserialize_double_option")]
    mood_override: Option<Option<MoodKind>>,
    effect_style: Option<EffectStyle>,
    global_brightness: Option<f32>,
    /// Allows cancelling an active Zero Hour countdown/show directly from mobile remote
    cancel_zero_hour: Option<bool>,
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

fn extract_auth_from_headers(headers: &HeaderMap) -> (Option<&str>, Option<&str>) {
    let pin = headers.get("x-luma-pin").and_then(|v| v.to_str().ok());
    let token = headers
        .get("x-luma-token")
        .and_then(|v| v.to_str().ok())
        .or_else(|| {
            headers
                .get(axum::http::header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.strip_prefix("Bearer "))
        });
    (pin, token)
}

async fn handle_index() -> Html<&'static str> {
    Html(REMOTE_UI_HTML)
}

async fn handle_auth(
    State(ctx): State<Arc<ServerContext>>,
    Json(req): Json<AuthRequest>,
) -> impl IntoResponse {
    match ctx.auth.verify_pin_and_issue_token(&req.pin) {
        Some(token) => (StatusCode::OK, Json(AuthResponse { token })).into_response(),
        None => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "invalid_pin" })),
        )
            .into_response(),
    }
}

async fn handle_get_state(
    State(ctx): State<Arc<ServerContext>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let (pin, token) = extract_auth_from_headers(&headers);
    if !ctx.auth.is_authorized(pin, token) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "unauthorized" })),
        )
            .into_response();
    }
    (StatusCode::OK, Json(build_remote_state(&ctx.app_state))).into_response()
}

fn apply_control_patch(ctx: &ServerContext, patch: RemoteControlPatch) -> Result<RemoteStatePayload, String> {
    let mut mood_changed = false;
    let mut sync_turned_off = false;

    if patch.cancel_zero_hour == Some(true) {
        let cancelled_test = ctx.app_state.zero_hour.cancel_test();
        crate::exit_zero_hour_fullscreen(&ctx.app_handle, &ctx.app_state);
        if !cancelled_test {
            ctx.app_state.config.write().zero_hour_config.enabled = false;
        }
        let persisted = ctx.app_state.config.read().zero_hour_config.clone();
        let zh_status = ctx.app_state.zero_hour.current_status(&persisted);
        let _ = ctx.app_handle.emit("lumaflow://zero-hour-status", &zh_status);
    }

    {
        let mut cfg = ctx.app_state.config.write();

        if let Some(sync) = patch.sync_enabled {
            if cfg.sync_enabled && !sync {
                sync_turned_off = true;
            }
            cfg.sync_enabled = sync;
        }

        if let Some(preset) = patch.preset_mode.as_deref() {
            match preset.to_ascii_lowercase().as_str() {
                "party" | "paaaarty" => {
                    cfg.global_mode = LightMode::Auto;
                    if cfg.mood_override != Some(MoodKind::Party) {
                        cfg.mood_override = Some(MoodKind::Party);
                        mood_changed = true;
                    }
                }
                "standard" => {
                    cfg.global_mode = LightMode::Auto;
                    if cfg.mood_override == Some(MoodKind::Party) {
                        cfg.mood_override = None;
                        mood_changed = true;
                    }
                }
                _ => {}
            }
        }

        if let Some(mode) = patch.global_mode {
            cfg.global_mode = mode;
        }

        if let Some(mood_opt) = patch.mood_override {
            if cfg.mood_override != mood_opt {
                cfg.mood_override = mood_opt;
                mood_changed = true;
            }
        }

        if let Some(style) = patch.effect_style {
            cfg.effect_style = style;
        }

        if let Some(b) = patch.global_brightness {
            cfg.global_brightness = b.clamp(0.05, 1.0);
        }
    }

    if sync_turned_off {
        drivers::hyperx::release_all_hyperx_devices();
        drivers::trust_gxt160::release_all_trust_gxt160_devices();
    }

    if mood_changed {
        ai_engine::refresh_mood_palette_now(&ctx.app_state, &ctx.app_handle);
    }

    let updated_cfg = ctx.app_state.config.read().clone();
    let _ = ctx.app_state.save_config();
    let _ = ctx.app_handle.emit("lumaflow://config-update", &updated_cfg);
    ctx.app_state.notify_remote_state();

    Ok(build_remote_state(&ctx.app_state))
}

async fn handle_post_control(
    State(ctx): State<Arc<ServerContext>>,
    headers: HeaderMap,
    Json(patch): Json<RemoteControlPatch>,
) -> impl IntoResponse {
    let (pin, token) = extract_auth_from_headers(&headers);
    if !ctx.auth.is_authorized(pin, token) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "unauthorized" })),
        )
            .into_response();
    }

    match apply_control_patch(&ctx, patch) {
        Ok(payload) => (StatusCode::OK, Json(payload)).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}

async fn handle_ws(
    State(ctx): State<Arc<ServerContext>>,
    headers: HeaderMap,
    Query(query): Query<WsAuthQuery>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    let (hdr_pin, hdr_token) = extract_auth_from_headers(&headers);
    let pin = query.pin.as_deref().or(hdr_pin);
    let token = query.token.as_deref().or(hdr_token);

    if !ctx.auth.is_authorized(pin, token) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "unauthorized" })),
        )
            .into_response();
    }

    let auth_epoch = ctx.auth.current_epoch();
    ws.on_upgrade(move |socket| run_ws_session(socket, ctx, auth_epoch))
        .into_response()
}

async fn run_ws_session(mut socket: WebSocket, ctx: Arc<ServerContext>, initial_epoch: u64) {
    ctx.connected_clients.fetch_add(1, Ordering::Relaxed);

    let mut notify_rx = ctx.app_state.remote_notify_tx.subscribe();
    let mut invalid_rx = ctx.auth.subscribe_invalidation();
    let mut shutdown_rx = ctx.shutdown_rx.clone();
    let mut periodic = tokio::time::interval(Duration::from_millis(750));
    periodic.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let mut last_sent_json = String::new();

    // Send initial state snapshot immediately on connect
    if let Ok(json) = serde_json::to_string(&build_remote_state(&ctx.app_state)) {
        last_sent_json = json.clone();
        if socket.send(Message::Text(json.into())).await.is_err() {
            ctx.connected_clients.fetch_sub(1, Ordering::Relaxed);
            return;
        }
    }

    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
            }
            Ok(new_epoch) = invalid_rx.recv() => {
                if new_epoch != initial_epoch {
                    let _ = socket
                        .send(Message::Text(r#"{"type":"auth_invalid"}"#.into()))
                        .await;
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
            }
            _ = notify_rx.recv() => {
                if let Ok(json) = serde_json::to_string(&build_remote_state(&ctx.app_state)) {
                    if json != last_sent_json {
                        last_sent_json = json.clone();
                        if socket.send(Message::Text(json.into())).await.is_err() {
                            break;
                        }
                    }
                }
            }
            _ = periodic.tick() => {
                if ctx.auth.current_epoch() != initial_epoch {
                    let _ = socket
                        .send(Message::Text(r#"{"type":"auth_invalid"}"#.into()))
                        .await;
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
                if let Ok(json) = serde_json::to_string(&build_remote_state(&ctx.app_state)) {
                    if json != last_sent_json {
                        last_sent_json = json.clone();
                        if socket.send(Message::Text(json.into())).await.is_err() {
                            break;
                        }
                    }
                }
            }
            msg_opt = socket.recv() => {
                match msg_opt {
                    Some(Ok(Message::Text(text))) => {
                        if ctx.auth.current_epoch() != initial_epoch {
                            let _ = socket
                                .send(Message::Text(r#"{"type":"auth_invalid"}"#.into()))
                                .await;
                            let _ = socket.send(Message::Close(None)).await;
                            break;
                        }
                        if let Ok(patch) = serde_json::from_str::<RemoteControlPatch>(text.as_str()) {
                            if let Ok(state_payload) = apply_control_patch(&ctx, patch) {
                                if let Ok(json) = serde_json::to_string(&state_payload) {
                                    last_sent_json = json.clone();
                                    if socket.send(Message::Text(json.into())).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }

    ctx.connected_clients.fetch_sub(1, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_settings_default_is_opt_in_disabled() {
        let cfg = RemoteSettings::default();
        assert!(!cfg.enabled);
        assert_eq!(cfg.port, 3777);
        assert_eq!(cfg.hostname, "lumaflow");
    }

    #[test]
    fn pin_validation_enforces_4_to_8_digits() {
        assert_eq!(validate_pin("1234").unwrap(), "1234");
        assert_eq!(validate_pin(" 98765432 ").unwrap(), "98765432");
        assert!(validate_pin("123").is_err());
        assert!(validate_pin("123456789").is_err());
        assert!(validate_pin("12a4").is_err());
        assert!(validate_pin("").is_err());
    }

    #[test]
    fn hostname_sanitization_cleans_invalid_chars() {
        assert_eq!(sanitize_hostname("LumaFlow.local."), "lumaflow");
        assert_eq!(sanitize_hostname("My Room! 01"), "myroom01");
        assert_eq!(sanitize_hostname("   "), "lumaflow");
    }

    #[test]
    fn pin_change_immediately_invalidates_previous_tokens() {
        let store = RemoteAuthStore::new("1234".to_string());
        assert!(store.verify_pin_and_issue_token("0000").is_none());

        let token = store
            .verify_pin_and_issue_token("1234")
            .expect("valid PIN should issue token");
        assert!(store.is_authorized(None, Some(&token)));

        // Change PIN -> old token & old PIN must immediately fail
        store.set_pin_and_revoke("5678".to_string());
        assert!(!store.is_authorized(None, Some(&token)));
        assert!(!store.is_authorized(Some("1234"), None));
        assert!(store.is_authorized(Some("5678"), None));
    }

    #[test]
    fn qr_svg_renders_valid_svg_markup() {
        let svg_str = render_qr_svg("http://lumaflow.local:3777");
        assert!(svg_str.contains("<svg"));
        assert!(svg_str.contains("</svg>"));
    }
}
