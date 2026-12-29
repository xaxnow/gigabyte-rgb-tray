#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod autostart;
mod config;
mod dynamic_lighting;
mod fan;
mod rgb;

use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Duration, Instant};

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{
    CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{Icon, TrayIconBuilder};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Controls::Dialogs::{
    ChooseColorW, GetOpenFileNameW, CC_ANYCOLOR, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW,
    OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, PeekMessageW, PostQuitMessage, TranslateMessage, MSG, PM_REMOVE, WM_QUIT,
};

use audio::AudioMonitor;
use config::{AppConfig, BackendKind, FanProfile, IconTheme, COLOR_PRESETS};
use fan::{spawn_fan_worker, FanCommand};
use rgb::gigabyte_hid::GigabyteHidBackend;
use rgb::openrgb::OpenRgbBackend;
use rgb::{hsv_to_rgb, LightingMode, MockBackend, RgbBackend, RgbColor};

enum RgbCommand {
    Apply {
        mode: LightingMode,
        color: RgbColor,
        brightness: u8,
        speed: u8,
    },
    Reconnect,
    Shutdown,
}

fn create_backend(cfg: &AppConfig) -> Box<dyn RgbBackend> {
    match cfg.backend {
        BackendKind::Hid => match GigabyteHidBackend::try_open() {
            Ok(b) => Box::new(b),
            Err(e) => {
                eprintln!("[RGB] HID open failed: {e}, falling back to Mock");
                Box::new(MockBackend)
            }
        },
        BackendKind::OpenRgb => match OpenRgbBackend::connect(&cfg.openrgb_addr) {
            Ok(b) => Box::new(b),
            Err(e) => {
                eprintln!("[RGB] OpenRGB connect failed: {e}, falling back to Mock");
                Box::new(MockBackend)
            }
        },
        BackendKind::Auto => {
            if let Ok(b) = GigabyteHidBackend::try_open() {
                Box::new(b)
            } else if let Ok(b) = OpenRgbBackend::connect(&cfg.openrgb_addr) {
                Box::new(b)
            } else {
                eprintln!("[RGB] No HID or OpenRGB backend found, using Mock backend");
                Box::new(MockBackend)
            }
        }
        BackendKind::Mock => Box::new(MockBackend),
    }
}

fn spawn_rgb_worker(initial_cfg: AppConfig) -> (Sender<RgbCommand>, String) {
    let mut backend = create_backend(&initial_cfg);
    let backend_name = backend.name().to_string();
    let cfg_for_reconnect = initial_cfg.clone();
    let (tx, rx) = mpsc::channel::<RgbCommand>();

    thread::spawn(move || {
        let mut mode = initial_cfg.mode;
        let mut color = initial_cfg.color;
        let mut brightness = initial_cfg.brightness;
        let mut speed = initial_cfg.speed;

        backend.set_rainbow_effect_id(initial_cfg.rainbow_effect_id);
        backend.set_rainbow_smooth_effect_id(initial_cfg.rainbow_smooth_effect_id);
        let init_brightness = if matches!(
            mode,
            LightingMode::MusicReactive | LightingMode::MusicReactiveRainbow
        ) {
            brightness
        } else {
            255
        };
        let _ = backend.apply_mode(mode, color, init_brightness, speed);

        let mut audio_monitor: Option<AudioMonitor> = if matches!(
            mode,
            LightingMode::MusicReactive | LightingMode::MusicReactiveRainbow
        ) {
            Some(AudioMonitor::start())
        } else {
            None
        };

        let mut hue: f32 = 0.0;
        let mut smooth_energy: f32 = 0.0;
        let mut avg_energy: f32 = 0.0;
        let mut dflash_step: usize = 0;
        let mut dflash_last = Instant::now();
        let mut last_wall = std::time::SystemTime::now();
        let mut need_reconnect = false;

        loop {
            if let Ok(elapsed) = last_wall.elapsed() {
                if elapsed >= Duration::from_secs(4) {
                    // System likely woke from sleep/hibernate; wait for USB HID to re-enumerate
                    need_reconnect = true;
                }
            }
            last_wall = std::time::SystemTime::now();

            if need_reconnect {
                need_reconnect = false;
                thread::sleep(Duration::from_millis(1200));
                backend = create_backend(&cfg_for_reconnect);
                let eff_b = if matches!(
                    mode,
                    LightingMode::MusicReactive | LightingMode::MusicReactiveRainbow
                ) {
                    brightness
                } else {
                    255
                };
                let _ = backend.apply_mode(mode, color, eff_b, speed);
                if matches!(
                    mode,
                    LightingMode::MusicReactive | LightingMode::MusicReactiveRainbow
                ) {
                    audio_monitor = Some(AudioMonitor::start());
                }
                last_wall = std::time::SystemTime::now();
            }

            let timeout = match mode {
                LightingMode::MusicReactive
                | LightingMode::MusicReactiveRainbow
                | LightingMode::RainbowSmooth => Some(Duration::from_millis(33)),
                LightingMode::DoubleFlash => {
                    // Step durations: On 200ms -> Off 220ms -> On 200ms -> Off pause 1200ms
                    let step_ms = match dflash_step {
                        0 => 200,
                        1 => 220,
                        2 => 200,
                        _ => 1200,
                    };
                    let elapsed = dflash_last.elapsed();
                    Some(Duration::from_millis(step_ms).saturating_sub(elapsed))
                }
                _ => None,
            };

            let cmd = if let Some(t) = timeout {
                rx.recv_timeout(t).ok()
            } else {
                match rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => break,
                }
            };

            if let Some(cmd) = cmd {
                match cmd {
                    RgbCommand::Apply {
                        mode: new_mode,
                        color: new_color,
                        brightness: new_brightness,
                        speed: new_speed,
                    } => {
                        mode = new_mode;
                        color = new_color;
                        brightness = new_brightness;
                        speed = new_speed;

                        if matches!(
                            mode,
                            LightingMode::MusicReactive | LightingMode::MusicReactiveRainbow
                        ) {
                            if audio_monitor.is_none() {
                                audio_monitor = Some(AudioMonitor::start());
                            }
                        } else {
                            audio_monitor = None;
                        }

                        if mode == LightingMode::DoubleFlash {
                            dflash_step = 0;
                            dflash_last = Instant::now();
                        }

                        if let Err(e) = backend.apply_mode(mode, color, brightness, speed) {
                            eprintln!("[RGB] apply_mode error: {e}");
                        }
                    }
                    RgbCommand::Reconnect => {
                        need_reconnect = true;
                    }
                    RgbCommand::Shutdown => break,
                }
            }

            if mode == LightingMode::RainbowSmooth {
                // Replicate GCC's 32-LED smooth rainbow wave streamed via 0xCC 0x58 / 0x59 at ~30 FPS
                const WAVE_LEDS: usize = 32;
                hue = (hue + 2.5) % 360.0;
                let mut leds = Vec::with_capacity(WAVE_LEDS);
                for i in 0..WAVE_LEDS {
                    // 12 LEDs per full smooth spectrum cycle (matches GCC capture: 00->72->e5)
                    let led_hue = (hue + (i as f32) * (360.0 / 12.0)) % 360.0;
                    leds.push(hsv_to_rgb(led_hue, 1.0, 1.0));
                }
                if backend
                    .set_per_led_colors(&leds, RgbColor::new(255, 255, 255))
                    .is_err()
                {
                    need_reconnect = true;
                }
            }

            if mode == LightingMode::DoubleFlash {
                let step_ms = match dflash_step {
                    0 => 200,
                    1 => 220,
                    2 => 200,
                    _ => 1200,
                };
                if dflash_last.elapsed() >= Duration::from_millis(step_ms) {
                    dflash_step = (dflash_step + 1) % 4;
                    dflash_last = Instant::now();
                    if dflash_step == 0 || dflash_step == 2 {
                        let _ = backend.apply_mode(LightingMode::Static, color, 255, 5);
                    } else {
                        let _ = backend.apply_mode(LightingMode::Off, RgbColor::new(0, 0, 0), 0, 5);
                    }
                }
            }

            if matches!(
                mode,
                LightingMode::MusicReactive | LightingMode::MusicReactiveRainbow
            ) {
                const WAVE_LEDS: usize = 32;
                let (bass, mid, high) = audio_monitor
                    .as_ref()
                    .map(|m| m.current_bands())
                    .unwrap_or((0.0, 0.0, 0.0));
                // Smooth color drift accelerated by mid/high
                hue = (hue + 0.8 + mid * 4.0 + high * 6.0) % 360.0;
                let raw_energy = (bass * 0.55 + mid * 0.25 + high * 0.20).clamp(0.0, 1.0);
                // Slow average baseline + strong transient beat punch at 30 FPS
                avg_energy = avg_energy * 0.94 + raw_energy * 0.06;
                let beat_punch = ((raw_energy - avg_energy).max(0.0) * 4.5).clamp(0.0, 1.0);
                let target_level = (raw_energy * 0.30 + beat_punch * 0.90).clamp(0.0, 1.0);

                let alpha = if target_level > smooth_energy { 0.85 } else { 0.18 };
                smooth_energy += alpha * (target_level - smooth_energy);

                // Perceptual Gamma 1.8 curve: 0 when silent, dim glow between beats, full 255 on beats
                let perceptual = if raw_energy <= 0.02 {
                    0.0
                } else {
                    smooth_energy.powf(1.8).clamp(0.05, 1.0)
                };
                let val = perceptual * (brightness as f32 / 255.0);

                if mode == LightingMode::MusicReactiveRainbow {
                    let mut leds = Vec::with_capacity(WAVE_LEDS);
                    for i in 0..WAVE_LEDS {
                        let led_hue = (hue + (i as f32) * (360.0 / 12.0)) % 360.0;
                        leds.push(hsv_to_rgb(led_hue, 1.0, val));
                    }
                    let fallback = hsv_to_rgb(hue, 1.0, val);
                    if backend.set_per_led_colors(&leds, fallback).is_err() {
                        need_reconnect = true;
                    }
                } else {
                    let c = hsv_to_rgb(hue, 1.0, val);
                    let leds = [c; WAVE_LEDS];
                    if backend.set_per_led_colors(&leds, c).is_err() {
                        need_reconnect = true;
                    }
                }
            }
        }
    });

    (tx, backend_name)
}

/// Loads the embedded 32x32 RGBA tray icon (white background for Dark Mode, black background for Light Mode).
fn build_tray_icon(theme: IconTheme) -> (Icon, bool) {
    const SIZE: u32 = 32;
    let use_white = match theme {
        IconTheme::Auto => dynamic_lighting::is_system_dark_mode(),
        IconTheme::White => true,
        IconTheme::Black => false,
    };
    let rgba = if use_white {
        include_bytes!("../assets/tray_icon.rgba").to_vec()
    } else {
        include_bytes!("../assets/tray_icon_dark.rgba").to_vec()
    };
    (Icon::from_rgba(rgba, SIZE, SIZE).expect("valid RGBA icon"), use_white)
}

/// Opens the native Windows Color Picker dialog and returns the chosen RgbColor.
fn pick_custom_color(initial: RgbColor) -> Option<RgbColor> {
    let mut custom_colors = [0u32; 16];
    let init_bgr = (initial.r as u32) | ((initial.g as u32) << 8) | ((initial.b as u32) << 16);
    let mut cc: CHOOSECOLORW = unsafe { std::mem::zeroed() };
    cc.lStructSize = std::mem::size_of::<CHOOSECOLORW>() as u32;
    cc.rgbResult = init_bgr;
    cc.lpCustColors = custom_colors.as_mut_ptr();
    cc.Flags = CC_FULLOPEN | CC_RGBINIT | CC_ANYCOLOR;

    let ok = unsafe { ChooseColorW(&mut cc) };
    if ok != 0 {
        let r = (cc.rgbResult & 0xFF) as u8;
        let g = ((cc.rgbResult >> 8) & 0xFF) as u8;
        let b = ((cc.rgbResult >> 16) & 0xFF) as u8;
        Some(RgbColor::new(r, g, b))
    } else {
        None
    }
}

/// Opens the native Windows file picker to select `fan-bridge.exe`.
fn pick_fan_bridge_exe() -> Option<String> {
    let filter: Vec<u16> = "Executable (*.exe)\0*.exe\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = "选择 fan-bridge.exe\0".encode_utf16().collect();
    let mut file_buf = vec![0u16; 1024];

    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok != 0 {
        let end = file_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(file_buf.len());
        Some(String::from_utf16_lossy(&file_buf[..end]))
    } else {
        None
    }
}

struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    let name: Vec<u16> = "Local\\GigabyteRgbTraySingleInstance\0".encode_utf16().collect();
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
        if handle.is_null() {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(handle);
            return None;
        }
        Some(SingleInstanceGuard(handle))
    }
}

fn main() {
    let Some(_instance_guard) = acquire_single_instance() else {
        eprintln!("[App] Another instance of gigabyte-rgb-tray is already running.");
        return;
    };

    let mut cfg = AppConfig::load();
    let (rgb_tx, backend_name) = spawn_rgb_worker(cfg.clone());
    let (fan_tx, fan_telemetry) = spawn_fan_worker(
        cfg.fan_profile,
        cfg.fan_curves.clone(),
        cfg.fan_bridge_path.clone(),
    );

    // Build tray menu
    let menu = Menu::new();
    let status_item = MenuItem::new(format!("后端: {backend_name}"), false, None);
    let _ = menu.append(&status_item);
    let _ = menu.append(&PredefinedMenuItem::separator());

    let mut mode_items: Vec<(LightingMode, CheckMenuItem)> = Vec::new();
    for &m in LightingMode::ALL {
        let item = CheckMenuItem::new(m.label(), true, cfg.mode == m, None);
        let _ = menu.append(&item);
        mode_items.push((m, item));
    }

    let _ = menu.append(&PredefinedMenuItem::separator());

    // Color preset submenu
    let color_submenu = Submenu::new("纯色预设 (Color)", true);
    let mut color_items: Vec<(usize, CheckMenuItem)> = Vec::new();
    for (idx, (label, _)) in COLOR_PRESETS.iter().enumerate() {
        let item = CheckMenuItem::new(*label, true, cfg.color_preset_index == idx, None);
        let _ = color_submenu.append(&item);
        color_items.push((idx, item));
    }
    let _ = color_submenu.append(&PredefinedMenuItem::separator());
    let custom_color_item = MenuItem::new("自定义颜色 (Custom RGB)...", true, None);
    let custom_color_id: MenuId = custom_color_item.id().clone();
    let _ = color_submenu.append(&custom_color_item);
    let _ = menu.append(&color_submenu);

    // Fan control submenu
    let fan_submenu = Submenu::new("风扇曲线 (Fan Control)", true);
    let mut fan_items: Vec<(FanProfile, CheckMenuItem)> = Vec::new();
    for &p in FanProfile::ALL {
        let item = CheckMenuItem::new(p.label(), true, cfg.fan_profile == p, None);
        let _ = fan_submenu.append(&item);
        fan_items.push((p, item));
    }
    let _ = fan_submenu.append(&PredefinedMenuItem::separator());
    let bridge_path_item = MenuItem::new("选择 fan-bridge.exe 路径...", true, None);
    let bridge_path_id: MenuId = bridge_path_item.id().clone();
    let _ = fan_submenu.append(&bridge_path_item);
    let _ = menu.append(&fan_submenu);

    let hotkey_hint = MenuItem::new(
        "快捷键: Ctrl+Alt+R 切模式 | Ctrl+Alt+C 换色 | Ctrl+Alt+O 开关 | Ctrl+Alt+F 切风扇",
        false,
        None,
    );
    let _ = menu.append(&hotkey_hint);
    let _ = menu.append(&PredefinedMenuItem::separator());

    let icon_theme_submenu = Submenu::new("托盘图标 (Tray Icon)", true);
    let mut icon_theme_items: Vec<(IconTheme, CheckMenuItem)> = Vec::new();
    for &t in IconTheme::ALL {
        let item = CheckMenuItem::new(t.label(), true, cfg.icon_theme == t, None);
        let _ = icon_theme_submenu.append(&item);
        icon_theme_items.push((t, item));
    }
    let _ = menu.append(&icon_theme_submenu);

    let dynamic_lighting_item = CheckMenuItem::new(
        "Windows 动态光效 (Dynamic Lighting)",
        true,
        dynamic_lighting::is_enabled(),
        None,
    );
    let dynamic_lighting_id: MenuId = dynamic_lighting_item.id().clone();
    let _ = menu.append(&dynamic_lighting_item);

    let open_config_item = MenuItem::new("打开配置文件 (config.json)", true, None);
    let open_config_id: MenuId = open_config_item.id().clone();
    let _ = menu.append(&open_config_item);

    let open_config_dir_item = MenuItem::new("打开配置目录 (AppData)", true, None);
    let open_config_dir_id: MenuId = open_config_dir_item.id().clone();
    let _ = menu.append(&open_config_dir_item);

    let autostart_item = CheckMenuItem::new(
        "开机自启动 (Launch at Startup)",
        true,
        autostart::is_enabled(),
        None,
    );
    let autostart_id: MenuId = autostart_item.id().clone();
    let _ = menu.append(&autostart_item);

    let quit_item = MenuItem::new("退出 (Exit)", true, None);
    let quit_id: MenuId = quit_item.id().clone();
    let _ = menu.append(&quit_item);

    let (initial_icon, mut current_icon_white) = build_tray_icon(cfg.icon_theme);
    let tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip(format!("Gigabyte RGB Tray - {}", cfg.mode.label()))
        .with_icon(initial_icon)
        .build()
        .expect("Failed to create tray icon");

    // Register global hotkeys
    let hk_manager = GlobalHotKeyManager::new().expect("Failed to init global hotkey manager");
    let hk_next_mode = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyR);
    let hk_next_color = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyC);
    let hk_toggle_power = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyO);
    let hk_next_fan = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyF);

    let _ = hk_manager.register(hk_next_mode);
    let _ = hk_manager.register(hk_next_color);
    let _ = hk_manager.register(hk_toggle_power);
    let _ = hk_manager.register(hk_next_fan);

    let hk_mode_id = hk_next_mode.id();
    let hk_color_id = hk_next_color.id();
    let hk_power_id = hk_toggle_power.id();
    let hk_fan_id = hk_next_fan.id();

    let apply_and_sync = |cfg: &mut AppConfig, new_mode: LightingMode| {
        if new_mode != LightingMode::Off {
            cfg.last_on_mode = new_mode;
        }
        cfg.mode = new_mode;
        cfg.save();

        for (m, item) in &mode_items {
            item.set_checked(*m == cfg.mode);
        }
        let effective_brightness = if matches!(
            cfg.mode,
            LightingMode::MusicReactive | LightingMode::MusicReactiveRainbow
        ) {
            cfg.brightness
        } else {
            255
        };
        let _ = rgb_tx.send(RgbCommand::Apply {
            mode: cfg.mode,
            color: cfg.color,
            brightness: effective_brightness,
            speed: cfg.speed,
        });
    };

    let apply_fan_and_sync = |cfg: &mut AppConfig, new_profile: FanProfile| {
        cfg.fan_profile = new_profile;
        cfg.save();
        for (p, item) in &fan_items {
            item.set_checked(*p == cfg.fan_profile);
        }
        let _ = fan_tx.send(FanCommand::SetProfile(cfg.fan_profile, cfg.fan_curves.clone()));
    };

    // Background poller for tray menu & global hotkey events, posting WM_QUIT on exit
    let menu_rx = MenuEvent::receiver();
    let hk_rx = GlobalHotKeyEvent::receiver();
    let mut last_tooltip_update = Instant::now();
    let mut last_main_wall = std::time::SystemTime::now();

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        // Process any pending menu events
        while let Ok(event) = menu_rx.try_recv() {
            if event.id == quit_id {
                let _ = rgb_tx.send(RgbCommand::Shutdown);
                let _ = fan_tx.send(FanCommand::Shutdown);
                unsafe { PostQuitMessage(0) };
                break;
            }
            if event.id == open_config_id {
                let path = AppConfig::config_path();
                if !path.exists() {
                    cfg.save();
                }
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("cmd")
                    .args(["/C", "start", ""])
                    .arg(&path)
                    .creation_flags(0x08000000)
                    .spawn();
                continue;
            }
            if event.id == open_config_dir_id {
                let path = AppConfig::config_path();
                if !path.exists() {
                    cfg.save();
                }
                if let Some(dir) = path.parent() {
                    let _ = std::process::Command::new("explorer").arg(dir).spawn();
                }
                continue;
            }
            if event.id == dynamic_lighting_id {
                let target = !dynamic_lighting::is_enabled();
                if let Err(e) = dynamic_lighting::set_enabled(target) {
                    eprintln!("[DynamicLighting] Failed to update registry: {e}");
                }
                dynamic_lighting_item.set_checked(dynamic_lighting::is_enabled());
                continue;
            }
            if event.id == autostart_id {
                let target = !autostart::is_enabled();
                if let Err(e) = autostart::set_enabled(target) {
                    eprintln!("[Autostart] Failed to update registry: {e}");
                }
                autostart_item.set_checked(autostart::is_enabled());
                continue;
            }
            if event.id == bridge_path_id {
                if let Some(path) = pick_fan_bridge_exe() {
                    cfg.fan_bridge_path = Some(path.clone());
                    cfg.save();
                    let _ = fan_tx.send(FanCommand::SetBridgePath(Some(path)));
                }
                continue;
            }
            if let Some(&(t, _)) = icon_theme_items
                .iter()
                .find(|(_, item)| *item.id() == event.id)
            {
                cfg.icon_theme = t;
                cfg.save();
                for (theme, item) in &icon_theme_items {
                    item.set_checked(*theme == t);
                }
                let (icon, is_white) = build_tray_icon(cfg.icon_theme);
                let _ = tray_icon.set_icon(Some(icon));
                current_icon_white = is_white;
                continue;
            }
            if let Some(&(m, _)) = mode_items.iter().find(|(_, item)| *item.id() == event.id) {
                apply_and_sync(&mut cfg, m);
            } else if let Some(&(p, _)) = fan_items.iter().find(|(_, item)| *item.id() == event.id) {
                apply_fan_and_sync(&mut cfg, p);
            } else if event.id == custom_color_id {
                if let Some(picked) = pick_custom_color(cfg.color) {
                    cfg.color = picked;
                    cfg.color_hex = Some(format!("#{:02X}{:02X}{:02X}", picked.r, picked.g, picked.b));
                    for (_, item) in &color_items {
                        item.set_checked(false);
                    }
                    let target_mode = if cfg.mode == LightingMode::Off {
                        LightingMode::Static
                    } else {
                        cfg.mode
                    };
                    apply_and_sync(&mut cfg, target_mode);
                }
            } else if let Some(&(idx, _)) =
                color_items.iter().find(|(_, item)| *item.id() == event.id)
            {
                cfg.color_preset_index = idx;
                cfg.color = COLOR_PRESETS[idx].1;
                cfg.color_hex = None;
                for (i, item) in &color_items {
                    item.set_checked(*i == idx);
                }
                let target_mode = if cfg.mode == LightingMode::Off {
                    LightingMode::Static
                } else {
                    cfg.mode
                };
                apply_and_sync(&mut cfg, target_mode);
            }
        }

        // Process any pending global hotkey events
        while let Ok(event) = hk_rx.try_recv() {
            if event.state != HotKeyState::Pressed {
                continue;
            }
            if event.id == hk_mode_id {
                let next = cfg.mode.next_in_cycle();
                apply_and_sync(&mut cfg, next);
            } else if event.id == hk_color_id {
                let next_idx = (cfg.color_preset_index + 1) % COLOR_PRESETS.len();
                cfg.color_preset_index = next_idx;
                cfg.color = COLOR_PRESETS[next_idx].1;
                for (i, item) in &color_items {
                    item.set_checked(*i == next_idx);
                }
                let current_mode = cfg.mode;
                apply_and_sync(&mut cfg, current_mode);
            } else if event.id == hk_power_id {
                let next = if cfg.mode == LightingMode::Off {
                    cfg.last_on_mode
                } else {
                    LightingMode::Off
                };
                apply_and_sync(&mut cfg, next);
            } else if event.id == hk_fan_id {
                let next = cfg.fan_profile.next_in_cycle();
                apply_fan_and_sync(&mut cfg, next);
            }
        }

        if last_tooltip_update.elapsed() >= Duration::from_secs(2) {
            last_tooltip_update = Instant::now();
            if let Ok(elapsed) = last_main_wall.elapsed() {
                if elapsed >= Duration::from_secs(8) {
                    // Main loop detected wake from sleep/hibernate -> force RGB HID reconnect & re-init
                    let _ = rgb_tx.send(RgbCommand::Reconnect);
                }
            }
            last_main_wall = std::time::SystemTime::now();
            if cfg.icon_theme == IconTheme::Auto {
                let want_white = dynamic_lighting::is_system_dark_mode();
                if want_white != current_icon_white {
                    let (icon, is_white) = build_tray_icon(cfg.icon_theme);
                    let _ = tray_icon.set_icon(Some(icon));
                    current_icon_white = is_white;
                }
            }
            if let Ok(t) = fan_telemetry.lock() {
                if t.bridge_ready {
                    let cpu = t.cpu_temp.map_or("--".to_string(), |v| format!("{v:.0}°C"));
                    let gpu = t.gpu_temp.map_or("--".to_string(), |v| format!("{v:.0}°C"));
                    let rpm = t.max_rpm.map_or("--".to_string(), |v| format!("{v:.0} RPM"));
                    let tip = format!(
                        "RGB: {} | 风扇: {}\nCPU {} | GPU {} | {}",
                        cfg.mode.label(),
                        cfg.fan_profile.short_label(),
                        cpu,
                        gpu,
                        rpm
                    );
                    let _ = tray_icon.set_tooltip(Some(tip));
                }
            }
        }

        // Pump Win32 message queue (non-blocking check + brief sleep to keep tray/hotkey responsive)
        unsafe {
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
}
