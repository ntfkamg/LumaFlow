use crate::state::RgbColor;
use hidapi::{DeviceInfo, HidApi, HidDevice};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::CString;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tracing::info;

/// Known USB Vendor IDs used by Trust Gaming GXT 160 Ture / Trust OEM mouse controllers.
pub const VID_TRUST: u16 = 0x145F;
pub const VID_HOLTEK: u16 = 0x04D9;
pub const VID_MAXXTER: u16 = 0x18F8;
pub const VID_SINOWEALTH: u16 = 0x258A;

/// Hard safety limits to protect the mouse's internal flash/EEPROM and prevent cursor stutter.
pub const MIN_SAFE_FPS: u8 = 1;
pub const MAX_SAFE_FPS: u8 = 15;
pub const DEFAULT_SAFE_FPS: u8 = 10;
const MIN_WRITE_INTERVAL_MS: u64 = 67; // Hard floor (~15 FPS max, never 60 FPS)
const COLOR_DELTA_THRESHOLD: u8 = 4; // Ignore negligible RGB noise (0..3/255)

/// Captured Step 1: 8-byte HID Feature Report (`SET_REPORT`) unlocking/preparing RGB update.
const FEATURE_CMD_DATA: [u8; 8] = [0x27, 0x2D, 0x0D, 0x00, 0x60, 0x65, 0x96, 0x36];
/// Captured Step 2: 32-byte `URB_INTERRUPT out` payload length (endpoint 0x04).
const INTERRUPT_OUT_LEN: usize = 32;

/// Known Trust GXT 160 Ture VID/PID pairs (with product-string fallback for other revisions).
const KNOWN_MODELS: &[(u16, u16, &str)] = &[
    (VID_TRUST, 0x0264, "Trust GXT 160 Ture"),
    (VID_TRUST, 0x0265, "Trust GXT 160 Ture"),
    (VID_TRUST, 0x0212, "Trust GXT 160 Ture"),
    (VID_TRUST, 0x0221, "Trust GXT 160 Ture"),
    (VID_TRUST, 0x02C9, "Trust GXT 160 Ture"),
    (VID_HOLTEK, 0xA09F, "Trust GXT 160 Ture"),
    (VID_HOLTEK, 0xFC38, "Trust GXT 160 Ture"),
    (VID_MAXXTER, 0x0F99, "Trust GXT 160 Ture"),
    (VID_MAXXTER, 0x1286, "Trust GXT 160 Ture"),
    (VID_SINOWEALTH, 0x1007, "Trust GXT 160 Ture"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustGxt160DetectionInfo {
    pub connected: bool,
    pub product_name: Option<String>,
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    pub interface_number: Option<i32>,
    pub usage_page: Option<u16>,
}

impl Default for TrustGxt160DetectionInfo {
    fn default() -> Self {
        Self {
            connected: false,
            product_name: None,
            vendor_id: None,
            product_id: None,
            interface_number: None,
            usage_page: None,
        }
    }
}

/// Global registry of active Trust GXT 160 HID slots so `release()` can be invoked synchronously
/// and instantaneously on device disable, Master Sync OFF, device deletion, or `RunEvent::Exit`.
type HandleSlot = Arc<Mutex<Option<TrustGxt160Driver>>>;

fn active_registry() -> &'static Mutex<HashMap<String, HandleSlot>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, HandleSlot>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn register_trust_gxt160_slot(device_id: &str) -> HandleSlot {
    let mut reg = active_registry().lock();
    reg.entry(device_id.to_string())
        .or_insert_with(|| Arc::new(Mutex::new(None)))
        .clone()
}

/// Immediately closes all open USB HID handles for one Trust GXT 160 device.
pub fn release_trust_gxt160_device(device_id: &str) {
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

/// Immediately releases ALL open Trust GXT 160 USB HID handles (Master Sync OFF & App Exit).
pub fn release_all_trust_gxt160_devices() {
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

pub fn unregister_trust_gxt160_slot(device_id: &str) {
    release_trust_gxt160_device(device_id);
    active_registry().lock().remove(device_id);
}

#[derive(Debug, Clone)]
struct CandidateInterface {
    path: CString,
    vid: u16,
    pid: u16,
    interface_number: i32,
    usage_page: u16,
    product_name: String,
    score: u32,
}

fn match_trust_gxt160_identity(
    vid: u16,
    pid: u16,
    product_str: Option<&str>,
    manufacturer_str: Option<&str>,
) -> Option<(String, u32)> {
    let prod_low = product_str.unwrap_or("").to_lowercase();
    let mfg_low = manufacturer_str.unwrap_or("").to_lowercase();

    // 1. Exact product string match ("GXT 160" / "GXT160" / "Ture")
    if prod_low.contains("gxt 160")
        || prod_low.contains("gxt160")
        || (prod_low.contains("trust") && prod_low.contains("ture"))
    {
        let label = product_str
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Trust GXT 160 Ture")
            .to_string();
        return Some((label, 120));
    }

    // 2. Known VID/PID match from Trust / OEM gaming mouse table
    if let Some(&(_, _, name)) = KNOWN_MODELS.iter().find(|&&(v, p, _)| v == vid && p == pid) {
        let label = product_str
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(name)
            .to_string();
        return Some((label, 90));
    }

    // 3. Fallback: Trust VID (0x145F) or "Trust" product/manufacturer string on a mouse-like device
    if vid == VID_TRUST || prod_low.contains("trust") || mfg_low.contains("trust") {
        let label = product_str
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Trust GXT 160 Ture")
            .to_string();
        return Some((label, 50));
    }

    None
}

/// Strictly filters for vendor-defined HID control interfaces (`usage_page >= 0xFF00`) or
/// secondary HID interfaces used for Feature Report / Interrupt OUT (endpoint 0x04),
/// NEVER touching the standard OS mouse pointer (`usage_page 0x0001`, `usage 0x0002`).
fn score_vendor_hid_interface(info: &DeviceInfo) -> Option<u32> {
    let usage_page = info.usage_page();
    let usage = info.usage();
    let iface = info.interface_number();

    // Never open standard mouse pointer (0x0001:0x0002) or standard keyboard (0x0001:0x0006)
    if usage_page == 0x0001 && (usage == 0x0002 || usage == 0x0006) {
        return None;
    }

    // Must be a vendor-defined HID usage page (0xFF00..=0xFFFF) or secondary control interface
    if usage_page < 0xFF00 && iface < 1 {
        return None;
    }

    let mut score = 10u32;
    if usage_page >= 0xFF00 {
        score += 60;
    }
    if usage_page == 0xFF00 || usage_page == 0xFFA0 || usage_page == 0xFF01 {
        score += 20;
    }
    if iface == 1 || iface == 2 {
        score += 30;
    } else if iface > 2 {
        score += 15;
    }

    Some(score)
}

fn find_trust_gxt160_interfaces(api: &HidApi) -> Vec<CandidateInterface> {
    let mut candidates = Vec::new();

    for dev in api.device_list() {
        let vid = dev.vendor_id();
        let pid = dev.product_id();
        let Some((name, id_score)) =
            match_trust_gxt160_identity(vid, pid, dev.product_string(), dev.manufacturer_string())
        else {
            continue;
        };
        let Some(iface_score) = score_vendor_hid_interface(dev) else {
            continue;
        };

        candidates.push(CandidateInterface {
            path: dev.path().to_owned(),
            vid,
            pid,
            interface_number: dev.interface_number(),
            usage_page: dev.usage_page(),
            product_name: name,
            score: id_score + iface_score,
        });
    }

    // Highest-scoring vendor interfaces first (preferring exact GXT 160 match + 0xFF00+ usage page)
    candidates.sort_by(|a, b| b.score.cmp(&a.score));

    // Keep only interfaces belonging to the top-matched physical mouse (same VID:PID)
    if let Some(first) = candidates.first().cloned() {
        candidates.retain(|c| c.vid == first.vid && c.pid == first.pid);
    }

    candidates
}

/// Non-invasively checks whether a Trust GXT 160 Ture mouse is currently connected via USB HID.
/// Does NOT open or hold any HID handle.
pub fn detect_trust_gxt160() -> TrustGxt160DetectionInfo {
    let Ok(api) = HidApi::new() else {
        return TrustGxt160DetectionInfo::default();
    };
    let candidates = find_trust_gxt160_interfaces(&api);
    let Some(best) = candidates.first() else {
        return TrustGxt160DetectionInfo::default();
    };

    TrustGxt160DetectionInfo {
        connected: true,
        product_name: Some(best.product_name.clone()),
        vendor_id: Some(best.vid),
        product_id: Some(best.pid),
        interface_number: Some(best.interface_number),
        usage_page: Some(best.usage_page),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FeatureReportMode {
    Prefix00,
    Prefix02,
    Raw8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutReportMode {
    Prefix00,
    Prefix02,
    Raw32,
}

/// Native USB HID driver for the Trust GXT 160 Ture gaming mouse.
/// - Enforces strict rate-limiting (1–15 FPS, min >= 67ms between writes) to protect onboard flash
///   and prevent mouse cursor stutter.
/// - Skips redundant USB writes via RGB delta-check.
/// - Releases & drops all HID handles immediately on `release()` or `Drop`.
pub struct TrustGxt160Driver {
    handles: Vec<HidDevice>,
    feature_handle_idx: Option<usize>,
    feature_mode: Option<FeatureReportMode>,
    out_handle_idx: Option<usize>,
    out_mode: Option<OutReportMode>,
    min_interval: Duration,
    last_sent_at: Option<Instant>,
    last_sent_color: Option<RgbColor>,
    pub product_name: String,
    pub vendor_id: u16,
    pub product_id: u16,
}

impl TrustGxt160Driver {
    /// Opens the vendor-defined USB HID interface(s) for Feature Report + Interrupt Out (ep 0x04).
    pub fn connect(fps: u8) -> Result<Self, String> {
        let safe_fps = fps.clamp(MIN_SAFE_FPS, MAX_SAFE_FPS);
        let interval_ms = (1000u64 / safe_fps as u64).max(MIN_WRITE_INTERVAL_MS);

        let api = HidApi::new().map_err(|e| format!("Chyba inicializace USB HID API: {e}"))?;
        let candidates = find_trust_gxt160_interfaces(&api);
        if candidates.is_empty() {
            return Err("Myš Trust GXT 160 Ture nebyla nalezena na USB HID.".to_string());
        }

        let primary = &candidates[0];
        let mut opened = Vec::new();
        let mut last_open_err: Option<String> = None;

        // Open vendor-defined collection handle(s) for Feature Report + Interrupt OUT
        for cand in candidates.iter().take(4) {
            match api.open_path(&cand.path) {
                Ok(dev) => opened.push(dev),
                Err(err) => {
                    last_open_err = Some(format!(
                        "Nelze otevřít HID rozhraní iface {} (0x{:04X}): {err}",
                        cand.interface_number, cand.usage_page
                    ));
                }
            }
        }

        if opened.is_empty() {
            return Err(last_open_err.unwrap_or_else(|| {
                format!(
                    "Nelze otevřít USB HID rozhraní {} (0x{:04X}:0x{:04X}).",
                    primary.product_name, primary.vid, primary.pid
                )
            }));
        }

        info!(
            "Trust GXT 160 USB HID connected: '{}' (0x{:04X}:0x{:04X}, {} vendor handle(s), max {} FPS / {} ms)",
            primary.product_name,
            primary.vid,
            primary.pid,
            opened.len(),
            safe_fps,
            interval_ms
        );

        Ok(Self {
            handles: opened,
            feature_handle_idx: None,
            feature_mode: None,
            out_handle_idx: None,
            out_mode: None,
            min_interval: Duration::from_millis(interval_ms),
            last_sent_at: None,
            last_sent_color: None,
            product_name: primary.product_name.clone(),
            vendor_id: primary.vid,
            product_id: primary.pid,
        })
    }

    fn try_send_feature(dev: &HidDevice, mode: FeatureReportMode) -> Result<(), String> {
        match mode {
            FeatureReportMode::Prefix00 => {
                let mut buf = [0u8; 9];
                buf[0] = 0x00;
                buf[1..9].copy_from_slice(&FEATURE_CMD_DATA);
                dev.send_feature_report(&buf).map_err(|e| e.to_string())
            }
            FeatureReportMode::Prefix02 => {
                let mut buf = [0u8; 9];
                buf[0] = 0x02;
                buf[1..9].copy_from_slice(&FEATURE_CMD_DATA);
                dev.send_feature_report(&buf).map_err(|e| e.to_string())
            }
            FeatureReportMode::Raw8 => dev
                .send_feature_report(&FEATURE_CMD_DATA)
                .map_err(|e| e.to_string()),
        }
    }

    fn send_step1_feature_report(&mut self) -> Result<(), String> {
        if let (Some(idx), Some(mode)) = (self.feature_handle_idx, self.feature_mode) {
            if let Some(dev) = self.handles.get(idx) {
                return Self::try_send_feature(dev, mode)
                    .map_err(|e| format!("Trust GXT 160 SET_REPORT chyba: {e}"));
            }
        }

        // Probe report ID prefix (0x00, 0x02, or raw 8B) across opened vendor handle(s)
        let modes = [
            FeatureReportMode::Prefix00,
            FeatureReportMode::Prefix02,
            FeatureReportMode::Raw8,
        ];
        let mut last_err = String::from("Žádný HID handle nepřijal SET_REPORT");
        for (idx, dev) in self.handles.iter().enumerate() {
            for mode in modes {
                match Self::try_send_feature(dev, mode) {
                    Ok(()) => {
                        self.feature_handle_idx = Some(idx);
                        self.feature_mode = Some(mode);
                        return Ok(());
                    }
                    Err(e) => last_err = e,
                }
            }
        }

        Err(format!("Trust GXT 160 SET_REPORT selhal: {last_err}"))
    }

    fn build_interrupt_payload(r: u8, g: u8, b: u8) -> [u8; INTERRUPT_OUT_LEN] {
        let mut payload = [0u8; INTERRUPT_OUT_LEN];
        payload[1] = 0xFF;
        payload[3] = 0xFF;
        payload[9] = 0xFF;
        payload[10] = r;
        payload[11] = g;
        payload[12] = b;
        payload
    }

    fn try_send_interrupt_out(
        dev: &HidDevice,
        payload: &[u8; INTERRUPT_OUT_LEN],
        mode: OutReportMode,
    ) -> Result<(), String> {
        match mode {
            OutReportMode::Prefix00 => {
                let mut buf = [0u8; INTERRUPT_OUT_LEN + 1];
                buf[0] = 0x00;
                buf[1..].copy_from_slice(payload);
                dev.write(&buf).map(|_| ()).map_err(|e| e.to_string())
            }
            OutReportMode::Prefix02 => {
                let mut buf = [0u8; INTERRUPT_OUT_LEN + 1];
                buf[0] = 0x02;
                buf[1..].copy_from_slice(payload);
                dev.write(&buf).map(|_| ()).map_err(|e| e.to_string())
            }
            OutReportMode::Raw32 => dev.write(payload).map(|_| ()).map_err(|e| e.to_string()),
        }
    }

    fn send_step2_interrupt_out(&mut self, r: u8, g: u8, b: u8) -> Result<(), String> {
        let payload = Self::build_interrupt_payload(r, g, b);

        if let (Some(idx), Some(mode)) = (self.out_handle_idx, self.out_mode) {
            if let Some(dev) = self.handles.get(idx) {
                return Self::try_send_interrupt_out(dev, &payload, mode)
                    .map_err(|e| format!("Trust GXT 160 Interrupt OUT chyba: {e}"));
            }
        }

        // Probe Report ID prefix (0x00 -> 0x02 -> raw 32B) across opened vendor handle(s)
        let modes = [
            OutReportMode::Prefix00,
            OutReportMode::Prefix02,
            OutReportMode::Raw32,
        ];
        let mut last_err = String::from("Žádný HID handle nepřijal Interrupt OUT paket");
        for (idx, dev) in self.handles.iter().enumerate() {
            for mode in modes {
                match Self::try_send_interrupt_out(dev, &payload, mode) {
                    Ok(()) => {
                        self.out_handle_idx = Some(idx);
                        self.out_mode = Some(mode);
                        return Ok(());
                    }
                    Err(e) => last_err = e,
                }
            }
        }

        Err(format!("Trust GXT 160 Interrupt OUT selhal: {last_err}"))
    }

    /// Sends a single RGB color update to the Trust GXT 160 Ture using the captured 2-step protocol:
    /// 1) `SET_REPORT` 8-byte Feature Report (`[0x27, 0x2d, 0x0d, 0x00, 0x60, 0x65, 0x96, 0x36]`)
    /// 2) `URB_INTERRUPT out` 32-byte payload (endpoint `0x04`) with R, G, B at bytes 10, 11, 12.
    ///
    /// Returns `Ok(true)` when a USB packet pair was written, or `Ok(false)` when skipped due to
    /// rate-limit protection or identical/negligible RGB delta.
    /// On USB disconnect or write failure, immediately drops all handles without panicking.
    pub fn send_color(&mut self, r: u8, g: u8, b: u8) -> Result<bool, String> {
        if self.handles.is_empty() {
            return Err("Trust GXT 160 USB HID není připojena".to_string());
        }

        let now = Instant::now();

        // 1. Strict rate-limit guard (protects internal mouse memory & prevents cursor stutter)
        if let Some(prev_time) = self.last_sent_at {
            if now.duration_since(prev_time) < self.min_interval {
                return Ok(false);
            }
        }

        // 2. RGB delta-check / debouncing: skip USB traffic if color hasn't meaningfully changed
        let next_color = RgbColor::new(r, g, b);
        if let Some(prev) = self.last_sent_color {
            let max_delta = prev
                .r
                .abs_diff(next_color.r)
                .max(prev.g.abs_diff(next_color.g))
                .max(prev.b.abs_diff(next_color.b));
            if max_delta < COLOR_DELTA_THRESHOLD {
                return Ok(false);
            }
        }

        // 3. Execute captured 2-step RGB update sequence
        if let Err(err) = self.send_step1_feature_report() {
            self.release();
            return Err(err);
        }
        if let Err(err) = self.send_step2_interrupt_out(r, g, b) {
            self.release();
            return Err(err);
        }

        self.last_sent_at = Some(now);
        self.last_sent_color = Some(next_color);
        Ok(true)
    }

    /// Immediately closes (`Drop`) all open USB HID handles.
    pub fn release(&mut self) {
        if !self.handles.is_empty() {
            self.handles.clear();
            self.feature_handle_idx = None;
            self.feature_mode = None;
            self.out_handle_idx = None;
            self.out_mode = None;
            self.last_sent_at = None;
            self.last_sent_color = None;
            info!(
                "Trust GXT 160 USB HID released: '{}' (0x{:04X}:0x{:04X})",
                self.product_name, self.vendor_id, self.product_id
            );
        }
    }
}

impl Drop for TrustGxt160Driver {
    fn drop(&mut self) {
        self.release();
    }
}
