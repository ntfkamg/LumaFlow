use crate::state::RgbColor;
use futures_util::{SinkExt, StreamExt};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};

/// Hard floor to protect Zigbee coordinators/meshes from command flooding.
const ZIGBEE_MIN_INTERVAL_MS: u64 = 1500;

fn build_ha_ws_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Home Assistant URL is required".to_string());
    }
    let ws_base = if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if trimmed.starts_with("ws://") || trimmed.starts_with("wss://") {
        trimmed.to_string()
    } else {
        format!("ws://{trimmed}")
    };

    if ws_base.ends_with("/api/websocket") {
        Ok(ws_base)
    } else {
        Ok(format!("{ws_base}/api/websocket"))
    }
}

/// Home Assistant WebSocket driver for Aqara Zigbee bulbs with mandatory
/// rate-limiting (>= 1.5s) and color-delta debouncing.
pub struct AqaraHaDriver {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    entity_id: String,
    min_interval: Duration,
    transition_secs: f32,
    msg_id: u64,
    last_sent_at: Option<Instant>,
    last_sent_color: Option<RgbColor>,
    last_sent_brightness: Option<u8>,
}

impl AqaraHaDriver {
    pub async fn connect(
        ha_url: &str,
        access_token: &str,
        entity_id: &str,
        min_interval_ms: u64,
        transition_secs: f32,
    ) -> Result<Self, String> {
        let token = access_token.trim();
        let entity = entity_id.trim();
        if token.is_empty() || entity.is_empty() {
            return Err("Home Assistant access_token and entity_id are required".to_string());
        }

        let ws_url = build_ha_ws_url(ha_url)?;
        let (mut ws, _resp) = tokio::time::timeout(Duration::from_secs(7), connect_async(&ws_url))
            .await
            .map_err(|_| format!("Timed out connecting to Home Assistant at {ws_url}"))?
            .map_err(|e| format!("Home Assistant WebSocket connect failed: {e}"))?;

        // 1. Expect `auth_required`
        let first_msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .map_err(|_| "Timed out waiting for HA auth_required".to_string())?
            .ok_or_else(|| "HA WebSocket closed before auth handshake".to_string())?
            .map_err(|e| format!("HA WebSocket read error: {e}"))?;

        if let Message::Text(txt) = first_msg {
            let v: serde_json::Value = serde_json::from_str(&txt).unwrap_or_default();
            if v.get("type").and_then(|t| t.as_str()) != Some("auth_required") {
                return Err(format!("Unexpected HA handshake message: {txt}"));
            }
        }

        // 2. Send long-lived access token
        let auth_payload = serde_json::json!({
            "type": "auth",
            "access_token": token
        });
        ws.send(Message::Text(auth_payload.to_string().into()))
            .await
            .map_err(|e| format!("Failed sending HA auth message: {e}"))?;

        // 3. Expect `auth_ok`
        let auth_reply = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .map_err(|_| "Timed out waiting for HA auth response".to_string())?
            .ok_or_else(|| "HA WebSocket closed during auth".to_string())?
            .map_err(|e| format!("HA WebSocket auth read error: {e}"))?;

        match auth_reply {
            Message::Text(txt) => {
                let v: serde_json::Value = serde_json::from_str(&txt).unwrap_or_default();
                match v.get("type").and_then(|t| t.as_str()) {
                    Some("auth_ok") => {}
                    Some("auth_invalid") => {
                        let msg = v
                            .get("message")
                            .and_then(|m| m.as_str())
                            .unwrap_or("Invalid Home Assistant access token");
                        return Err(format!("HA auth rejected: {msg}"));
                    }
                    other => {
                        return Err(format!("Unexpected HA auth response: {other:?}"));
                    }
                }
            }
            _ => return Err("Unexpected non-text HA auth reply".to_string()),
        }

        Ok(Self {
            ws,
            entity_id: entity.to_string(),
            min_interval: Duration::from_millis(min_interval_ms.max(ZIGBEE_MIN_INTERVAL_MS)),
            transition_secs: transition_secs.clamp(0.4, 5.0),
            msg_id: 1,
            last_sent_at: None,
            last_sent_color: None,
            last_sent_brightness: None,
        })
    }

    /// Sends a smooth ambient color update if and only if the Zigbee rate-limit window
    /// (>= 1.5s) has elapsed and the color/brightness delta is visually meaningful.
    /// Returns `Ok(true)` when a command was dispatched, `Ok(false)` when rate-limited/debounced.
    pub async fn maybe_send_color(
        &mut self,
        color: RgbColor,
        brightness_01: f32,
    ) -> Result<bool, String> {
        let now = Instant::now();
        if let Some(last_time) = self.last_sent_at {
            if now.duration_since(last_time) < self.min_interval {
                return Ok(false);
            }
        }

        let brightness_u8 = (brightness_01.clamp(0.02, 1.0) * 255.0).round() as u8;

        // Debounce small shifts to preserve Zigbee coordinator headroom
        if let (Some(prev_c), Some(prev_b)) = (self.last_sent_color, self.last_sent_brightness) {
            let color_dist_sq = prev_c.distance_sq(color);
            let bri_diff = (prev_b as i16 - brightness_u8 as i16).abs();
            if color_dist_sq < 12 * 12 && bri_diff < 8 {
                return Ok(false);
            }
        }

        let id = self.msg_id;
        self.msg_id += 1;

        let payload = serde_json::json!({
            "id": id,
            "type": "call_service",
            "domain": "light",
            "service": "turn_on",
            "service_data": {
                "entity_id": self.entity_id,
                "rgb_color": [color.r, color.g, color.b],
                "brightness": brightness_u8,
                "transition": self.transition_secs
            }
        });

        self.ws
            .send(Message::Text(payload.to_string().into()))
            .await
            .map_err(|e| format!("HA WebSocket send error: {e}"))?;

        // Drain any immediate response / ping frame without blocking the loop
        while let Ok(Some(msg)) = tokio::time::timeout(Duration::from_millis(5), self.ws.next()).await
        {
            if let Ok(Message::Ping(data)) = msg {
                let _ = self.ws.send(Message::Pong(data)).await;
            }
        }

        self.last_sent_at = Some(now);
        self.last_sent_color = Some(color);
        self.last_sent_brightness = Some(brightness_u8);
        Ok(true)
    }

    pub async fn close(&mut self) {
        let _ = self.ws.close(None).await;
    }
}

/// Verifies connectivity and authentication against a Home Assistant WebSocket endpoint.
pub async fn test_ha_connection(
    ha_url: &str,
    access_token: &str,
    entity_id: &str,
) -> Result<String, String> {
    let mut driver = AqaraHaDriver::connect(ha_url, access_token, entity_id, 1800, 1.5).await?;
    driver.close().await;
    Ok(format!(
        "Home Assistant WebSocket ověřen pro entitu {}",
        entity_id.trim()
    ))
}
