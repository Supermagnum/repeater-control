//! Repeater modules: power, temperature, loaded flowgraphs, TX state.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Maximum RF power in watts (PA saturates above this).
pub const MAX_POWER_W: f64 = 3.5;

/// Maximum number of modules in the simulation build.
pub const MAX_MODULES: u8 = 2;

pub type ModuleId = u8;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LoadedFlowgraph {
    pub path: PathBuf,
    pub file_name: String,
    pub rx_freq_mhz: Option<f64>,
    pub tx_freq_mhz: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModuleState {
    pub id: ModuleId,
    pub power_w: f64,
    pub pa_temp_c: f64,
    pub forward_power_w: f64,
    pub reflected_power_w: f64,
    pub swr: f64,
    /// Operating mode label (e.g. `nfm`, `m17`), derived from the loaded flowgraph.
    pub mode: String,
    pub tx_enabled: bool,
    pub tx_shutdown: bool,
    pub flowgraph: Option<LoadedFlowgraph>,
}

impl ModuleState {
    pub fn new(id: ModuleId) -> Self {
        Self {
            id,
            power_w: 1.0,
            pa_temp_c: 25.0,
            forward_power_w: 1.0,
            reflected_power_w: 0.0,
            swr: 1.0,
            mode: String::new(),
            tx_enabled: true,
            tx_shutdown: false,
            flowgraph: None,
        }
    }
}

#[derive(Debug)]
pub struct Module {
    state: ModuleState,
}

impl Module {
    pub fn new(id: ModuleId) -> Self {
        Self {
            state: ModuleState::new(id),
        }
    }

    pub fn id(&self) -> ModuleId {
        self.state.id
    }

    pub fn state(&self) -> &ModuleState {
        &self.state
    }

    pub fn set_power(&mut self, watts: f64) -> Result<()> {
        if watts > MAX_POWER_W {
            return Err(Error::PowerLimit {
                requested: watts,
                max: MAX_POWER_W,
            });
        }
        if watts < 0.0 {
            return Err(Error::msg("RF power cannot be negative"));
        }
        self.state.power_w = watts;
        self.state.forward_power_w = watts;
        Ok(())
    }

    pub fn set_rf_meter(
        &mut self,
        forward_power_w: f64,
        reflected_power_w: f64,
        swr: f64,
    ) -> Result<()> {
        if forward_power_w < 0.0 || reflected_power_w < 0.0 || swr < 1.0 {
            return Err(Error::msg("invalid RF meter values"));
        }
        self.state.forward_power_w = forward_power_w;
        self.state.reflected_power_w = reflected_power_w;
        self.state.swr = swr;
        Ok(())
    }

    pub fn set_pa_temp(&mut self, celsius: f64) -> Result<()> {
        if !(-25.0..=70.0).contains(&celsius) {
            return Err(Error::msg(format!(
                "PA temperature {celsius} C out of simulated range -25..70"
            )));
        }
        self.state.pa_temp_c = celsius;
        Ok(())
    }

    pub fn shutdown_tx(&mut self) {
        self.state.tx_enabled = false;
        self.state.tx_shutdown = true;
    }

    pub fn reset_tx(&mut self) {
        self.state.tx_shutdown = false;
        self.state.tx_enabled = true;
    }

    pub fn is_tx_shutdown(&self) -> bool {
        self.state.tx_shutdown
    }

    pub fn set_flowgraph(&mut self, fg: LoadedFlowgraph) {
        self.state.mode = mode_from_flowgraph_name(&fg.file_name);
        self.state.flowgraph = Some(fg);
    }

    pub fn clear_flowgraph(&mut self) {
        self.state.mode.clear();
        self.state.flowgraph = None;
    }

    pub fn tx_freq_mhz(&self) -> Option<f64> {
        self.state.flowgraph.as_ref().and_then(|f| f.tx_freq_mhz)
    }

    pub fn rx_freq_mhz(&self) -> Option<f64> {
        self.state.flowgraph.as_ref().and_then(|f| f.rx_freq_mhz)
    }
}

/// Collection of modules with frequency-conflict checks.
#[derive(Debug)]
pub struct ModuleBank {
    modules: HashMap<ModuleId, Module>,
    max: u8,
}

impl ModuleBank {
    pub fn new(max: u8) -> Self {
        let max = max.clamp(1, MAX_MODULES);
        let mut modules = HashMap::new();
        for id in 1..=max {
            modules.insert(id, Module::new(id));
        }
        Self { modules, max }
    }

    pub fn get(&self, id: ModuleId) -> Result<&Module> {
        self.modules.get(&id).ok_or(Error::InvalidModule(id))
    }

    pub fn get_mut(&mut self, id: ModuleId) -> Result<&mut Module> {
        self.modules.get_mut(&id).ok_or(Error::InvalidModule(id))
    }

    pub fn max(&self) -> u8 {
        self.max
    }

    pub fn all_states(&self) -> Vec<ModuleState> {
        let mut ids: Vec<_> = self.modules.keys().copied().collect();
        ids.sort_unstable();
        ids.into_iter()
            .map(|id| self.modules[&id].state().clone())
            .collect()
    }

    /// Reject if another module already uses the same TX frequency.
    pub fn check_tx_conflict(&self, module: ModuleId, tx_freq_mhz: Option<f64>) -> Result<()> {
        let Some(freq) = tx_freq_mhz else {
            return Ok(());
        };
        for (id, m) in &self.modules {
            if *id == module {
                continue;
            }
            if let Some(other) = m.tx_freq_mhz() {
                if freqs_equal(freq, other) {
                    return Err(Error::FrequencyConflict {
                        other: *id,
                        freq_mhz: freq,
                    });
                }
            }
        }
        Ok(())
    }
}

fn freqs_equal(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn mode_from_flowgraph_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains("m17") {
        "m17".into()
    } else if lower.contains("nfm") {
        "nfm".into()
    } else if let Some(stem) = PathBuf::from(name).file_stem().and_then(|s| s.to_str()) {
        stem.split('_').next().unwrap_or(stem).to_string()
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_limit() {
        let mut m = Module::new(1);
        assert!(m.set_power(3.5).is_ok());
        let err = m.set_power(4.0).unwrap_err();
        assert!(matches!(err, Error::PowerLimit { .. }));
    }

    #[test]
    fn frequency_conflict() {
        let mut bank = ModuleBank::new(2);
        bank.get_mut(1).unwrap().set_flowgraph(LoadedFlowgraph {
            path: "a.grc".into(),
            file_name: "a.grc".into(),
            rx_freq_mhz: None,
            tx_freq_mhz: Some(145.0),
        });
        let err = bank.check_tx_conflict(2, Some(145.0)).unwrap_err();
        assert!(matches!(err, Error::FrequencyConflict { other: 1, .. }));
    }

    #[test]
    fn tx_shutdown_needs_reset() {
        let mut m = Module::new(1);
        m.shutdown_tx();
        assert!(m.is_tx_shutdown());
        assert!(!m.state().tx_enabled);
        m.reset_tx();
        assert!(!m.is_tx_shutdown());
        assert!(m.state().tx_enabled);
    }
}
