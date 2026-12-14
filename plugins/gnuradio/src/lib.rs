//! GNU Radio plugin: compile `.grc` with `grcc`, run as child process, ZMQ I/O.
//!
//! Core connects module RX audio out to the other module's TX audio in for relaying.

use parking_lot::Mutex;
use repeater_core::engine::FlowgraphRunner;
use repeater_core::error::{Error, Result};
use repeater_core::module::ModuleId;
use repeater_core::plugin::{Command, Plugin, PluginContext, PluginResponse, UserInfo};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as ProcCommand, Stdio};
use std::sync::Arc;

/// Default ZMQ base port; module N uses base+N for RX out and base+100+N for TX in.
pub const ZMQ_BASE_PORT: u16 = 54000;

pub fn zmq_rx_out_endpoint(module: ModuleId) -> String {
    format!("tcp://127.0.0.1:{}", ZMQ_BASE_PORT + module as u16)
}

pub fn zmq_tx_in_endpoint(module: ModuleId) -> String {
    format!("tcp://127.0.0.1:{}", ZMQ_BASE_PORT + 100 + module as u16)
}

struct RunningGraph {
    child: Option<Child>,
    #[allow(dead_code)]
    path: PathBuf,
    #[allow(dead_code)]
    compiled: PathBuf,
}

/// Runs flowgraphs via `grcc` + python child processes.
pub struct GnuRadioRunner {
    processes: Mutex<HashMap<ModuleId, RunningGraph>>,
    /// When true, skip actually spawning grcc (unit tests / no GR).
    dry_run: bool,
    work_dir: PathBuf,
}

impl GnuRadioRunner {
    pub fn new(work_dir: PathBuf, dry_run: bool) -> Self {
        Self {
            processes: Mutex::new(HashMap::new()),
            dry_run,
            work_dir,
        }
    }

    pub fn dry_run_default() -> Self {
        let dry =
            std::env::var("REPEATER_GR_DRY_RUN").ok().as_deref() == Some("1") || !grcc_available();
        Self::new(std::env::temp_dir().join("repeater-gr"), dry)
    }

    fn compile_grc(&self, path: &Path) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.work_dir)?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| Error::InvalidFlowgraph("bad file name".into()))?;
        let out_py = self.work_dir.join(format!("{stem}.py"));

        if self.dry_run {
            // Write a stub python that immediately exits successfully.
            std::fs::write(
                &out_py,
                format!(
                    "#!/usr/bin/env python3\n# dry-run stub for {}\nprint('dry-run ok')\n",
                    path.display()
                ),
            )?;
            return Ok(out_py);
        }

        let status = ProcCommand::new("grcc")
            .arg("-o")
            .arg(&self.work_dir)
            .arg(path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .status()
            .map_err(|e| Error::InvalidFlowgraph(format!("failed to run grcc: {e}")))?;

        if !status.success() {
            return Err(Error::InvalidFlowgraph(format!(
                "grcc failed for {}",
                path.display()
            )));
        }

        if !out_py.exists() {
            // grcc may nest output; search
            if let Ok(entries) = std::fs::read_dir(&self.work_dir) {
                for ent in entries.flatten() {
                    let p = ent.path();
                    if p.extension().and_then(|e| e.to_str()) == Some("py")
                        && p.file_stem().and_then(|s| s.to_str()) == Some(stem)
                    {
                        return Ok(p);
                    }
                }
            }
            return Err(Error::InvalidFlowgraph(format!(
                "grcc did not produce {}",
                out_py.display()
            )));
        }
        Ok(out_py)
    }

    fn spawn_python(&self, py: &Path, module: ModuleId) -> Result<Option<Child>> {
        if self.dry_run {
            return Ok(None);
        }
        let child = ProcCommand::new("python3")
            .arg(py)
            .env("REPEATER_MODULE", module.to_string())
            .env("REPEATER_ZMQ_RX_OUT", zmq_rx_out_endpoint(module))
            .env("REPEATER_ZMQ_TX_IN", zmq_tx_in_endpoint(module))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| Error::Plugin(format!("failed to spawn flowgraph: {e}")))?;
        Ok(Some(child))
    }
}

impl FlowgraphRunner for GnuRadioRunner {
    fn load(&self, path: &Path, module: ModuleId) -> Result<()> {
        self.unload(module)?;
        let compiled = self.compile_grc(path)?;
        let child = self.spawn_python(&compiled, module)?;
        self.processes.lock().insert(
            module,
            RunningGraph {
                child,
                path: path.to_path_buf(),
                compiled,
            },
        );
        Ok(())
    }

    fn unload(&self, module: ModuleId) -> Result<()> {
        if let Some(mut rg) = self.processes.lock().remove(&module) {
            if let Some(ref mut child) = rg.child {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        Ok(())
    }
}

fn grcc_available() -> bool {
    ProcCommand::new("grcc")
        .arg("--help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Software ZMQ audio relay between two modules (sim / integration tests).
#[derive(Debug, Default)]
pub struct AudioRelay {
    /// module -> last audio frame (f32 samples) or IQ bytes
    buffers: Mutex<HashMap<ModuleId, Vec<f32>>>,
    /// digital payload relay for M17 tests
    payloads: Mutex<HashMap<ModuleId, Vec<u8>>>,
}

impl AudioRelay {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn inject_audio(&self, module: ModuleId, samples: Vec<f32>) {
        self.buffers.lock().insert(module, samples);
    }

    pub fn take_audio(&self, module: ModuleId) -> Option<Vec<f32>> {
        self.buffers.lock().remove(&module)
    }

    /// Relay RX-out of `from` into TX-in of `to`.
    pub fn relay(&self, from: ModuleId, to: ModuleId) {
        let mut buffers = self.buffers.lock();
        if let Some(samples) = buffers.get(&from).cloned() {
            buffers.insert(to, samples);
        }
        let mut payloads = self.payloads.lock();
        if let Some(p) = payloads.get(&from).cloned() {
            payloads.insert(to, p);
        }
    }

    pub fn inject_payload(&self, module: ModuleId, payload: Vec<u8>) {
        self.payloads.lock().insert(module, payload);
    }

    pub fn take_payload(&self, module: ModuleId) -> Option<Vec<u8>> {
        self.payloads.lock().remove(&module)
    }

    pub fn peek_payload(&self, module: ModuleId) -> Option<Vec<u8>> {
        self.payloads.lock().get(&module).cloned()
    }
}

/// Detect a tone near `freq_hz` in a real signal sampled at `sample_rate`.
/// Returns estimated SNR in dB via quadrature correlation against a reference tone.
pub fn detect_tone_snr(samples: &[f32], sample_rate: f32, freq_hz: f32) -> f64 {
    if samples.len() < 16 {
        return -100.0;
    }
    let n = samples.len() as f64;
    let mut i_acc = 0.0f64;
    let mut q_acc = 0.0f64;
    let mut total = 0.0f64;
    for (idx, &x) in samples.iter().enumerate() {
        let t = idx as f64 / sample_rate as f64;
        let phase = 2.0 * std::f64::consts::PI * freq_hz as f64 * t;
        let xv = x as f64;
        i_acc += xv * phase.cos();
        q_acc += xv * phase.sin();
        total += xv * xv;
    }
    // Coherent tone power estimate (Parseval-style for single bin).
    let tone_power = 2.0 * (i_acc * i_acc + q_acc * q_acc) / n;
    let noise_power = (total - tone_power).max(1e-12);
    10.0 * (tone_power.max(1e-12) / noise_power).log10()
}

/// Generate a 1 kHz tone for injection tests.
pub fn generate_tone(sample_rate: f32, freq_hz: f32, duration_s: f32, amplitude: f32) -> Vec<f32> {
    let n = (sample_rate * duration_s) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / sample_rate;
            amplitude * (2.0 * std::f32::consts::PI * freq_hz * t).sin()
        })
        .collect()
}

pub struct GnuRadioPlugin {
    runner: Arc<GnuRadioRunner>,
    pub relay: Arc<AudioRelay>,
}

impl GnuRadioPlugin {
    pub fn new(runner: Arc<GnuRadioRunner>, relay: Arc<AudioRelay>) -> Self {
        Self { runner, relay }
    }

    pub fn runner(&self) -> Arc<GnuRadioRunner> {
        self.runner.clone()
    }
}

impl Plugin for GnuRadioPlugin {
    fn name(&self) -> &str {
        "gnuradio"
    }

    fn init(&mut self, ctx: &mut PluginContext) -> Result<()> {
        ctx.logs.info(format!(
            "gnuradio plugin init (dry_run={})",
            self.runner.dry_run
        ));
        Ok(())
    }

    fn handle_command(
        &mut self,
        cmd: &Command,
        _user: &UserInfo,
    ) -> Result<Option<PluginResponse>> {
        match cmd {
            Command::Raw { line } => {
                let parts: Vec<&str> = line.split_whitespace().collect();
                match parts.as_slice() {
                    ["gr", "status"] => {
                        let n = self.runner.processes.lock().len();
                        Ok(Some(PluginResponse::ok(format!("running_flowgraphs={n}"))))
                    }
                    ["gr", "relay", from_s, to_s] => {
                        let from: ModuleId =
                            from_s.parse().map_err(|_| Error::msg("bad module"))?;
                        let to: ModuleId = to_s.parse().map_err(|_| Error::msg("bad module"))?;
                        self.relay.relay(from, to);
                        Ok(Some(PluginResponse::ok(format!(
                            "relayed audio/payload module {from} -> {to}"
                        ))))
                    }
                    _ => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }

    fn shutdown(&mut self) -> Result<()> {
        let mut procs = self.runner.processes.lock();
        for (_, mut rg) in procs.drain() {
            if let Some(ref mut child) = rg.child {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_detection_finds_1khz() {
        let sr = 48000.0;
        let samples = generate_tone(sr, 1000.0, 0.5, 0.8);
        let snr = detect_tone_snr(&samples, sr, 1000.0);
        assert!(snr > 10.0, "snr was {snr}");
    }

    #[test]
    fn dry_run_load() {
        let dir = tempfile::tempdir().unwrap();
        let grc = dir.path().join("t.grc");
        std::fs::write(&grc, "name: rx_freq\nvalue: '145e6'\n").unwrap();
        let runner = GnuRadioRunner::new(dir.path().join("out"), true);
        runner.load(&grc, 1).unwrap();
        runner.unload(1).unwrap();
    }
}
