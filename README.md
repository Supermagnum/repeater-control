# repeater-control

Control system for a multi-module amateur radio SDR repeater. Rust core with
plugins, Debian 13 (trixie) simulation (no RF hardware required), and FPGA
attenuator gateware for the 3U backplane.

Hardware specifications and KiCad sources live in a separate repository:

- **[Supermagnum/SDR-repeater](https://github.com/Supermagnum/SDR-repeater)** — modular SDR repeater mechanical/electrical design (backplane, modules, FPGA pinout).

This repository is the **software and simulation** stack that runs on the host
(Milk-V / Debian) and talks to that hardware.

## Workspace

| Path | Role |
|------|------|
| `crates/core` | Engine, safety, sessions, plugin API, socket protocol |
| `crates/cli` | `repeater-control` daemon and client |
| `crates/sim` | Simulation harness and integration tests |
| `plugins/gnss` | GNSS time source |
| `plugins/timeserver` | chrony NTS/NTP time source |
| `plugins/gnuradio` | Flowgraph load/run and ZMQ relay helpers |
| `plugins/fpga` | RF attenuator control via Unix-socket bridge |
| `fpga/` | Attenuator gateware, Verilator bridge, nextpnr build |
| `config/` | Default `config.toml` and `fpga_pins.toml` |
| `tests/flowgraphs/` | NFM / M17 test `.grc` files (ZMQ I/O) |

## Requirements (GNU Radio / gr-m17)

| Component | Version / branch | Notes |
|-----------|------------------|-------|
| Debian | 13 (trixie) | Simulation and CI base |
| GNU Radio | **3.10.x** (trixie package, currently 3.10.12) | From apt |
| [gr-m17](https://github.com/M17-Project/gr-m17) | branch **`main`** | Targets GNU Radio 3.10 |
| gr-m17 `3.8` branch | Do **not** use | Only for GNU Radio 3.8 |

The Docker image and CI clone gr-m17 with `--branch main --recurse-submodules`.

## Quick start (host)

```bash
cargo test --workspace
cargo run -p repeater-cli -- --help
```

## Full simulation in Docker (recommended)

Builds GNU Radio, gr-m17 (`main`), Rust, Yosys/nextpnr/Verilator, runs unit +
integration + FPGA selftest + bitstream, writes `docs/test-results.md`:

```bash
./scripts/run-docker-sim.sh
# equivalent:
docker compose build && docker compose run --rm sim all
```

Runs as non-root user `repeater` inside `debian:trixie`.

## Safety highlights

- Max RF power **3.5 W** per module
- PA alarm at **45 C**, TX shutdown at **50 C** (configurable)
- After shutdown, TX stays off until admin `module <n> reset-tx`
- Time source fallback: GNSS → remote GNSS → timeserver
- Frequency conflict: two modules cannot share the same TX frequency

## Configuration and pins

| Topic | Document |
|-------|----------|
| PA / battery / socket / modules | [`docs/configuration.md`](docs/configuration.md), [`config/config.toml`](config/config.toml) |
| Threshold behaviour | [`docs/thresholds.md`](docs/thresholds.md) |
| FPGA pins, changing LOCATE lines | [`docs/fpga-programming.md`](docs/fpga-programming.md), [`config/fpga_pins.toml`](config/fpga_pins.toml), [`fpga/backplane.lpf`](fpga/backplane.lpf) |
| Plugins and socket protocol | [`docs/plugins.md`](docs/plugins.md) |
| Simulation details | [`docs/simulation.md`](docs/simulation.md) |
| Debian install | [`docs/debian-setup.md`](docs/debian-setup.md) |
| Latest Docker test report | [`docs/test-results.md`](docs/test-results.md) |

## FPGA (LFE5UM-25F-6BG381)

Minimal gateware drives the RF attenuator (`RF_ATT_DATA`, `RF_ATT_CLK`, LE1–LE8).
Module mapping: 1→LE1/LE2, 2→LE3/LE4, 3→LE5/LE6, 4→LE7/LE8.

```bash
make -C fpga selftest   # Verilator bridge
make -C fpga bit        # yosys → nextpnr-ecp5 --um-25k --package CABGA381 --speed 6 → ecppack
```

Simulation bridge socket: `REPEATER_FPGA_SOCK` (default `/tmp/repeater-fpga.sock`).

## License

GPL-3.0-or-later. Test flowgraph provenance: `tests/flowgraphs/SOURCES.md`.
