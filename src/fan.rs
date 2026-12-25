use serde::Deserialize;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::config::{FanCurves, FanProfile};

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Default)]
pub struct FanTelemetry {
    pub bridge_ready: bool,
    pub cpu_temp: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub max_rpm: Option<f32>,
    pub target_duty: Option<f32>,
}

pub enum FanCommand {
    SetProfile(FanProfile, FanCurves),
    SetBridgePath(Option<String>),
    Shutdown,
}

#[derive(Deserialize)]
struct PollResponse {
    cpu_temp: Option<f32>,
    gpu_temp: Option<f32>,
    #[serde(default)]
    fans: Vec<FanReading>,
}

#[derive(Deserialize)]
struct FanReading {
    rpm: f32,
}

fn find_bridge_exe(custom_path: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = custom_path {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Some(pb);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let next_to = dir.join("fan-bridge.exe");
            if next_to.exists() {
                return Some(next_to);
            }
        }
    }
    let candidates = [
        "fan-bridge/bin/Release/net10.0-windows/win-x64/publish/fan-bridge.exe",
        "fan-bridge/bin/Release/net10.0-windows/win-x64/fan-bridge.exe",
        "fan-bridge/bin/Release/net10.0-windows/fan-bridge.exe",
        "fan-bridge/bin/Debug/net10.0-windows/fan-bridge.exe",
    ];
    for c in candidates {
        let p = PathBuf::from(c);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

struct BridgeProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl BridgeProcess {
    fn spawn(custom_path: Option<&str>) -> Option<Self> {
        let mut cmd = if let Some(exe) = find_bridge_exe(custom_path) {
            Command::new(exe)
        } else if PathBuf::from("fan-bridge/fan-bridge.csproj").exists() {
            let mut c = Command::new("dotnet");
            c.args(["run", "--project", "fan-bridge/fan-bridge.csproj", "-c", "Release"]);
            c
        } else {
            return None;
        };

        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd.spawn().ok()?;
        let stdin = child.stdin.take()?;
        let stdout = BufReader::new(child.stdout.take()?);
        Some(Self {
            child,
            stdin,
            stdout,
        })
    }

    fn request(&mut self, json_line: &str) -> Option<String> {
        writeln!(self.stdin, "{json_line}").ok()?;
        self.stdin.flush().ok()?;
        let mut resp = String::new();
        self.stdout.read_line(&mut resp).ok()?;
        if resp.is_empty() {
            None
        } else {
            Some(resp)
        }
    }
}

impl Drop for BridgeProcess {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "{{\"cmd\":\"quit\"}}");
        let _ = self.stdin.flush();
        let _ = self.child.wait();
    }
}

pub fn spawn_fan_worker(
    initial_profile: FanProfile,
    initial_curves: FanCurves,
    initial_bridge_path: Option<String>,
) -> (Sender<FanCommand>, Arc<Mutex<FanTelemetry>>) {
    let (tx, rx) = mpsc::channel::<FanCommand>();
    let telemetry = Arc::new(Mutex::new(FanTelemetry::default()));
    let telemetry_clone = Arc::clone(&telemetry);

    thread::spawn(move || {
        let mut bridge = BridgeProcess::spawn(initial_bridge_path.as_deref());
        if let Ok(mut t) = telemetry_clone.lock() {
            t.bridge_ready = bridge.is_some();
        }
        if bridge.is_none() {
            eprintln!("[Fan] fan-bridge not found/built; fan control disabled.");
        }

        let mut profile = initial_profile;
        let mut curves = initial_curves;
        let mut last_temp_for_hysteresis: Option<f32> = None;
        let mut last_applied_duty: Option<f32> = None;

        loop {
            while let Ok(cmd) = rx.try_recv() {
                match cmd {
                    FanCommand::SetProfile(new_profile, new_curves) => {
                        profile = new_profile;
                        curves = new_curves;
                        last_temp_for_hysteresis = None;
                        if profile == FanProfile::BiosDefault {
                            last_applied_duty = None;
                            if let Some(ref mut b) = bridge {
                                let _ = b.request("{\"cmd\":\"restore\"}");
                            }
                        }
                    }
                    FanCommand::SetBridgePath(new_path) => {
                        if let Some(ref mut b) = bridge {
                            let _ = b.request("{\"cmd\":\"restore\"}");
                        }
                        bridge = BridgeProcess::spawn(new_path.as_deref());
                        last_temp_for_hysteresis = None;
                        last_applied_duty = None;
                        if let Ok(mut t) = telemetry_clone.lock() {
                            t.bridge_ready = bridge.is_some();
                            if bridge.is_none() {
                                t.cpu_temp = None;
                                t.gpu_temp = None;
                                t.max_rpm = None;
                                t.target_duty = None;
                            }
                        }
                    }
                    FanCommand::Shutdown => {
                        if let Some(ref mut b) = bridge {
                            let _ = b.request("{\"cmd\":\"restore\"}");
                        }
                        return;
                    }
                }
            }

            if let Some(ref mut b) = bridge {
                if let Some(raw) = b.request("{\"cmd\":\"poll\"}") {
                    if let Ok(parsed) = serde_json::from_str::<PollResponse>(&raw) {
                        let max_rpm = parsed
                            .fans
                            .iter()
                            .map(|f| f.rpm)
                            .fold(None, |acc: Option<f32>, r| {
                                Some(acc.map_or(r, |a| a.max(r)))
                            });

                        let control_temp = match (parsed.cpu_temp, parsed.gpu_temp) {
                            (Some(c), Some(g)) => Some(c.max(g)),
                            (Some(c), None) => Some(c),
                            (None, Some(g)) => Some(g),
                            (None, None) => None,
                        };

                        let mut applied_duty = last_applied_duty;

                        if let Some(temp) = control_temp {
                            if let Some(raw_duty) = curves.eval(profile, temp) {
                                // 2°C hysteresis to avoid fan hunting
                                let should_update = match last_temp_for_hysteresis {
                                    None => true,
                                    Some(prev_t) => (temp - prev_t).abs() >= 2.0,
                                };
                                if should_update {
                                    last_temp_for_hysteresis = Some(temp);
                                    let rounded = raw_duty.round();
                                    if last_applied_duty != Some(rounded) {
                                        let req = format!("{{\"cmd\":\"set_all\",\"duty\":{rounded}}}");
                                        let _ = b.request(&req);
                                        last_applied_duty = Some(rounded);
                                        applied_duty = Some(rounded);
                                    }
                                }
                            }
                        }

                        if let Ok(mut t) = telemetry_clone.lock() {
                            t.cpu_temp = parsed.cpu_temp;
                            t.gpu_temp = parsed.gpu_temp;
                            t.max_rpm = max_rpm;
                            t.target_duty = applied_duty;
                        }
                    }
                }
            }

            thread::sleep(Duration::from_millis(1500));
        }
    });

    (tx, telemetry)
}
