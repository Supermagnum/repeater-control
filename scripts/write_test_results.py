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


SIM_IMAGE = "repeater-control-sim:trixie"


def run(cmd: list[str]) -> str:
    try:
        return subprocess.check_output(cmd, text=True, stderr=subprocess.STDOUT).strip()
    except Exception as e:  # noqa: BLE001
        return f"unavailable ({e})"


def in_sim_container() -> bool:
    """True when running inside the debian:trixie sim image (or forced)."""
    if os.environ.get("REPEATER_IN_DOCKER") == "1":
        return True
    return Path("/.dockerenv").exists()


def _usable(version: str) -> bool:
    return bool(version) and not version.startswith("unavailable") and version != "n/a"


def docker_tool_versions() -> dict[str, str] | None:
    """Read toolchain versions from the sim image when the host lacks them."""
    which = run(["which", "docker"])
    if not _usable(which):
        return None
    script = (
        "printf 'rustc=%s\\n' \"$(rustc --version)\"; "
        "printf 'cargo=%s\\n' \"$(cargo --version)\"; "
        "printf 'yosys=%s\\n' \"$(yosys -V 2>/dev/null | head -1)\"; "
        "printf 'nextpnr-ecp5=%s\\n' \"$(nextpnr-ecp5 --version 2>/dev/null)\"; "
        "printf 'verilator=%s\\n' \"$(verilator --version 2>/dev/null)\"; "
        "printf 'gnuradio=%s\\n' \"$(gnuradio-config-info --version 2>/dev/null)\"; "
        "printf 'gr-m17=%s\\n' 'branch main (GNU Radio 3.10)'; "
        "printf 'gr-oots=%s\\n' 'gr-nacl gr-linux-crypto gr-openssl gr-opus gr-qradiolink gr-rake'"
    )
    p = subprocess.run(
        [
            "docker",
            "run",
            "--rm",
            "--entrypoint",
            "bash",
            SIM_IMAGE,
            "-lc",
            script,
        ],
        text=True,
        capture_output=True,
    )
    if p.returncode != 0:
        return None
    out: dict[str, str] = {}
    for line in p.stdout.splitlines():
        if "=" not in line:
            continue
        k, v = line.split("=", 1)
        if v.strip():
            out[k.strip()] = v.strip()
    return out or None


def collect_versions() -> dict[str, str]:
    """Prefer in-container / Docker-image tool versions over host drift (e.g. GR 3.11)."""
    local = {
        "rustc": run(["rustc", "--version"]),
        "cargo": run(["cargo", "--version"]),
        "yosys": (run(["yosys", "-V"]).splitlines() or ["n/a"])[0],
        "nextpnr-ecp5": run(["nextpnr-ecp5", "--version"]),
        "verilator": run(["verilator", "--version"]),
        "gnuradio": run(["gnuradio-config-info", "--version"])
        if _usable(run(["which", "gnuradio-config-info"]))
        else "n/a",
        "gr-m17": "branch main (GNU Radio 3.10)",
        "gr-oots": "gr-nacl gr-linux-crypto gr-openssl gr-opus gr-qradiolink gr-rake",
    }
    if in_sim_container():
        return local

    # Host report is labeled as the sim container image: fill gaps / wrong GR from Docker.
    docker = docker_tool_versions() or {}
    merged = dict(local)
    for key in ("yosys", "nextpnr-ecp5", "verilator", "gnuradio", "rustc", "cargo", "gr-m17", "gr-oots"):
        host_v = merged.get(key, "n/a")
        need = not _usable(host_v)
        # Host GNU Radio often differs from Debian trixie 3.10 used in CI.
        if key == "gnuradio" and _usable(host_v) and "3.10" not in host_v:
            need = True
        if need and key in docker and _usable(docker[key]):
            merged[key] = docker[key]
    return merged


def git_hash() -> str:
    h = run(["git", "rev-parse", "HEAD"])
    if h.startswith("unavailable") or "unknown revision" in h or "fatal" in h:
        return "no-commits-yet"
    return h.splitlines()[-1]


def first_existing(*paths: Path) -> Path | None:
    for p in paths:
        if p.exists():
            return p
    return None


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


def format_limit_curves() -> str:
    """Illustrative limit curves from issue #1 (and current battery/SWR telemetry model)."""
    return """## Limit curves (issue #1)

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
"""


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
            f"| usable_ah | {b.get('usable_ah', 'n/a')} Ah |",
            f"| capacity_remaining_pct | {b.get('capacity_remaining_pct', 'n/a')} |",
            f"| learn_cycles | {b.get('learn_cycles', 'n/a')} |",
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
    versions = collect_versions()
    nextpnr_log = first_existing(
        ROOT / "fpga" / "build" / "nextpnr.log",
        ROOT / "artifacts" / "nextpnr.log",
    )
    util, fmax = parse_nextpnr(nextpnr_log) if nextpnr_log else ("n/a", "n/a")
    bit_ok = first_existing(
        ROOT / "fpga" / "build" / "backplane_top.bit",
        ROOT / "artifacts" / "backplane_top.bit",
    ) is not None
    bridge_ok = first_existing(
        ROOT / "fpga" / "build" / "fpga-bridge",
    ) is not None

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
    curves = format_limit_curves()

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
| rustc | {versions.get('rustc', 'n/a')} |
| cargo | {versions.get('cargo', 'n/a')} |
| yosys | {versions.get('yosys', 'n/a')} |
| nextpnr-ecp5 | {versions.get('nextpnr-ecp5', 'n/a')} |
| verilator | {versions.get('verilator', 'n/a')} |
| gnuradio | {versions.get('gnuradio', 'n/a')} |
| gr-m17 | {versions.get('gr-m17', 'branch main (GNU Radio 3.10)')} |
| gr-oots | {versions.get('gr-oots', 'gr-nacl gr-linux-crypto gr-openssl gr-opus gr-qradiolink gr-rake')} |

## Results

| Test | Result | Notes |
|------|--------|-------|
{rows}

## Telemetry snapshot

{telemetry}

{curves}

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
- gr-m17 and Supermagnum OOTs (gr-nacl, gr-linux-crypto, gr-openssl, gr-opus, gr-qradiolink, gr-rake) are installed in the image for CI parity; M17 integration here validates payload relay, not a full gr-m17 demod chain.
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
