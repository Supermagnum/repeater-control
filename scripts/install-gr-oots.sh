#!/usr/bin/env bash
# Build and install GNU Radio OOT dependencies used with repeater-control.
# Target: Debian 13 (trixie) / GNU Radio 3.10.x
set -euo pipefail

PREFIX="${CMAKE_INSTALL_PREFIX:-/usr/local}"
BUILD_ROOT="${GR_OOT_BUILD_ROOT:-/tmp/gr-oot-build}"
JOBS="${JOBS:-$(nproc)}"
LIBSODIUM_TAG="${LIBSODIUM_TAG:-1.0.22-RELEASE}"

log() { printf '[gr-oots] %s\n' "$*"; }

need_cmd() {
  command -v "$1" >/dev/null 2>&1 || {
    echo "missing required command: $1" >&2
    exit 1
  }
}

install_apt_deps() {
  if [[ "${SKIP_APT:-0}" == "1" ]]; then
    log "SKIP_APT=1; not installing packages"
    return
  fi
  if [[ "$(id -u)" -ne 0 ]]; then
    log "not root; ensure build deps are already installed"
    return
  fi
  export DEBIAN_FRONTEND=noninteractive
  apt-get update
  apt-get install -y --no-install-recommends \
    build-essential \
    cmake \
    git \
    pkg-config \
    python3 \
    python3-dev \
    pybind11-dev \
    libspdlog-dev \
    libsndfile1-dev \
    libboost-dev \
    libboost-system-dev \
    libboost-filesystem-dev \
    libboost-thread-dev \
    libboost-program-options-dev \
    libboost-regex-dev \
    libboost-date-time-dev \
    libboost-test-dev \
    libvolk-dev \
    libssl-dev \
    libkeyutils-dev \
    libopus-dev \
    libcodec2-dev \
    libzmq3-dev \
    cppzmq-dev \
    libgpgme-dev \
    gnuradio \
    gnuradio-dev \
    autoconf \
    automake \
    libtool
}

ensure_libsodium() {
  local ver newest
  ver="$(pkg-config --modversion libsodium 2>/dev/null || true)"
  if [[ -n "${ver}" ]]; then
    # Require 1.0.22+ for X-Wing / SHA-3 APIs used by gr-nacl.
    newest="$(printf '%s\n' "${ver}" "1.0.22" | sort -V | tail -1)"
    if [[ "${newest}" == "${ver}" ]]; then
      log "libsodium ${ver} OK"
      return
    fi
    log "libsodium ${ver} is older than 1.0.22; building ${LIBSODIUM_TAG}"
  else
    log "libsodium not found; building ${LIBSODIUM_TAG}"
  fi

  need_cmd git
  need_cmd make
  mkdir -p "${BUILD_ROOT}"
  local src="${BUILD_ROOT}/libsodium"
  rm -rf "${src}"
  git clone --depth 1 --branch "${LIBSODIUM_TAG}" \
    https://github.com/jedisct1/libsodium.git "${src}"
  (
    cd "${src}"
    ./autogen.sh
    ./configure --prefix="${PREFIX}"
    make -j"${JOBS}"
    make install
  )
  ldconfig || true
  export PKG_CONFIG_PATH="${PREFIX}/lib/pkgconfig:${PREFIX}/lib/x86_64-linux-gnu/pkgconfig:${PKG_CONFIG_PATH:-}"
}

build_oot() {
  local name="$1"
  local url="$2"
  local ref="$3"
  local extra_cmake="${4:-}"

  need_cmd cmake
  need_cmd git
  mkdir -p "${BUILD_ROOT}"
  local src="${BUILD_ROOT}/${name}"
  log "building ${name} (${ref})"
  rm -rf "${src}"
  git clone --depth 1 --branch "${ref}" --recurse-submodules "${url}" "${src}"
  git -C "${src}" submodule update --init --recursive || true
  cmake -S "${src}" -B "${src}/build" \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX="${PREFIX}" \
    ${extra_cmake}
  cmake --build "${src}/build" -j"${JOBS}"
  cmake --install "${src}/build"
  ldconfig || true
  log "installed ${name}"
}

main() {
  need_cmd gnuradio-config-info
  log "GNU Radio $(gnuradio-config-info --version)"
  install_apt_deps
  export PKG_CONFIG_PATH="${PREFIX}/lib/pkgconfig:${PREFIX}/lib/x86_64-linux-gnu/pkgconfig:${PKG_CONFIG_PATH:-}"
  ensure_libsodium

  # Build order: crypto primitives first, then higher-level modules.
  build_oot gr-openssl https://github.com/Supermagnum/gr-openssl.git master
  build_oot gr-nacl https://github.com/Supermagnum/gr-nacl.git master
  build_oot gr-opus https://github.com/Supermagnum/gr-opus.git main
  build_oot gr-linux-crypto https://github.com/Supermagnum/gr-linux-crypto.git master
  build_oot gr-rake https://github.com/Supermagnum/gr-rake.git main
  build_oot gr-qradiolink https://github.com/Supermagnum/gr-qradiolink.git main

  log "all OOT modules installed under ${PREFIX}"
  python3 - <<'PY' || true
mods = [
    ("gnuradio.crypto", "gr-openssl"),
    ("gnuradio.nacl", "gr-nacl"),
    ("gr_opus", "gr-opus"),
    ("gnuradio.linux_crypto", "gr-linux-crypto"),
    ("gnuradio.rake_receiver", "gr-rake"),
    ("gnuradio.qradiolink", "gr-qradiolink"),
]
import importlib
for mod, label in mods:
    try:
        importlib.import_module(mod)
        print(f"import ok: {label} ({mod})")
    except Exception as e:
        print(f"import check skipped/failed for {label}: {e}")
PY
}

main "$@"
