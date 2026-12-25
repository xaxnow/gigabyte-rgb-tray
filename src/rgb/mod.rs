pub mod gigabyte_hid;
pub mod openrgb;

use serde::{Deserialize, Serialize};
use std::error::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn scale(self, brightness: u8) -> Self {
        let f = brightness as f32 / 255.0;
        Self {
            r: (self.r as f32 * f).round() as u8,
            g: (self.g as f32 * f).round() as u8,
            b: (self.b as f32 * f).round() as u8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LightingMode {
    Off,
    Static,
    Breathing,
    Flash,
    DoubleFlash,
    Rainbow,
    RainbowSmooth,
    MusicReactive,
    MusicReactiveRainbow,
}

impl LightingMode {
    pub const ALL: &'static [LightingMode] = &[
        LightingMode::Static,
        LightingMode::Breathing,
        LightingMode::Flash,
        LightingMode::DoubleFlash,
        LightingMode::Rainbow,
        LightingMode::RainbowSmooth,
        LightingMode::MusicReactive,
        LightingMode::MusicReactiveRainbow,
        LightingMode::Off,
    ];

    /// Modes included when cycling via hotkey (excludes Off so toggle hotkey handles On/Off).
    pub const CYCLE_ORDER: &'static [LightingMode] = &[
        LightingMode::Static,
        LightingMode::Breathing,
        LightingMode::Flash,
        LightingMode::DoubleFlash,
        LightingMode::Rainbow,
        LightingMode::RainbowSmooth,
        LightingMode::MusicReactive,
        LightingMode::MusicReactiveRainbow,
    ];

    pub fn label(self) -> &'static str {
        match self {
            LightingMode::Off => "关灯 (Off)",
            LightingMode::Static => "恒亮 (Static)",
            LightingMode::Breathing => "呼吸 (Breathing)",
            LightingMode::Flash => "闪烁 (Flash)",
            LightingMode::DoubleFlash => "双重闪烁 (Double Flash)",
            LightingMode::Rainbow => "彩虹波浪 - 硬件 (Hardware Wave)",
            LightingMode::RainbowSmooth => "彩虹波浪 - 丝滑渐变 (GCC Wave)",
            LightingMode::MusicReactive => "音乐律动 (Music Reactive)",
            LightingMode::MusicReactiveRainbow => "音乐律动 - 彩虹波浪 (Music Wave)",
        }
    }

    pub fn next_in_cycle(self) -> Self {
        let pos = Self::CYCLE_ORDER.iter().position(|&m| m == self);
        match pos {
            Some(i) => Self::CYCLE_ORDER[(i + 1) % Self::CYCLE_ORDER.len()],
            None => Self::CYCLE_ORDER[0],
        }
    }
}

pub trait RgbBackend: Send {
    fn name(&self) -> &str;
    #[allow(dead_code)]
    fn zone_count(&self) -> usize {
        1
    }
    fn set_rainbow_effect_id(&mut self, _id: u8) {}
    fn set_rainbow_smooth_effect_id(&mut self, _id: u8) {}
    fn apply_mode(
        &mut self,
        mode: LightingMode,
        color: RgbColor,
        brightness: u8,
        speed: u8,
    ) -> Result<(), Box<dyn Error>>;
    /// Fast path for software-driven animations (MusicReactive).
    fn set_direct_color(&mut self, color: RgbColor) -> Result<(), Box<dyn Error>>;
    /// Set individual colors per hardware zone (used by multi-zone MusicReactive).
    #[allow(dead_code)]
    fn set_zone_colors(&mut self, colors: &[RgbColor]) -> Result<(), Box<dyn Error>> {
        if let Some(&first) = colors.first() {
            self.set_direct_color(first)
        } else {
            Ok(())
        }
    }
    /// Set individual colors per LED on 5V ARGB headers (D_LED1 / D_LED2).
    #[allow(dead_code)]
    fn set_per_led_colors(
        &mut self,
        leds: &[RgbColor],
        fallback_zone_color: RgbColor,
    ) -> Result<(), Box<dyn Error>> {
        let _ = leds;
        self.set_direct_color(fallback_zone_color)
    }
}

pub struct MockBackend;

impl RgbBackend for MockBackend {
    fn name(&self) -> &str {
        "Mock (No Hardware)"
    }

    fn apply_mode(
        &mut self,
        mode: LightingMode,
        color: RgbColor,
        brightness: u8,
        speed: u8,
    ) -> Result<(), Box<dyn Error>> {
        println!(
            "[MockRGB] mode={:?}, color=({}, {}, {}), brightness={}, speed={}",
            mode, color.r, color.g, color.b, brightness, speed
        );
        Ok(())
    }

    fn set_direct_color(&mut self, _color: RgbColor) -> Result<(), Box<dyn Error>> {
        Ok(())
    }
}

/// Convert HSV (hue 0.0..360.0, sat 0.0..1.0, val 0.0..1.0) to RgbColor.
pub fn hsv_to_rgb(hue: f32, sat: f32, val: f32) -> RgbColor {
    let h = ((hue % 360.0) + 360.0) % 360.0;
    let c = val * sat;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = val - c;

    let (r1, g1, b1) = match h as u32 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };

    RgbColor {
        r: ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        g: ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        b: ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    }
}
