#!/usr/bin/env python3
"""Collect tool versions and write docs/test-results.md after a sim run."""

from __future__ import annotations

import datetime as dt
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "docs" / "test-results.md"


def run(cmd: list[str]) -> str:
    try:
        return subprocess.check_output(cmd, text=True, stderr=subprocess.STDOUT).strip()
    except Exception as e:  # noqa: BLE001
        return f"unavailable ({e})"


def git_hash() -> str:
    h = run(["git", "rev-parse", "HEAD"])
    if h.startswith("unavailable") or "unknown revision" in h or "fatal" in h:
        return "no-commits-yet"
    return h.splitlines()[-1]


def parse_nextpnr(log: Path) -> tuple[str, str]:
    if not log.exists():
        return "n/a", "n/a"
    text = log.read_text(errors="replace")
    util = "n/a"
    fmax = "n/a"
    lut = re.search(r"Total LUT4s:\s+(\d+)/(\d+)\s+(\d+)%", text)
    dff = re.search(r"Total DFFs:\s+(\d+)/(\d+)\s+(\d+)%", text)
    parts = []
    if lut:
        parts.append(f"LUT4 {lut.group(1)}/{lut.group(2)} ({lut.group(3)}%)")
    if dff:
        parts.append(f"DFF {dff.group(1)}/{dff.group(2)} ({dff.group(3)}%)")
    slices = re.findall(r"Info:\s+([A-Z0-9_]+):\s+(\d+)/(\d+)\s+(\d+)%", text)
    for n, a, b, p in slices:
        if n in ("TRELLIS_FF", "TRELLIS_COMB", "TRELLIS_SLICE", "DPIOMUX"):
            parts.append(f"{n} {a}/{b} ({p}%)")
    seen = set()
    uniq = []
    for p in parts:
        if p not in seen:
            seen.add(p)
            uniq.append(p)
    if uniq:
        util = ", ".join(uniq[:8])
    freqs = re.findall(r"Max frequency for clock [^:]+: ([0-9.]+) MHz", text)
    if freqs:
        fmax = f"{freqs[-1]} MHz"
    return util, fmax


def sim_snapshot() -> dict:
    env = os.environ.copy()
    env["REPEATER_GR_DRY_RUN"] = "1"
    p = subprocess.run(
        ["cargo", "run", "-q", "-p", "repeater-sim", "--", "snapshot"],
        cwd=ROOT,
        text=True,
        capture_output=True,
        env=env,
    )
    if p.returncode != 0:
        return {"error": (p.stdout + p.stderr)[-500:]}
    # Snapshot prints JSON; ignore tracing noise before the first '{'
    out = p.stdout
    idx = out.find("{")
    if idx < 0:
        return {"error": "no JSON in snapshot output"}
    try:
        return json.loads(out[idx:])
    except json.JSONDecodeError as e:
        return {"error": f"json: {e}"}


def format_telemetry(snap: dict) -> str:
    if "error" in snap:
        return f"_snapshot unavailable: {snap['error']}_"
    rows = []
    for m in snap.get("modules", []):
        fg = m.get("flowgraph") or {}
        rx = fg.get("rx_freq_mhz")
        tx = fg.get("tx_freq_mhz")
        rx_s = f"{rx:.3f}" if isinstance(rx, (int, float)) else "-"
        tx_s = f"{tx:.3f}" if isinstance(tx, (int, float)) else "-"
        rows.append(
            f"| {m.get('id')} | {m.get('pa_temp_c', 0):.1f} | "
            f"{m.get('forward_power_w', 0):.2f} | {m.get('reflected_power_w', 0):.2f} | "
            f"{m.get('swr', 0):.2f} | {m.get('mode') or '-'} | {rx_s} | {tx_s} |"
        )
    module_table = "\n".join(rows) if rows else "| - | - | - | - | - | - | - | - |"
    b = snap.get("battery") or {}
    bat_rows = "\n".join(
        [
            f"| battery_v | {b.get('battery_v', 'n/a')} V |",
            f"| battery_i | {b.get('battery_i', 'n/a')} A |",
            f"| battery_temp_c | {b.get('temperature_c', 'n/a')} |",
            f"| internal_temp_c | {b.get('internal_temp_c', 'n/a')} |",
            f"| input_v | {b.get('input_v', 'n/a')} V |",
            f"| output_v | {b.get('output_v', 'n/a')} V |",
            f"| output_i | {b.get('output_i', 'n/a')} A |",
            f"| state | {b.get('state', 'n/a')} |",
            f"| charging | {b.get('charging', 'n/a')} |",
            f"| discharging | {b.get('discharging', 'n/a')} |",
            f"| on_battery | {b.get('on_battery', 'n/a')} |",
            f"| ac_fail | {b.get('ac_fail', 'n/a')} |",
            f"| fault_status | {b.get('fault_status', 'n/a')} |",
            f"| charge_status | {b.get('charge_status', 'n/a')} |",
            f"| system_status | {b.get('system_status', 'n/a')} |",
        ]
    )
    return f"""### Modules

| Module | PA temp (C) | Fwd power (W) | Refl power (W) | SWR | Mode | RX (MHz) | TX (MHz) |
|--------|-------------|-----------------|----------------|-----|------|----------|----------|
{module_table}

### Battery plugin (DRS-240-24 sim)

| Field | Value |
|-------|-------|
{bat_rows}
"""


def main() -> int:
    now = dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%d %H:%M:%S UTC")
    versions = {
        "rustc": run(["rustc", "--version"]),
        "cargo": run(["cargo", "--version"]),
        "yosys": run(["yosys", "-V"]).splitlines()[0] if run(["yosys", "-V"]) else "n/a",
        "nextpnr-ecp5": run(["nextpnr-ecp5", "--version"]),
        "ecppack": run(["ecppack", "--help"]).splitlines()[0]
        if "unavailable" not in run(["which", "ecppack"])
        else "n/a",
        "verilator": run(["verilator", "--version"]),
        "gnuradio": run(["gnuradio-config-info", "--version"])
        if "unavailable" not in run(["which", "gnuradio-config-info"])
        else run(["apt-cache", "policy", "gnuradio"]).splitlines()[:3],
    }
    util, fmax = parse_nextpnr(ROOT / "fpga" / "build" / "nextpnr.log")
    bit_ok = (ROOT / "fpga" / "build" / "backplane_top.bit").exists()
    bridge_ok = (ROOT / "fpga" / "build" / "fpga-bridge").exists()

    tests = []

    def cargo_test(label: str, args: list[str]) -> None:
        env = os.environ.copy()
        p = subprocess.run(
            ["cargo", "test", *args],
            cwd=ROOT,
            text=True,
            capture_output=True,
            env=env,
        )
        out = p.stdout + p.stderr
        passed = p.returncode == 0
        reason = "ok"
        if not passed:
            lines = [ln for ln in out.splitlines() if "FAILED" in ln or "error" in ln.lower()]
            reason = lines[-1][:200] if lines else f"exit {p.returncode}"
        tests.append((label, passed, reason))

    cargo_test("unit: repeater-core", ["-p", "repeater-core", "--lib"])
    cargo_test("unit: repeater-fpga", ["-p", "repeater-fpga", "--lib"])
    cargo_test("unit: repeater-battery", ["-p", "repeater-battery", "--lib"])
    cargo_test(
        "integration: NFM/M17/safety/atten/reset/battery",
        ["-p", "repeater-sim", "--test", "integration"],
    )

    bridge = ROOT / "fpga" / "build" / "fpga-bridge"
    if bridge.is_file() and os.access(bridge, os.X_OK):
        p = subprocess.run(
            [str(bridge), "--selftest"],
            cwd=ROOT,
            text=True,
            capture_output=True,
        )
        tests.append(
            (
                "FPGA Verilator selftest",
                p.returncode == 0,
                "ok" if p.returncode == 0 else (p.stdout + p.stderr)[-200:],
            )
        )
    else:
        tests.append(("FPGA Verilator selftest", False, "fpga-bridge binary missing"))
    tests.append(
        (
            "FPGA nextpnr+ecppack bitstream",
            bit_ok,
            "backplane_top.bit present" if bit_ok else "bit file missing",
        )
    )

    snap = sim_snapshot()
    telemetry = format_telemetry(snap)

    rows = "\n".join(
        f"| {name} | {'PASS' if ok else 'FAIL'} | {reason} |" for name, ok, reason in tests
    )

    body = f"""# Test results

- **Date:** {now}
- **Commit:** `{git_hash()}`
- **Container image:** `repeater-control-sim:trixie` (base `debian:trixie`)
- **User:** `repeater` (non-root)

## Tool versions

| Tool | Version |
|------|---------|
| rustc | {versions['rustc']} |
| cargo | {versions['cargo']} |
| yosys | {versions['yosys']} |
| nextpnr-ecp5 | {versions['nextpnr-ecp5']} |
| verilator | {versions['verilator']} |
| gnuradio | {versions['gnuradio']} |

## Results

| Test | Result | Notes |
|------|--------|-------|
{rows}

## Telemetry snapshot

{telemetry}

## FPGA (LFE5UM-25F / um-25k CABGA381 speed 6)

| Item | Value |
|------|-------|
| Bridge binary | {'yes' if bridge_ok else 'no'} |
| Bitstream | {'yes' if bit_ok else 'no'} (`fpga/build/backplane_top.bit`) |
| Resource use | {util} |
| Max frequency | {fmax} |
| Constraints | `fpga/backplane.lpf` (`--lpf-allow-unconstrained`) |

Decision applied: after a 50 C TX shutdown, TX stays off until admin `module <n> reset-tx`.

## Known gaps

- GNU Radio flowgraphs run in dry-run mode in this container (`REPEATER_GR_DRY_RUN=1`); NFM tone and M17 payload checks use the in-process ZMQ audio/payload relay, not live SDR hardware or a full GR runtime path.
- PCIe / SERDES, JTAG, and MSPI flash programming are not simulated in Verilator; only the RF attenuator DATA/CLK/LE path is.
- Modules 3–4 attenuator LE pairs are implemented in gateware/plugin mapping but the control-system sim defaults to two modules.
- gr-m17 is installed in the image for CI parity; M17 integration here validates payload relay, not a full gr-m17 demod chain.
- Battery hardware Modbus path requires a USB–RS-485 adapter; Docker/CI uses the `sim` feature (no serial).
"""
    OUT.parent.mkdir(parents=True, exist_ok=True)
    written = []
    for dest in (OUT, ROOT / "artifacts" / "test-results.md", Path("/tmp/test-results.md")):
        try:
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(body)
            written.append(str(dest))
        except OSError as e:
            print(f"warning: could not write {dest}: {e}", file=sys.stderr)
    if not written:
        print(body)
        print("error: could not write test-results.md anywhere", file=sys.stderr)
        return 2
    print("Wrote " + ", ".join(written))
    return 0 if all(ok for _, ok, _ in tests) else 1


if __name__ == "__main__":
    sys.exit(main())
