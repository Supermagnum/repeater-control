#!/usr/bin/env bash
# Run as user `repeater` inside the debian:trixie simulation container.
set -euo pipefail

cd /work
export REPEATER_FPGA_SOCK="${REPEATER_FPGA_SOCK:-/tmp/repeater-fpga.sock}"
export REPEATER_GR_DRY_RUN="${REPEATER_GR_DRY_RUN:-1}"
export REPEATER_REQUIRE_FPGA="${REPEATER_REQUIRE_FPGA:-1}"
export REPEATER_IN_DOCKER="${REPEATER_IN_DOCKER:-1}"
export PATH="/opt/cargo/bin:${PATH}"

CMD="${1:-all}"

start_fpga_bridge() {
  if [[ ! -x fpga/build/fpga-bridge ]]; then
    echo "Building FPGA Verilator bridge..."
    make -C fpga sim
  fi
  rm -f "${REPEATER_FPGA_SOCK}"
  fpga/build/fpga-bridge --socket "${REPEATER_FPGA_SOCK}" &
  BRIDGE_PID=$!
  for _ in $(seq 1 50); do
    [[ -S "${REPEATER_FPGA_SOCK}" ]] && break
    sleep 0.1
  done
  if [[ ! -S "${REPEATER_FPGA_SOCK}" ]]; then
    echo "FPGA bridge failed to create ${REPEATER_FPGA_SOCK}" >&2
    exit 1
  fi
  echo "FPGA bridge pid ${BRIDGE_PID} on ${REPEATER_FPGA_SOCK}"
}

stop_fpga_bridge() {
  if [[ -n "${BRIDGE_PID:-}" ]]; then
    kill "${BRIDGE_PID}" 2>/dev/null || true
    wait "${BRIDGE_PID}" 2>/dev/null || true
  fi
  rm -f "${REPEATER_FPGA_SOCK}"
}

trap stop_fpga_bridge EXIT

run_unit() {
  cargo test -p repeater-core --lib
  cargo test -p repeater-fpga --lib
  cargo test -p repeater-battery --lib
  cargo test -p repeater-gnuradio --lib
  cargo test -p repeater-gnss --lib
  cargo test -p repeater-timeserver --lib
  cargo test -p repeater-sim --lib
}

run_fpga_selftest() {
  if [[ ! -x fpga/build/fpga-bridge ]]; then
    make -C fpga sim
  fi
  make -C fpga selftest
}

run_fpga_synth() {
  if [[ ! -f fpga/build/backplane_top.bit ]]; then
    make -C fpga bit
  else
    echo "Using existing fpga/build/backplane_top.bit"
  fi
  echo "---- nextpnr log (tail) ----"
  tail -n 80 fpga/build/nextpnr.log || true
}

run_integration() {
  start_fpga_bridge
  cargo test -p repeater-sim --test integration -- --nocapture
}

publish_artifacts() {
  mkdir -p /work/artifacts
  cp -f fpga/build/backplane_top.bit /work/artifacts/ 2>/dev/null || true
  cp -f fpga/build/nextpnr.log /work/artifacts/ 2>/dev/null || true
  cp -f fpga/build/backplane_top.nextpnr.json /work/artifacts/ 2>/dev/null || true
  cp -f docs/test-results.md /work/artifacts/ 2>/dev/null || true
}

write_results() {
  python3 scripts/write_test_results.py "$@"
  publish_artifacts
}

case "${CMD}" in
  unit)
    run_unit
    ;;
  fpga)
    run_fpga_selftest
    run_fpga_synth
    ;;
  integration)
    run_integration
    ;;
  all)
    run_fpga_selftest
    run_fpga_synth
    run_unit
    run_integration
    write_results
    ;;
  results)
    write_results
    ;;
  bridge)
    exec fpga/build/fpga-bridge --socket "${REPEATER_FPGA_SOCK}"
    ;;
  *)
    echo "Usage: $0 {all|unit|fpga|integration|results|bridge}" >&2
    exit 2
    ;;
esac
