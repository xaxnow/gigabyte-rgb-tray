use std::error::Error;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use super::{LightingMode, RgbBackend, RgbColor};

const OPENRGB_MAGIC: &[u8; 4] = b"ORGB";
const PROTOCOL_VERSION: u32 = 3;

mod pkt_id {
    pub const REQUEST_CONTROLLER_COUNT: u32 = 0;
    pub const SET_CLIENT_NAME: u32 = 50;
    pub const SET_PROTOCOL_VERSION: u32 = 40;
    pub const RGBCONTROLLER_UPDATELEDS: u32 = 1050;
}

/// Minimal OpenRGB SDK TCP client.
/// Useful when controlling Gigabyte GPUs / RGB RAM alongside the motherboard.
pub struct OpenRgbBackend {
    stream: TcpStream,
    controller_count: u32,
}

impl OpenRgbBackend {
    pub fn connect(addr: &str) -> Result<Self, Box<dyn Error>> {
        let stream = TcpStream::connect_timeout(&addr.parse()?, Duration::from_millis(800))?;
        stream.set_read_timeout(Some(Duration::from_millis(800)))?;
        stream.set_write_timeout(Some(Duration::from_millis(800)))?;

        let mut client = Self {
            stream,
            controller_count: 0,
        };
        client.send_packet(0, pkt_id::SET_PROTOCOL_VERSION, &PROTOCOL_VERSION.to_le_bytes())?;
        let _ = client.read_packet();

        let mut name = b"gigabyte-rgb-tray\0".to_vec();
        client.send_packet(0, pkt_id::SET_CLIENT_NAME, &name)?;
        name.clear();

        client.send_packet(0, pkt_id::REQUEST_CONTROLLER_COUNT, &[])?;
        let (_, _, data) = client.read_packet()?;
        if data.len() >= 4 {
            client.controller_count = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        }
        Ok(client)
    }

    fn send_packet(&mut self, dev_idx: u32, id: u32, data: &[u8]) -> Result<(), Box<dyn Error>> {
        let mut header = [0u8; 16];
        header[0..4].copy_from_slice(OPENRGB_MAGIC);
        header[4..8].copy_from_slice(&dev_idx.to_le_bytes());
        header[8..12].copy_from_slice(&id.to_le_bytes());
        header[12..16].copy_from_slice(&(data.len() as u32).to_le_bytes());
        self.stream.write_all(&header)?;
        if !data.is_empty() {
            self.stream.write_all(data)?;
        }
        Ok(())
    }

    fn read_packet(&mut self) -> Result<(u32, u32, Vec<u8>), Box<dyn Error>> {
        let mut header = [0u8; 16];
        self.stream.read_exact(&mut header)?;
        if &header[0..4] != OPENRGB_MAGIC {
            return Err("Invalid OpenRGB packet magic".into());
        }
        let dev_idx = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
        let id = u32::from_le_bytes([header[8], header[9], header[10], header[11]]);
        let len = u32::from_le_bytes([header[12], header[13], header[14], header[15]]) as usize;
        let mut data = vec![0u8; len];
        if len > 0 {
            self.stream.read_exact(&mut data)?;
        }
        Ok((dev_idx, id, data))
    }

    fn broadcast_solid(&mut self, color: RgbColor) -> Result<(), Box<dyn Error>> {
        // Fill up to 120 LEDs per controller (OpenRGB ignores excess or pads safely when using UpdateLEDs,
        // though querying exact LED count per controller can be added if needed).
        const LED_COUNT: usize = 64;
        let mut payload = Vec::with_capacity(4 + 2 + LED_COUNT * 4);
        let data_size = (2 + LED_COUNT * 4) as u32;
        payload.extend_from_slice(&data_size.to_le_bytes());
        payload.extend_from_slice(&(LED_COUNT as u16).to_le_bytes());
        for _ in 0..LED_COUNT {
            payload.push(color.r);
            payload.push(color.g);
            payload.push(color.b);
            payload.push(0);
        }

        for idx in 0..self.controller_count {
            self.send_packet(idx, pkt_id::RGBCONTROLLER_UPDATELEDS, &payload)?;
        }
        Ok(())
    }
}

impl RgbBackend for OpenRgbBackend {
    fn name(&self) -> &str {
        "OpenRGB SDK (TCP 6742)"
    }

    fn apply_mode(
        &mut self,
        mode: LightingMode,
        color: RgbColor,
        brightness: u8,
        _speed: u8,
    ) -> Result<(), Box<dyn Error>> {
        let c = match mode {
            LightingMode::Off => RgbColor::new(0, 0, 0),
            _ => color.scale(brightness),
        };
        self.broadcast_solid(c)
    }

    fn set_direct_color(&mut self, color: RgbColor) -> Result<(), Box<dyn Error>> {
        self.broadcast_solid(color)
    }
}
