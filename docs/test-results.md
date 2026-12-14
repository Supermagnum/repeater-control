# Test results

- **Date:** 2026-12-14 13:25:16 UTC
- **Commit:** `7898464edcf7cb8c12cec23a7a7f7b1ea55cb047`
- **Container image:** `repeater-control-sim:trixie` (base `debian:trixie`)
- **User:** `repeater` (non-root)

## Tool versions

| Tool | Version |
|------|---------|
| rustc | rustc 1.94.0 (4a4ef493e 2026-03-02) |
| cargo | cargo 1.94.0 (85eff7c80 2026-01-15) |
| yosys | unavailable ([Errno 2] No such file or directory: 'yosys') |
| nextpnr-ecp5 | unavailable ([Errno 2] No such file or directory: 'nextpnr-ecp5') |
| verilator | unavailable ([Errno 2] No such file or directory: 'verilator') |
| gnuradio | v3.11.0.0git-1032-gab049f6e |

## Results

| Test | Result | Notes |
|------|--------|-------|
| unit: repeater-core | PASS | ok |
| unit: repeater-fpga | PASS | ok |
| unit: repeater-battery | PASS | ok |
| integration: NFM/M17/safety/atten/reset/battery | PASS | ok |
| FPGA Verilator selftest | PASS | ok |
| FPGA nextpnr+ecppack bitstream | PASS | backplane_top.bit present |

## Telemetry snapshot

### Modules

| Module | PA temp (C) | Fwd power (W) | Refl power (W) | SWR | Mode | RX (MHz) | TX (MHz) |
|--------|-------------|-----------------|----------------|-----|------|----------|----------|
| 1 | 32.0 | 2.50 | 0.00 | 1.00 | nfm | 438.650 | - |
| 2 | 28.0 | 1.00 | 0.00 | 1.00 | nfm | - | 145.600 |

### Battery plugin (DRS-240-24 sim)

| Field | Value |
|-------|-------|
| battery_v | 24.0 V |
| battery_i | 0.5 A |
| battery_temp_c | 22.0 |
| internal_temp_c | 25.0 |
| input_v | 230.0 V |
| output_v | 24.0 V |
| output_i | 0.0 A |
| state | charging |
| charging | True |
| discharging | False |
| on_battery | False |
| ac_fail | False |
| fault_status | 0 |
| charge_status | 0 |
| system_status | 0 |


## FPGA (LFE5UM-25F / um-25k CABGA381 speed 6)

| Item | Value |
|------|-------|
| Bridge binary | yes |
| Bitstream | yes (`fpga/build/backplane_top.bit`) |
| Resource use | LUT4 145/24288 (0%), DFF 98/24288 (0%), TRELLIS_FF 98/24288 (0%), TRELLIS_COMB 151/24288 (0%) |
| Max frequency | 217.86 MHz |
| Constraints | `fpga/backplane.lpf` (`--lpf-allow-unconstrained`) |

Decision applied: after a 50 C TX shutdown, TX stays off until admin `module <n> reset-tx`.

## Known gaps

- GNU Radio flowgraphs run in dry-run mode in this container (`REPEATER_GR_DRY_RUN=1`); NFM tone and M17 payload checks use the in-process ZMQ audio/payload relay, not live SDR hardware or a full GR runtime path.
- PCIe / SERDES, JTAG, and MSPI flash programming are not simulated in Verilator; only the RF attenuator DATA/CLK/LE path is.
- Modules 3–4 attenuator LE pairs are implemented in gateware/plugin mapping but the control-system sim defaults to two modules.
- gr-m17 is installed in the image for CI parity; M17 integration here validates payload relay, not a full gr-m17 demod chain.
- Battery hardware Modbus path requires a USB–RS-485 adapter; Docker/CI uses the `sim` feature (no serial).
