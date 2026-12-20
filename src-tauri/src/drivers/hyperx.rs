use crate::state::RgbColor;
use hidapi::{DeviceInfo, HidApi, HidDevice};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use tracing::info;

/// HP Inc. (current HyperX owner) & legacy Kingston Technology USB Vendor IDs.
pub const VID_HP: u16 = 0x03F0;
pub const VID_KINGSTON: u16 = 0x0951;

const REPORT_LEN: usize = 65; // 1 byte Report ID (0x00) + 64 bytes HID payload
const COLOR_PACKET_COUNT: usize = 9;
const LEDS_PER_PACKET: usize = 16; // 16 * 4 bytes ([0x81, R, G, B]) = 64 bytes
const TOTAL_LED_SLOTS: usize = COLOR_PACKET_COUNT * LEDS_PER_PACKET; // 144 LED slots

/// Known HyperX Alloy Origins family USB Product IDs -> (Display Name, Horizontal Key Columns).
const KNOWN_MODELS: &[(u16, u16, &str, u16)] = &[
    // HP Inc. (0x03F0)
    (VID_HP, 0x0591, "HyperX Alloy Origins", 22),
    (VID_HP, 0x0B91, "HyperX Alloy Origins", 22),
    (VID_HP, 0x098F, "HyperX Alloy Origins Core", 18),
    (VID_HP, 0x0790, "HyperX Alloy Origins Core", 18),
    (VID_HP, 0x0C8E, "HyperX Alloy Origins 60", 15),
    (VID_HP, 0x038F, "HyperX Alloy Origins 65", 16),
    // Legacy Kingston Technology (0x0951)
    (VID_KINGSTON, 0x16E5, "HyperX Alloy Origins (Kingston)", 22),
    (VID_KINGSTON, 0x16E6, "HyperX Alloy Origins Core (Kingston)", 18),
    (VID_KINGSTON, 0x171F, "HyperX Alloy Origins 60 (Kingston)", 15),
    (VID_KINGSTON, 0x172A, "HyperX Alloy Origins 65 (Kingston)", 16),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HyperXDetectionInfo {
    pub connected: bool,
    pub product_name: Option<String>,
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    pub interface_number: Option<i32>,
    pub key_columns: u16,
}

impl Default for HyperXDetectionInfo {
    fn default() -> Self {
        Self {
            connected: false,
            product_name: None,
            vendor_id: None,
            product_id: None,
            interface_number: None,
            key_columns: 22,
        }
    }
}

/// Global registry of active HyperX HID slots so `release()` can be invoked synchronously
/// and instantaneously on device disable, Master Sync OFF, or `tauri::RunEvent::Exit`.
type HandleSlot = Arc<Mutex<Option<HyperXDriver>>>;

fn active_registry() -> &'static Mutex<HashMap<String, HandleSlot>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, HandleSlot>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn register_hyperx_slot(device_id: &str) -> HandleSlot {
    let mut reg = active_registry().lock();
    reg.entry(device_id.to_string())
        .or_insert_with(|| Arc::new(Mutex::new(None)))
        .clone()
}

/// Immediately restores onboard RGB mode and closes the USB HID handle for one HyperX device.
pub fn release_hyperx_device(device_id: &str) {
    let slot = {
        let reg = active_registry().lock();
        reg.get(device_id).cloned()
    };
    if let Some(slot) = slot {
        if let Some(mut drv) = slot.lock().take() {
            drv.release();
        }
    }
}

/// Immediately releases ALL open HyperX USB HID handles (called on Master Sync OFF & App Exit).
pub fn release_all_hyperx_devices() {
    let slots: Vec<HandleSlot> = {
        let reg = active_registry().lock();
        reg.values().cloned().collect()
    };
    for slot in slots {
        if let Some(mut drv) = slot.lock().take() {
            drv.release();
        }
    }
}

pub fn unregister_hyperx_slot(device_id: &str) {
    release_hyperx_device(device_id);
    active_registry().lock().remove(device_id);
}

fn lookup_known_model(vid: u16, pid: u16, product_str: Option<&str>) -> Option<(String, u16)> {
    if let Some((_, _, name, cols)) = KNOWN_MODELS
        .iter()
        .find(|&&(v, p, _, _)| v == vid && p == pid)
    {
        return Some(((*name).to_string(), *cols));
    }

    // Fallback match for newer HP / Kingston revisions exposing "Alloy Origins" in product string
    if vid == VID_HP || vid == VID_KINGSTON {
        if let Some(pstr) = product_str {
            let low = pstr.to_lowercase();
            if low.contains("alloy origins") {
                let cols = if low.contains("60") {
                    15
                } else if low.contains("65") {
                    16
                } else if low.contains("core") || low.contains("tkl") {
                    18
                } else {
                    22
                };
                return Some((pstr.to_string(), cols));
            }
        }
    }
    None
}

/// Scores HID interfaces so we strictly select the vendor-defined RGB control interface
/// (never standard typing keyboard usage_page 0x0001 or media keys 0x000C).
fn score_vendor_led_interface(info: &DeviceInfo) -> Option<u32> {
    let usage_page = info.usage_page();
    let iface = info.interface_number();

    // Must be a vendor-defined HID usage page (0xFF00..=0xFFFF) or explicitly interface 3
    if usage_page < 0xFF00 && iface != 3 {
        return None;
    }

    let mut score = 10u32;
    if usage_page == 0xFF90 {
        score += 50; // Primary HyperX NGENUITY RGB control usage page
    } else if usage_page == 0xFF00 || usage_page == 0xFF13 {
        score += 30;
    }
    if iface == 3 {
        score += 40; // Standard Alloy Origins RGB interface index
    } else if iface == 2 {
        score += 15;
    }
    Some(score)
}

fn find_best_hyperx_interface(api: &HidApi) -> Option<(&DeviceInfo, String, u16)> {
    let mut best: Option<(u32, &DeviceInfo, String, u16)> = None;

    for dev in api.device_list() {
        let vid = dev.vendor_id();
        if vid != VID_HP && vid != VID_KINGSTON {
            continue;
        }
        let pid = dev.product_id();
        let Some((name, cols)) = lookup_known_model(vid, pid, dev.product_string()) else {
            continue;
        };
        let Some(score) = score_vendor_led_interface(dev) else {
            continue;
        };

        let replace = match &best {
            None => true,
            Some((best_score, _, _, _)) => score > *best_score,
        };
        if replace {
            best = Some((score, dev, name, cols));
        }
    }

    best.map(|(_, dev, name, cols)| (dev, name, cols))
}

/// Non-invasively checks whether a HyperX Alloy Origins keyboard is currently connected via USB HID.
/// Does NOT open or hold any HID handle (100% safe alongside HyperX NGENUITY).
pub fn detect_hyperx_keyboard() -> HyperXDetectionInfo {
    let Ok(api) = HidApi::new() else {
        return HyperXDetectionInfo::default();
    };
    let Some((dev, name, cols)) = find_best_hyperx_interface(&api) else {
        return HyperXDetectionInfo::default();
    };

    HyperXDetectionInfo {
        connected: true,
        product_name: Some(name),
        vendor_id: Some(dev.vendor_id()),
        product_id: Some(dev.product_id()),
        interface_number: Some(dev.interface_number()),
        key_columns: cols,
    }
}

/// Native USB HID driver for HyperX Alloy Origins keyboards.
/// Guarantees immediate onboard RGB restoration and USB HID handle closure on `release()` or `Drop`.
pub struct HyperXDriver {
    device: Option<HidDevice>,
    use_feature_reports: bool,
    pub product_name: String,
    pub key_columns: u16,
    report_buf: [u8; REPORT_LEN],
}

impl HyperXDriver {
    /// Opens the HyperX Alloy Origins vendor-defined USB HID interface and switches it into
    /// direct real-time RGB control mode.
    pub fn connect() -> Result<Self, String> {
        let api = HidApi::new().map_err(|e| format!("Chyba inicializace USB HID API: {e}"))?;
        let Some((dev_info, product_name, key_columns)) = find_best_hyperx_interface(&api) else {
            return Err("HyperX Alloy Origins nebyla nalezena na USB HID.".to_string());
        };

        let vid = dev_info.vendor_id();
        let pid = dev_info.product_id();
        let iface = dev_info.interface_number();
        let path = dev_info.path().to_owned();

        let hid_device = api.open_path(&path).map_err(|e| {
            format!(
                "Nelze otevřít USB HID rozhraní {product_name} (VID 0x{vid:04X}, PID 0x{pid:04X}): {e}"
            )
        })?;

        let mut driver = Self {
            device: Some(hid_device),
            use_feature_reports: true,
            product_name: product_name.clone(),
            key_columns,
            report_buf: [0u8; REPORT_LEN],
        };

        // Enter Direct Software RGB Mode: [0x00, 0x04, 0xF2, 0, 0, 0, 0, 0, 0, 0x01, ...]
        let mut init_pkt = [0u8; REPORT_LEN];
        init_pkt[1] = 0x04;
        init_pkt[2] = 0xF2;
        init_pkt[9] = 0x01;

        if let Err(feat_err) = driver.send_report_auto(&init_pkt) {
            // Clean up handle immediately if initialization fails
            driver.device = None;
            return Err(format!("Nepodařilo se přepnout klávesnici do Direct RGB režimu: {feat_err}"));
        }

        info!(
            "HyperX USB HID connected: '{product_name}' (0x{vid:04X}:0x{pid:04X}, iface {iface}, {key_columns} cols)"
        );
        Ok(driver)
    }

    fn send_report_auto(&mut self, packet: &[u8; REPORT_LEN]) -> Result<(), String> {
        let Some(dev) = self.device.as_ref() else {
            return Err("HID handle není otevřen".to_string());
        };

        if self.use_feature_reports {
            match dev.send_feature_report(packet) {
                Ok(()) => return Ok(()),
                Err(_) => {
                    // Some HP Alloy Origins firmware revisions accept standard interrupt OUT writes
                    if dev.write(packet).is_ok() {
                        self.use_feature_reports = false;
                        return Ok(());
                    }
                    return Err("Zápis USB HID paketu selhal (zařízení odpojeno nebo blokováno)".to_string());
                }
            }
        }

        dev.write(packet)
            .map(|_| ())
            .map_err(|e| format!("USB HID write chyba: {e}"))
    }

    /// Transmits a full RGB frame (mapped smoothly across horizontal keyboard columns) at up to 60 FPS.
    /// On USB disconnect or write failure, immediately drops the dead handle without panicking.
    pub fn send_frame(&mut self, column_colors: &[RgbColor]) -> Result<(), String> {
        if self.device.is_none() || column_colors.is_empty() {
            return Err("HyperX HID zařízení není připojeno".to_string());
        }

        // 1. Frame Header Packet: prepare keyboard for 9 sequential 64-byte RGB payload packets
        self.report_buf.fill(0);
        self.report_buf[1] = 0x04;
        self.report_buf[2] = 0xF2;
        self.report_buf[9] = COLOR_PACKET_COUNT as u8;
        let header = self.report_buf;
        if let Err(err) = self.send_report_auto(&header) {
            self.device = None;
            return Err(err);
        }

        // 2. Send 9 sequential RGB payload packets covering all 144 LED slots ([0x81, R, G, B] per LED)
        let cols = (self.key_columns as usize).max(1);
        let src_len = column_colors.len();

        for pkt_idx in 0..COLOR_PACKET_COUNT {
            self.report_buf.fill(0);
            self.report_buf[0] = 0x00; // Report ID

            for local_led in 0..LEDS_PER_PACKET {
                let led_slot = pkt_idx * LEDS_PER_PACKET + local_led;
                if led_slot >= TOTAL_LED_SLOTS {
                    break;
                }
                // Map matrix slot to horizontal keyboard column for cohesive left-to-right & center-out visuals
                let col = led_slot % cols;
                let color_idx = if cols <= 1 {
                    0
                } else {
                    (col * (src_len - 1)) / (cols - 1)
                };
                let c = column_colors[color_idx.min(src_len - 1)];

                let offset = 1 + local_led * 4;
                self.report_buf[offset] = 0x81; // Direct LED enable flag
                self.report_buf[offset + 1] = c.r;
                self.report_buf[offset + 2] = c.g;
                self.report_buf[offset + 3] = c.b;
            }

            let pkt = self.report_buf;
            if let Err(err) = self.send_report_auto(&pkt) {
                self.device = None;
                return Err(err);
            }
        }

        Ok(())
    }

    /// Stops direct RGB streaming, sends the Restore Onboard Profile command to the keyboard,
    /// and IMMEDIATELY closes (`Drop`) the USB HID handle so HyperX NGENUITY has zero conflict.
    pub fn release(&mut self) {
        if let Some(dev) = self.device.take() {
            let mut restore_pkt = [0u8; REPORT_LEN];
            restore_pkt[1] = 0x04;
            restore_pkt[2] = 0xF2;
            restore_pkt[9] = 0x00; // 0x00 = return control to onboard lighting profile

            if self.use_feature_reports {
                let _ = dev.send_feature_report(&restore_pkt);
            } else {
                let _ = dev.write(&restore_pkt);
            }

            drop(dev);
            info!(
                "HyperX USB HID released and restored to onboard lighting: '{}'",
                self.product_name
            );
        }
    }
}

impl Drop for HyperXDriver {
    fn drop(&mut self) {
        self.release();
    }
}
