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
    # Prefer the summarised totals when present.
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
    # de-dupe while preserving order
    seen = set()
    uniq = []
    for p in parts:
        if p not in seen:
            seen.add(p)
            uniq.append(p)
    if uniq:
        util = ", ".join(uniq[:8])
    # Use the last reported Fmax (final timing pass).
    freqs = re.findall(r"Max frequency for clock [^:]+: ([0-9.]+) MHz", text)
    if freqs:
        fmax = f"{freqs[-1]} MHz"
    return util, fmax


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

    # Re-run key tests to capture pass/fail for the report table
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
            # last error-ish line
            lines = [ln for ln in out.splitlines() if "FAILED" in ln or "error" in ln.lower()]
            reason = lines[-1][:200] if lines else f"exit {p.returncode}"
        tests.append((label, passed, reason))

    cargo_test("unit: repeater-core", ["-p", "repeater-core", "--lib"])
    cargo_test("unit: repeater-fpga", ["-p", "repeater-fpga", "--lib"])
    cargo_test(
        "integration: NFM/M17/safety/atten/reset",
        ["-p", "repeater-sim", "--test", "integration"],
    )

    # FPGA selftest
    p = subprocess.run(
        ["fpga/build/fpga-bridge", "--selftest"],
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
    tests.append(
        (
            "FPGA nextpnr+ecppack bitstream",
            bit_ok,
            "backplane_top.bit present" if bit_ok else "bit file missing",
        )
    )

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
