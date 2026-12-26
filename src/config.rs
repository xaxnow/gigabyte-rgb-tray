use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use crate::rgb::{LightingMode, RgbColor};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IconTheme {
    Auto,
    White,
    Black,
}

impl IconTheme {
    pub const ALL: &'static [IconTheme] = &[IconTheme::Auto, IconTheme::White, IconTheme::Black];

    pub fn label(self) -> &'static str {
        match self {
            IconTheme::Auto => "跟随系统 (Auto: 夜间用白 / 日间用黑)",
            IconTheme::White => "白色背景 (White)",
            IconTheme::Black => "黑色背景 (Black)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackendKind {
    Auto,
    Hid,
    OpenRgb,
    Mock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FanProfile {
    BiosDefault,
    Silent,
    Standard,
    Gaming,
    FullSpeed,
}

impl FanProfile {
    pub const ALL: &'static [FanProfile] = &[
        FanProfile::BiosDefault,
        FanProfile::Silent,
        FanProfile::Standard,
        FanProfile::Gaming,
        FanProfile::FullSpeed,
    ];

    pub const CYCLE_ORDER: &'static [FanProfile] = &[
        FanProfile::Silent,
        FanProfile::Standard,
        FanProfile::Gaming,
        FanProfile::FullSpeed,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FanProfile::BiosDefault => "BIOS 默认 (Auto / Restore)",
            FanProfile::Silent => "静音 (Silent)",
            FanProfile::Standard => "标准 (Standard)",
            FanProfile::Gaming => "游戏 (Gaming)",
            FanProfile::FullSpeed => "满速 (Full Speed 100%)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            FanProfile::BiosDefault => "BIOS",
            FanProfile::Silent => "静音",
            FanProfile::Standard => "标准",
            FanProfile::Gaming => "游戏",
            FanProfile::FullSpeed => "满速",
        }
    }

    pub fn next_in_cycle(self) -> Self {
        let pos = Self::CYCLE_ORDER.iter().position(|&p| p == self);
        match pos {
            Some(i) => Self::CYCLE_ORDER[(i + 1) % Self::CYCLE_ORDER.len()],
            None => Self::CYCLE_ORDER[0],
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CurvePoint {
    pub temp_c: f32,
    pub duty_pct: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FanCurves {
    pub silent: Vec<CurvePoint>,
    pub standard: Vec<CurvePoint>,
    pub gaming: Vec<CurvePoint>,
}

impl Default for FanCurves {
    fn default() -> Self {
        Self {
            silent: vec![
                CurvePoint { temp_c: 35.0, duty_pct: 25.0 },
                CurvePoint { temp_c: 50.0, duty_pct: 30.0 },
                CurvePoint { temp_c: 65.0, duty_pct: 45.0 },
                CurvePoint { temp_c: 75.0, duty_pct: 65.0 },
                CurvePoint { temp_c: 85.0, duty_pct: 90.0 },
            ],
            standard: vec![
                CurvePoint { temp_c: 35.0, duty_pct: 35.0 },
                CurvePoint { temp_c: 50.0, duty_pct: 45.0 },
                CurvePoint { temp_c: 65.0, duty_pct: 65.0 },
                CurvePoint { temp_c: 75.0, duty_pct: 85.0 },
                CurvePoint { temp_c: 85.0, duty_pct: 100.0 },
            ],
            gaming: vec![
                CurvePoint { temp_c: 35.0, duty_pct: 50.0 },
                CurvePoint { temp_c: 50.0, duty_pct: 65.0 },
                CurvePoint { temp_c: 65.0, duty_pct: 85.0 },
                CurvePoint { temp_c: 75.0, duty_pct: 100.0 },
            ],
        }
    }
}

impl FanCurves {
    pub fn eval(&self, profile: FanProfile, temp_c: f32) -> Option<f32> {
        let points = match profile {
            FanProfile::BiosDefault => return None,
            FanProfile::FullSpeed => return Some(100.0),
            FanProfile::Silent => &self.silent,
            FanProfile::Standard => &self.standard,
            FanProfile::Gaming => &self.gaming,
        };
        if points.is_empty() {
            return Some(50.0);
        }
        if temp_c <= points[0].temp_c {
            return Some(points[0].duty_pct.clamp(0.0, 100.0));
        }
        for w in points.windows(2) {
            let (a, b) = (w[0], w[1]);
            if temp_c <= b.temp_c && b.temp_c > a.temp_c {
                let t = (temp_c - a.temp_c) / (b.temp_c - a.temp_c);
                let duty = a.duty_pct + t * (b.duty_pct - a.duty_pct);
                return Some(duty.clamp(0.0, 100.0));
            }
        }
        Some(points.last().unwrap().duty_pct.clamp(0.0, 100.0))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub backend: BackendKind,
    pub openrgb_addr: String,
    pub mode: LightingMode,
    pub last_on_mode: LightingMode,
    pub color: RgbColor,
    pub color_hex: Option<String>,
    pub color_preset_index: usize,
    pub brightness: u8,
    pub speed: u8,
    pub rainbow_effect_id: u8,
    pub rainbow_smooth_effect_id: u8,
    pub per_led_count: usize,
    pub fan_profile: FanProfile,
    pub fan_curves: FanCurves,
    pub fan_bridge_path: Option<String>,
    pub icon_theme: IconTheme,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            backend: BackendKind::Auto,
            openrgb_addr: "127.0.0.1:6742".to_string(),
            mode: LightingMode::Static,
            last_on_mode: LightingMode::Static,
            color: RgbColor::new(0, 168, 255),
            color_hex: None,
            color_preset_index: 0,
            brightness: 255,
            speed: 5,
            rainbow_effect_id: 0x09,
            rainbow_smooth_effect_id: 0x0B,
            per_led_count: 24,
            fan_profile: FanProfile::BiosDefault,
            fan_curves: FanCurves::default(),
            fan_bridge_path: None,
            icon_theme: IconTheme::Auto,
        }
    }
}

pub const COLOR_PRESETS: &[(&str, RgbColor)] = &[
    ("冰川蓝 (Ice Blue)", RgbColor { r: 0, g: 140, b: 255 }),
    ("烈焰红 (Red)", RgbColor { r: 255, g: 0, b: 0 }),
    ("翡翠绿 (Green)", RgbColor { r: 0, g: 255, b: 0 }),
    ("赛博紫 (Purple)", RgbColor { r: 160, g: 0, b: 255 }),
    ("琥珀橙 (Orange)", RgbColor { r: 255, g: 80, b: 0 }),
    ("纯净白 (White)", RgbColor { r: 255, g: 255, b: 255 }),
    ("樱花粉 (Pink)", RgbColor { r: 255, g: 20, b: 140 }),
];

impl AppConfig {
    pub fn config_path() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("gigabyte-rgb-tray").join("config.json")
    }

    pub fn parse_hex(s: &str) -> Option<RgbColor> {
        let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
        if hex.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(RgbColor::new(r, g, b))
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(data) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<Self>(&data) {
                if let Some(ref hex) = cfg.color_hex {
                    if let Some(parsed) = Self::parse_hex(hex) {
                        cfg.color = parsed;
                    }
                }
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}
