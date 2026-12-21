use crate::state::{AppState, MoodKind, ReccoBeatsStatus};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tracing::{debug, info, warn};

const RECCOBEATS_BASE_URL: &str = "https://api.reccobeats.com/v1";
const HTTP_TIMEOUT: Duration = Duration::from_millis(2500);
const CACHE_FILENAME: &str = "reccobeats_cache.json";
const MAX_DISK_CACHE_ENTRIES: usize = 1000;

/// Fair-use client-side rate-limit policy for ReccoBeats API:
/// - Debounce track changes by 1.5 s before sending any network request.
/// - Max 12 outbound HTTP requests per rolling 60 s window (~6 track lookups including audio features).
/// - Minimum spacing between consecutive API calls (cache hits bypass the limiter completely).
/// - Respects HTTP 429 `Retry-After` (defaults to 60 s if header is missing).
pub const TRACK_CHANGE_DEBOUNCE: Duration = Duration::from_millis(1500);
pub const MAX_REQUESTS_PER_MINUTE: usize = 12;
pub const RATE_LIMIT_WINDOW: Duration = Duration::from_secs(60);
pub const MIN_API_SPACING: Duration = Duration::from_millis(450);
pub const DEFAULT_429_COOLDOWN_SECS: u64 = 60;
const MAX_429_COOLDOWN_SECS: u64 = 600;

/// Spotify-style audio features returned by ReccoBeats `/v1/track/{id}/audio-features`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ReccoAudioFeatures {
    #[serde(default)]
    pub energy: f32,
    #[serde(default)]
    pub valence: f32,
    #[serde(default)]
    pub danceability: f32,
    #[serde(default)]
    pub acousticness: f32,
    #[serde(default)]
    pub tempo: f32,
    #[serde(default)]
    pub loudness: Option<f32>,
    #[serde(default)]
    pub key: Option<i32>,
    /// Musical modality: 0 = minor (moll), 1 = major (dur)
    #[serde(default)]
    pub mode: Option<i32>,
    #[serde(default)]
    pub instrumentalness: Option<f32>,
    #[serde(default)]
    pub liveness: Option<f32>,
    #[serde(default)]
    pub speechiness: Option<f32>,
}

/// Complete resolved track mood & audio metrics from ReccoBeats (or local cache).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReccoTrackMood {
    pub track_id: String,
    pub matched_title: String,
    pub matched_artist: String,
    pub mood: MoodKind,
    pub features: ReccoAudioFeatures,
}

/// Outcome of a ReccoBeats track lookup, carrying transparent status for the UI.
#[derive(Debug, Clone)]
pub enum ReccoLookupOutcome {
    Ok(ReccoTrackMood),
    Cached(ReccoTrackMood),
    RateLimited { retry_after_secs: u64 },
    Cooldown429 { retry_after_secs: u64 },
    Unavailable,
}

impl ReccoLookupOutcome {
    pub fn into_parts(self) -> (Option<ReccoTrackMood>, ReccoBeatsStatus) {
        match self {
            ReccoLookupOutcome::Ok(mood) => (
                Some(mood),
                ReccoBeatsStatus {
                    state: "ok".to_string(),
                    retry_after_secs: 0,
                    message: Some("Mood source: ReccoBeats API".to_string()),
                },
            ),
            ReccoLookupOutcome::Cached(mood) => (
                Some(mood),
                ReccoBeatsStatus {
                    state: "cached".to_string(),
                    retry_after_secs: 0,
                    message: Some("Mood source: ReccoBeats API (cached)".to_string()),
                },
            ),
            ReccoLookupOutcome::RateLimited { retry_after_secs } => (
                None,
                ReccoBeatsStatus::rate_limited(retry_after_secs),
            ),
            ReccoLookupOutcome::Cooldown429 { retry_after_secs } => (
                None,
                ReccoBeatsStatus::cooldown_429(retry_after_secs),
            ),
            ReccoLookupOutcome::Unavailable => (
                None,
                ReccoBeatsStatus {
                    state: "unavailable".to_string(),
                    retry_after_secs: 0,
                    message: None,
                },
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateLimitBlock {
    /// Blocked by client-side rolling 1-minute quota (e.g. rapid skipping).
    ClientWindow { retry_after_secs: u64 },
    /// Brief minimum spacing between consecutive HTTP requests.
    MinSpacing { wait: Duration },
    /// Blocked because ReccoBeats returned HTTP 429 Too Many Requests.
    Cooldown429 { retry_after_secs: u64 },
}

/// Client-side rolling-window rate limiter + HTTP 429 cooldown tracker.
#[derive(Debug)]
pub struct ReccoRateLimiter {
    max_per_window: usize,
    window: Duration,
    min_spacing: Duration,
    timestamps: VecDeque<Instant>,
    last_request_at: Option<Instant>,
    cooldown_429_until: Option<Instant>,
}

impl ReccoRateLimiter {
    pub fn new(max_per_window: usize, window: Duration, min_spacing: Duration) -> Self {
        Self {
            max_per_window: max_per_window.max(1),
            window,
            min_spacing,
            timestamps: VecDeque::with_capacity(max_per_window + 4),
            last_request_at: None,
            cooldown_429_until: None,
        }
    }

    fn evict_expired(&mut self, now: Instant) {
        while let Some(&front) = self.timestamps.front() {
            if now.duration_since(front) >= self.window {
                self.timestamps.pop_front();
            } else {
                break;
            }
        }
        if let Some(until) = self.cooldown_429_until {
            if now >= until {
                self.cooldown_429_until = None;
            }
        }
    }

    /// Checks whether outbound requests are currently blocked (without consuming a token).
    pub fn active_block(&mut self, now: Instant) -> Option<RateLimitBlock> {
        self.evict_expired(now);

        if let Some(until) = self.cooldown_429_until {
            if now < until {
                let secs = until.duration_since(now).as_secs_f64().ceil().max(1.0) as u64;
                return Some(RateLimitBlock::Cooldown429 {
                    retry_after_secs: secs,
                });
            }
        }

        if self.timestamps.len() >= self.max_per_window {
            if let Some(&oldest) = self.timestamps.front() {
                let unlock_at = oldest + self.window;
                let secs = unlock_at
                    .saturating_duration_since(now)
                    .as_secs_f64()
                    .ceil()
                    .max(1.0) as u64;
                return Some(RateLimitBlock::ClientWindow {
                    retry_after_secs: secs,
                });
            }
        }

        if let Some(last) = self.last_request_at {
            let earliest = last + self.min_spacing;
            if now < earliest {
                return Some(RateLimitBlock::MinSpacing {
                    wait: earliest.duration_since(now),
                });
            }
        }

        None
    }

    /// Attempts to consume 1 outbound HTTP request slot from the rolling window.
    pub fn try_acquire(&mut self, now: Instant) -> Result<(), RateLimitBlock> {
        if let Some(block) = self.active_block(now) {
            return Err(block);
        }
        self.timestamps.push_back(now);
        self.last_request_at = Some(now);
        Ok(())
    }

    /// Activates HTTP 429 cooldown based on `Retry-After` seconds (defaults to 60 s).
    pub fn record_429(&mut self, now: Instant, retry_after_header: Option<&str>) -> u64 {
        let secs = parse_retry_after_secs(retry_after_header);
        self.cooldown_429_until = Some(now + Duration::from_secs(secs));
        secs
    }
}

pub fn parse_retry_after_secs(header_val: Option<&str>) -> u64 {
    header_val
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|s| s.clamp(1, MAX_429_COOLDOWN_SECS))
        .unwrap_or(DEFAULT_429_COOLDOWN_SECS)
}

fn global_rate_limiter() -> &'static RwLock<ReccoRateLimiter> {
    static LIMITER: OnceLock<RwLock<ReccoRateLimiter>> = OnceLock::new();
    LIMITER.get_or_init(|| {
        RwLock::new(ReccoRateLimiter::new(
            MAX_REQUESTS_PER_MINUTE,
            RATE_LIMIT_WINDOW,
            MIN_API_SPACING,
        ))
    })
}

/// Returns live remaining cooldown status if the client limiter or HTTP 429 cooldown is active.
pub fn current_rate_limit_status() -> Option<ReccoBeatsStatus> {
    let mut lim = global_rate_limiter().write();
    match lim.active_block(Instant::now()) {
        Some(RateLimitBlock::Cooldown429 { retry_after_secs }) => {
            Some(ReccoBeatsStatus::cooldown_429(retry_after_secs))
        }
        Some(RateLimitBlock::ClientWindow { retry_after_secs }) => {
            Some(ReccoBeatsStatus::rate_limited(retry_after_secs))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Deserialize)]
struct SearchPage<T> {
    #[serde(default = "Vec::new")]
    content: Vec<T>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct ReccoArtistItem {
    id: String,
    name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReccoTrackItem {
    id: String,
    #[serde(alias = "title", alias = "name", default)]
    track_title: String,
    #[serde(default)]
    artists: Vec<ReccoArtistItem>,
}

/// In-memory cache entry: `Some(...)` for hits (also persisted to disk JSON),
/// `None` for session-local negative cache misses (never stored on 429 or rate-limit blocks).
type CacheMap = HashMap<String, Option<ReccoTrackMood>>;

fn http_client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .timeout(HTTP_TIMEOUT)
                .connect_timeout(Duration::from_millis(1500))
                .user_agent("LumaFlow/0.3 (Windows)")
                .build()
                .map_err(|e| format!("Failed building ReccoBeats HTTP client: {e}"))
        })
        .as_ref()
        .map_err(|e| e.clone())
}

fn cache_file_path() -> PathBuf {
    AppState::resolve_app_data_dir().join(CACHE_FILENAME)
}

fn memory_cache() -> &'static RwLock<CacheMap> {
    static CACHE: OnceLock<RwLock<CacheMap>> = OnceLock::new();
    CACHE.get_or_init(|| {
        let mut map: CacheMap = HashMap::new();
        let path = cache_file_path();
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(disk_entries) = serde_json::from_str::<HashMap<String, ReccoTrackMood>>(&raw) {
                let count = disk_entries.len();
                for (k, v) in disk_entries {
                    map.insert(k, Some(v));
                }
                debug!(
                    "Loaded {count} cached ReccoBeats track entries from {}",
                    path.display()
                );
            }
        }
        RwLock::new(map)
    })
}

fn persist_positive_cache(map: &CacheMap) {
    let path = cache_file_path();
    let positive: HashMap<&String, &ReccoTrackMood> = map
        .iter()
        .filter_map(|(k, v)| v.as_ref().map(|m| (k, m)))
        .take(MAX_DISK_CACHE_ENTRIES)
        .collect();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(&positive) {
        let _ = std::fs::write(&path, json);
    }
}

/// Normalizes cache key as `"{artist} - {title}"` trimmed and lowercased.
pub fn cache_key(artist: &str, title: &str) -> String {
    let norm = |s: &str| {
        s.trim()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    format!("{} - {}", norm(artist), norm(title))
}

/// Fast synchronous check against the local memory/disk cache (zero network I/O, bypasses debounce
/// and rate limiter completely).
pub fn lookup_cached(artist: &str, title: &str) -> Option<Option<ReccoTrackMood>> {
    let a = artist.trim();
    let t = title.trim();
    if a.is_empty() || t.is_empty() {
        return None;
    }
    let key = cache_key(a, t);
    memory_cache().read().get(&key).cloned()
}

/// Strips parenthetical/remaster/feat suffixes and punctuation for resilient track title matching.
fn normalize_match_text(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut cleaned = String::with_capacity(lower.len());
    let mut paren_depth = 0u32;
    for ch in lower.chars() {
        match ch {
            '(' | '[' => paren_depth = paren_depth.saturating_add(1),
            ')' | ']' => paren_depth = paren_depth.saturating_sub(1),
            _ if paren_depth == 0 => cleaned.push(ch),
            _ => {}
        }
    }
    let before_dash = cleaned.split(" - ").next().unwrap_or(&cleaned);
    let before_feat = before_dash
        .split(" feat.")
        .next()
        .unwrap_or(before_dash)
        .split(" ft.")
        .next()
        .unwrap_or(before_dash);

    before_feat
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Extracts the primary artist name from SMTC multi-artist strings (e.g. `"Artist A, Artist B"`).
fn extract_primary_artist(artist: &str) -> String {
    let trimmed = artist.trim();
    for sep in [", ", "; ", " & ", " feat. ", " ft. ", " x ", " / "] {
        if let Some(first) = trimmed.split(sep).next() {
            if !first.trim().is_empty() && first.len() < trimmed.len() {
                return first.trim().to_string();
            }
        }
    }
    trimmed.to_string()
}

fn score_track_match(item: &ReccoTrackItem, target_artist: &str, target_title: &str) -> u32 {
    let t_norm = normalize_match_text(target_title);
    let a_norm = normalize_match_text(&extract_primary_artist(target_artist));
    let item_title = normalize_match_text(&item.track_title);

    if t_norm.is_empty() || item_title.is_empty() {
        return 0;
    }

    let title_score = if item_title == t_norm {
        100
    } else if item_title.contains(&t_norm) || t_norm.contains(&item_title) {
        70
    } else {
        let t_words: Vec<&str> = t_norm.split_whitespace().collect();
        let matches = t_words
            .iter()
            .filter(|&&w| w.len() >= 2 && item_title.contains(w))
            .count();
        if matches == 0 {
            return 0;
        }
        ((matches * 55) / t_words.len().max(1)) as u32
    };

    if a_norm.is_empty() {
        return title_score;
    }

    let artist_score = item
        .artists
        .iter()
        .map(|ar| {
            let ar_norm = normalize_match_text(&ar.name);
            if ar_norm == a_norm {
                100
            } else if ar_norm.contains(&a_norm) || a_norm.contains(&ar_norm) {
                75
            } else {
                0
            }
        })
        .max()
        .unwrap_or(0);

    if artist_score == 0 {
        return 0;
    }
    title_score + artist_score
}

/// Maps Spotify/ReccoBeats audio features (`valence`, `energy`, `acousticness`, `mode`, `tempo`,
/// `danceability`, `loudness`) to LumaFlow's initial primary `MoodKind` for the track.
pub fn map_audio_features_to_mood(features: &ReccoAudioFeatures) -> MoodKind {
    let energy = features.energy.clamp(0.0, 1.0);
    let valence = features.valence.clamp(0.0, 1.0);
    let acousticness = features.acousticness.clamp(0.0, 1.0);
    let danceability = features.danceability.clamp(0.0, 1.0);
    let tempo = features.tempo.max(0.0);
    let is_minor = features.mode == Some(0);
    let is_major = features.mode == Some(1);
    let loudness = features.loudness.unwrap_or(-8.0);

    // 1. Calm / Chill: low energy, or acoustic / slow-tempo ballad
    if energy < 0.42 || (energy < 0.56 && (acousticness >= 0.55 || (tempo > 0.0 && tempo < 94.0))) {
        if is_minor && valence < 0.24 && acousticness < 0.40 && energy >= 0.28 {
            return MoodKind::Dark;
        }
        return MoodKind::Chill;
    }

    // 2. High Energy + Low Valence (especially minor) -> Dark / Wild / Aggressive
    if energy >= 0.60 && valence < 0.42 {
        if energy >= 0.78 && valence < 0.30 && (is_minor || loudness > -6.0) {
            if danceability >= 0.62 {
                return MoodKind::Wild;
            }
            return MoodKind::Aggressive;
        }
        if energy >= 0.72 && danceability >= 0.64 {
            return MoodKind::Wild;
        }
        return MoodKind::Dark;
    }

    // 3. High Energy + Higher Valence -> Energetic / Euphoric
    if energy >= 0.60 && valence >= 0.42 {
        if valence >= 0.74 && is_major && energy >= 0.65 {
            return MoodKind::Euphoric;
        }
        return MoodKind::Energetic;
    }

    // 4. Mid-Energy region (0.42..0.60)
    if valence < 0.36 && (is_minor || acousticness < 0.45) {
        MoodKind::Dark
    } else if valence >= 0.68 && is_major {
        MoodKind::Euphoric
    } else if valence >= 0.48 && (tempo == 0.0 || tempo >= 100.0) {
        MoodKind::Energetic
    } else {
        MoodKind::Chill
    }
}

enum HttpStepError {
    RateLimited { retry_after_secs: u64 },
    Cooldown429 { retry_after_secs: u64 },
    NotFoundOrFailed,
}

/// Acquires an outbound slot from the global rate limiter (sleeping briefly for sub-second spacing
/// between steps of the same track lookup, or aborting immediately on 1-minute quota / 429).
async fn acquire_outbound_slot() -> Result<(), HttpStepError> {
    loop {
        let res = {
            let mut lim = global_rate_limiter().write();
            lim.try_acquire(Instant::now())
        };
        match res {
            Ok(()) => return Ok(()),
            Err(RateLimitBlock::MinSpacing { wait }) => {
                tokio::time::sleep(wait).await;
            }
            Err(RateLimitBlock::ClientWindow { retry_after_secs }) => {
                warn!(
                    "ReccoBeats API: client rate limit reached ({MAX_REQUESTS_PER_MINUTE}/min) — fallback to local AI (retry in {retry_after_secs}s)"
                );
                return Err(HttpStepError::RateLimited { retry_after_secs });
            }
            Err(RateLimitBlock::Cooldown429 { retry_after_secs }) => {
                debug!(
                    "ReccoBeats API: HTTP 429 cooldown active — fallback to local AI (retry in {retry_after_secs}s)"
                );
                return Err(HttpStepError::Cooldown429 { retry_after_secs });
            }
        }
    }
}

/// Performs a single rate-limited GET request to ReccoBeats and handles HTTP 429 `Retry-After`.
async fn recco_get(
    client: &reqwest::Client,
    url: &str,
    query: &[(&str, &str)],
) -> Result<reqwest::Response, HttpStepError> {
    acquire_outbound_slot().await?;

    let mut req = client.get(url).header("Accept", "application/json");
    if !query.is_empty() {
        req = req.query(query);
    }

    match req.send().await {
        Ok(resp) if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS => {
            let retry_hdr = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok());
            let secs = global_rate_limiter()
                .write()
                .record_429(Instant::now(), retry_hdr);
            warn!(
                "ReccoBeats API returned HTTP 429 Too Many Requests — pausing API lookups for {secs}s (local AI fallback active)"
            );
            Err(HttpStepError::Cooldown429 {
                retry_after_secs: secs,
            })
        }
        Ok(resp) if resp.status().is_success() => Ok(resp),
        Ok(resp) => {
            debug!("ReccoBeats GET {url} returned HTTP {}", resp.status());
            Err(HttpStepError::NotFoundOrFailed)
        }
        Err(e) => {
            debug!("ReccoBeats GET {url} request failed: {e}");
            Err(HttpStepError::NotFoundOrFailed)
        }
    }
}

async fn search_track(
    client: &reqwest::Client,
    artist: &str,
    title: &str,
) -> Result<ReccoTrackItem, HttpStepError> {
    let primary_artist = extract_primary_artist(artist);
    let clean_title = title.trim();
    if clean_title.len() < 2 {
        return Err(HttpStepError::NotFoundOrFailed);
    }

    // Attempt 1: direct track search endpoint
    let track_search_url = format!("{RECCOBEATS_BASE_URL}/track/search");
    let query_text = if clean_title.len() >= 3 {
        clean_title.to_string()
    } else {
        format!("{primary_artist} {clean_title}")
    };

    match recco_get(
        client,
        &track_search_url,
        &[("searchText", query_text.as_str()), ("size", "15")],
    )
    .await
    {
        Ok(resp) => {
            if let Ok(page) = resp.json::<SearchPage<ReccoTrackItem>>().await {
                if let Some(best) = page
                    .content
                    .into_iter()
                    .map(|item| {
                        let s = score_track_match(&item, artist, title);
                        (s, item)
                    })
                    .filter(|(s, _)| *s >= 130)
                    .max_by_key(|(s, _)| *s)
                    .map(|(_, item)| item)
                {
                    return Ok(best);
                }
            }
        }
        Err(err @ (HttpStepError::RateLimited { .. } | HttpStepError::Cooldown429 { .. })) => {
            return Err(err);
        }
        Err(HttpStepError::NotFoundOrFailed) => {}
    }

    // Attempt 2: documented /v1/artist/search -> /v1/artist/{id}/track
    if primary_artist.len() < 2 {
        return Err(HttpStepError::NotFoundOrFailed);
    }

    let artist_search_url = format!("{RECCOBEATS_BASE_URL}/artist/search");
    let artist_resp = recco_get(
        client,
        &artist_search_url,
        &[("searchText", primary_artist.as_str()), ("size", "5")],
    )
    .await?;

    let artist_page = artist_resp
        .json::<SearchPage<ReccoArtistItem>>()
        .await
        .map_err(|_| HttpStepError::NotFoundOrFailed)?;

    let target_artist_norm = normalize_match_text(&primary_artist);
    let best_artist = artist_page
        .content
        .into_iter()
        .max_by_key(|a| {
            let n = normalize_match_text(&a.name);
            if n == target_artist_norm {
                100u32
            } else if n.contains(&target_artist_norm) || target_artist_norm.contains(&n) {
                70
            } else {
                10
            }
        })
        .ok_or(HttpStepError::NotFoundOrFailed)?;

    let artist_tracks_url = format!("{RECCOBEATS_BASE_URL}/artist/{}/track", best_artist.id);
    let tracks_resp =
        recco_get(client, &artist_tracks_url, &[("page", "0"), ("size", "50")]).await?;

    let tracks_page = tracks_resp
        .json::<SearchPage<ReccoTrackItem>>()
        .await
        .map_err(|_| HttpStepError::NotFoundOrFailed)?;

    tracks_page
        .content
        .into_iter()
        .map(|mut item| {
            if item.artists.is_empty() {
                item.artists.push(best_artist.clone());
            }
            let s = score_track_match(&item, artist, title);
            (s, item)
        })
        .filter(|(s, _)| *s >= 120)
        .max_by_key(|(s, _)| *s)
        .map(|(_, item)| item)
        .ok_or(HttpStepError::NotFoundOrFailed)
}

async fn fetch_audio_features(
    client: &reqwest::Client,
    track_id: &str,
) -> Result<ReccoAudioFeatures, HttpStepError> {
    let url = format!("{RECCOBEATS_BASE_URL}/track/{track_id}/audio-features");
    let resp = recco_get(client, &url, &[]).await?;
    resp.json::<ReccoAudioFeatures>().await.map_err(|e| {
        warn!("ReccoBeats audio-features JSON parse error for '{track_id}': {e}");
        HttpStepError::NotFoundOrFailed
    })
}

/// One-shot async track mood lookup returning full status (including `Cached`, `RateLimited`,
/// `Cooldown429`, or `Unavailable`) so the UI can show transparent fair-use notices while
/// automatically falling back to local `mood_classifier.onnx`.
pub async fn fetch_track_mood_with_status(artist: &str, title: &str) -> ReccoLookupOutcome {
    let artist_trimmed = artist.trim();
    let title_trimmed = title.trim();
    if title_trimmed.is_empty() || artist_trimmed.is_empty() {
        return ReccoLookupOutcome::Unavailable;
    }

    let key = cache_key(artist_trimmed, title_trimmed);

    // 1. Check local memory/disk cache first (always allowed, bypasses rate limiter)
    if let Some(cached) = memory_cache().read().get(&key).cloned() {
        if let Some(hit) = cached {
            info!(
                "ReccoBeats cache hit: '{} - {}' -> {:?} (valence={:.2}, energy={:.2}, tempo={:.1}, mode={})",
                hit.matched_artist,
                hit.matched_title,
                hit.mood,
                hit.features.valence,
                hit.features.energy,
                hit.features.tempo,
                hit.features
                    .mode
                    .map(|m| if m == 1 { "major" } else { "minor" })
                    .unwrap_or("unknown"),
            );
            return ReccoLookupOutcome::Cached(hit);
        }
        debug!("ReccoBeats negative cache hit for '{key}' -> using local ONNX/heuristic");
        return ReccoLookupOutcome::Unavailable;
    }

    // 2. Cache miss -> verify rate limiter / HTTP 429 cooldown before creating network load
    {
        let mut lim = global_rate_limiter().write();
        match lim.active_block(Instant::now()) {
            Some(RateLimitBlock::Cooldown429 { retry_after_secs }) => {
                return ReccoLookupOutcome::Cooldown429 { retry_after_secs };
            }
            Some(RateLimitBlock::ClientWindow { retry_after_secs }) => {
                return ReccoLookupOutcome::RateLimited { retry_after_secs };
            }
            _ => {}
        }
    }

    let client = match http_client() {
        Ok(c) => c,
        Err(e) => {
            warn!("{e}");
            return ReccoLookupOutcome::Unavailable;
        }
    };

    let matched = match search_track(client, artist_trimmed, title_trimmed).await {
        Ok(t) => t,
        Err(HttpStepError::RateLimited { retry_after_secs }) => {
            return ReccoLookupOutcome::RateLimited { retry_after_secs };
        }
        Err(HttpStepError::Cooldown429 { retry_after_secs }) => {
            return ReccoLookupOutcome::Cooldown429 { retry_after_secs };
        }
        Err(HttpStepError::NotFoundOrFailed) => {
            debug!("ReccoBeats: no matching track for '{artist_trimmed} - {title_trimmed}' -> fallback to local ONNX");
            memory_cache().write().insert(key, None);
            return ReccoLookupOutcome::Unavailable;
        }
    };

    let features = match fetch_audio_features(client, &matched.id).await {
        Ok(f) => f,
        Err(HttpStepError::RateLimited { retry_after_secs }) => {
            return ReccoLookupOutcome::RateLimited { retry_after_secs };
        }
        Err(HttpStepError::Cooldown429 { retry_after_secs }) => {
            return ReccoLookupOutcome::Cooldown429 { retry_after_secs };
        }
        Err(HttpStepError::NotFoundOrFailed) => {
            debug!(
                "ReccoBeats: audio features unavailable for '{}' ({}) -> fallback to local ONNX",
                matched.track_title, matched.id
            );
            memory_cache().write().insert(key, None);
            return ReccoLookupOutcome::Unavailable;
        }
    };

    let mood = map_audio_features_to_mood(&features);
    let matched_artist = matched
        .artists
        .first()
        .map(|a| a.name.clone())
        .unwrap_or_else(|| artist_trimmed.to_string());

    info!(
        "ReccoBeats matched: '{} - {}' (id={}) | valence={:.2}, energy={:.2}, acousticness={:.2}, tempo={:.1}, mode={} -> {:?}",
        matched_artist,
        matched.track_title,
        matched.id,
        features.valence,
        features.energy,
        features.acousticness,
        features.tempo,
        features
            .mode
            .map(|m| if m == 1 { "major(1)" } else { "minor(0)" })
            .unwrap_or("unknown"),
        mood
    );

    let result = ReccoTrackMood {
        track_id: matched.id,
        matched_title: matched.track_title,
        matched_artist,
        mood,
        features,
    };

    {
        let mut cache = memory_cache().write();
        cache.insert(key, Some(result.clone()));
        persist_positive_cache(&cache);
    }

    ReccoLookupOutcome::Ok(result)
}

/// Convenience wrapper returning `Option<ReccoTrackMood>`.
#[allow(dead_code)]
pub async fn fetch_track_mood(artist: &str, title: &str) -> Option<ReccoTrackMood> {
    fetch_track_mood_with_status(artist, title).await.into_parts().0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_normalizes_whitespace_and_case() {
        assert_eq!(
            cache_key("  Darude  ", "  Sandstorm  "),
            "darude - sandstorm"
        );
        assert_eq!(
            cache_key("Daft   Punk", "Get   Lucky"),
            "daft punk - get lucky"
        );
    }

    #[test]
    fn maps_high_energy_low_valence_minor_to_dark_wild_or_aggressive() {
        let aggressive = ReccoAudioFeatures {
            energy: 0.88,
            valence: 0.18,
            danceability: 0.42,
            acousticness: 0.04,
            tempo: 145.0,
            loudness: Some(-4.5),
            mode: Some(0),
            ..Default::default()
        };
        assert_eq!(map_audio_features_to_mood(&aggressive), MoodKind::Aggressive);

        let wild_club = ReccoAudioFeatures {
            energy: 0.86,
            valence: 0.24,
            danceability: 0.78,
            acousticness: 0.05,
            tempo: 132.0,
            loudness: Some(-5.2),
            mode: Some(0),
            ..Default::default()
        };
        assert_eq!(map_audio_features_to_mood(&wild_club), MoodKind::Wild);

        let dark_moody = ReccoAudioFeatures {
            energy: 0.66,
            valence: 0.28,
            danceability: 0.50,
            acousticness: 0.12,
            tempo: 118.0,
            loudness: Some(-7.5),
            mode: Some(0),
            ..Default::default()
        };
        assert_eq!(map_audio_features_to_mood(&dark_moody), MoodKind::Dark);
    }

    #[test]
    fn maps_high_energy_higher_valence_to_energetic_or_euphoric() {
        let energetic = ReccoAudioFeatures {
            energy: 0.82,
            valence: 0.60,
            danceability: 0.70,
            acousticness: 0.08,
            tempo: 126.0,
            mode: Some(1),
            ..Default::default()
        };
        assert_eq!(map_audio_features_to_mood(&energetic), MoodKind::Energetic);

        let euphoric = ReccoAudioFeatures {
            energy: 0.78,
            valence: 0.85,
            danceability: 0.74,
            acousticness: 0.10,
            tempo: 124.0,
            mode: Some(1),
            ..Default::default()
        };
        assert_eq!(map_audio_features_to_mood(&euphoric), MoodKind::Euphoric);
    }

    #[test]
    fn maps_low_energy_acoustic_or_slow_tempo_to_chill() {
        let acoustic_chill = ReccoAudioFeatures {
            energy: 0.34,
            valence: 0.48,
            danceability: 0.45,
            acousticness: 0.82,
            tempo: 82.0,
            mode: Some(1),
            ..Default::default()
        };
        assert_eq!(map_audio_features_to_mood(&acoustic_chill), MoodKind::Chill);

        let slow_mid_energy = ReccoAudioFeatures {
            energy: 0.48,
            valence: 0.42,
            danceability: 0.50,
            acousticness: 0.65,
            tempo: 78.0,
            mode: Some(1),
            ..Default::default()
        };
        assert_eq!(map_audio_features_to_mood(&slow_mid_energy), MoodKind::Chill);
    }

    #[test]
    fn track_matching_handles_remaster_and_feat_suffixes() {
        let item = ReccoTrackItem {
            id: "uuid-123".to_string(),
            track_title: "Sandstorm - Radio Edit".to_string(),
            artists: vec![ReccoArtistItem {
                id: "a1".to_string(),
                name: "Darude".to_string(),
            }],
        };
        assert!(score_track_match(&item, "Darude", "Sandstorm") >= 170);
        assert_eq!(score_track_match(&item, "Completely Other", "Sandstorm"), 0);
    }

    #[test]
    fn rate_limiter_blocks_after_per_minute_quota_and_recovers_after_window() {
        let mut lim = ReccoRateLimiter::new(
            12,
            Duration::from_secs(60),
            Duration::from_millis(450),
        );
        let t0 = Instant::now();

        // 12 requests spaced 1s apart succeed
        for i in 0..12 {
            let ts = t0 + Duration::from_secs(i);
            assert!(lim.try_acquire(ts).is_ok());
        }

        // 13th request at t0 + 12s MUST be rejected with retry_after_secs == 48s (60 - 12)
        let blocked = lim.try_acquire(t0 + Duration::from_secs(12));
        assert_eq!(
            blocked,
            Err(RateLimitBlock::ClientWindow {
                retry_after_secs: 48
            })
        );

        // Once the oldest request (at t0) ages out at t0 + 60s, a new slot opens!
        assert!(lim.try_acquire(t0 + Duration::from_secs(60)).is_ok());
    }

    #[test]
    fn rate_limiter_respects_http_429_retry_after_and_default_cooldown() {
        let mut lim = ReccoRateLimiter::new(
            12,
            Duration::from_secs(60),
            Duration::from_millis(450),
        );
        let t0 = Instant::now();

        // Simulated HTTP 429 with Retry-After: 45
        let secs = lim.record_429(t0, Some("45"));
        assert_eq!(secs, 45);
        assert_eq!(
            lim.try_acquire(t0 + Duration::from_secs(10)),
            Err(RateLimitBlock::Cooldown429 {
                retry_after_secs: 35
            })
        );
        // Unblocks cleanly after 45s
        assert!(lim.try_acquire(t0 + Duration::from_secs(45)).is_ok());

        // Simulated HTTP 429 with missing/unparseable Retry-After -> defaults to 60s
        let t1 = t0 + Duration::from_secs(50);
        let default_secs = lim.record_429(t1, None);
        assert_eq!(default_secs, DEFAULT_429_COOLDOWN_SECS);
        assert_eq!(
            lim.try_acquire(t1 + Duration::from_secs(20)),
            Err(RateLimitBlock::Cooldown429 {
                retry_after_secs: 40
            })
        );
        assert!(lim.try_acquire(t1 + Duration::from_secs(60)).is_ok());
    }

    #[test]
    fn rate_limiter_enforces_minimum_spacing_between_requests() {
        let mut lim = ReccoRateLimiter::new(
            12,
            Duration::from_secs(60),
            Duration::from_millis(500),
        );
        let t0 = Instant::now();
        assert!(lim.try_acquire(t0).is_ok());
        assert!(matches!(
            lim.try_acquire(t0 + Duration::from_millis(100)),
            Err(RateLimitBlock::MinSpacing { .. })
        ));
        assert!(lim.try_acquire(t0 + Duration::from_millis(500)).is_ok());
    }
}
