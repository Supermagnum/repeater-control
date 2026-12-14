//! Mean Well DRS-240-24 battery / PSU monitoring plugin (Modbus RTU).
//!
//! Production build talks RS-485 via a USB serial adapter (115200 8N1).
//! With feature `sim`, readings are generated in-process (no serial port).

use repeater_core::config::BatteryConfig;
use repeater_core::error::{Error, Result};
use repeater_core::event::Event;
use repeater_core::plugin::{Command, Plugin, PluginContext, PluginResponse, UserInfo};
use repeater_core::safety::BatteryState;
use std::time::{Duration, Instant};

/// Modbus holding / input register addresses (DRS series).
mod regs {
    pub const FAULT_STATUS: u16 = 0x0040;
    pub const READ_VIN: u16 = 0x0050;
    pub const READ_VOUT: u16 = 0x0060;
    pub const READ_IOUT: u16 = 0x0061;
    pub const READ_TEMPERATURE_1: u16 = 0x0062;
    pub const CHG_STATUS: u16 = 0x00B8;
    pub const SCALING_FACTOR: u16 = 0x00C0;
    pub const SYSTEM_STATUS: u16 = 0x00C3;
    pub const READ_VBAT: u16 = 0x00D3;
    pub const READ_IBAT: u16 = 0x00D4;
    pub const READ_BAT_TEMPERATURE: u16 = 0x00D5;
}

/// Decoded SCALING_FACTOR block (registers 0x00C0–0x00C2).
#[derive(Debug, Clone, Copy)]
pub struct ScalingFactors {
    pub vout: f64,
    pub iout: f64,
    pub vin: f64,
    pub temperature_1: f64,
}

impl Default for ScalingFactors {
    fn default() -> Self {
        // Typical DRS-240-24 defaults when nibble code is 0x5 / 0x6.
        Self {
            vout: 0.01,
            iout: 0.01,
            vin: 0.1,
            temperature_1: 0.1,
        }
    }
}

impl ScalingFactors {
    /// Parse three Modbus registers (6 bytes) as SCALING_FACTOR.
    pub fn from_registers(r0: u16, r1: u16, _r2: u16) -> Self {
        // Modbus register: high byte first on the wire = Mean Well Byte0, Byte1, …
        let byte0 = (r0 >> 8) as u8;
        let byte1 = (r0 & 0xFF) as u8;
        let byte2 = (r1 >> 8) as u8;
        Self {
            vout: nibble_factor(byte0 & 0x0F),
            iout: nibble_factor((byte0 >> 4) & 0x0F),
            vin: nibble_factor(byte1 & 0x0F),
            temperature_1: nibble_factor(byte2 & 0x0F),
        }
    }
}

fn nibble_factor(code: u8) -> f64 {
    match code {
        0x4 => 0.001,
        0x5 => 0.01,
        0x6 => 0.1,
        0x7 => 1.0,
        0x8 => 10.0,
        0x9 => 100.0,
        _ => 0.01, // sensible fallback when unsupported / reserved
    }
}

fn i16_reg(raw: u16) -> i16 {
    raw as i16
}

pub struct BatteryPlugin {
    cfg: BatteryConfig,
    sim: bool,
    last_poll: Option<Instant>,
    last_state: BatteryState,
    scaling: ScalingFactors,
    /// Set by `battery poll` so the next `tick` pushes into SafetyMonitor.
    pending_push: bool,
}

impl BatteryPlugin {
    pub fn new(cfg: BatteryConfig, sim: bool) -> Self {
        Self {
            cfg,
            sim,
            last_poll: None,
            last_state: BatteryState::default(),
            scaling: ScalingFactors::default(),
            pending_push: false,
        }
    }

    pub fn last_state(&self) -> &BatteryState {
        &self.last_state
    }

    fn due(&self, now: Instant) -> bool {
        match self.last_poll {
            None => true,
            Some(prev) => {
                now.duration_since(prev) >= Duration::from_secs(self.cfg.poll_interval_secs)
            }
        }
    }

    fn poll_reading(&mut self) -> Result<BatteryState> {
        if self.sim {
            return Ok(self.sim_reading());
        }
        self.poll_modbus()
    }

    fn sim_reading(&self) -> BatteryState {
        // Keep admin-overridden temp/state when present on last_state.
        let mut s = self.last_state.clone();
        if s.battery_v == 0.0 {
            s.battery_v = 27.2;
        }
        if s.input_v == 0.0 {
            s.input_v = 230.0;
        }
        if s.output_v == 0.0 {
            s.output_v = 27.2;
        }
        if s.internal_temp_c == 0.0 {
            s.internal_temp_c = 30.0;
        }
        // Mild charge current when not already discharging / AC-fail.
        if !s.ac_fail && s.battery_i == 0.0 {
            s.battery_i = 0.5;
        }
        s.fault_status = if s.ac_fail {
            BatteryState::FAULT_AC_FAIL
        } else {
            0
        };
        s.charge_status = if s.battery_i < 0.0 {
            BatteryState::CHG_DCM
        } else {
            0
        };
        s.system_status = if s.ac_fail { BatteryState::SYS_UPS } else { 0 };
        s.derive_flags()
    }

    fn poll_modbus(&mut self) -> Result<BatteryState> {
        let mut port = serialport::new(&self.cfg.port, 115_200)
            .data_bits(serialport::DataBits::Eight)
            .parity(serialport::Parity::None)
            .stop_bits(serialport::StopBits::One)
            .timeout(Duration::from_millis(500))
            .open()
            .map_err(|e| Error::Plugin(format!("battery serial {}: {e}", self.cfg.port)))?;

        let scale_regs = modbus_read(&mut *port, self.cfg.slave_id, 0x03, regs::SCALING_FACTOR, 3)?;
        self.scaling = ScalingFactors::from_registers(
            scale_regs[0],
            scale_regs.get(1).copied().unwrap_or(0),
            scale_regs.get(2).copied().unwrap_or(0),
        );

        let vin = modbus_read(&mut *port, self.cfg.slave_id, 0x04, regs::READ_VIN, 1)?[0];
        let vout = modbus_read(&mut *port, self.cfg.slave_id, 0x04, regs::READ_VOUT, 1)?[0];
        let iout = modbus_read(&mut *port, self.cfg.slave_id, 0x04, regs::READ_IOUT, 1)?[0];
        let itemp = modbus_read(
            &mut *port,
            self.cfg.slave_id,
            0x04,
            regs::READ_TEMPERATURE_1,
            1,
        )?[0];
        let vbat = modbus_read(&mut *port, self.cfg.slave_id, 0x04, regs::READ_VBAT, 1)?[0];
        let ibat = modbus_read(&mut *port, self.cfg.slave_id, 0x04, regs::READ_IBAT, 1)?[0];
        let btemp = modbus_read(
            &mut *port,
            self.cfg.slave_id,
            0x04,
            regs::READ_BAT_TEMPERATURE,
            1,
        )?[0];

        let fault = modbus_read(&mut *port, self.cfg.slave_id, 0x03, regs::FAULT_STATUS, 1)?[0];
        let chg = modbus_read(&mut *port, self.cfg.slave_id, 0x03, regs::CHG_STATUS, 1)?[0];
        let sys = modbus_read(&mut *port, self.cfg.slave_id, 0x03, regs::SYSTEM_STATUS, 1)?[0];

        let s = BatteryState {
            temperature_c: f64::from(i16_reg(btemp)) * self.scaling.temperature_1,
            state: String::new(),
            battery_v: f64::from(vbat) * self.scaling.vout,
            battery_i: f64::from(i16_reg(ibat)) * self.scaling.iout,
            internal_temp_c: f64::from(i16_reg(itemp)) * self.scaling.temperature_1,
            input_v: f64::from(vin) * self.scaling.vin,
            output_v: f64::from(vout) * self.scaling.vout,
            output_i: f64::from(i16_reg(iout)) * self.scaling.iout,
            fault_status: fault,
            charge_status: chg,
            system_status: sys,
            charging: false,
            discharging: false,
            on_battery: false,
            ac_fail: false,
        };
        Ok(s.derive_flags())
    }
}

impl Plugin for BatteryPlugin {
    fn name(&self) -> &str {
        "battery"
    }

    fn init(&mut self, ctx: &mut PluginContext) -> Result<()> {
        ctx.logs.info(format!(
            "battery plugin init (sim={}, port={}, slave=0x{:02X}, poll={}s)",
            self.sim, self.cfg.port, self.cfg.slave_id, self.cfg.poll_interval_secs
        ));
        if self.sim {
            let s = self.sim_reading();
            self.last_state = s.clone();
            ctx.push_battery(s);
        }
        Ok(())
    }

    fn handle_command(&mut self, cmd: &Command, user: &UserInfo) -> Result<Option<PluginResponse>> {
        match cmd {
            Command::Raw { line } => {
                let parts: Vec<&str> = line.split_whitespace().collect();
                match parts.as_slice() {
                    ["battery", "status"] => Ok(Some(
                        PluginResponse::ok(format!(
                            "battery V={:.2} I={:.2}A T={:.1}C state={} ac_fail={} on_battery={}",
                            self.last_state.battery_v,
                            self.last_state.battery_i,
                            self.last_state.temperature_c,
                            self.last_state.state,
                            self.last_state.ac_fail,
                            self.last_state.on_battery
                        ))
                        .with_data(serde_json::to_value(&self.last_state)?),
                    )),
                    ["battery", "poll"] if user.role.can_configure() => {
                        let s = self.poll_reading()?;
                        self.last_poll = Some(Instant::now());
                        self.last_state = s.clone();
                        self.pending_push = true;
                        Ok(Some(
                            PluginResponse::ok("battery polled")
                                .with_data(serde_json::to_value(&s)?),
                        ))
                    }
                    // Sim overrides used by engine builtins also update plugin cache.
                    ["battery", "temp", temp_s] if self.sim && user.role.can_configure() => {
                        let temp: f64 = temp_s
                            .parse()
                            .map_err(|_| Error::msg(format!("invalid temperature: {temp_s}")))?;
                        self.last_state.temperature_c = temp;
                        Ok(None) // let engine builtin also run
                    }
                    ["battery", "state", state] if self.sim && user.role.can_configure() => {
                        self.last_state.state = (*state).to_string();
                        if *state == "ac_fail" {
                            self.last_state.ac_fail = true;
                            self.last_state.fault_status = BatteryState::FAULT_AC_FAIL;
                        }
                        Ok(None)
                    }
                    _ => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }

    fn on_event(&mut self, event: &Event) -> Result<()> {
        let _ = event;
        Ok(())
    }

    fn tick(&mut self, ctx: &mut PluginContext) -> Result<()> {
        if self.pending_push {
            self.pending_push = false;
            ctx.push_battery(self.last_state.clone());
        }
        let now = Instant::now();
        if !self.due(now) {
            return Ok(());
        }
        match self.poll_reading() {
            Ok(s) => {
                self.last_poll = Some(now);
                self.last_state = s.clone();
                ctx.push_battery(s);
            }
            Err(e) => {
                ctx.logs.error(format!("battery poll failed: {e}"));
            }
        }
        Ok(())
    }
}

fn modbus_read(
    port: &mut dyn serialport::SerialPort,
    slave: u8,
    fc: u8,
    start: u16,
    qty: u16,
) -> Result<Vec<u16>> {
    let mut req = vec![
        slave,
        fc,
        (start >> 8) as u8,
        (start & 0xFF) as u8,
        (qty >> 8) as u8,
        (qty & 0xFF) as u8,
    ];
    let crc = crc16_modbus(&req);
    req.push((crc & 0xFF) as u8);
    req.push((crc >> 8) as u8);
    port.write_all(&req)
        .map_err(|e| Error::Plugin(format!("modbus write: {e}")))?;
    port.flush()
        .map_err(|e| Error::Plugin(format!("modbus flush: {e}")))?;

    let mut hdr = [0u8; 3];
    port.read_exact(&mut hdr)
        .map_err(|e| Error::Plugin(format!("modbus read hdr: {e}")))?;
    if hdr[0] != slave || hdr[1] != fc {
        return Err(Error::Plugin(format!(
            "modbus unexpected hdr {:02X?}",
            &hdr
        )));
    }
    let byte_count = hdr[2] as usize;
    let mut body = vec![0u8; byte_count + 2];
    port.read_exact(&mut body)
        .map_err(|e| Error::Plugin(format!("modbus read body: {e}")))?;
    let mut frame = Vec::with_capacity(3 + body.len());
    frame.extend_from_slice(&hdr);
    frame.extend_from_slice(&body[..byte_count]);
    let expect = crc16_modbus(&frame);
    let got = u16::from(body[byte_count]) | (u16::from(body[byte_count + 1]) << 8);
    if expect != got {
        return Err(Error::Plugin(format!(
            "modbus CRC mismatch expect={expect:04X} got={got:04X}"
        )));
    }
    let mut regs = Vec::with_capacity(byte_count / 2);
    for chunk in body[..byte_count].chunks_exact(2) {
        regs.push(u16::from(chunk[0]) << 8 | u16::from(chunk[1]));
    }
    Ok(regs)
}

fn crc16_modbus(data: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for b in data {
        crc ^= u16::from(*b);
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xA001;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_nibble_decode() {
        // r0 high=Byte0 (IOUT<<4|VOUT=0x55), low=Byte1 (VIN=0x06)
        // r1 high=Byte2 (TEMP=0x06)
        let s = ScalingFactors::from_registers(0x5506, 0x0600, 0);
        assert!((s.vout - 0.01).abs() < 1e-9);
        assert!((s.iout - 0.01).abs() < 1e-9);
        assert!((s.vin - 0.1).abs() < 1e-9);
        assert!((s.temperature_1 - 0.1).abs() < 1e-9);
    }

    #[test]
    fn sim_poll_produces_reading() {
        let mut p = BatteryPlugin::new(BatteryConfig::default(), true);
        let s = p.poll_reading().unwrap();
        assert!(s.battery_v > 0.0);
    }
}
