use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Default for RgbColor {
    fn default() -> Self {
        Self {
            r: 56,
            g: 189,
            b: 248,
        }
    }
}

impl RgbColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const BLACK: Self = Self { r: 0, g: 0, b: 0 };

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            r: (self.r as f32 + (other.r as f32 - self.r as f32) * t).round() as u8,
            g: (self.g as f32 + (other.g as f32 - self.g as f32) * t).round() as u8,
            b: (self.b as f32 + (other.b as f32 - self.b as f32) * t).round() as u8,
        }
    }

    pub fn scale(self, factor: f32) -> Self {
        let f = factor.clamp(0.0, 1.0);
        Self {
            r: (self.r as f32 * f).round().clamp(0.0, 255.0) as u8,
            g: (self.g as f32 * f).round().clamp(0.0, 255.0) as u8,
            b: (self.b as f32 * f).round().clamp(0.0, 255.0) as u8,
        }
    }

    #[allow(dead_code)]
    pub fn to_u16_rgb(self) -> (u16, u16, u16) {
        (
            (self.r as u16) * 257,
            (self.g as u16) * 257,
            (self.b as u16) * 257,
        )
    }

    pub fn distance_sq(self, other: Self) -> u32 {
        let dr = self.r as i32 - other.r as i32;
        let dg = self.g as i32 - other.g as i32;
        let db = self.b as i32 - other.b as i32;
        (dr * dr + dg * dg + db * db) as u32
    }

    pub fn to_hsv(self) -> (f32, f32, f32) {
        let r = self.r as f32 / 255.0;
        let g = self.g as f32 / 255.0;
        let b = self.b as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;

        let h = if delta < 1e-5 {
            0.0
        } else if (max - r).abs() < 1e-5 {
            60.0 * (((g - b) / delta).rem_euclid(6.0))
        } else if (max - g).abs() < 1e-5 {
            60.0 * (((b - r) / delta) + 2.0)
        } else {
            60.0 * (((r - g) / delta) + 4.0)
        };
        let s = if max < 1e-5 { 0.0 } else { delta / max };
        (h, s, max)
    }

    pub fn from_hsv(h: f32, s: f32, v: f32) -> Self {
        let h = h.rem_euclid(360.0);
        let s = s.clamp(0.0, 1.0);
        let v = v.clamp(0.0, 1.0);
        let c = v * s;
        let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
        let m = v - c;
        let (r1, g1, b1) = match h {
            h if h < 60.0 => (c, x, 0.0),
            h if h < 120.0 => (x, c, 0.0),
            h if h < 180.0 => (0.0, c, x),
            h if h < 240.0 => (0.0, x, c),
            h if h < 300.0 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        Self {
            r: ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            g: ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            b: ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        }
    }

    pub fn shift_hue(self, degrees: f32, sat_boost: f32) -> Self {
        let (h, s, v) = self.to_hsv();
        Self::from_hsv(h + degrees, (s * sat_boost).clamp(0.0, 1.0), v)
    }

    pub fn boost_vivid(self, min_sat: f32, min_val: f32) -> Self {
        let (h, s, v) = self.to_hsv();
        let next_s = if s > 0.06 { s.max(min_sat) } else { min_sat * 0.75 };
        let next_v = v.max(min_val);
        Self::from_hsv(h, next_s.min(1.0), next_v.min(1.0))
    }
}

pub fn hue_distance_deg(h1: f32, h2: f32) -> f32 {
    let diff = (h1 - h2).abs() % 360.0;
    if diff > 180.0 {
        360.0 - diff
    } else {
        diff
    }
}

/// Computes the maximum angular hue spread (in degrees, 0..=180) across a palette.
pub fn palette_hue_spread(palette: &[RgbColor]) -> f32 {
    if palette.len() < 2 {
        return 0.0;
    }
    let hues: Vec<f32> = palette.iter().map(|c| c.to_hsv().0).collect();
    let mut max_gap = 0.0f32;
    for i in 0..hues.len() {
        for j in (i + 1)..hues.len() {
            let d = hue_distance_deg(hues[i], hues[j]);
            if d > max_gap {
                max_gap = d;
            }
        }
    }
    max_gap
}

/// Computes average HSV saturation (0.0..=1.0) of a palette.
pub fn palette_avg_saturation(palette: &[RgbColor]) -> f32 {
    if palette.is_empty() {
        return 0.0;
    }
    let sum: f32 = palette.iter().map(|c| c.to_hsv().1).sum();
    sum / palette.len() as f32
}

/// Smart HSV palette enrichment:
/// Inspects hue spread and saturation of extracted colors. If all colors fall inside a
/// narrow monochromatic/brown/grey wedge (< 45 deg spread) or lack vibrancy, boosts the
/// primary saturation to `min_sat` and populates remaining slots with triadic/complementary
/// contrasts (+120 deg, +180 deg, -60 deg) for genuine visual depth on LEDs & Hue.
pub fn enrich_palette_smart(
    raw: &[RgbColor],
    min_sat: f32,
    high_contrast_boost: bool,
) -> Vec<RgbColor> {
    if raw.is_empty() {
        return Vec::new();
    }

    let spread = palette_hue_spread(raw);
    let avg_sat = palette_avg_saturation(raw);
    let needs_enrichment = spread < 45.0 || avg_sat < 0.44 || raw.len() < 3;

    if !needs_enrichment && !high_contrast_boost {
        return raw
            .iter()
            .take(5)
            .map(|c| c.boost_vivid(min_sat.min(0.68), 0.52))
            .collect();
    }

    // Pick the strongest chromatic anchor from the album cover
    let anchor = raw
        .iter()
        .copied()
        .max_by(|a, b| {
            let (_, sa, va) = a.to_hsv();
            let (_, sb, vb) = b.to_hsv();
            (sa * va).total_cmp(&(sb * vb))
        })
        .unwrap_or(raw[0]);

    let (base_h, base_s, base_v) = anchor.to_hsv();
    // If cover is pure grayscale (sat < 0.08), anchor to a clean electric cyan/sapphire hue
    let anchor_h = if base_s < 0.08 { 202.0 } else { base_h };
    let target_s = base_s.max(min_sat).clamp(0.72, 1.0);
    let target_v = base_v.max(if high_contrast_boost { 0.88 } else { 0.74 }).min(1.0);

    let primary = RgbColor::from_hsv(anchor_h, target_s, target_v);

    if needs_enrichment {
        // Synthesize triadic + complementary contrasts anchored to the album's own primary hue
        let comp = RgbColor::from_hsv(
            anchor_h + 180.0,
            (target_s * 0.96).clamp(0.72, 1.0),
            (target_v * 0.96).clamp(0.70, 1.0),
        );
        let triad = RgbColor::from_hsv(
            anchor_h + 120.0,
            (target_s * 0.94).clamp(0.70, 1.0),
            (target_v * 0.94).clamp(0.68, 1.0),
        );
        let warm_split = RgbColor::from_hsv(
            anchor_h - 60.0,
            (target_s * 0.90).clamp(0.68, 1.0),
            (target_v * 0.92).clamp(0.66, 1.0),
        );
        vec![primary, comp, triad, warm_split]
    } else {
        // Already diverse album palette, lift vibrancy cleanly for high-energy / PAAAARTY stages
        raw.iter()
            .take(5)
            .map(|c| c.boost_vivid(min_sat, 0.78))
            .collect()
    }
}
