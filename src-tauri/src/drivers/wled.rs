use crate::state::RgbColor;
use std::net::SocketAddr;
use tokio::net::UdpSocket;

const DDP_HEADER_LEN: usize = 10;
const DDP_MAX_LEDS_PER_PACKET: usize = 480; // 480 * 3 = 1440 bytes payload (< MTU)
const DDP_FLAG_VER1: u8 = 0x40;
const DDP_FLAG_PUSH: u8 = 0x01;
const DDP_TYPE_RGB_8BIT: u8 = 0x01;
const DDP_ID_DEFAULT: u8 = 0x01;

/// Stateless, zero-blocking UDP client implementing the Distributed Display Protocol (DDP)
/// for WLED / Gledopto ESP32/ESP8266 controllers (default port 4048) at up to 60 FPS.
pub struct WledDdpDriver {
    socket: UdpSocket,
    target: SocketAddr,
    sequence: u8,
    packet_buf: Vec<u8>,
}

impl WledDdpDriver {
    pub async fn connect(ip: &str, port: u16) -> Result<Self, String> {
        let addr_str = format!("{ip}:{port}");
        let target: SocketAddr = addr_str
            .parse()
            .map_err(|e| format!("Invalid WLED target '{addr_str}': {e}"))?;

        let socket = UdpSocket::bind("0.0.0.0:0")
            .await
            .map_err(|e| format!("Failed binding UDP socket for WLED DDP: {e}"))?;

        Ok(Self {
            socket,
            target,
            sequence: 1,
            packet_buf: vec![0u8; DDP_HEADER_LEN + DDP_MAX_LEDS_PER_PACKET * 3],
        })
    }

    /// Sends an entire RGB pixel array using one or more DDP UDP datagrams.
    pub async fn send_frame(&mut self, pixels: &[RgbColor]) -> Result<u64, String> {
        if pixels.is_empty() {
            return Ok(0);
        }

        let total_chunks = pixels.len().div_ceil(DDP_MAX_LEDS_PER_PACKET);
        let mut packets_sent = 0u64;

        for (chunk_idx, chunk) in pixels.chunks(DDP_MAX_LEDS_PER_PACKET).enumerate() {
            let is_last = chunk_idx + 1 == total_chunks;
            let byte_offset = (chunk_idx * DDP_MAX_LEDS_PER_PACKET * 3) as u32;
            let payload_len = (chunk.len() * 3) as u16;

            self.packet_buf[0] = if is_last {
                DDP_FLAG_VER1 | DDP_FLAG_PUSH
            } else {
                DDP_FLAG_VER1
            };
            self.packet_buf[1] = self.sequence & 0x0F;
            self.packet_buf[2] = DDP_TYPE_RGB_8BIT;
            self.packet_buf[3] = DDP_ID_DEFAULT;
            self.packet_buf[4..8].copy_from_slice(&byte_offset.to_be_bytes());
            self.packet_buf[8..10].copy_from_slice(&payload_len.to_be_bytes());

            let mut cursor = DDP_HEADER_LEN;
            for px in chunk {
                self.packet_buf[cursor] = px.r;
                self.packet_buf[cursor + 1] = px.g;
                self.packet_buf[cursor + 2] = px.b;
                cursor += 3;
            }

            self.socket
                .send_to(&self.packet_buf[..cursor], self.target)
                .await
                .map_err(|e| format!("WLED DDP send error ({}): {e}", self.target))?;

            packets_sent += 1;
        }

        // Sequence numbers 1..=15 per DDP spec (0 disables sequencing)
        self.sequence = if self.sequence >= 15 { 1 } else { self.sequence + 1 };
        Ok(packets_sent)
    }
}
