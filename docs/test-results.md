# Test results

- **Date:** 2026-12-14 12:56:54 UTC
- **Commit:** `no-commits-yet` (updated on next Docker run after push)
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
| integration: NFM/M17/safety/atten/reset | PASS | ok |
| FPGA Verilator selftest | PASS | ok |
| FPGA nextpnr+ecppack bitstream | PASS | backplane_top.bit present |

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
- Modules 3-4 attenuator LE pairs are implemented in gateware/plugin mapping but the control-system sim defaults to two modules.
- gr-m17 is installed from branch `main` for GNU Radio 3.10 parity; M17 integration here validates payload relay, not a full gr-m17 demod chain.
