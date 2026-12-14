# Simulation environment

Target platform: Debian 13 (trixie), amd64. The same sources must also build
for riscv64.

- GNU Radio **3.10.x** from apt; [gr-m17](https://github.com/M17-Project/gr-m17) branch **`main`** (GR 3.10). Do not use gr-m17 branch `3.8`.
- Related OOTs installed by [`scripts/install-gr-oots.sh`](../scripts/install-gr-oots.sh): [gr-nacl](https://github.com/Supermagnum/gr-nacl), [gr-linux-crypto](https://github.com/Supermagnum/gr-linux-crypto), [gr-openssl](https://github.com/Supermagnum/gr-openssl), [gr-opus](https://github.com/Supermagnum/gr-opus), [gr-qradiolink](https://github.com/Supermagnum/gr-qradiolink), [gr-rake](https://github.com/Supermagnum/gr-rake).
- Hardware reference: [Supermagnum/SDR-repeater](https://github.com/Supermagnum/SDR-repeater)
- Full stack (recommended): `./scripts/run-docker-sim.sh`

## Dedicated user

Never run the daemon as root. Create the `repeater` system user (see
`packaging/systemd/repeater-sysusers.conf`) and start via
`packaging/systemd/repeater-control.service`, which enables hardening options
such as `NoNewPrivileges` and `ProtectSystem=strict`.

## Build

```bash
cargo build --workspace
```

Simulation binary:

```bash
cargo run -p repeater-sim
```

Daemon in sim mode (uses simulated GNSS / dry-run GNU Radio when `grcc` is
absent):

```bash
cargo run -p repeater-cli -- --sim --config ./config/config.toml daemon
```

Override the socket path in `config/config.toml` for local runs (for example
`/tmp/repeater-control.sock`).

## Flowgraphs

Test flowgraphs live in `tests/flowgraphs/` (NFM and M17, RX/TX, 2 m and
70 cm). Provenance is recorded in `tests/flowgraphs/SOURCES.md`.

## Tests

Unit tests (no GNU Radio required):

```bash
cargo test -p repeater-core
cargo test -p repeater-gnuradio
```

Integration tests (simulation issue scenarios):

```bash
cargo test -p repeater-sim --test integration
```

Full workspace:

```bash
cargo test --workspace
```

### Integration scenarios

1. **NFM**: load `nfm_70cm_rx.grc` on module 1 and `nfm_2m_tx.grc` on module 2;
   inject a 1 kHz tone; pass when module 2 output SNR exceeds the threshold.
2. **M17**: load `m17_70cm_rx.grc` on module 2 and `m17_2m_tx.grc` on module 1;
   inject payload/callsign; pass when it arrives unchanged.
3. **Safety**: 4 W rejected; 45 C alarm; 50 C TX shutdown; TX stays off until
   `module <n> reset-tx`; TX frequency conflict rejected.

Interval logging uses an injectable clock so 30-minute periods advance
instantly in tests.

## Time source fallback

Order: GNSS plugin → GNSS from a linked remote repeater → timeserver
(chrony). Every switch is logged.

## GNU Radio in CI / local

Set `REPEATER_GR_DRY_RUN=1` to force stub compilation. When `grcc` is on
`PATH`, the gnuradio plugin compiles `.grc` files and runs the generated
Python as a child process. Module audio/IQ uses ZMQ; core relays module RX
audio out to the other module TX audio in.
