use hidapi::{HidApi, HidDevice};
use std::error::Error;

use super::{LightingMode, RgbBackend, RgbColor};

/// ITE Tech USB VID used by Gigabyte RGB Fusion 2.0 / GCC controllers.
const GIGABYTE_VID: u16 = 0x048D;
/// Known Gigabyte ITE RGB controller PIDs (IT8297, IT5702, IT5701, IT5711).
const KNOWN_PIDS: &[u16] = &[0x8297, 0x5702, 0x5701, 0x5711];
const RGB_USAGE_PAGE: u16 = 0xFF89;
const RGB_USAGE: u16 = 0x00CC;
const REPORT_ID: u8 = 0xCC;
/// Per-LED Direct ARGB stream report commands for D_LED1 and D_LED2
const D_LED_HEADERS: &[u8] = &[0x58, 0x59];
const MAX_LEDS_PER_PACKET: usize = 19; // 19 * 3 = 57 bytes fits inside 64-byte report (header = 5 bytes)

/// Gigabyte hardware effect IDs (IT8297 / IT57xx family).
mod hw_effect {
    pub const STATIC: u8 = 0x01;
    pub const BREATHING: u8 = 0x02;
    pub const FLASH: u8 = 0x03;
    /// Digital Rainbow Wave on Gigabyte D_LED ARGB headers (0x09 = Digital A / Wave; 0x0B = Digital C smooth wave)
    pub const DEFAULT_RAINBOW_WAVE: u8 = 0x09;
    pub const DEFAULT_RAINBOW_SMOOTH: u8 = 0x0B;
}

/// Zone IDs on Gigabyte motherboards (0x20..=0x27 cover onboard LEDs + ARGB/RGB headers).
const ALL_ZONES: &[u8] = &[0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27];

pub struct GigabyteHidBackend {
    device: HidDevice,
    pid: u16,
    rainbow_effect_id: u8,
    rainbow_smooth_effect_id: u8,
    active_zones: Vec<u8>,
}

impl GigabyteHidBackend {
    pub fn try_open() -> Result<Self, Box<dyn Error>> {
        let api = HidApi::new()?;
        let mut candidates = Vec::new();

        for dev in api.device_list() {
            if dev.vendor_id() == GIGABYTE_VID {
                let pid = dev.product_id();
                let up = dev.usage_page();
                let u = dev.usage();
                let iface = dev.interface_number();
                eprintln!(
                    "[HID] Found ITE device: PID=0x{pid:04X}, usage_page=0x{up:04X}, usage=0x{u:04X}, iface={iface}"
                );
                if KNOWN_PIDS.contains(&pid) || up == RGB_USAGE_PAGE {
                    let priority = (up == RGB_USAGE_PAGE && u == RGB_USAGE, up == RGB_USAGE_PAGE);
                    candidates.push((priority, pid, dev));
                }
            }
        }

        // Prefer devices with usage_page == 0xFF89 and usage == 0x00CC first
        candidates.sort_by_key(|(priority, _, _)| std::cmp::Reverse(*priority));

        for (_, pid, dev_info) in candidates {
            if let Ok(device) = dev_info.open_device(&api) {
                // Probe with a 0x60 init/info report to confirm this interface accepts 0xCC feature reports
                let mut probe = [0u8; 64];
                probe[0] = REPORT_ID;
                probe[1] = 0x60;
                if let Err(e) = device.send_feature_report(&probe) {
                    eprintln!(
                        "[HID] Probe 0xCC/0x60 failed on PID=0x{pid:04X} (usage_page=0x{:04X}): {e}",
                        dev_info.usage_page()
                    );
                    continue;
                }
                eprintln!(
                    "[HID] Connected to Gigabyte RGB controller PID=0x{pid:04X} (usage_page=0x{:04X})",
                    dev_info.usage_page()
                );
                let backend = Self {
                    device,
                    pid,
                    rainbow_effect_id: hw_effect::DEFAULT_RAINBOW_WAVE,
                    rainbow_smooth_effect_id: hw_effect::DEFAULT_RAINBOW_SMOOTH,
                    active_zones: ALL_ZONES.to_vec(),
                };
                return Ok(backend);
            }
        }

        Err("No usable Gigabyte ITE USB HID RGB controller found (VID 0x048D)".into())
    }

    fn send_packet(&self, payload: &[u8; 64]) -> Result<(), Box<dyn Error>> {
        self.device.send_feature_report(payload)?;
        Ok(())
    }

    fn commit(&self) -> Result<(), Box<dyn Error>> {
        let mut pkt = [0u8; 64];
        pkt[0] = REPORT_ID;
        pkt[1] = 0x28; // Apply / Commit register
        pkt[2] = 0xFF;
        self.send_packet(&pkt)
    }

    /// Toggle per-LED Direct mode for D_LED headers via `0xCC 0x32 <bitmask>`:
    /// `0x03` = enable D_LED1 (bit 0) + D_LED2 (bit 1); `0x00` = disable Direct mode (back to hardware zone mode).
    fn set_direct_mode(&self, mask: u8) {
        let mut pkt = [0u8; 64];
        pkt[0] = REPORT_ID;
        pkt[1] = 0x32;
        pkt[2] = mask;
        let _ = self.send_packet(&pkt);
    }

    /// Exact GCC initialization sequence to enter flicker-free Per-LED Direct mode
    /// on D_LED1 (0x58) + D_LED2 (0x59), replicated byte-for-byte from Wireshark capture.
    fn enter_direct_mode(&self, onboard_color_cycle: bool) -> Result<(), Box<dyn Error>> {
        // 1. Clear all zones 0x20..=0x27 and commit
        for &zone in ALL_ZONES {
            let mut pkt = [0u8; 64];
            pkt[0] = REPORT_ID;
            pkt[1] = zone;
            let _ = self.send_packet(&pkt);
        }
        let _ = self.commit();

        // 2. Configure onboard non-D_LED zones (0x21, 0x22, 0x24)
        if onboard_color_cycle {
            for &zone in &[0x21u8, 0x22, 0x24] {
                let mut pkt = [0u8; 64];
                pkt[0] = REPORT_ID;
                pkt[1] = zone;
                let mask = 1u32 << (zone - 0x20);
                pkt[2..6].copy_from_slice(&mask.to_le_bytes());
                pkt[11] = 0x04;
                pkt[12] = 0xFF;
                pkt[22..24].copy_from_slice(&400u16.to_le_bytes());
                pkt[24..26].copy_from_slice(&200u16.to_le_bytes());
                pkt[30] = 0x07;
                let _ = self.send_packet(&pkt);
            }
        }

        // 3. Enable D_LED1 direct mode (cc 32 01), configure zone 0x25 (Static 0x01, 0xFF, black)
        self.set_direct_mode(0x01);
        let _ = self.send_zone_effect(0x25, hw_effect::STATIC, RgbColor::new(0, 0, 0), 255, 5);

        // 4. Enable D_LED1 + D_LED2 direct mode (cc 32 03), configure zone 0x26 (Static 0x01, 0xFF, black)
        self.set_direct_mode(0x03);
        let _ = self.send_zone_effect(0x26, hw_effect::STATIC, RgbColor::new(0, 0, 0), 255, 5);

        // 5. Commit! (Critical step so D_LED1 & D_LED2 lock into Direct mode without flickering)
        self.commit()
    }

    fn send_zone_effect(
        &self,
        zone: u8,
        effect: u8,
        color: RgbColor,
        brightness: u8,
        speed: u8,
    ) -> Result<(), Box<dyn Error>> {
        let period = ((11u16.saturating_sub(speed.clamp(1, 10) as u16)) * 200).clamp(100, 2000);

        let mut pkt = [0u8; 64];
        pkt[0] = REPORT_ID;
        pkt[1] = zone;
        // 32-bit zone bitmask at bytes 2..=5
        let mask = 1u32 << (zone - 0x20);
        pkt[2..6].copy_from_slice(&mask.to_le_bytes());

        pkt[11] = effect;
        pkt[12] = brightness; // MaxBrightness (confirmed 0xFF = 255 in GCC capture)
        pkt[13] = 0x00;       // MinBrightness
        // Color0 (B, G, R, 0) at bytes 14..=17
        pkt[14] = color.b;
        pkt[15] = color.g;
        pkt[16] = color.r;
        pkt[17] = 0x00;

        // Timing & effect parameters (Period0..2 at 22..27, EffectParam0 at 30, EffectParam2 at 32 = 0x00 per GCC capture)
        match effect {
            hw_effect::STATIC => {
                // Clean static packet: Period0 = 0, EffectParam2 = 0
            }
            hw_effect::BREATHING => {
                let p_in: u16 = 1500;
                let p_out: u16 = 1500;
                let p_off_wait: u16 = 400;
                pkt[22..24].copy_from_slice(&p_in.to_le_bytes());
                pkt[24..26].copy_from_slice(&p_out.to_le_bytes());
                pkt[26..28].copy_from_slice(&p_off_wait.to_le_bytes());
            }
            hw_effect::FLASH => {
                let p_on: u16 = 200;
                let p_off: u16 = 200;
                let p_wait: u16 = period.max(600);
                pkt[22..24].copy_from_slice(&p_on.to_le_bytes());
                pkt[24..26].copy_from_slice(&p_off.to_le_bytes());
                pkt[26..28].copy_from_slice(&p_wait.to_le_bytes());
                pkt[30] = 0x01;
            }
            _ => {
                pkt[22..24].copy_from_slice(&period.to_le_bytes());
            }
        }

        self.send_packet(&pkt)
    }
}

impl RgbBackend for GigabyteHidBackend {
    fn name(&self) -> &str {
        match self.pid {
            0x8297 => "Gigabyte HID (IT8297)",
            0x5702 => "Gigabyte HID (IT5702)",
            0x5701 => "Gigabyte HID (IT5701)",
            0x5711 => "Gigabyte HID (IT5711)",
            _ => "Gigabyte HID",
        }
    }

    fn zone_count(&self) -> usize {
        self.active_zones.len()
    }

    fn set_rainbow_effect_id(&mut self, id: u8) {
        self.rainbow_effect_id = id;
    }

    fn set_rainbow_smooth_effect_id(&mut self, id: u8) {
        self.rainbow_smooth_effect_id = id;
    }

    fn apply_mode(
        &mut self,
        mode: LightingMode,
        color: RgbColor,
        brightness: u8,
        speed: u8,
    ) -> Result<(), Box<dyn Error>> {
        if mode == LightingMode::RainbowSmooth {
            // Replicate exact GCC init sequence (clear -> onboard cycle -> cc32 01/03 -> 0x25/0x26 -> commit)
            return self.enter_direct_mode(true);
        }
        if mode == LightingMode::MusicReactive || mode == LightingMode::MusicReactiveRainbow {
            // Enter flicker-free 30 FPS Direct mode on D_LED1/D_LED2 for crisp audio-reactive brightness
            return self.enter_direct_mode(false);
        }

        // Disable Direct Per-LED mode (0xCC 0x32 0x00) when returning to normal zone modes
        self.set_direct_mode(0x00);

        let (effect, eff_color, eff_bright, eff_speed) = match mode {
            // Using STATIC with black (0,0,0) reliably turns off LEDs on IT5702/IT8297
            LightingMode::Off => (hw_effect::STATIC, RgbColor::new(0, 0, 0), 0, speed),
            LightingMode::Static => (hw_effect::STATIC, color, brightness, speed),
            LightingMode::Breathing => (hw_effect::BREATHING, color, brightness, speed),
            LightingMode::Flash => (hw_effect::FLASH, color, brightness, speed),
            LightingMode::DoubleFlash => (hw_effect::STATIC, color, brightness, speed),
            LightingMode::Rainbow => (
                self.rainbow_effect_id,
                RgbColor::new(255, 255, 255),
                brightness,
                speed,
            ),
            LightingMode::RainbowSmooth => (
                self.rainbow_smooth_effect_id,
                RgbColor::new(255, 255, 255),
                brightness,
                2,
            ),
            // MusicReactive is driven frame-by-frame via set_per_led_colors
            LightingMode::MusicReactive | LightingMode::MusicReactiveRainbow => {
                (hw_effect::STATIC, color, brightness, speed)
            }
        };

        for &zone in ALL_ZONES {
            let _ = self.send_zone_effect(zone, effect, eff_color, eff_bright, eff_speed);
        }
        self.commit()
    }

    fn set_direct_color(&mut self, color: RgbColor) -> Result<(), Box<dyn Error>> {
        for &zone in ALL_ZONES {
            let _ = self.send_zone_effect(zone, hw_effect::STATIC, color, 255, 5);
        }
        self.commit()
    }

    fn set_zone_colors(&mut self, colors: &[RgbColor]) -> Result<(), Box<dyn Error>> {
        if colors.is_empty() {
            return Ok(());
        }
        let zones = self.active_zones.clone();
        for (i, zone) in zones.into_iter().enumerate() {
            let c = colors[i % colors.len()];
            self.send_zone_effect(zone, hw_effect::STATIC, c, 255, 5)?;
        }
        self.commit()
    }

    fn set_per_led_colors(
        &mut self,
        leds: &[RgbColor],
        _fallback_zone_color: RgbColor,
    ) -> Result<(), Box<dyn Error>> {
        // Send per-LED RGB array to D_LED1 (0x58) and D_LED2 (0x59).
        // Do NOT call commit (0x28) here, as 0x28 re-applies zone effects (0x20..0x27)
        // and causes the LEDs to flicker between Direct mode and Zone mode.
        for &header_cmd in D_LED_HEADERS {
            let mut led_idx = 0usize;
            for chunk in leds.chunks(MAX_LEDS_PER_PACKET) {
                let mut pkt = [0u8; 64];
                pkt[0] = REPORT_ID;
                pkt[1] = header_cmd;
                let byte_offset = (led_idx * 3) as u16;
                pkt[2..4].copy_from_slice(&byte_offset.to_le_bytes());
                pkt[4] = (chunk.len() * 3) as u8;
                for (j, &c) in chunk.iter().enumerate() {
                    let base = 5 + j * 3;
                    // GCC 0x58/0x59 direct stream uses R, G, B order (confirmed from capture: e50000 -> e57200 -> e5e500)
                    pkt[base] = c.r;
                    pkt[base + 1] = c.g;
                    pkt[base + 2] = c.b;
                }
                self.send_packet(&pkt)?;
                led_idx += chunk.len();
            }
        }
        Ok(())
    }
}
