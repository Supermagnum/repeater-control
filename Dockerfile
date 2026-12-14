# Repeater-control simulation image (Debian 13 / trixie)
FROM debian:trixie

ENV DEBIAN_FRONTEND=noninteractive \
    CARGO_HOME=/opt/cargo \
    RUSTUP_HOME=/opt/rustup \
    PATH=/opt/cargo/bin:/usr/local/bin:$PATH \
    REPEATER_FPGA_SOCK=/tmp/repeater-fpga.sock \
    REPEATER_GR_DRY_RUN=1

RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        cmake \
        curl \
        git \
        pkg-config \
        python3 \
        python3-dev \
        sudo \
        gnuradio \
        gnuradio-dev \
        libspdlog-dev \
        pybind11-dev \
        libsndfile1-dev \
        libudev-dev \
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
        autoconf \
        automake \
        libtool \
        yosys \
        nextpnr-ecp5 \
        nextpnr-ecp5-chipdb \
        fpga-trellis \
        fpga-trellis-database \
        verilator \
        libfmt-dev \
        help2man \
    && rm -rf /var/lib/apt/lists/*

# gr-m17: branch `main` targets GNU Radio 3.10 (matches Debian trixie gnuradio).
# Branch `3.8` is for GNU Radio 3.8 only — do not use it here.
ARG GR_M17_REF=main
RUN set -eux; \
    git clone --depth 1 --branch "${GR_M17_REF}" --recurse-submodules \
      https://github.com/M17-Project/gr-m17.git /tmp/gr-m17; \
    git -C /tmp/gr-m17 submodule update --init --recursive; \
    cmake -S /tmp/gr-m17 -B /tmp/gr-m17/build -DCMAKE_BUILD_TYPE=Release; \
    cmake --build /tmp/gr-m17/build -j"$(nproc)"; \
    cmake --install /tmp/gr-m17/build; \
    ldconfig; \
    rm -rf /tmp/gr-m17; \
    gnuradio-config-info --version; \
    echo "gr-m17 built from branch ${GR_M17_REF} for GNU Radio 3.10"

# Supermagnum OOTs: gr-openssl, gr-nacl, gr-opus, gr-linux-crypto, gr-rake, gr-qradiolink.
# Builds libsodium 1.0.22+ when the distro package is too old (trixie ships 1.0.18).
COPY scripts/install-gr-oots.sh /tmp/install-gr-oots.sh
RUN chmod +x /tmp/install-gr-oots.sh \
    && SKIP_APT=1 /tmp/install-gr-oots.sh \
    && rm -f /tmp/install-gr-oots.sh \
    && rm -rf /tmp/gr-oot-build

RUN useradd --system --create-home --home-dir /home/repeater --shell /bin/bash repeater \
    && mkdir -p /work /opt/cargo /opt/rustup \
    && chown -R repeater:repeater /work /home/repeater /opt/cargo /opt/rustup

# Install Rust as repeater so we never recursively chown a huge toolchain tree
USER repeater
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --default-toolchain stable \
    && /opt/cargo/bin/rustup component add rustfmt clippy

WORKDIR /work
COPY --chown=repeater:repeater . /work

RUN chmod +x /work/scripts/docker-entrypoint.sh /work/scripts/write_test_results.py

# Prebuild so `docker compose up` focuses on running tests
RUN make -C fpga sim selftest \
    && make -C fpga bit \
    && cargo build --workspace

ENTRYPOINT ["/work/scripts/docker-entrypoint.sh"]
CMD ["all"]
