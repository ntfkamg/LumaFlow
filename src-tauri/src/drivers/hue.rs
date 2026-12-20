use crate::state::RgbColor;
use dtls::cipher_suite::CipherSuiteId;
use dtls::config::Config as DtlsConfig;
use dtls::conn::DTLSConn;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;
use webrtc_util::conn::Conn;

const HUE_DTLS_PORT: u16 = 2100;
const HUE_STREAM_PROTOCOL: &[u8; 9] = b"HueStream";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HuePairingResult {
    pub username: String,
    pub client_key: String,
    pub application_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HueEntertainmentArea {
    pub id: String,
    pub name: String,
    pub channel_count: u8,
    pub status: String,
}

fn build_hue_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(|e| format!("Failed creating Hue HTTPS client: {e}"))
}

/// Pairs LumaFlow with a Philips Hue Bridge after the user presses the physical Link button.
/// Requests `generateclientkey: true` required for DTLS/UDP Entertainment API v2 streaming.
pub async fn pair_hue_bridge(bridge_ip: &str) -> Result<HuePairingResult, String> {
    let ip = bridge_ip.trim();
    if ip.is_empty() {
        return Err("Bridge IP address is required".to_string());
    }
    let client = build_hue_http_client()?;
    let url = format!("https://{ip}/api");

    let body = serde_json::json!({
        "devicetype": "lumaflow#windows",
        "generateclientkey": true
    });

    let resp = client
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Cannot reach Hue Bridge at {ip}: {e}"))?;

    let payload: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid Hue Bridge pairing response: {e}"))?;

    let first = payload
        .as_array()
        .and_then(|arr| arr.first())
        .ok_or_else(|| "Unexpected empty response from Hue Bridge".to_string())?;

    if let Some(err) = first.get("error") {
        let err_type = err.get("type").and_then(|v| v.as_u64()).unwrap_or(0);
        let desc = err
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown Hue Bridge error");
        if err_type == 101 {
            return Err(
                "Stiskněte fyzické tlačítko na Philips Hue Bridge a klikněte na Spárovat znovu."
                    .to_string(),
            );
        }
        return Err(format!("Hue Bridge error ({err_type}): {desc}"));
    }

    let success = first
        .get("success")
        .ok_or_else(|| "Hue Bridge did not return pairing credentials".to_string())?;

    let username = success
        .get("username")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing `username` in Hue pairing response".to_string())?
        .to_string();

    let client_key = success
        .get("clientkey")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing `clientkey` in Hue pairing response".to_string())?
        .to_string();

    // Retrieve `hue-application-id` required as PSK identity in Hue Entertainment API v2
    let auth_resp = client
        .get(format!("https://{ip}/auth/v1"))
        .header("hue-application-key", &username)
        .send()
        .await
        .map_err(|e| format!("Failed querying hue-application-id: {e}"))?;

    let application_id = auth_resp
        .headers()
        .get("hue-application-id")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| username.clone());

    Ok(HuePairingResult {
        username,
        client_key,
        application_id,
    })
}

/// Fetches configured Hue Entertainment Areas via CLIP API v2.
pub async fn list_entertainment_areas(
    bridge_ip: &str,
    username: &str,
) -> Result<Vec<HueEntertainmentArea>, String> {
    let client = build_hue_http_client()?;
    let url = format!(
        "https://{}/clip/v2/resource/entertainment_configuration",
        bridge_ip.trim()
    );

    let resp = client
        .get(&url)
        .header("hue-application-key", username.trim())
        .send()
        .await
        .map_err(|e| format!("Failed to fetch Hue Entertainment Areas: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Hue Bridge rejected Entertainment Area query (HTTP {})",
            resp.status()
        ));
    }

    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Failed parsing Hue Entertainment Areas JSON: {e}"))?;

    let mut areas = Vec::new();
    if let Some(items) = json.get("data").and_then(|d| d.as_array()) {
        for item in items {
            let id = item
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let name = item
                .get("metadata")
                .and_then(|m| m.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("Entertainment Area")
                .to_string();
            let channel_count = item
                .get("channels")
                .and_then(|c| c.as_array())
                .map(|arr| arr.len().clamp(1, 20) as u8)
                .unwrap_or(1);
            let status = item
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("inactive")
                .to_string();

            if !id.is_empty() {
                areas.push(HueEntertainmentArea {
                    id,
                    name,
                    channel_count,
                    status,
                });
            }
        }
    }

    Ok(areas)
}

async fn set_entertainment_stream_active(
    bridge_ip: &str,
    username: &str,
    area_id: &str,
    active: bool,
) -> Result<(), String> {
    let client = build_hue_http_client()?;
    let url = format!(
        "https://{}/clip/v2/resource/entertainment_configuration/{}",
        bridge_ip.trim(),
        area_id.trim()
    );
    let action = if active { "start" } else { "stop" };
    let resp = client
        .put(&url)
        .header("hue-application-key", username.trim())
        .json(&serde_json::json!({ "action": action }))
        .send()
        .await
        .map_err(|e| format!("Failed to {action} Hue Entertainment stream: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let txt = resp.text().await.unwrap_or_default();
        return Err(format!("Hue stream {action} failed ({status}): {txt}"));
    }
    Ok(())
}

/// Real-time Philips Hue Entertainment API v2 streaming client over DTLS 1.2 PSK / UDP (port 2100).
pub struct HueEntertainmentDriver {
    dtls_conn: DTLSConn,
    bridge_ip: String,
    username: String,
    area_id: String,
    sequence: u8,
    frame_buf: Vec<u8>,
}

impl HueEntertainmentDriver {
    pub async fn connect(
        bridge_ip: &str,
        username: &str,
        client_key_hex: &str,
        application_id: &str,
        area_id: &str,
    ) -> Result<Self, String> {
        let ip = bridge_ip.trim();
        let user = username.trim();
        let area = area_id.trim();
        if ip.is_empty() || user.is_empty() || client_key_hex.trim().is_empty() || area.is_empty() {
            return Err(
                "Hue Entertainment requires Bridge IP, paired username, clientkey, and Entertainment Area ID"
                    .to_string(),
            );
        }

        let psk_bytes = hex::decode(client_key_hex.trim())
            .map_err(|e| format!("Invalid Hue clientkey hex: {e}"))?;

        // 1. Activate streaming mode on the Bridge for the target Entertainment Area
        set_entertainment_stream_active(ip, user, area, true).await?;

        // 2. Open connected UDP socket to port 2100 and perform DTLS 1.2 PSK handshake
        let udp = UdpSocket::bind("0.0.0.0:0")
            .await
            .map_err(|e| format!("Hue UDP bind failed: {e}"))?;
        udp.connect(format!("{ip}:{HUE_DTLS_PORT}"))
            .await
            .map_err(|e| format!("Hue UDP connect to {ip}:{HUE_DTLS_PORT} failed: {e}"))?;

        let identity_str = if !application_id.trim().is_empty() {
            application_id.trim().to_string()
        } else {
            user.to_string()
        };

        let psk_for_cb = psk_bytes.clone();
        let dtls_cfg = DtlsConfig {
            psk: Some(Arc::new(move |_hint: &[u8]| Ok(psk_for_cb.clone()))),
            psk_identity_hint: Some(identity_str.into_bytes()),
            cipher_suites: vec![CipherSuiteId::Tls_Psk_With_Aes_128_Gcm_Sha256],
            insecure_skip_verify: true,
            ..Default::default()
        };

        let conn_arc: Arc<dyn Conn + Send + Sync> = Arc::new(udp);
        let dtls_conn = tokio::time::timeout(
            Duration::from_secs(8),
            DTLSConn::new(conn_arc, dtls_cfg, true, None),
        )
        .await
        .map_err(|_| "Hue DTLS handshake timed out (check Bridge reachability & credentials)".to_string())?
        .map_err(|e| format!("Hue DTLS handshake failed: {e}"))?;

        Ok(Self {
            dtls_conn,
            bridge_ip: ip.to_string(),
            username: user.to_string(),
            area_id: area.to_string(),
            sequence: 0,
            frame_buf: Vec::with_capacity(52 + 20 * 7),
        })
    }

    /// Encodes and transmits a HueStream v2.0 binary packet (16-bit RGB) over DTLS/UDP port 2100.
    pub async fn send_channels(&mut self, channels: &[RgbColor]) -> Result<(), String> {
        let count = channels.len().min(20);
        self.frame_buf.clear();

        // 52-byte HueStream v2.0 header
        self.frame_buf.extend_from_slice(HUE_STREAM_PROTOCOL); // 9 bytes
        self.frame_buf.extend_from_slice(&[0x02, 0x00]); // Protocol v2.0
        self.frame_buf.push(self.sequence); // Sequence number
        self.frame_buf.extend_from_slice(&[0x00, 0x00]); // Reserved
        self.frame_buf.push(0x00); // Color space: 0x00 = RGB
        self.frame_buf.push(0x00); // Reserved

        // 36-byte Entertainment Area UUID (ASCII)
        let mut area_bytes = [b' '; 36];
        let src = self.area_id.as_bytes();
        let copy_len = src.len().min(36);
        area_bytes[..copy_len].copy_from_slice(&src[..copy_len]);
        self.frame_buf.extend_from_slice(&area_bytes);

        // 7 bytes per entertainment channel: [channel_id: u8, r: u16be, g: u16be, b: u16be]
        for (ch_id, color) in channels.iter().take(count).enumerate() {
            let (r16, g16, b16) = encode_hue_v2_rgb(*color);
            self.frame_buf.push(ch_id as u8);
            self.frame_buf.extend_from_slice(&r16.to_be_bytes());
            self.frame_buf.extend_from_slice(&g16.to_be_bytes());
            self.frame_buf.extend_from_slice(&b16.to_be_bytes());
        }

        self.sequence = self.sequence.wrapping_add(1);

        self.dtls_conn
            .send(&self.frame_buf)
            .await
            .map_err(|e| format!("Hue DTLS frame send failed: {e}"))?;
        Ok(())
    }

    pub async fn stop(&mut self) {
        let _ = self.dtls_conn.close().await;
        let _ = set_entertainment_stream_active(&self.bridge_ip, &self.username, &self.area_id, false)
            .await;
    }
}

/// Converts 8-bit RGB to 16-bit HueStream v2.0 RGB while preserving exact hue ratios
/// and applying a gentle luminance lift so Hue bulbs effortlessly hit 85–100% brightness
/// during medium-to-loud passages instead of looking dimmed by Hue's internal curve.
fn encode_hue_v2_rgb(color: RgbColor) -> (u16, u16, u16) {
    let max_c = color.r.max(color.g).max(color.b) as f32 / 255.0;
    if max_c <= 0.004 {
        return (0, 0, 0);
    }
    let target_max = max_c.powf(0.80).clamp(0.0, 1.0);
    let scale = target_max / max_c;
    let r = ((color.r as f32 / 255.0) * scale * 65535.0)
        .round()
        .clamp(0.0, 65535.0) as u16;
    let g = ((color.g as f32 / 255.0) * scale * 65535.0)
        .round()
        .clamp(0.0, 65535.0) as u16;
    let b = ((color.b as f32 / 255.0) * scale * 65535.0)
        .round()
        .clamp(0.0, 65535.0) as u16;
    (r, g, b)
}
