# Test results

- **Date:** 2026-12-14 13:28:00 UTC
- **Commit:** `0b2f95cbbfface185b764f5efbb82b91d7b7070e`
- **Container image:** `repeater-control-sim:trixie` (base `debian:trixie`)
- **User:** `repeater` (non-root)

## Tool versions

| Tool | Version |
|------|---------|
| rustc | rustc 1.100.1 (20ddd0171 2026-11-25) |
| cargo | cargo 1.100.1 (3acc79c0c 2026-11-05) |
| yosys | Yosys 0.52 (git sha1 fee39a3284c90249e1d9684cf6944ffbbcbb8f90) |
| nextpnr-ecp5 | nextpnr-ecp5 0.7-1+b2 |
| verilator | Verilator 5.032 2025-01-01 rev (Debian 5.032-1+b2) |
| gnuradio | 3.10.12.0 |
| gr-m17 | branch main (GNU Radio 3.10) |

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
| usable_ah | 20.0 Ah |
| capacity_remaining_pct | 38.5 |
| learn_cycles | 0 |
| fault_status | 0 |
| charge_status | 0 |
| system_status | 0 |

## Limit curves (issue #1)

Limits from [issue #1](https://github.com/Supermagnum/repeater-control/issues/1): max RF power **3.5 W**; PA alarm **45 C**; PA TX shutdown **50 C**; simulated PA range **-25 C to +70 C** (charts below start at **-20 C**). Battery capacity remaining is an **illustrative self-learning estimate** (coulomb-count + voltage learning; not a DRS register).

### RF power limit (reject above 3.5 W)

Requested power vs allowed forward power. Values above 3.5 W are rejected (`PowerLimit`).

```mermaid
xychart-beta
    title "RF power: requested vs allowed (MAX 3.5 W)"
    x-axis "Requested power (W)" [0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0]
    y-axis "Allowed forward power (W)" 0 --> 4
    line "Allowed" [0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 0, 0, 0]
    line "Limit 3.5 W" [3.5, 3.5, 3.5, 3.5, 3.5, 3.5, 3.5, 3.5, 3.5, 3.5, 3.5]
```

Over-power kicks in at **3.5 W**: requests at 4 W / 5 W map to allowed **0** (command rejected).

### PA temperature actions (from -20 C)

Action level: 0 = periodic log only, 1 = alarm, 2 = TX shutdown (stays off until `module <n> reset-tx`).

```mermaid
xychart-beta
    title "PA temperature safety (alarm 45 C, shutdown 50 C)"
    x-axis "PA temp (C)" [-20, -10, 0, 10, 20, 30, 40, 44, 45, 49, 50, 60, 70]
    y-axis "Action level" 0 --> 2.5
    line "Action" [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 2, 2, 2]
    line "Alarm 45 C" [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]
    line "Shutdown 50 C" [2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2]
```

| PA temperature | Action |
|----------------|--------|
| below 45 C | Log every 30 minutes only |
| >= 45 C | Alarm + log |
| >= 50 C | TX shutdown + alarm + log; admin `reset-tx` required |

### Battery charge / discharge and capacity remaining

Illustrative 6-hour sim window: positive `Ibat` = charge, negative = discharge. Capacity remaining (%) is a **self-learning** estimate (plugin learns usable Ah from charge cycles; not raw Modbus).

```mermaid
xychart-beta
    title "Battery current (A) and capacity remaining (%)"
    x-axis "Time (hours)" [0, 1, 2, 3, 4, 5, 6]
    y-axis "Value" -2 --> 100
    line "Ibat (A)" [0.5, 0.4, 0.2, -0.8, -1.2, -0.5, 0.3]
    line "Capacity remaining (%)" [72, 78, 82, 76, 64, 58, 62]
```

| Phase | Hours | Ibat | Capacity trend |
|-------|-------|------|----------------|
| Charge (AC OK) | 0-2 | +0.2 to +0.5 A | rising |
| Discharge (UPS / load) | 3-5 | -0.5 to -1.2 A | falling |
| Recover | 6 | +0.3 A | rising |

### SWR ratio per module

Current snapshot SWR (linear VSWR). Ideal match is **1.0**; rising reflected power increases SWR.

```mermaid
xychart-beta
    title "SWR ratio per module (snapshot)"
    x-axis "Module" ["1", "2"]
    y-axis "SWR" 1 --> 2
    bar "SWR" [1.00, 1.00]
```

Example reflected-power sweep at 2.5 W forward (module 1) for operator reference:

```mermaid
xychart-beta
    title "Module 1: SWR vs reflected power (Fwd 2.5 W)"
    x-axis "Reflected (W)" [0.00, 0.05, 0.10, 0.20, 0.40, 0.60]
    y-axis "SWR" 1 --> 3
    line "SWR" [1.00, 1.33, 1.50, 1.80, 2.33, 2.85]
```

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
